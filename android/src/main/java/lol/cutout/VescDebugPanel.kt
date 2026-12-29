package lol.cutout

import android.content.Context
import android.graphics.Typeface
import android.os.SystemClock
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import android.widget.TextView
import java.util.Locale
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileLinkStageDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileRiderHeadroomValueDto
import uniffi.cutout_mobile_ffi.MobileRiderSafetyMetricDescriptorDto
import uniffi.cutout_mobile_ffi.mobileRideSupportsFootpad
import uniffi.cutout_mobile_ffi.mobileRiderDashboardProjection
import uniffi.cutout_mobile_ffi.rideAngleDisplay
import uniffi.cutout_mobile_ffi.rideCurrentDisplay
import uniffi.cutout_mobile_ffi.rideTemperatureDisplay
import uniffi.cutout_mobile_ffi.rideVoltageDisplay
import uniffi.cutout_mobile_ffi.telemetrySampleIsFresh

/** Read-only VESC diagnostics rendered from the same admitted Rust snapshot as Ride. */
internal class VescDebugPanel(context: Context) : HorizonPageView(
    context,
    title = "",
    bodyTopPaddingDp = 8,
    bottomPaddingDp = 24,
) {
    private val ui = CutoutUi(context)
    private val title get() = header.titleView
    private val subtitle get() = header.subtitleView
    private val metrics = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
    private val controllerHeading = HorizonScreenChrome.buildSectionLabel(context, "Controller").apply {
        isAccessibilityHeading = true
    }
    private val unavailableInfo = HorizonScreenChrome.buildInfoBox(
        context,
        UNAVAILABLE_MESSAGE,
        "vesc.debug.unavailable",
    )
    private val metricValues = linkedMapOf<String, TextView>()
    private val metricDetails = linkedMapOf<String, TextView>()
    private val rows = linkedMapOf<String, Pair<LinearLayout, TextView>>()

    init {
        clipToPadding = false
        body.addView(unavailableInfo, LinearLayout.LayoutParams(-1, -2).apply {
            topMargin = ui.dp(8)
            bottomMargin = ui.dp(HorizonLayout.ITEM_GAP_DP)
        })
        listOf(listOf("duty", "headroom"), listOf("board", "controller")).forEach { keys ->
            val row = LinearLayout(context).apply {
                orientation = LinearLayout.HORIZONTAL
                foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            }
            keys.forEachIndexed { index, key ->
                val valueColor = when (key) {
                    "headroom" -> HorizonChromeColors.MINT
                    "board" -> HorizonChromeColors.INK
                    else -> HorizonChromeColors.PEACH
                }
                val tile = LinearLayout(context).apply {
                    orientation = LinearLayout.VERTICAL
                    setPadding(0, ui.dp(12), 0, ui.dp(12))
                    addView(TextView(context).apply {
                        text = ui.label("vesc.debug.metric.$key")
                        textSize = 13f
                        setTextColor(HorizonChromeColors.MUTED_INK)
                        includeFontPadding = false
                    })
                }
                metricValues[key] = TextView(context).apply {
                    text = "—"
                    textSize = 24f
                    typeface = Typeface.create("sans-serif", Typeface.BOLD)
                    setTextColor(valueColor)
                    includeFontPadding = false
                    tag = "vesc.debug.metric.$key"
                    tile.addView(this, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(4) })
                }
                metricDetails[key] = TextView(context).apply {
                    textSize = 12f
                    setTextColor(HorizonChromeColors.MUTED_INK)
                    includeFontPadding = false
                    tile.addView(this, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(4) })
                }
                row.addView(tile, LinearLayout.LayoutParams(0, -2, 1f).apply { if (index > 0) marginStart = ui.dp(16) })
            }
            metrics.addView(row, LinearLayout.LayoutParams(-1, -2))
        }
        body.addView(metrics)
        body.addView(controllerHeading)
        listOf("session", "protocol", "state", "notifications", "pack_voltage", "battery_current", "motor_current", "footpad").forEach { key ->
            val valueColor = when (key) {
                "session", "state", "footpad" -> HorizonChromeColors.MINT
                else -> HorizonChromeColors.PEACH
            }
            val row = LinearLayout(context).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = ui.dp(50)
                setPadding(0, ui.dp(11), 0, ui.dp(11))
                setBackgroundColor(HorizonChromeColors.CANVAS)
                foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            }
            row.addView(TextView(context).apply {
                text = ui.label("vesc.debug.row.$key")
                textSize = 15.5f
                setTextColor(HorizonChromeColors.INK)
                includeFontPadding = false
            }, LinearLayout.LayoutParams(0, -2, 1f))
            val value = TextView(context).apply {
                text = "—"
                textSize = 15.5f
                typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                setTextColor(valueColor)
                includeFontPadding = false
                tag = "vesc.debug.row.$key"
                gravity = Gravity.END
            }
            row.addView(value, LinearLayout.LayoutParams(0, -2, 1f))
            rows[key] = row to value
            body.addView(row)
        }
        render(BlePresentation())
    }

    fun render(presentation: BlePresentation) {
        val session = presentation.session
        val snapshot = presentation.telemetry.takeIf {
            session?.connection?.readiness == MobileConnectionReadinessDto.VERIFIED &&
                session.identity?.protocol == MobileProtocolFamilyDto.VESC
        }
        val phase = context.getString(when {
            presentation.problem -> R.string.connection_failed
            session?.connection?.readiness == MobileConnectionReadinessDto.VERIFIED -> R.string.connected
            presentation.link?.stage == MobileLinkStageDto.CONNECTING ||
                presentation.link?.stage == MobileLinkStageDto.RETRYING -> R.string.connecting
            presentation.link?.stage == MobileLinkStageDto.DISCOVERING -> R.string.discovering
            presentation.link?.stage == MobileLinkStageDto.IDENTIFIED ||
                presentation.link?.stage == MobileLinkStageDto.SUBSCRIBING -> R.string.identifying
            else -> R.string.disconnected
        })
        val stale = snapshot != null && !telemetrySampleIsFresh(
            snapshot.atMs?.milliseconds,
            SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong(),
        )
        val staleLabel = context.getString(R.string.ride_cockpit_telemetry_lost)
        val showLive = snapshot != null && !stale
        title.text = session?.identity?.model?.takeIf(String::isNotBlank) ?: ui.label("vesc.debug.title")
        subtitle.text = if (stale) "$phase · $staleLabel" else phase
        metrics.visibility = if (showLive) View.VISIBLE else View.GONE
        controllerHeading.visibility = if (showLive) View.VISIBLE else View.GONE
        unavailableInfo.text = if (stale) staleLabel else UNAVAILABLE_MESSAGE
        unavailableInfo.setTextColor(if (stale) HorizonChromeColors.PEACH else HorizonChromeColors.MUTED_INK)
        unavailableInfo.visibility = if (showLive) View.GONE else View.VISIBLE
        val showsFootpad = session?.identity?.let { mobileRideSupportsFootpad(it.vehicleKind, it.isRefloat) } == true
        rows.forEach { (key, row) ->
            row.first.visibility = if (
                key == "session" ||
                (snapshot != null && (key == "protocol" || key == "notifications")) ||
                (showLive && (key != "footpad" || showsFootpad))
            ) View.VISIBLE else View.GONE
        }
        row("session", phase)
        if (stale) {
            row("protocol", "VESC")
            row("notifications", presentation.notificationCount.toString())
            metricValues.keys.forEach { key -> metric(key, null, "") }
            listOf("state", "pack_voltage", "battery_current", "motor_current", "footpad").forEach { key -> row(key, null) }
            return
        }
        if (snapshot == null) {
            metricValues.keys.forEach { key -> metric(key, null, "") }
            listOf("protocol", "state", "notifications", "pack_voltage", "battery_current", "motor_current", "footpad").forEach { key -> row(key, null) }
            return
        }
        metric("duty", snapshot.pwm?.permille?.let { number(it.toDouble() / 10, 1) + " %" }, ui.label("vesc.debug.detail.motor_duty"))
        val headroom = mobileRiderDashboardProjection(snapshot).safetyMetrics.filterIsInstance<MobileRiderSafetyMetricDescriptorDto.PwmHeadroom>().firstOrNull()?.value as? MobileRiderHeadroomValueDto.Available
        metric("headroom", headroom?.let { number(it.permille.toDouble() / 10, 1) + " %" }, ui.label("vesc.debug.detail.remaining_duty"))
        metric("board", snapshot.pitch?.value?.value?.let { rideAngleDisplay(it).let { d -> "${d.text}${d.unitSymbol}" } }, detail("vesc.debug.detail.balance", snapshot.balanceAngle?.value?.value?.let { rideAngleDisplay(it).let { d -> "${d.text}${d.unitSymbol}" } } ?: "—"))
        metric("controller", snapshot.controllerTemperature?.value?.value?.let { rideTemperatureDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" } }, detail("vesc.debug.detail.motor_temperature", snapshot.motorTemperature?.value?.value?.let { rideTemperatureDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" } } ?: "—"))
        row("protocol", "VESC")
        row("state", ui.label("vesc.debug.state." + snapshot.operatingState.name.lowercase(Locale.ROOT)))
        row("notifications", presentation.notificationCount.toString())
        row("pack_voltage", snapshot.voltage?.value?.value?.let { rideVoltageDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" } })
        row("battery_current", snapshot.batteryCurrent?.value?.let { TelemetryValueFormatting.current(context, it) })
        row("motor_current", snapshot.motorCurrent?.value?.value?.let { rideCurrentDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" } })
        row("footpad", snapshot.footpad?.takeIf { showsFootpad }?.let { TelemetryValueFormatting.footpad(ui, it) })
    }

    private fun metric(key: String, value: String?, detail: String) { metricValues[key]?.text = value ?: "—"; metricDetails[key]?.text = detail }
    private fun row(key: String, value: String?) { rows[key]?.second?.text = value ?: "—" }
    private fun number(value: Double, digits: Int) = String.format(Locale.getDefault(), "%.${digits}f", value)
    private fun detail(key: String, value: String) = String.format(Locale.getDefault(), ui.label(key).replace("%1\$@", "%1\$s").replace("%@", "%s"), value)

    private companion object {
        const val UNAVAILABLE_MESSAGE = "Connect to a VESC controller to view live diagnostics."
    }
}
