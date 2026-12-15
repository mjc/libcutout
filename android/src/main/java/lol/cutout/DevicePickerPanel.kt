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
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import java.text.DateFormat
import java.util.Date
import java.util.Locale
import uniffi.cutout_mobile_ffi.DiscoveryCandidateAction
import uniffi.cutout_mobile_ffi.DiscoveryCandidateSection
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileDemoVehicleProfileDto
import uniffi.cutout_mobile_ffi.MobileGarageVehicleDto
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.MobileRideRecordDto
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

/** Native Android rendering of the Horizon device picker. The bottom navigation belongs to the host. */
class DevicePickerPanel(
    context: Context,
    private val onScan: () -> Unit,
    private val onOpenSettings: () -> Unit,
    @Suppress("unused") private val onOpenConfiguration: () -> Unit = {},
    private val onConnect: (String) -> Unit,
    private val onRenameGarageVehicle: (String, String?) -> Unit = { _, _ -> },
    private val onRemoveGarageVehicle: (String) -> Unit = {},
    private val onStartDemo: (MobileDemoVehicleProfileDto) -> Unit = {},
    private val nowWallClockMs: () -> Long = System::currentTimeMillis,
    private val onToggleRecordOnConnect: ((Boolean, (Result<Unit>) -> Unit) -> Unit)? = null,
    private val onOpenLastRide: ((MobileRideRecordDto) -> Unit)? = null,
) : ScrollView(context) {
    private val appContext = context
    private val ui = CutoutUi(appContext)
    private val apricotFill = HorizonChromeColors.PEACH
    private val apricotInk = HorizonChromeColors.BANNER_INK
    private val content = ui.column()
    private val header = ui.row()

    private val lastVehicleCard = ui.column().apply {
        tag = "picker_last_vehicle_card"
        setPadding(0, ui.dp(2), 0, ui.dp(12))
        background = HorizonScreenChrome.roundedDrawable(appContext, HorizonChromeColors.CANVAS, radiusDp = 0f)
        visibility = View.GONE
    }
    private val lastVehicleIcon = GarageVehicleIcon(appContext)
    private val lastVehicleName = ui.text("", 20f, true).apply {
        tag = "picker_last_name"
        maxLines = 1
        setSingleLine(true)
        ellipsize = TextUtils.TruncateAt.END
    }
    private val lastVehicleSubtitle = ui.text("", 14f, false, ui.muted).apply {
        tag = "picker_last_subtitle"
        maxLines = 1
        setSingleLine(true)
        ellipsize = TextUtils.TruncateAt.END
    }
    private val lastVehiclePresence = ui.text("", 13f, true, ui.muted).apply {
        tag = "picker_last_presence"
    }
    private val lastVehicleConnect = Button(appContext).apply {
        tag = "picker_last_connect"
        isAllCaps = false
        includeFontPadding = false
        setSingleLine(true)
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
        textSize = 16f
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        elevation = 0f
        stateListAnimator = null
        val targetHeight = ui.dp(56)
        minHeight = targetHeight
        minimumHeight = targetHeight
        maxHeight = targetHeight
        setPadding(ui.dp(16), 0, ui.dp(16), 0)
    }

    private var bindingRecordOnConnect = false
    private val recordOnConnectSwitch = Switch(appContext).apply {
        tag = "picker_record_on_connect"
        contentDescription = appContext.getString(R.string.picker_record_on_connect)
        isEnabled = false
        thumbTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
        trackTintList = ColorStateList.valueOf(0x66FFAD88)
        setOnCheckedChangeListener { _, checked ->
            if (bindingRecordOnConnect) return@setOnCheckedChangeListener
            val toggle = onToggleRecordOnConnect ?: return@setOnCheckedChangeListener
            isEnabled = false
            toggle(checked) { result ->
                if (result.isFailure) {
                    bindingRecordOnConnect = true
                    isChecked = !checked
                    bindingRecordOnConnect = false
                }
                isEnabled = true
            }
        }
    }

    private var lastSavedRide: MobileRideRecordDto? = null
    private val lastRideSectionLabel = ui.text(appContext.getString(R.string.picker_last_saved_ride), 13f, true, HorizonChromeColors.PEACH).apply {
        isAccessibilityHeading = true
        visibility = View.GONE
    }
    private val lastRideCard = ui.row().apply {
        tag = "picker_last_ride_card"
        gravity = Gravity.CENTER_VERTICAL
        setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
        background = RippleDrawable(
            ColorStateList.valueOf(0x22FFF5E8),
            HorizonScreenChrome.roundedDrawable(appContext, HorizonChromeColors.CANVAS, radiusDp = 0f),
            null,
        )
        minimumHeight = ui.dp(64)
        isClickable = true
        isFocusable = true
        visibility = View.GONE
        accessibilityDelegate = object : AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = Button::class.java.name
            }
        }
        setOnClickListener { lastSavedRide?.let { onOpenLastRide?.invoke(it) } }
    }
    private val lastRideTitle = ui.text("", 16f, true).apply {
        tag = "picker_last_ride_title"
        maxLines = 1
        setSingleLine(true)
        ellipsize = TextUtils.TruncateAt.END
    }
    private val lastRideMetrics = ui.text("", 14f, false, ui.muted).apply {
        tag = "picker_last_ride_metrics"
        maxLines = 1
        setSingleLine(true)
        ellipsize = TextUtils.TruncateAt.END
    }
    private val lastRideThumbnail = RouteThumbnail(appContext).apply {
        contentDescription = appContext.getString(R.string.picker_last_saved_ride)
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }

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
        setPadding(0, ui.dp(4), 0, ui.dp(4))
        background = HorizonScreenChrome.roundedDrawable(appContext, HorizonChromeColors.CANVAS, radiusDp = 0f)
    }
    private val recoveryText = HorizonScreenChrome.buildInfoBox(appContext, "").apply { text = "" }
    private val recoveryAction = Button(appContext).apply {
        tag = "picker_recovery_primary"
        isAllCaps = false
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        textSize = 16f
        minHeight = ui.dp(56)
        minimumHeight = ui.dp(56)
        setTextColor(HorizonChromeColors.BANNER_INK)
        background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.PEACH)
    }
    private val settingsAction = Button(appContext).apply {
        tag = "picker_recovery_settings"
        isAllCaps = false
        text = appContext.getString(R.string.picker_open_settings)
        setTextColor(HorizonChromeColors.INK)
        minHeight = ui.dp(52)
        minimumHeight = ui.dp(52)
        background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.SECONDARY_BUTTON_FILL)
        setOnClickListener { onOpenSettings() }
    }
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
        DemoProfileButtonSpec(MobileDemoVehicleProfileDto.ELECTRIC_SKATEBOARD, R.string.demo_profile_eskate, "demo_profile_eskate"),
        DemoProfileButtonSpec(MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD, R.string.demo_profile_vesc, "demo_profile_vesc"),
        DemoProfileButtonSpec(MobileDemoVehicleProfileDto.ELECTRIC_SCOOTER, R.string.demo_profile_scooter, "demo_profile_scooter"),
        DemoProfileButtonSpec(MobileDemoVehicleProfileDto.ELECTRIC_BIKE, R.string.demo_profile_ebike, "demo_profile_ebike"),
        DemoProfileButtonSpec(MobileDemoVehicleProfileDto.ELECTRIC_MOTORCYCLE, R.string.demo_profile_emoto, "demo_profile_emoto"),
    )

    init {
        isFillViewport = true
        clipToPadding = false
        setBackgroundColor(HorizonChromeColors.CANVAS)
        content.setPadding(ui.dp(20), 0, ui.dp(20), ui.dp(24))
        addView(content, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        val horizonHeader = HorizonScreenChrome.buildHeader(
            appContext,
            appContext.getString(R.string.picker_title),
            "Bluetooth on",
            HorizonHeaderStyle.ROOT,
        )
        horizonHeader.titleView.contentDescription = appContext.getString(R.string.picker_title)
        content.addView(horizonHeader, LinearLayout.LayoutParams(-1, -2).apply {
            leftMargin = -ui.dp(20)
            rightMargin = -ui.dp(20)
        })

        buildLastConnectedCard()
        content.addView(lastVehicleCard, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(16) })

        val recordCard = ui.row().apply {
            tag = "picker_record_on_connect_card"
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ui.dp(0), ui.dp(6), ui.dp(0), ui.dp(6))
            background = HorizonScreenChrome.roundedDrawable(appContext, HorizonChromeColors.CANVAS, radiusDp = 0f)
            addView(
                ui.text(appContext.getString(R.string.picker_record_on_connect), 16f, true),
                LinearLayout.LayoutParams(0, -2, 1f).apply { marginEnd = ui.dp(12) },
            )
            addView(recordOnConnectSwitch)
        }
        recordCard.foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        content.addView(recordCard, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(12) })

        buildLastRideCard()
        content.addView(lastRideSectionLabel, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(16) })
        content.addView(lastRideCard, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(4) })

        val garageHeader = ui.text(appContext.getString(R.string.garage_section_title), 18f, true).apply {
            isAccessibilityHeading = true
            tag = "picker_garage_header"
        }
        val garageSubtitle = ui.text(appContext.getString(R.string.picker_manage_saved_vehicles), 13f, false, ui.muted).apply {
            tag = "picker_garage_subtitle"
        }
        garageSection.addView(garageHeader, LinearLayout.LayoutParams(-1, -2))
        garageSection.addView(garageSubtitle, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(2) })
        garageSection.addView(garageRows, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
        content.addView(garageSection, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(16) })

        content.addView(ui.text(appContext.getString(R.string.picker_find_another_vehicle), 15f, false, ui.muted).apply {
            tag = "picker_nearby_header"
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        }, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(16) })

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
            indeterminateTintList = ColorStateList.valueOf(HorizonChromeColors.MINT)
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
            setPadding(0, 0, 0, 0)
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
            val button = HorizonScreenChrome.buildFlatRow(
                appContext,
                label,
                leadingIcon = null,
                showChevron = true,
                showBottomDivider = true,
                tag = spec.buttonTag,
                onClick = { onStartDemo(spec.profile) },
            ).apply {
                contentDescription = label
            }
            demoSection.addView(button, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(if (index == 0) 4 else 0)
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

    /** Updates the persisted Record on connect toggle without triggering a save callback. */
    fun setRecordOnConnect(enabled: Boolean?, busy: Boolean = false) {
        bindingRecordOnConnect = true
        try {
            recordOnConnectSwitch.isChecked = enabled == true
            recordOnConnectSwitch.isEnabled = enabled != null && !busy
        } finally {
            bindingRecordOnConnect = false
        }
    }

    /** Updates the 1-tap Last saved ride shortcut on Devices, omitting it when empty. */
    fun setLastSavedRide(ride: MobileRideRecordDto?) {
        lastSavedRide = ride
        if (ride == null) {
            lastRideCard.visibility = View.GONE
            lastRideSectionLabel.visibility = View.GONE
            return
        }
        val recorded = if (ride.createdAtMilliseconds == 0uL) {
            appContext.getString(R.string.ride_map_untitled)
        } else {
            DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT, Locale.getDefault())
                .format(Date(ride.createdAtMilliseconds.toLong()))
        }
        val vehicleName = ride.associatedVehicleName?.takeIf(String::isNotBlank)
            ?: ride.candidateVehicleName?.takeIf(String::isNotBlank)
        lastRideTitle.text = if (vehicleName != null) "$recorded · $vehicleName" else recorded
        val distanceText = RideMetricFormatting.distance(appContext, ride.summary.distanceMillimetres.toDouble() / 1000.0)
        val durationText = when (val elapsed = ride.summary.elapsedTime) {
            is MobileRideElapsedTimeDto.Complete -> RideMetricFormatting.duration(elapsed.durationMilliseconds)
            is MobileRideElapsedTimeDto.Partial -> "≥ ${RideMetricFormatting.duration(elapsed.durationMilliseconds)}"
            MobileRideElapsedTimeDto.Unavailable -> "--"
        }
        lastRideMetrics.text = "$distanceText · $durationText"
        lastRideCard.contentDescription = "${appContext.getString(R.string.picker_last_saved_ride)}: ${lastRideTitle.text}, $distanceText, $durationText"
        lastRideCard.visibility = View.VISIBLE
        lastRideSectionLabel.visibility = View.VISIBLE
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

    private fun buildLastConnectedCard() {
        val topRow = ui.row().apply { gravity = Gravity.CENTER_VERTICAL }
        topRow.addView(
            ui.text(
                appContext.getString(R.string.picker_last_connected),
                13f,
                true,
                HorizonChromeColors.PEACH,
            ).apply { isAccessibilityHeading = true },
            LinearLayout.LayoutParams(0, -2, 1f),
        )
        topRow.addView(lastVehiclePresence)
        lastVehicleCard.addView(topRow)

        val vehicleRow = ui.row().apply { gravity = Gravity.CENTER_VERTICAL }
        lastVehicleIcon.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        val labels = ui.column().apply {
            addView(lastVehicleName)
            addView(lastVehicleSubtitle, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(2) })
        }
        vehicleRow.addView(labels, LinearLayout.LayoutParams(0, -2, 1f).apply { marginStart = ui.dp(12) })
        vehicleRow.addView(lastVehicleIcon, LinearLayout.LayoutParams(ui.dp(76), ui.dp(54)))
        lastVehicleCard.addView(vehicleRow, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
        lastVehicleCard.addView(lastVehicleConnect, LinearLayout.LayoutParams(-1, ui.dp(56)).apply { topMargin = ui.dp(14) })
    }

    private fun buildLastRideCard() {
        lastRideCard.setPadding(0, ui.dp(8), 0, ui.dp(8))
        lastRideCard.background = HorizonScreenChrome.roundedDrawable(appContext, HorizonChromeColors.CANVAS, radiusDp = 0f)
        lastRideCard.foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        lastRideCard.addView(lastRideThumbnail, LinearLayout.LayoutParams(ui.dp(48), ui.dp(48)).apply { marginEnd = ui.dp(12) })
        val labels = ui.column().apply {
            addView(lastRideTitle, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(2) })
            addView(lastRideMetrics, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(2) })
        }
        lastRideCard.addView(labels, LinearLayout.LayoutParams(0, -2, 1f).apply { marginEnd = ui.dp(10) })
        lastRideCard.addView(ui.icon(CutoutSymbol.CHEVRON, ui.muted, 16))
    }

    private fun vehicleKindLabel(kind: MobileVehicleKindDto): String = when (kind) {
        MobileVehicleKindDto.ELECTRIC_UNICYCLE -> ui.label("vesc.vehicle.electric_unicycle")
        MobileVehicleKindDto.ONEWHEEL -> ui.label("vesc.vehicle.float")
        MobileVehicleKindDto.EBIKE -> ui.label("vesc.vehicle.bike")
        MobileVehicleKindDto.ESKATE -> ui.label("vesc.vehicle.skateboard")
        MobileVehicleKindDto.SCOOTER -> ui.label("device.type.scooter")
        MobileVehicleKindDto.EMOTO -> ui.label("device.type.emoto")
        MobileVehicleKindDto.UNKNOWN -> ui.label("vesc.vehicle.unknown")
    }

    private fun horizonVehicleKind(kind: MobileVehicleKindDto): HorizonVehicleKind = when (kind) {
        MobileVehicleKindDto.ELECTRIC_UNICYCLE, MobileVehicleKindDto.UNKNOWN -> HorizonVehicleKind.EUC
        MobileVehicleKindDto.ONEWHEEL -> HorizonVehicleKind.ONEWHEEL
        MobileVehicleKindDto.ESKATE -> HorizonVehicleKind.SKATEBOARD
        MobileVehicleKindDto.SCOOTER -> HorizonVehicleKind.SCOOTER
        MobileVehicleKindDto.EBIKE -> HorizonVehicleKind.E_BIKE
        MobileVehicleKindDto.EMOTO -> HorizonVehicleKind.E_MOTO
    }

    private fun nearbyVehicleKind(device: NearbyPev): HorizonVehicleKind {
        val category = device.candidate?.productCategory.orEmpty().lowercase(Locale.US)
        return when {
            "motorcycle" in category || "moto" in category -> HorizonVehicleKind.E_MOTO
            "bike" in category || "bicycle" in category -> HorizonVehicleKind.E_BIKE
            "scooter" in category -> HorizonVehicleKind.SCOOTER
            "skate" in category || "eskate" in category -> HorizonVehicleKind.SKATEBOARD
            "onewheel" in category || "one wheel" in category -> HorizonVehicleKind.ONEWHEEL
            else -> HorizonVehicleKind.EUC
        }
    }

    private fun renderLastConnected() {
        val hero = garageVehicles.firstOrNull()
        if (hero == null) {
            lastVehicleCard.visibility = View.GONE
            return
        }
        lastVehicleCard.visibility = View.VISIBLE
        lastVehicleIcon.kind = horizonVehicleKind(hero.vehicleKind)
        lastVehicleIcon.invalidate()

        val customNickname = hero.nickname?.trim()?.takeIf { it.isNotEmpty() }
        val primaryName = customNickname ?: hero.displayName
        lastVehicleName.text = primaryName
        val kindText = vehicleKindLabel(hero.vehicleKind)
        lastVehicleSubtitle.text = if (customNickname != null && customNickname != hero.displayName) {
            "$kindText · ${hero.displayName}"
        } else {
            kindText
        }

        val heroId = hero.platformIdentifier
        val isNearby = lastPresentation.session?.connection?.token?.platformIdentifier
            ?.equals(heroId, ignoreCase = true) == true ||
            lastPresentation.devices.any { it.id.equals(heroId, ignoreCase = true) }
        lastVehiclePresence.text = if (isNearby) "• ${appContext.getString(R.string.picker_nearby_status)}"
        else appContext.getString(R.string.picker_out_of_reach_status)
        lastVehiclePresence.setTextColor(if (isNearby) HorizonChromeColors.MINT else ui.muted)

        when (garageActionState(heroId)) {
            GarageActionState.CONNECT -> {
                lastVehicleConnect.isEnabled = true
                lastVehicleConnect.text = appContext.getString(R.string.picker_connect)
                lastVehicleConnect.setTextColor(apricotInk)
                lastVehicleConnect.background = HorizonScreenChrome.clickableBackground(appContext, apricotFill, 14f)
                lastVehicleConnect.contentDescription = appContext.getString(R.string.picker_connect_device, primaryName)
                lastVehicleConnect.setOnClickListener {
                    pendingGarageConnectId = heroId
                    renderGarage()
                    onConnect(heroId)
                }
            }
            GarageActionState.CONNECTING -> {
                lastVehicleConnect.isEnabled = false
                lastVehicleConnect.text = appContext.getString(R.string.garage_connecting)
                lastVehicleConnect.setTextColor(ui.muted)
                lastVehicleConnect.background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.SECONDARY_BUTTON_FILL)
                lastVehicleConnect.contentDescription = appContext.getString(R.string.garage_connecting)
                lastVehicleConnect.setOnClickListener(null)
            }
            GarageActionState.RETRY -> {
                lastVehicleConnect.isEnabled = true
                lastVehicleConnect.text = appContext.getString(R.string.garage_retry)
                lastVehicleConnect.setTextColor(apricotInk)
                lastVehicleConnect.background = HorizonScreenChrome.clickableBackground(appContext, apricotFill, 14f)
                lastVehicleConnect.contentDescription = "${appContext.getString(R.string.garage_retry)} $primaryName"
                lastVehicleConnect.setOnClickListener {
                    pendingGarageConnectId = heroId
                    renderGarage()
                    onConnect(heroId)
                }
            }
        }
    }

    private fun renderGarage() {
        renderLastConnected()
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
                    garageRows.addView(it, LinearLayout.LayoutParams(-1, -2))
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
                garageRows.addView(row, index, LinearLayout.LayoutParams(-1, -2))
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
                else -> GarageActionState.CONNECTING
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
        private val connect = Button(appContext).apply {
            text = appContext.getString(R.string.picker_connect)
            isAllCaps = false
            textSize = 16f
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            setTextColor(HorizonChromeColors.BANNER_INK)
            background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.PEACH)
        }
        private var latest: NearbyPev? = null
        private val glyph = GarageVehicleIcon(appContext)

        init {
            tag = "picker_row:$platformId"
            orientation = VERTICAL
            setPadding(0, ui.dp(8), 0, ui.dp(8))
            background = HorizonScreenChrome.roundedDrawable(appContext, HorizonChromeColors.CANVAS, radiusDp = 0f)
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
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
                background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.CANVAS, 12f)
                setOnClickListener { latest?.let(::showDetails) }
            }
            summary.addView(info, LinearLayout.LayoutParams(ui.dp(48), ui.dp(48)))
            addView(summary)
            connect.minHeight = ui.dp(56)
            connect.minimumHeight = ui.dp(56)
            connect.typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            addView(connect, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(18) })
        }

        fun update(device: NearbyPev) {
            latest = device
            val candidate = device.candidate ?: return
            name.text = candidate.displayName
            val supported = candidate.support == uniffi.cutout_mobile_ffi.DiscoveryCandidateSupport.SUPPORTED
            name.setTextColor(if (supported) HorizonChromeColors.INK else Color.argb(
                148, Color.red(HorizonChromeColors.INK), Color.green(HorizonChromeColors.INK), Color.blue(HorizonChromeColors.INK),
            ))
            identity.setTextColor(if (supported) ui.muted else Color.argb(
                122, Color.red(HorizonChromeColors.INK), Color.green(HorizonChromeColors.INK), Color.blue(HorizonChromeColors.INK),
            ))
            val secondaryIdentity = device.advertisedName?.takeIf {
                it.isNotBlank() && it != candidate.displayName
            }
            identity.text = secondaryIdentity.orEmpty()
            identity.visibility = if (secondaryIdentity == null) View.GONE else View.VISIBLE
            glyph.kind = nearbyVehicleKind(device)
            glyph.invalidate()
            val action = candidate.recommendedAction
            val canAct = action == DiscoveryCandidateAction.USE || action == DiscoveryCandidateAction.PROBE
            connect.visibility = if (canAct) View.VISIBLE else View.GONE
            connect.text = appContext.getString(R.string.picker_connect)
            connect.setTextColor(HorizonChromeColors.BANNER_INK)
            connect.background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.PEACH)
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
            val yellow = HorizonChromeColors.PEACH
            if (supported) {
                paint.style = Paint.Style.FILL
                paint.color = HorizonChromeColors.CANVAS
                canvas.drawCircle(center, center, side / 2f, paint)
                paint.style = Paint.Style.STROKE
                paint.strokeWidth = maxOf(ui.dp(2).toFloat(), side * 0.08f)
                paint.color = yellow
                canvas.drawCircle(center, center, center - paint.strokeWidth / 2f, paint)
                paint.style = Paint.Style.FILL
                paint.color = HorizonChromeColors.ELEVATED_SURFACE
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
            color = HorizonChromeColors.PEACH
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
            background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.CANVAS, 12f)
            addView(TextView(appContext).apply {
                text = "✎"
                textSize = 20f
                setTextColor(HorizonChromeColors.PEACH)
                gravity = Gravity.CENTER
            }, FrameLayout.LayoutParams(-1, -1))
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
            setPadding(0, ui.dp(8), 0, ui.dp(8))
            background = RippleDrawable(ColorStateList.valueOf(0x22FFF5E8), HorizonScreenChrome.roundedDrawable(appContext, HorizonChromeColors.CANVAS, radiusDp = 0f), null)
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            isClickable = true
            isFocusable = true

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
            addView(ui.icon(CutoutSymbol.CHEVRON, ui.muted, 16), LayoutParams(ui.dp(20), ui.dp(24)))
            actionButton.visibility = View.GONE
            addView(actionButton, LayoutParams(ui.dp(1), ui.dp(1)))

            menuButton.setOnClickListener {
                currentVehicle?.let(::showActionsMenu)
            }
        }

        fun update(vehicle: MobileGarageVehicleDto, actionState: GarageActionState, nowMs: Long) {
            currentVehicle = vehicle
            glyph.kind = horizonVehicleKind(vehicle.vehicleKind)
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
                    isClickable = true
                    setOnClickListener {
                        pendingGarageConnectId = platformId
                        renderGarage()
                        onConnect(platformId)
                    }
                    actionButton.isEnabled = true
                    actionButton.text = appContext.getString(R.string.picker_connect)
                    actionButton.setTextColor(HorizonChromeColors.BANNER_INK)
                    actionButton.background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.PEACH)
                    actionButton.contentDescription = appContext.getString(R.string.picker_connect_device, primaryLabel)
                    actionButton.setOnClickListener {
                        pendingGarageConnectId = platformId
                        renderGarage()
                        onConnect(platformId)
                    }
                }
                GarageActionState.CONNECTING -> {
                    isClickable = false
                    setOnClickListener(null)
                    actionButton.isEnabled = false
                    actionButton.text = appContext.getString(R.string.garage_connecting)
                    actionButton.setTextColor(ui.muted)
                    actionButton.background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.SECONDARY_BUTTON_FILL)
                    actionButton.contentDescription = appContext.getString(R.string.garage_connecting)
                    actionButton.setOnClickListener(null)
                }
                GarageActionState.RETRY -> {
                    isClickable = true
                    setOnClickListener {
                        pendingGarageConnectId = platformId
                        renderGarage()
                        onConnect(platformId)
                    }
                    actionButton.isEnabled = true
                    actionButton.text = appContext.getString(R.string.garage_retry)
                    actionButton.setTextColor(HorizonChromeColors.BANNER_INK)
                    actionButton.background = HorizonScreenChrome.clickableBackground(appContext, HorizonChromeColors.PEACH)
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
            val input = HorizonScreenChrome.buildInputField(
                appContext,
                appContext.getString(R.string.garage_nickname_hint),
                vehicle.nickname.orEmpty(),
                "picker_garage_rename_input",
            ).apply { setSingleLine(true) }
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
                .setTitle(R.string.picker_remove_vehicle_title)
                .setMessage(appContext.getString(R.string.picker_remove_vehicle_message, label))
                .setNegativeButton(R.string.cancel, null)
                .setPositiveButton(R.string.garage_remove) { _, _ ->
                    onRemoveGarageVehicle(vehicle.platformIdentifier)
                }
                .show()
        }
    }

    private inner class GarageVehicleIcon(context: Context) : View(context) {
        var kind: HorizonVehicleKind = HorizonVehicleKind.EUC
        private val illustration get() = HorizonScreenChrome.buildVehicleIllustration(context, kind)

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            if (width <= 0 || height <= 0) return
            val side = minOf(width, height)
            val drawable = illustration
            drawable.setBounds((width - side) / 2, (height - side) / 2, (width + side) / 2, (height + side) / 2)
            drawable.draw(canvas)
        }
    }

    private inner class RouteThumbnail(context: Context) : View(context) {
        private val backgroundPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFF211A2B.toInt() }
        private val routePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = HorizonChromeColors.PEACH
            style = Paint.Style.STROKE
            strokeWidth = (2.5f * resources.displayMetrics.density)
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }
        private val route = Path()

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val side = minOf(width, height).toFloat()
            val left = (width - side) / 2f
            val top = (height - side) / 2f
            val rect = android.graphics.RectF(left, top, left + side, top + side)
            canvas.drawRoundRect(rect, ui.dp(6).toFloat(), ui.dp(6).toFloat(), backgroundPaint)
            route.reset()
            route.moveTo(left + side * .18f, top + side * .73f)
            route.cubicTo(left + side * .08f, top + side * .52f, left + side * .48f, top + side * .60f, left + side * .35f, top + side * .35f)
            route.cubicTo(left + side * .26f, top + side * .16f, left + side * .65f, top + side * .24f, left + side * .79f, top + side * .14f)
            route.cubicTo(left + side * .92f, top + side * .25f, left + side * .59f, top + side * .50f, left + side * .78f, top + side * .74f)
            canvas.drawPath(route, routePaint)
        }
    }

    private companion object {
        const val MENU_RENAME = 1
        const val MENU_REMOVE = 2
    }
}
