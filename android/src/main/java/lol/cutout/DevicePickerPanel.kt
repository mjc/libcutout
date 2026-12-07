package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Typeface
import android.graphics.drawable.RippleDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import java.util.Locale
import uniffi.cutout_mobile_ffi.DiscoveryCandidateAction
import uniffi.cutout_mobile_ffi.DiscoveryCandidateSection
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileDemoVehicleProfileDto
import uniffi.cutout_mobile_ffi.MobileGarageVehicleDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto

internal fun formatGarageReadingAge(context: Context, observedAtMs: ULong?, nowMs: Long): String {
    if (observedAtMs == null || observedAtMs == 0uL) {
        return context.getString(R.string.garage_saved_earlier)
    }
    val observedLong = observedAtMs.toLong()
    val safeNow = maxOf(nowMs, observedLong)
    val ageMs = safeNow - observedLong
    val minutes = ageMs / 60_000L
    val hours = ageMs / 3_600_000L
    val days = ageMs / 86_400_000L
    return when {
        minutes < 1L -> context.getString(R.string.garage_saved_just_now)
        hours < 1L -> context.getString(R.string.garage_saved_minutes_ago, minutes.toInt())
        days < 1L -> context.getString(R.string.garage_saved_hours_ago, hours.toInt())
        else -> context.getString(R.string.garage_saved_days_ago, days.toInt())
    }
}

/** Native Android rendering of the SwiftUI device picker. The bottom navigation belongs to the host. */
class DevicePickerPanel(
    context: Context,
    private val onScan: () -> Unit,
    private val onOpenSettings: () -> Unit,
    private val onOpenConfiguration: () -> Unit,
    private val onConnect: (String) -> Unit,
    private val onRenameGarageVehicle: (String, String?) -> Unit = { _, _ -> },
    private val onRemoveGarageVehicle: (String) -> Unit = {},
    private val onStartDemo: (MobileDemoVehicleProfileDto) -> Unit = {},
    private val nowWallClockMs: () -> Long = System::currentTimeMillis,
) : ScrollView(context) {
    private val appContext = context
    private val ui = CutoutUi(appContext)
    private val content = ui.column()
    private val header = ui.row()
    private val garageSection = ui.column().apply {
        tag = "picker_garage_section"
        visibility = View.GONE
    }
    private val garageRows = ui.column().apply { tag = "picker_garage_rows" }
    private val garageRowViews = linkedMapOf<String, GarageRow>()
    private var garageVehicles: List<MobileGarageVehicleDto> = emptyList()
    private var renderedGarageOrder: List<String> = emptyList()
    private var lastPresentation = BlePresentation()
    private var lastPermitted = true
    private var lastEnabled = true
    private var lastHasScanned = false
    private var hasRendered = false
    private var pendingGarageConnectId: String? = null
    private val status = ui.row()
    private val rows = ui.column()
    private val rowViews = linkedMapOf<String, DeviceRow>()
    private val recoveryPanel = ui.column().apply {
        tag = "picker_recovery"
        setPadding(ui.dp(18), ui.dp(18), ui.dp(18), ui.dp(18))
        background = ui.rounded(24)
    }
    private val recoveryText = ui.text("", 14f, false, ui.muted)
    private val recoveryAction = ui.action("", primary = true) { }.apply { tag = "picker_recovery_primary" }
    private val settingsAction = ui.action(appContext.getString(R.string.picker_open_settings)) { onOpenSettings() }
        .apply { tag = "picker_recovery_settings" }
    private var renderedOrder: List<String> = emptyList()
    private var renderedRecovery: List<Boolean>? = null

    private enum class GarageActionState { CONNECT, CONNECTING, RETRY }

    private data class DemoProfileButtonSpec(
        val profile: MobileDemoVehicleProfileDto,
        val labelRes: Int,
        val buttonTag: String,
    )

    private val demoProfileButtons = listOf(
        DemoProfileButtonSpec(MobileDemoVehicleProfileDto.ELECTRIC_UNICYCLE, R.string.demo_profile_euc, "demo_profile_euc"),
        DemoProfileButtonSpec(MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD, R.string.demo_profile_vesc, "demo_profile_vesc"),
        DemoProfileButtonSpec(MobileDemoVehicleProfileDto.ELECTRIC_SKATEBOARD, R.string.demo_profile_eskate, "demo_profile_eskate"),
    )

    init {
        isFillViewport = true
        clipToPadding = false
        setBackgroundColor(ui.background)
        content.setPadding(ui.dp(24), ui.dp(8), ui.dp(24), ui.dp(24))
        addView(content, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

        val brand = ui.text("CutOut", 17f, true)
        header.addView(brand, LinearLayout.LayoutParams(0, ui.dp(44), 1f))
        val gear = FrameLayout(appContext).apply {
            tag = "picker_setup"
            isClickable = true
            isFocusable = true
            contentDescription = appContext.getString(R.string.picker_open_setup)
            addView(ui.icon(CutoutSymbol.GEAR, ui.foreground, 22), FrameLayout.LayoutParams(ui.dp(22), ui.dp(22), Gravity.CENTER))
            setOnClickListener { onOpenConfiguration() }
            minimumWidth = ui.dp(48); minimumHeight = ui.dp(48)
            background = ui.rounded(12, ui.background, false)
        }
        header.addView(gear, LinearLayout.LayoutParams(ui.dp(48), ui.dp(48)))
        content.addView(header)

        val title = ui.title(appContext.getString(R.string.picker_title))
        title.contentDescription = appContext.getString(R.string.picker_title)
        content.addView(title, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(20) })

        val garageHeader = ui.text(appContext.getString(R.string.garage_section_title), 18f, true).apply {
            isAccessibilityHeading = true
            tag = "picker_garage_header"
        }
        garageSection.addView(garageHeader, LinearLayout.LayoutParams(-1, -2))
        garageSection.addView(garageRows, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
        content.addView(garageSection, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(16) })

        content.addView(ui.text(appContext.getString(R.string.picker_subtitle), 15f, false, ui.muted).apply {
            tag = "picker_nearby_header"
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        }, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(14) })

        status.gravity = Gravity.CENTER_VERTICAL
        val indicator = FrameLayout(appContext)
        indicator.addView(PickerStatusGlyph(appContext).apply { tag = "picker_status_glyph" },
            FrameLayout.LayoutParams(ui.dp(18), ui.dp(18), Gravity.CENTER))
        status.addView(indicator, LinearLayout.LayoutParams(ui.dp(20), ui.dp(20)))
        val statusText = ui.text("", 15f, false, ui.muted)
        statusText.tag = "picker_status_text"
        status.addView(statusText, LinearLayout.LayoutParams(0, -2, 1f).apply { leftMargin = ui.dp(10) })
        val spinner = ProgressBar(appContext).apply {
            tag = "picker_spinner"
            isIndeterminate = true
            indeterminateTintList = android.content.res.ColorStateList.valueOf(ui.yellow)
        }
        indicator.addView(spinner, FrameLayout.LayoutParams(ui.dp(18), ui.dp(18), Gravity.CENTER))
        content.addView(status, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(20) })

        recoveryPanel.addView(recoveryText)
        recoveryPanel.addView(recoveryAction, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(14) })
        recoveryPanel.addView(settingsAction, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
        content.addView(recoveryPanel, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(16) })
        content.addView(rows, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(20) })

        val demoSection = ui.column().apply {
            tag = "picker_demo_section"
            setPadding(ui.dp(16), ui.dp(16), ui.dp(16), ui.dp(16))
            background = ui.rounded(20)
        }
        demoSection.addView(ui.text(appContext.getString(R.string.demo_section_title), 18f, true).apply {
            tag = "picker_demo_header"
            isAccessibilityHeading = true
        })
        demoSection.addView(
            ui.text(appContext.getString(R.string.demo_section_subtitle), 14f, false, ui.muted),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(4) },
        )
        demoProfileButtons.forEachIndexed { index, spec ->
            val label = appContext.getString(spec.labelRes)
            val button = ui.gloveButton(
                title = label,
                fill = ui.background,
                textColor = ui.foreground,
                borderColor = ui.stroke,
                borderWidthDp = 1f,
                minHeightDp = 52,
            ) {
                onStartDemo(spec.profile)
            }.apply {
                tag = spec.buttonTag
                maxLines = 2
                contentDescription = label
            }
            demoSection.addView(button, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(if (index == 0) 12 else 8)
            })
        }
        content.addView(demoSection, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(20) })
    }

    /** Updates saved garage vehicles and refreshes their rows against current connection state. */
    fun setGarageVehicles(vehicles: List<MobileGarageVehicleDto>) {
        garageVehicles = vehicles
        renderGarage()
        if (hasRendered) {
            renderNearby(lastPresentation, lastPermitted, lastEnabled, lastHasScanned)
        }
    }

    /** Refreshes visible presentation while retaining row views for stable device identities. */
    fun render(value: BlePresentation, permitted: Boolean, enabled: Boolean, hasScanned: Boolean) {
        lastPresentation = value
        lastPermitted = permitted
        lastEnabled = enabled
        lastHasScanned = hasScanned
        hasRendered = true
        val tokenPlatformId = value.session?.connection?.token?.platformIdentifier
        if (tokenPlatformId != null) {
            pendingGarageConnectId = null
        } else if (value.phase == NativePhase.IDLE && !value.problem) {
            pendingGarageConnectId = null
        }
        renderGarage()
        renderNearby(value, permitted, enabled, hasScanned)
    }

    private fun renderNearby(value: BlePresentation, permitted: Boolean, enabled: Boolean, hasScanned: Boolean) {
        val statusText = status.findViewWithTag<TextView>("picker_status_text")
        val spinner = status.findViewWithTag<ProgressBar>("picker_spinner")
        val statusGlyph = status.findViewWithTag<View>("picker_status_glyph")
        val permissionNeeded = !permitted
        val bluetoothOff = permitted && !enabled
        val readiness = value.session?.connection?.readiness
        val connecting = readiness == MobileConnectionReadinessDto.PENDING ||
            readiness == null && value.phase != NativePhase.IDLE
        val connected = readiness == MobileConnectionReadinessDto.VERIFIED
        val relevantDevices = value.devices.filter { device ->
            val candidate = device.candidate ?: return@filter false
            candidate.isPickerCandidate && candidate.section in setOf(
                DiscoveryCandidateSection.SUPPORTED,
                DiscoveryCandidateSection.PROBE_FIRST,
            )
        }
        val message = when {
            permissionNeeded -> appContext.getString(R.string.picker_status_permission_denied)
            bluetoothOff -> appContext.getString(R.string.picker_status_bluetooth_unavailable)
            connecting -> appContext.getString(R.string.picker_status_connecting)
            connected -> appContext.getString(R.string.picker_status_live)
            readiness == MobileConnectionReadinessDto.FAILED -> appContext.getString(R.string.picker_status_connection_failed)
            readiness == MobileConnectionReadinessDto.RECORD_ONLY -> appContext.getString(R.string.picker_status_record_only)
            readiness == MobileConnectionReadinessDto.CONFLICTED -> appContext.getString(R.string.picker_status_conflicted)
            value.scanning -> appContext.getString(R.string.picker_status_scanning)
            value.problem -> appContext.getString(R.string.picker_status_scan_problem)
            hasScanned && relevantDevices.isEmpty() -> appContext.getString(R.string.picker_status_no_devices)
            hasScanned -> appContext.getString(R.string.picker_status_scan_complete)
            else -> appContext.getString(R.string.picker_status_starting)
        }
        statusText.text = message
        val showsActivity = value.scanning || connecting
        spinner.visibility = if (showsActivity) View.VISIBLE else View.GONE
        statusGlyph.visibility = if (showsActivity) View.GONE else View.VISIBLE

        val garageIds = garageVehicles.mapTo(hashSetOf()) { it.platformIdentifier.lowercase(Locale.US) }
        val discovered = relevantDevices.filterNot { garageIds.contains(it.id.lowercase(Locale.US)) }
        val activeIds = discovered.mapTo(hashSetOf()) { it.id }
        val staleIds = rowViews.keys.filterNot(activeIds::contains)
        staleIds.forEach { id -> rowViews.remove(id)?.let(rows::removeView) }
        discovered.forEach { device ->
            val row = rowViews.getOrPut(device.id) {
                DeviceRow(device.id).also {
                    rows.addView(it, LinearLayout.LayoutParams(-1, -2).apply {
                        if (rows.childCount > 0) topMargin = ui.dp(12)
                    })
                }
            }
            row.update(device)
        }
        reorderRowsIfNeeded(discovered.map { it.id })
        updateRecovery(permissionNeeded, bluetoothOff, value.problem, hasScanned && relevantDevices.isEmpty())
    }

    private fun renderGarage() {
        if (garageVehicles.isEmpty()) {
            garageSection.visibility = View.GONE
            garageRows.removeAllViews()
            garageRowViews.clear()
            renderedGarageOrder = emptyList()
            return
        }
        garageSection.visibility = View.VISIBLE
        val activeIds = garageVehicles.mapTo(hashSetOf()) { it.platformIdentifier }
        val staleIds = garageRowViews.keys.filterNot(activeIds::contains)
        staleIds.forEach { id -> garageRowViews.remove(id)?.let(garageRows::removeView) }
        val nowMs = nowWallClockMs()
        garageVehicles.forEach { vehicle ->
            val row = garageRowViews.getOrPut(vehicle.platformIdentifier) {
                GarageRow(vehicle.platformIdentifier).also {
                    garageRows.addView(it, LinearLayout.LayoutParams(-1, -2).apply {
                        if (garageRows.childCount > 0) topMargin = ui.dp(10)
                    })
                }
            }
            row.update(vehicle, garageActionState(vehicle.platformIdentifier), nowMs)
        }
        reorderGarageRowsIfNeeded(garageVehicles.map { it.platformIdentifier })
    }

    private fun reorderGarageRowsIfNeeded(order: List<String>) {
        if (order == renderedGarageOrder) return
        order.forEachIndexed { index, id ->
            val row = garageRowViews[id] ?: return@forEachIndexed
            if (garageRows.getChildAt(index) !== row) {
                garageRows.removeView(row)
                garageRows.addView(row, index, LinearLayout.LayoutParams(-1, -2).apply {
                    if (index > 0) topMargin = ui.dp(10)
                })
            }
        }
        renderedGarageOrder = order
    }

    private fun garageActionState(platformId: String): GarageActionState {
        val connection = lastPresentation.session?.connection
        val tokenId = connection?.token?.platformIdentifier
        val readiness = connection?.readiness
        if (tokenId == platformId) {
            return when {
                readiness == MobileConnectionReadinessDto.PENDING ||
                    (readiness == null && lastPresentation.phase != NativePhase.IDLE) -> GarageActionState.CONNECTING
                readiness == MobileConnectionReadinessDto.FAILED ||
                    readiness == MobileConnectionReadinessDto.CONFLICTED ||
                    readiness == MobileConnectionReadinessDto.RECORD_ONLY ||
                    (lastPresentation.problem && readiness != MobileConnectionReadinessDto.VERIFIED) -> GarageActionState.RETRY
                else -> GarageActionState.CONNECT
            }
        }
        if (tokenId == null && pendingGarageConnectId == platformId) {
            return when {
                lastPresentation.problem -> GarageActionState.RETRY
                lastPresentation.phase != NativePhase.IDLE -> GarageActionState.CONNECTING
                else -> GarageActionState.CONNECT
            }
        }
        return GarageActionState.CONNECT
    }

    private fun reorderRowsIfNeeded(order: List<String>) {
        if (order == renderedOrder) return
        order.forEachIndexed { index, id ->
            val row = rowViews[id] ?: return@forEachIndexed
            if (rows.getChildAt(index) !== row) {
                rows.removeView(row)
                rows.addView(row, index, LinearLayout.LayoutParams(-1, -2).apply {
                    if (index > 0) topMargin = ui.dp(12)
                })
            }
        }
        renderedOrder = order
    }

    private fun updateRecovery(permissionNeeded: Boolean, bluetoothOff: Boolean, failed: Boolean, empty: Boolean) {
        val key = listOf(permissionNeeded, bluetoothOff, failed, empty)
        if (key == renderedRecovery) return
        renderedRecovery = key
        val visible = permissionNeeded || bluetoothOff || failed || empty
        recoveryPanel.visibility = if (visible) View.VISIBLE else View.GONE
        if (!visible) return
        val message = when {
            permissionNeeded -> appContext.getString(R.string.picker_permission_detail)
            bluetoothOff -> appContext.getString(R.string.picker_bluetooth_detail)
            failed -> appContext.getString(R.string.picker_problem_detail)
            else -> appContext.getString(R.string.picker_empty_detail)
        }
        recoveryText.text = message
        recoveryText.visibility = View.VISIBLE
        recoveryAction.text = when {
            permissionNeeded -> appContext.getString(R.string.picker_allow_nearby)
            bluetoothOff -> appContext.getString(R.string.picker_enable_bluetooth)
            failed -> appContext.getString(R.string.picker_try_again)
            else -> appContext.getString(R.string.picker_scan_again)
        }
        recoveryAction.setOnClickListener {
            when {
                permissionNeeded || bluetoothOff || failed || empty -> onScan()
            }
        }
        settingsAction.visibility = if (permissionNeeded) View.VISIBLE else View.GONE
    }

    private inner class DeviceRow(private val platformId: String) : LinearLayout(appContext) {
        private val name = ui.text("", 20f).apply {
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            tag = "picker_name:$platformId"
        }
        private val identity = ui.text("", 15f, false, ui.muted).apply { tag = "picker_identity:$platformId" }
        private val info = FrameLayout(context)
        private val connect = ui.action(appContext.getString(R.string.picker_connect), primary = true) { }
        private var latest: NearbyPev? = null
        private val glyph = PickerGlyph(appContext)

        init {
            tag = "picker_row:$platformId"
            orientation = VERTICAL
            setPadding(ui.dp(18), ui.dp(18), ui.dp(18), ui.dp(18))
            background = ui.rounded(24)
            val summary = ui.row().apply { gravity = Gravity.TOP }
            glyph.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            summary.addView(glyph, LinearLayout.LayoutParams(ui.dp(56), ui.dp(56)))
            val labels = ui.column()
            labels.addView(name)
            labels.addView(identity, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(4) })
            summary.addView(labels, LinearLayout.LayoutParams(0, -2, 1f).apply { leftMargin = ui.dp(14); rightMargin = ui.dp(14) })
            info.apply {
                tag = "picker_details:$platformId"
                isClickable = true; isFocusable = true; minimumWidth = ui.dp(48); minimumHeight = ui.dp(48)
                this.contentDescription = appContext.getString(R.string.picker_details)
                addView(ui.icon(CutoutSymbol.INFO, ui.muted, 21), FrameLayout.LayoutParams(ui.dp(21), ui.dp(21), Gravity.CENTER))
                background = ui.rounded(12, ui.card, false)
                setOnClickListener { latest?.let(::showDetails) }
            }
            summary.addView(info, LinearLayout.LayoutParams(ui.dp(48), ui.dp(48)))
            addView(summary)
            connect.minHeight = ui.dp(46)
            connect.minimumHeight = ui.dp(46)
            connect.typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            addView(connect, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(18) })
        }

        fun update(device: NearbyPev) {
            latest = device
            val candidate = device.candidate ?: return
            name.text = candidate.displayName
            val supported = candidate.support == uniffi.cutout_mobile_ffi.DiscoveryCandidateSupport.SUPPORTED
            name.setTextColor(if (supported) ui.foreground else Color.argb(
                148, Color.red(ui.foreground), Color.green(ui.foreground), Color.blue(ui.foreground),
            ))
            identity.setTextColor(if (supported) ui.muted else Color.argb(
                122, Color.red(ui.foreground), Color.green(ui.foreground), Color.blue(ui.foreground),
            ))
            val secondaryIdentity = device.advertisedName?.takeIf {
                it.isNotBlank() && it != candidate.displayName
            }
            identity.text = secondaryIdentity.orEmpty()
            identity.visibility = if (secondaryIdentity == null) View.GONE else View.VISIBLE
            glyph.supported = supported
            glyph.invalidate()
            val action = candidate.recommendedAction
            val canAct = action == DiscoveryCandidateAction.USE || action == DiscoveryCandidateAction.PROBE
            connect.visibility = if (canAct) View.VISIBLE else View.GONE
            connect.text = appContext.getString(R.string.picker_connect)
            connect.contentDescription = appContext.getString(R.string.picker_connect_device, candidate.displayName)
            connect.setOnClickListener { onConnect(device.id) }
            info.contentDescription = appContext.getString(R.string.picker_details_for_device, candidate.displayName)
        }

        private fun showDetails(device: NearbyPev) {
            val candidate = device.candidate ?: return
            val advertisedName = device.advertisedName?.takeIf { it.isNotBlank() && it != candidate.displayName }
                ?.let { "\n${appContext.getString(R.string.picker_advertised_name)}: $it" }.orEmpty()
            AlertDialog.Builder(appContext)
                .setTitle(candidate.displayName)
                .setMessage("${candidate.productCategory}\n\n${candidate.evidence}\n\n${candidate.detail}\n\n${appContext.getString(R.string.picker_device_identifier)}: ${device.id}$advertisedName\n${appContext.getString(R.string.picker_signal)}: ${device.rssi} dBm")
                .setPositiveButton(appContext.getString(R.string.picker_done), null)
                .show()
        }
    }

    private inner class PickerGlyph(context: Context) : View(context) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        var supported = false

        override fun onDraw(canvas: android.graphics.Canvas) {
            super.onDraw(canvas)
            val side = minOf(width, height).toFloat()
            val center = side / 2f
            val yellow = ui.yellow
            if (supported) {
                paint.style = Paint.Style.FILL
                paint.color = ui.background
                canvas.drawCircle(center, center, side / 2f, paint)
                paint.style = Paint.Style.STROKE
                paint.strokeWidth = maxOf(ui.dp(2).toFloat(), side * 0.08f)
                paint.color = yellow
                canvas.drawCircle(center, center, center - paint.strokeWidth / 2f, paint)
                paint.style = Paint.Style.FILL
                paint.color = ui.card
                canvas.drawCircle(center, center, side * 0.21f, paint)
                paint.color = yellow
                for (index in 0 until 8) {
                    val angle = index * Math.PI / 4.0 - Math.PI / 2.0
                    canvas.drawCircle(
                        center + (side * 0.16f * kotlin.math.cos(angle)).toFloat(),
                        center + (side * 0.16f * kotlin.math.sin(angle)).toFloat(),
                        side * 0.0425f,
                        paint,
                    )
                }
                canvas.drawCircle(center, center, side * 0.05f, paint)
            } else {
                paint.style = Paint.Style.FILL
                paint.color = Color.argb(41, Color.red(yellow), Color.green(yellow), Color.blue(yellow))
                canvas.drawCircle(center, center, side / 2f, paint)
                paint.style = Paint.Style.STROKE
                paint.strokeWidth = ui.dp(2).toFloat()
                paint.color = yellow
                canvas.drawCircle(center, center, side * 0.30f, paint)
                paint.style = Paint.Style.FILL
                paint.typeface = Typeface.create("sans-serif", Typeface.BOLD)
                paint.textSize = side * 0.42f
                val mark = "?"
                val bounds = android.graphics.Rect()
                paint.getTextBounds(mark, 0, mark.length, bounds)
                canvas.drawText(mark, center - bounds.exactCenterX(), center - bounds.exactCenterY(), paint)
            }
        }
    }

    private inner class PickerStatusGlyph(context: Context) : View(context) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = ui.yellow
            style = Paint.Style.STROKE
            strokeWidth = ui.dp(2).toFloat()
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }

        init { importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO }

        override fun onDraw(canvas: android.graphics.Canvas) {
            super.onDraw(canvas)
            val side = minOf(width, height).toFloat()
            val center = side / 2f
            canvas.drawCircle(center, center, center - paint.strokeWidth / 2f, paint)
            val path = android.graphics.Path().apply {
                moveTo(side * 0.33f, side * 0.36f)
                lineTo(side * 0.67f, side * 0.36f)
                lineTo(side * 0.52f, side * 0.50f)
                lineTo(side * 0.72f, side * 0.50f)
                lineTo(side * 0.32f, side * 0.69f)
                lineTo(side * 0.46f, side * 0.54f)
                lineTo(side * 0.28f, side * 0.54f)
                close()
            }
            canvas.drawPath(path, paint)
        }
    }

    private inner class GarageRow(private val platformId: String) : LinearLayout(appContext) {
        private val glyph = GarageVehicleIcon(appContext)
        private val nameView = ui.text("", 18f, bold = true).apply {
            tag = "picker_garage_name:$platformId"
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        private val modelView = ui.text("", 13f, bold = false, color = ui.muted).apply {
            tag = "picker_garage_model:$platformId"
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        private val batteryView = ui.text("", 13f, bold = false, color = ui.muted).apply {
            tag = "picker_garage_battery:$platformId"
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
        }
        private val odometerView = ui.text("", 13f, bold = false, color = ui.muted).apply {
            tag = "picker_garage_odometer:$platformId"
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        private val menuButton = FrameLayout(appContext).apply {
            tag = "picker_garage_menu:$platformId"
            isClickable = true
            isFocusable = true
            minimumWidth = ui.dp(48)
            minimumHeight = ui.dp(48)
            background = ui.rounded(12, ui.card, false)
            addView(
                ui.icon(CutoutSymbol.MORE, ui.muted, 20),
                FrameLayout.LayoutParams(ui.dp(20), ui.dp(20), Gravity.CENTER),
            )
            accessibilityDelegate = object : AccessibilityDelegate() {
                override fun onInitializeAccessibilityNodeInfo(
                    host: View,
                    info: android.view.accessibility.AccessibilityNodeInfo,
                ) {
                    super.onInitializeAccessibilityNodeInfo(host, info)
                    info.className = Button::class.java.name
                }
            }
        }
        private val actionButton = Button(appContext).apply {
            tag = "picker_garage_action:$platformId"
            isAllCaps = false
            includeFontPadding = false
            setSingleLine(true)
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            textSize = 14f
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            elevation = 0f
            stateListAnimator = null
            val slotWidth = ui.dp(108)
            val slotHeight = ui.dp(56)
            minWidth = slotWidth
            minimumWidth = slotWidth
            maxWidth = slotWidth
            minHeight = slotHeight
            minimumHeight = slotHeight
            maxHeight = slotHeight
            setPadding(ui.dp(10), 0, ui.dp(10), 0)
        }
        private var currentVehicle: MobileGarageVehicleDto? = null

        init {
            tag = "picker_garage_row:$platformId"
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ui.dp(14), ui.dp(14), ui.dp(14), ui.dp(14))
            background = ui.rounded(22)

            glyph.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            addView(glyph, LayoutParams(ui.dp(44), ui.dp(44)))

            val labels = ui.column().apply {
                addView(nameView)
                addView(modelView, LayoutParams(-1, -2).apply { topMargin = ui.dp(2) })
                addView(batteryView, LayoutParams(-1, -2).apply { topMargin = ui.dp(4) })
                addView(odometerView, LayoutParams(-1, -2).apply { topMargin = ui.dp(2) })
            }
            addView(labels, LayoutParams(0, -2, 1f).apply {
                marginStart = ui.dp(12)
                marginEnd = ui.dp(6)
            })

            addView(menuButton, LayoutParams(ui.dp(48), ui.dp(48)))
            addView(actionButton, LayoutParams(ui.dp(108), ui.dp(56)).apply {
                marginStart = ui.dp(6)
            })

            menuButton.setOnClickListener {
                currentVehicle?.let(::showActionsMenu)
            }
        }

        fun update(vehicle: MobileGarageVehicleDto, actionState: GarageActionState, nowMs: Long) {
            currentVehicle = vehicle
            glyph.kind = vehicle.vehicleKind
            glyph.invalidate()

            val customNickname = vehicle.nickname?.trim()?.takeIf { it.isNotEmpty() }
            val primaryLabel = customNickname ?: vehicle.displayName
            nameView.text = primaryLabel
            if (customNickname != null && customNickname != vehicle.displayName) {
                modelView.text = vehicle.displayName
                modelView.visibility = View.VISIBLE
            } else {
                modelView.text = ""
                modelView.visibility = View.GONE
            }

            val ageTimestampMs = if (vehicle.lastBatteryPercent == null && vehicle.lastVoltageMv == null) {
                vehicle.lastConnectedAtMs
            } else {
                vehicle.batteryObservedAtMs
            }
            val ageText = formatGarageReadingAge(appContext, ageTimestampMs, nowMs)
            val batteryParts = buildList {
                vehicle.lastBatteryPercent?.let { add("${it.toInt()}%") }
                vehicle.lastVoltageMv?.let { mv ->
                    add(String.format(Locale.getDefault(), "%.1f V", mv.toDouble() / 1_000.0))
                }
                add(ageText)
            }
            batteryView.text = batteryParts.joinToString(" · ")

            val odoMm = vehicle.lastOdometerMm
            if (odoMm != null) {
                val formattedDistance = RideMetricFormatting.distance(appContext, odoMm.toDouble() / 1_000.0)
                odometerView.text = appContext.getString(R.string.garage_odometer, formattedDistance)
                odometerView.visibility = View.VISIBLE
            } else {
                odometerView.text = ""
                odometerView.visibility = View.GONE
            }

            menuButton.contentDescription = appContext.getString(R.string.garage_vehicle_actions, primaryLabel)

            when (actionState) {
                GarageActionState.CONNECT -> {
                    actionButton.isEnabled = true
                    actionButton.text = appContext.getString(R.string.picker_connect)
                    actionButton.setTextColor(Color.BLACK)
                    actionButton.background = RippleDrawable(
                        ColorStateList.valueOf(if (ui.dark) 0x33FFFFFF else 0x22000000),
                        ui.rounded(14, ui.yellow, outlined = false),
                        null,
                    )
                    actionButton.contentDescription = appContext.getString(R.string.picker_connect_device, primaryLabel)
                    actionButton.setOnClickListener {
                        pendingGarageConnectId = platformId
                        renderGarage()
                        onConnect(platformId)
                    }
                }
                GarageActionState.CONNECTING -> {
                    actionButton.isEnabled = false
                    actionButton.text = appContext.getString(R.string.garage_connecting)
                    actionButton.setTextColor(ui.muted)
                    actionButton.background = ui.rounded(14, ui.background, outlined = true)
                    actionButton.contentDescription = appContext.getString(R.string.garage_connecting)
                    actionButton.setOnClickListener(null)
                }
                GarageActionState.RETRY -> {
                    actionButton.isEnabled = true
                    actionButton.text = appContext.getString(R.string.garage_retry)
                    actionButton.setTextColor(ui.highContrastCaution)
                    val border = ui.rounded(14, ui.background, outlined = false).apply {
                        setStroke(ui.dp(2).coerceAtLeast(1), ui.highContrastCaution)
                    }
                    actionButton.background = RippleDrawable(
                        ColorStateList.valueOf(if (ui.dark) 0x33FFFFFF else 0x22000000),
                        border,
                        null,
                    )
                    actionButton.contentDescription = "${appContext.getString(R.string.garage_retry)} $primaryLabel"
                    actionButton.setOnClickListener {
                        pendingGarageConnectId = platformId
                        renderGarage()
                        onConnect(platformId)
                    }
                }
            }
        }

        private fun showActionsMenu(vehicle: MobileGarageVehicleDto) {
            PopupMenu(appContext, menuButton).apply {
                menu.add(0, MENU_RENAME, 0, appContext.getString(R.string.garage_rename)).setOnMenuItemClickListener {
                    showRenameDialog(vehicle)
                    true
                }
                menu.add(0, MENU_REMOVE, 1, appContext.getString(R.string.garage_remove)).setOnMenuItemClickListener {
                    showRemoveDialog(vehicle)
                    true
                }
                show()
            }
        }

        private fun showRenameDialog(vehicle: MobileGarageVehicleDto) {
            val input = EditText(appContext).apply {
                tag = "picker_garage_rename_input"
                hint = appContext.getString(R.string.garage_nickname_hint)
                setText(vehicle.nickname.orEmpty())
                setSingleLine(true)
            }
            val container = FrameLayout(appContext).apply {
                setPadding(ui.dp(20), ui.dp(8), ui.dp(20), ui.dp(4))
                addView(input, FrameLayout.LayoutParams(-1, -2))
            }
            AlertDialog.Builder(appContext)
                .setTitle(R.string.garage_rename_title)
                .setView(container)
                .setNegativeButton(R.string.cancel, null)
                .setPositiveButton(R.string.garage_save_nickname) { _, _ ->
                    val next = input.text?.toString()?.trim()?.takeIf { it.isNotEmpty() }
                    onRenameGarageVehicle(vehicle.platformIdentifier, next)
                }
                .show()
        }

        private fun showRemoveDialog(vehicle: MobileGarageVehicleDto) {
            val label = vehicle.nickname?.trim()?.takeIf { it.isNotEmpty() } ?: vehicle.displayName
            AlertDialog.Builder(appContext)
                .setMessage(appContext.getString(R.string.garage_remove_confirm, label))
                .setNegativeButton(R.string.cancel, null)
                .setPositiveButton(R.string.garage_remove) { _, _ ->
                    onRemoveGarageVehicle(vehicle.platformIdentifier)
                }
                .show()
        }
    }

    private inner class GarageVehicleIcon(context: Context) : View(context) {
        var kind: MobileVehicleKindDto = MobileVehicleKindDto.ELECTRIC_UNICYCLE
        private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val side = minOf(width, height).toFloat()
            if (side <= 0f) return
            val cx = width / 2f
            val cy = height / 2f
            bgPaint.color = Color.argb(36, Color.red(ui.brand), Color.green(ui.brand), Color.blue(ui.brand))
            canvas.drawCircle(cx, cy, side * 0.48f, bgPaint)

            strokePaint.color = ui.brand
            strokePaint.strokeWidth = maxOf(ui.dp(2).toFloat(), side * 0.06f)
            when (kind) {
                MobileVehicleKindDto.ELECTRIC_UNICYCLE -> {
                    canvas.drawCircle(cx, cy, side * 0.28f, strokePaint)
                    canvas.drawCircle(cx, cy, side * 0.08f, strokePaint)
                    canvas.drawLine(cx - side * 0.14f, cy + side * 0.12f, cx + side * 0.14f, cy + side * 0.12f, strokePaint)
                }
                MobileVehicleKindDto.ONEWHEEL -> {
                    canvas.drawLine(cx - side * 0.30f, cy, cx + side * 0.30f, cy, strokePaint)
                    canvas.drawCircle(cx, cy, side * 0.13f, strokePaint)
                }
                MobileVehicleKindDto.ESKATE -> {
                    canvas.drawLine(cx - side * 0.30f, cy - side * 0.04f, cx + side * 0.30f, cy - side * 0.04f, strokePaint)
                    canvas.drawCircle(cx - side * 0.18f, cy + side * 0.12f, side * 0.06f, strokePaint)
                    canvas.drawCircle(cx + side * 0.18f, cy + side * 0.12f, side * 0.06f, strokePaint)
                }
                MobileVehicleKindDto.EBIKE, MobileVehicleKindDto.EMOTO, MobileVehicleKindDto.SCOOTER -> {
                    canvas.drawCircle(cx - side * 0.20f, cy + side * 0.12f, side * 0.11f, strokePaint)
                    canvas.drawCircle(cx + side * 0.20f, cy + side * 0.12f, side * 0.11f, strokePaint)
                    val frame = Path().apply {
                        moveTo(cx - side * 0.20f, cy + side * 0.12f)
                        lineTo(cx, cy - side * 0.08f)
                        lineTo(cx + side * 0.20f, cy + side * 0.12f)
                        moveTo(cx + side * 0.12f, cy - side * 0.16f)
                        lineTo(cx + side * 0.20f, cy + side * 0.12f)
                    }
                    canvas.drawPath(frame, strokePaint)
                }
                MobileVehicleKindDto.UNKNOWN -> {
                    canvas.drawCircle(cx, cy, side * 0.24f, strokePaint)
                }
            }
        }
    }

    private companion object {
        const val MENU_RENAME = 1
        const val MENU_REMOVE = 2
    }
}
