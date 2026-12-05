package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.text.SpannableString
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.text.TextUtils
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.os.SystemClock
import android.widget.TextView
import uniffi.cutout_mobile_ffi.*
import java.util.Locale

/** A fixed Ride instrument surface backed by Rust-selected dashboard and safety projections. */
class RideDashboardView(
    context: Context,
    private val onDisconnect: () -> Unit,
    private val onChooseDevice: () -> Unit,
    private val onOpenTune: () -> Unit = {},
    private val onChooseVehicleKind: () -> Unit = {},
) : FrameLayout(context) {
    private val ui = CutoutUi(context)
    private var surfaceKey: String? = null
    private var latestPresentation: BlePresentation? = null
    private var geometryWidth = 0
    private var geometryHeight = 0
    private var identityTitle = ""
    private var statusText = ""
    private var active = false
    private var warningStatus = false
    private var displayKind = DisplayKind.UNKNOWN
    private var details: List<Pair<String, String>> = emptyList()
    private var headingView: TextView? = null
    private var statusView: TextView? = null
    private var statusDot: View? = null
    private var closeView: TextView? = null
    private var emptyStatusView: TextView? = null
    private var speedView: TextView? = null
    private var speedUnitView: TextView? = null
    private var gpsSpeedView: TextView? = null
    private var phoneSpeedReadback: MobilePhoneLocationReadbackDto? = null
    private var gaugeView: HeadroomGauge? = null
    private var footpadView: TextView? = null
    private var readingValues = mutableMapOf<String, TextView>()
    private var batteryProgress: ProgressBar? = null
    private var recordingSnapshot: MobileRideMapCoreSnapshotDto? = null
    private var energyLabelView: TextView? = null
    private var tuneView: android.widget.Button? = null
    private var classificationRequirement: MobileVehicleClassificationRequirementDto? = null
    private var applicationDiscoveryFailed = false

    private enum class DisplayKind { EUC, STANDARD_VESC, VESC, UNKNOWN }

    init { setBackgroundColor(ui.background) }

    fun render(value: BlePresentation, chargeEstimate: MobileChargeEstimateStateDto? = null) {
        latestPresentation = value
        val identity = value.session?.identity
        identityTitle = identity?.model
            ?: value.session?.connection?.token?.platformIdentifier?.let { id -> value.devices.firstOrNull { it.id == id }?.name }
            ?: if (identity?.protocol == MobileProtocolFamilyDto.VESC) context.getString(R.string.ride_vesc_default_title)
                else context.getString(R.string.find_pev)
        active = value.session?.connection?.transport?.let { it != MobileConnectionTransportStateDto.DISCONNECTED } == true
        val readiness = value.session?.connection?.readiness
        val snapshot = value.telemetry.takeIf { readiness == MobileConnectionReadinessDto.VERIFIED }
        classificationRequirement = identity?.takeIf { it.protocol == MobileProtocolFamilyDto.VESC }
            ?.classificationRequirement
        applicationDiscoveryFailed = when (identity?.vescApplicationQuery) {
            is MobileVescApplicationQueryStateDto.KnownUnsent,
            is MobileVescApplicationQueryStateDto.PartialUncertain -> true
            else -> false
        }
        displayKind = when (identity?.protocol) {
            MobileProtocolFamilyDto.VETERAN_LEAPERKIM_NOSFET,
            MobileProtocolFamilyDto.BEGODE_GOTWAY -> DisplayKind.EUC
            MobileProtocolFamilyDto.VESC -> when (identity.vescApplication) {
                MobileVescApplicationDiscoveryDto.REFLOAT -> DisplayKind.VESC
                MobileVescApplicationDiscoveryDto.ABSENT -> DisplayKind.STANDARD_VESC
                MobileVescApplicationDiscoveryDto.PENDING, null -> DisplayKind.UNKNOWN
            }
            MobileProtocolFamilyDto.CATALOG -> when (identity.vehicleKind) {
                MobileVehicleKindDto.ELECTRIC_UNICYCLE -> DisplayKind.EUC
                else -> DisplayKind.UNKNOWN
            }
            MobileProtocolFamilyDto.BACKFIRE, null -> DisplayKind.UNKNOWN
        }
        warningStatus = displayKind == DisplayKind.VESC && snapshot != null && vescWarningTitle(snapshot) != null
        statusText = when {
            value.problem || readiness == MobileConnectionReadinessDto.FAILED -> context.getString(R.string.connection_failed)
            classificationRequirement == MobileVehicleClassificationRequirementDto.PENDING ->
                ui.label(if (applicationDiscoveryFailed) "device.type.discovery_failed" else "device.type.discovery_pending")
            classificationRequirement == MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED ->
                ui.label("device.type.choose")
            readiness == MobileConnectionReadinessDto.VERIFIED && snapshot != null -> when (displayKind) {
                DisplayKind.EUC, DisplayKind.STANDARD_VESC -> eucStatus(snapshot.operatingState)
                DisplayKind.VESC -> vescStatus(snapshot)
                DisplayKind.UNKNOWN -> context.getString(R.string.connected)
            }
            readiness == MobileConnectionReadinessDto.VERIFIED -> ui.label("euc.status.connected")
            readiness == MobileConnectionReadinessDto.RECORD_ONLY -> context.getString(R.string.record_only)
            readiness == MobileConnectionReadinessDto.CONFLICTED -> context.getString(R.string.connection_conflict)
            value.phase == NativePhase.CONNECTING -> context.getString(R.string.connecting)
            value.phase == NativePhase.DISCOVERING -> context.getString(R.string.discovering)
            value.phase == NativePhase.IDENTIFYING -> context.getString(R.string.identifying)
            else -> context.getString(R.string.disconnected)
        }
        if ((classificationRequirement == null || classificationRequirement == MobileVehicleClassificationRequirementDto.RESOLVED) &&
            snapshot?.operatingState == RideOperatingState.CHARGING) {
            when (chargeEstimate?.kind) {
                MobileChargeEstimateStateKindDto.FULL -> statusText = ui.label("charge.estimate.value.full")
                MobileChargeEstimateStateKindDto.BALANCING -> statusText = ui.label("charge.estimate.value.balancing")
                else -> Unit
            }
        }
        val projection = snapshot?.let(::mobileRiderDashboardProjection)
        val metrics = projection?.dashboardMetrics.orEmpty()
        val battery = metrics.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.BatteryLevel>()
            .firstOrNull()?.reading
        val voltage = metrics.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.PackVoltage>().firstOrNull()?.voltage
        val power = metrics.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.Power>().firstOrNull()?.power
        val thermal = metrics.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.Thermal>().firstOrNull()?.readback
        val telemetryFresh = telemetrySampleIsFresh(
            value.telemetry?.atMs?.milliseconds,
            SystemClock.elapsedRealtime().toULong(),
        )
        val headroom = if (telemetryFresh) projection?.takeIf {
            displayKind == DisplayKind.EUC || displayKind == DisplayKind.VESC
        }?.safetyMetrics.orEmpty()
            .filterIsInstance<MobileRiderSafetyMetricDescriptorDto.PwmHeadroom>().firstOrNull()?.value
        else null
        val speedQuantity = snapshot?.speed?.let { rideSpeedDisplay(it.value.value.toLong()) }
        val speed = speedQuantity?.text ?: ui.label("ride.hero.value.unavailable")
        val batteryText = battery?.let { (if (it.source == MobileValueSourceDto.ESTIMATED) "≈" else "") + it.value.value }
            ?: context.getString(R.string.unavailable)
        // Swift deliberately shows no range because limp-home distance is not a pace estimate.
        val unavailable = context.getString(R.string.unavailable)
        val voltageText = voltage?.let { format(it.value.toDouble() / 1000, 1) + " V" } ?: unavailable
        val powerText = power?.let { RideMetricFormatting.power(context, it.value) } ?: unavailable
        val thermalText = thermal?.maximum?.let { format(it.value.toDouble() / 1000, 0) + " °C" } ?: unavailable
        val headroomText = (headroom as? MobileRiderHeadroomValueDto.Available)?.let {
            "${ridePermillePercentLabel(it.permille.toLong()).text}%"
        } ?: unavailable
        val vescVoltageText = snapshot?.voltage?.value?.value?.let { format(it.toDouble() / 1000, 1) + " V" } ?: unavailable
        val motorCurrentText = snapshot?.motorCurrent?.value?.value?.let { format(it.toDouble() / 1000, 1) + " A" } ?: unavailable
        val boardAngleText = snapshot?.pitch?.value?.value?.let { format(it.toDouble() / 1000, 1) + "°" } ?: unavailable
        val vescTemperatureText = snapshot?.controllerTemperature?.value?.value?.let { format(it.toDouble() / 1000, 1) + " °C" } ?: unavailable
        val footpadText = snapshot?.footpad?.let(::footpadText).orEmpty()
        details = buildList {
            add(context.getString(R.string.speed) to "$speed ${context.getString(R.string.speed_unit)}")
            if (telemetryFresh && (displayKind == DisplayKind.EUC || displayKind == DisplayKind.VESC)) {
                add(context.getString(R.string.pwm_headroom) to headroomText)
            }
            if (displayKind == DisplayKind.VESC) {
                add(ui.label("vesc.metric.battery_voltage") to vescVoltageText)
                add(ui.label("vesc.metric.motor_current") to motorCurrentText)
                add(ui.label("vesc.metric.board_angle") to boardAngleText)
                add(ui.label("vesc.metric.controller") to vescTemperatureText)
                if (footpadText.isNotEmpty()) add(ui.label("footpad.title") to footpadText)
            }
            if (displayKind == DisplayKind.STANDARD_VESC) {
                add(ui.label("vesc.metric.pack_voltage") to vescVoltageText)
                add(ui.label("vesc.metric.battery_current") to (snapshot?.batteryCurrent?.value
                    ?.let { TelemetryValueFormatting.current(context, it) } ?: unavailable))
                add(ui.label("vesc.metric.motor_current") to motorCurrentText)
                add(ui.label("vesc.metric.controller_temperature") to vescTemperatureText)
                add(ui.label("vesc.metric.motor_temperature") to (snapshot?.motorTemperature?.value?.value
                    ?.let { format(it.toDouble() / 1000, 1) + " °C" } ?: unavailable))
                add(ui.label("vesc.metric.trip") to recordingTripText())
                add(ui.label("vesc.metric.ride_time") to recordingDurationText())
            }
            if (identity?.protocol == MobileProtocolFamilyDto.BACKFIRE) {
                add(ui.label("vesc.metric.trip") to boardDistanceText(snapshot?.tripDistance))
                add(ui.label("ride.metric.odometer") to boardDistanceText(snapshot?.distance))
            }
            metrics.forEach { metric -> when (metric) {
                is MobileRiderDashboardMetricDescriptorDto.BatteryLevel -> add(context.getString(R.string.battery) to "$batteryText%")
                is MobileRiderDashboardMetricDescriptorDto.ChargeEstimate -> {
                    val estimate = chargeEstimate
                    val hasDuration = estimate?.kind == MobileChargeEstimateStateKindDto.AVAILABLE ||
                        estimate?.kind == MobileChargeEstimateStateKindDto.COLLECTING_SAMPLES
                    val label = ui.label(if (hasDuration) "ride.metric.charge" else "euc.status.charging")
                    val value = estimate?.let(::chargeEstimateDisplayValue) ?: ui.label("euc.status.charging")
                    val detail = estimate?.let(::chargeEstimateDisplayDetail).orEmpty()
                    add(label to if (detail.isEmpty()) value else "$value · $detail")
                }
                is MobileRiderDashboardMetricDescriptorDto.PackVoltage -> if (displayKind != DisplayKind.STANDARD_VESC) add(context.getString(R.string.voltage) to voltageText)
                is MobileRiderDashboardMetricDescriptorDto.Power -> if (displayKind != DisplayKind.STANDARD_VESC) add(context.getString(R.string.power) to powerText)
                is MobileRiderDashboardMetricDescriptorDto.Thermal -> if (displayKind != DisplayKind.STANDARD_VESC) add(context.getString(R.string.temperature) to thermalText)
                is MobileRiderDashboardMetricDescriptorDto.LimpHomeRange -> Unit
            } }
        }
        val showInstruments = when (classificationRequirement) {
            MobileVehicleClassificationRequirementDto.PENDING,
            MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED -> false
            MobileVehicleClassificationRequirementDto.RESOLVED, null -> snapshot != null || displayKind != DisplayKind.UNKNOWN
        }
        val landscape = geometryWidth > geometryHeight && geometryWidth > 0
        val key = surfaceKey(showInstruments, landscape)
        if (key != surfaceKey) {
            surfaceKey = key
            createSurface(showInstruments, landscape)
        }
        updateSurface(speed, telemetryFresh, headroom, headroomText, batteryText, voltageText, powerText, thermalText, battery,
            vescVoltageText, motorCurrentText, boardAngleText, vescTemperatureText, footpadText)
        if (displayKind == DisplayKind.STANDARD_VESC) {
            energyLabelView?.text = if (battery == null) ui.label("vesc.metric.pack_voltage") else context.getString(R.string.battery)
            setQuantity("energy", if (battery == null) vescVoltageText else "$batteryText %")
            setQuantity("battery_current", snapshot?.batteryCurrent?.value
                ?.let { TelemetryValueFormatting.current(context, it) } ?: unavailable)
            setQuantity("motor_temperature", snapshot?.motorTemperature?.value?.value
                ?.let { format(it.toDouble() / 1000, 1) + " °C" } ?: unavailable)
            tuneView?.text = if (snapshot?.speed == null) ui.label("vesc.drivetrain.set") else context.getString(R.string.tune)
            updateRecordingReadings()
        }
        if (showsBoardDistances()) {
            setBoardDistance("board_trip", snapshot?.tripDistance)
            setBoardDistance("odometer", snapshot?.distance)
        }
    }

    /** Present the connected vehicle's Rust recording. Another open ride stays off these instruments. */
    fun renderRecording(value: MobileRideMapCoreSnapshotDto?) {
        recordingSnapshot = value
        updateRecordingReadings()
        if (displayKind == DisplayKind.STANDARD_VESC) {
            details = details.map { (label, reading) -> label to when (label) {
                ui.label("vesc.metric.trip") -> recordingTripText()
                ui.label("vesc.metric.ride_time") -> recordingDurationText()
                else -> reading
            } }
        }
    }

    private fun recordingForThisVehicle(): MobileRideMapCoreSnapshotDto? {
        val connected = latestPresentation?.session?.connection?.token?.platformIdentifier ?: return null
        val snapshot = recordingSnapshot ?: return null
        return snapshot.takeIf { recordingMatchesConnectedVehicle(it.associatedVehicle, connected) }
    }

    private fun recordingTripText(): String {
        val snapshot = recordingForThisVehicle()
        val statistics = snapshot?.liveActivityStatistics
        return if (snapshot != null && snapshot.summary.pointCount > 0UL && statistics != null)
            RideMetricFormatting.distance(context, statistics.distanceMillimetres.toDouble() / 1000)
        else context.getString(R.string.unavailable)
    }

    private fun recordingDurationText(): String = recordingForThisVehicle()?.liveActivityStatistics
        ?.let { RideMetricFormatting.duration(it.durationMilliseconds) } ?: context.getString(R.string.unavailable)

    private fun updateRecordingReadings() {
        readingValues["trip"]?.text = recordingTripText()
        readingValues["ride_time"]?.text = recordingDurationText()
    }

    /** Apply the independent Rust-normalized phone GPS speed readback. */
    fun renderPhoneSpeed(value: MobilePhoneLocationReadbackDto) {
        phoneSpeedReadback = value
        updatePhoneSpeed()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        geometryWidth = MeasureSpec.getSize(widthMeasureSpec)
        geometryHeight = MeasureSpec.getSize(heightMeasureSpec)
        // Rebuild before measuring children, but only when geometry changes the surface.
        // Replacing the hierarchy from onSizeChanged leaves new children unmeasured;
        // rerendering on every measure also needlessly updates the text hierarchy.
        val currentKey = surfaceKey
        val showInstruments = currentKey?.split(':')?.getOrNull(1) == "true"
        val landscape = geometryWidth > geometryHeight && geometryWidth > 0
        if (latestPresentation != null && surfaceKey(showInstruments, landscape) != currentKey) {
            render(checkNotNull(latestPresentation))
        }
        super.onMeasure(widthMeasureSpec, heightMeasureSpec)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        latestPresentation?.let(::render)
    }

    private fun surfaceKey(showInstruments: Boolean, landscape: Boolean): String {
        val density = resources.displayMetrics.density.coerceAtLeast(1f)
        val widthDp = geometryWidth / density
        val heightDp = geometryHeight / density
        val sizeClass = when {
            widthDp < 320f || heightDp < 440f -> "compact"
            widthDp >= 600f -> "wide"
            else -> "regular"
        }
        val fontScaleClass = when {
            resources.configuration.fontScale >= 1.5f -> "large-text"
            resources.configuration.fontScale >= 1.2f -> "scaled-text"
            else -> "standard-text"
        }
        return "${displayKind.name}:$showInstruments:$landscape:$sizeClass:$fontScaleClass:$geometryWidth:$geometryHeight:$classificationRequirement:$applicationDiscoveryFailed:${showsBoardDistances()}"
    }

    private fun eucStatus(state: RideOperatingState): String = when (state) {
        RideOperatingState.PARKED -> ui.label("euc.status.parked")
        RideOperatingState.STANDING -> ui.label("euc.status.standing")
        RideOperatingState.RIDING -> ui.label("euc.status.riding")
        RideOperatingState.CHARGING -> ui.label("euc.status.charging")
        RideOperatingState.UNKNOWN -> ui.label("euc.status.connected")
    }

    private fun vescStatus(snapshot: MobileTelemetrySnapshotDto): String {
        vescWarningTitle(snapshot)?.let { return it }
        when (snapshot.vescOperatingMode) {
            MobileVescRideOperatingModeDto.DARKRIDE -> return ui.label("vesc.mode.darkride")
            MobileVescRideOperatingModeDto.HANDTEST -> return ui.label("vesc.mode.handtest")
            MobileVescRideOperatingModeDto.FLYWHEEL -> return ui.label("vesc.mode.flywheel")
            else -> Unit
        }
        return when (snapshot.operatingState) {
            RideOperatingState.PARKED -> ui.label("vesc.debug.state.parked")
            RideOperatingState.STANDING -> ui.label("vesc.debug.state.standing")
            RideOperatingState.RIDING -> ui.label("vesc.debug.state.riding")
            RideOperatingState.CHARGING -> ui.label("vesc.debug.state.charging")
            // Swift's VESC screen presents an unknown state as generic connected.
            RideOperatingState.UNKNOWN -> ui.label("euc.status.connected")
        }
    }

    /** Mirrors Swift's warning title selection from the Rust-decoded warning/stop enums. */
    private fun vescWarningTitle(snapshot: MobileTelemetrySnapshotDto): String? = when (snapshot.vescWarning) {
        MobileVescRideWarningDto.LOW_VOLTAGE -> ui.label("vesc.warning.low_voltage")
        MobileVescRideWarningDto.HIGH_VOLTAGE -> ui.label("vesc.warning.high_voltage")
        MobileVescRideWarningDto.MOSFET_TEMPERATURE -> ui.label("vesc.warning.mosfet_temperature")
        MobileVescRideWarningDto.MOTOR_TEMPERATURE -> ui.label("vesc.warning.motor_temperature")
        MobileVescRideWarningDto.CURRENT -> ui.label("vesc.warning.current")
        MobileVescRideWarningDto.DUTY_PUSHBACK, MobileVescRideWarningDto.SPEED_PUSHBACK -> ui.label("vesc.warning.duty_pushback")
        MobileVescRideWarningDto.TEMPERATURE_PUSHBACK -> ui.label("vesc.warning.temperature_pushback")
        MobileVescRideWarningDto.WHEELSLIP -> ui.label("vesc.warning.wheelslip")
        MobileVescRideWarningDto.SENSORS -> ui.label("vesc.warning.sensors")
        MobileVescRideWarningDto.LOW_BATTERY -> ui.label("vesc.warning.low_battery")
        MobileVescRideWarningDto.ERROR, MobileVescRideWarningDto.BMS_CONNECTION -> ui.label("vesc.warning.error")
        MobileVescRideWarningDto.NONE -> when (snapshot.vescStopReason) {
            MobileVescRideStopReasonDto.PITCH -> ui.label("vesc.stop.pitch")
            MobileVescRideStopReasonDto.ROLL -> ui.label("vesc.stop.roll")
            MobileVescRideStopReasonDto.SWITCH_HALF -> ui.label("vesc.stop.switch_half")
            MobileVescRideStopReasonDto.SWITCH_FULL -> ui.label("vesc.stop.switch_full")
            MobileVescRideStopReasonDto.REVERSE -> ui.label("vesc.stop.reverse")
            MobileVescRideStopReasonDto.QUICK_STOP -> ui.label("vesc.stop.quick_stop")
            else -> null
        }
        // A missing/unknown warning is not itself evidence of a stop reason.
        else -> null
    }

    private fun footpadText(footpad: MobileFootpadTelemetryDto): String = TelemetryValueFormatting.footpad(ui, footpad)

    private fun createSurface(showInstruments: Boolean, landscape: Boolean) {
        removeAllViews()
        readingValues.clear()
        gaugeView = null; batteryProgress = null; footpadView = null
        energyLabelView = null; tuneView = null
        speedView = null; speedUnitView = null; gpsSpeedView = null
        emptyStatusView = null
        val root = ui.column().apply { setPadding(ui.dp(24), ui.dp(4), ui.dp(24), ui.dp(12)) }
        addView(root, LayoutParams(-1, -1))

        val header = ui.row().apply { isBaselineAligned = true }
        headingView = ui.text(identityTitle, 19f, true).apply {
            maxLines = 1; setSingleLine(true); ellipsize = TextUtils.TruncateAt.END
            contentDescription = identityTitle
        }
        statusDot = View(context).apply {
            background = android.graphics.drawable.GradientDrawable().apply { shape = android.graphics.drawable.GradientDrawable.OVAL; setColor(ui.muted) }
        }
        statusView = ui.text(statusText, 14f, color = ui.muted).apply {
            maxLines = 1; setSingleLine(true); ellipsize = TextUtils.TruncateAt.END
        }
        header.addView(headingView, LinearLayout.LayoutParams(0, -2, 1f))
        header.addView(statusDot, LinearLayout.LayoutParams(ui.dp(6), ui.dp(6)).apply { marginEnd = ui.dp(6) })
        header.addView(statusView, LinearLayout.LayoutParams(0, -2, 0.7f))
        val close = TextView(context).apply {
            text = "×"; textSize = 25f; gravity = Gravity.CENTER
            setTextColor(ui.foreground); contentDescription = context.getString(if (active) R.string.disconnect else R.string.choose_device)
            tag = "dashboard.disconnect"; isClickable = true; isFocusable = true
            accessibilityDelegate = object : View.AccessibilityDelegate() {
                override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                    super.onInitializeAccessibilityNodeInfo(host, info)
                    info.className = android.widget.Button::class.java.name
                }
            }
            setOnClickListener { if (active) onDisconnect() else onChooseDevice() }
        }
        closeView = close
        header.addView(close, LinearLayout.LayoutParams(ui.dp(48), ui.dp(48)))
        root.addView(header, LinearLayout.LayoutParams(-1, ui.dp(48)))
        if (classificationRequirement == MobileVehicleClassificationRequirementDto.PENDING) {
            val discovery = ui.column().apply {
                gravity = Gravity.CENTER
                tag = "device.type.application-check"
            }
            if (!applicationDiscoveryFailed) discovery.addView(ProgressBar(context))
            emptyStatusView = ui.text(statusText, 20f, true).apply {
                gravity = Gravity.CENTER
            }.also { discovery.addView(it) }
            if (applicationDiscoveryFailed) {
                discovery.addView(ui.action(ui.label("device.type.back_to_connect"), false, onDisconnect))
            }
            root.addView(discovery, LinearLayout.LayoutParams(-1, 0, 1f))
            return
        }
        if (classificationRequirement == MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED) {
            val choice = ui.column().apply {
                gravity = Gravity.CENTER
                tag = "device.type.selection"
            }
            choice.addView(ui.text(ui.label("device.type.choose.explanation"), 18f, color = ui.muted).apply {
                gravity = Gravity.CENTER
            })
            choice.addView(ui.space(16))
            choice.addView(ui.action(ui.label("device.type.choose"), true, onChooseVehicleKind).apply {
                tag = "ride.choose-vehicle-kind"
            }, LinearLayout.LayoutParams(-1, -2))
            root.addView(choice, LinearLayout.LayoutParams(-1, 0, 1f))
            return
        }

        if (!showInstruments) {
            val empty = ui.column().apply { gravity = Gravity.CENTER }
            empty.addView(ui.icon(CutoutSymbol.RIDE, ui.muted, 40)); empty.addView(ui.space(12))
            emptyStatusView = ui.text(statusText, 20f, true).also { empty.addView(it) }
            empty.addView(ui.space(18)); empty.addView(ui.action(context.getString(R.string.choose_device), true, onChooseDevice))
            root.addView(empty, LinearLayout.LayoutParams(-1, 0, 1f))
            return
        }
        if (resources.configuration.fontScale >= 1.5f) {
            val scroll = ScrollView(context).apply {
                isFillViewport = false
                descendantFocusability = ViewGroup.FOCUS_AFTER_DESCENDANTS
                tag = "ride.accessible.readings.scroll"
            }
            val readings = ui.column().apply { setPadding(0, ui.dp(12), 0, ui.dp(24)) }
            scroll.addView(readings, FrameLayout.LayoutParams(-1, -2))
            root.addView(scroll, LinearLayout.LayoutParams(-1, 0, 1f))
            createAccessibleReadings(readings)
            return
        }
        when (displayKind) {
            DisplayKind.EUC -> createEuc(root, landscape)
            DisplayKind.STANDARD_VESC -> createStandardVesc(root, landscape)
            DisplayKind.VESC -> createVesc(root, landscape)
            DisplayKind.UNKNOWN -> createUnknown(root, landscape)
        }
    }

    /** Large system fonts get the same essential readings in a native scrollable surface. */
    private fun createAccessibleReadings(parent: LinearLayout) {
        parent.addView(
            speedReading(withGps = displayKind == DisplayKind.EUC),
            LinearLayout.LayoutParams(-1, -2),
        )
        parent.addView(ui.space(12))
        when (displayKind) {
            DisplayKind.EUC -> {
                addAccessibleHeadroom(parent, ui.label("ride.safety.pwm_headroom"))
                parent.addView(ui.divider())
                addAccessibleMetric(parent, "range", context.getString(R.string.range), "— ${context.getString(R.string.distance_unit)}")
                addAccessibleMetric(parent, "battery", context.getString(R.string.battery), "— %")
                parent.addView(ui.divider())
                addAccessibleMetric(parent, "voltage", context.getString(R.string.voltage), "—")
                addAccessibleMetric(parent, "power", context.getString(R.string.power), "—")
                addAccessibleMetric(parent, "temperature", context.getString(R.string.temperature), "—")
            }
            DisplayKind.STANDARD_VESC -> {
                addStandardEnergy(parent, accessible = true)
                addTuneAction(parent)
                listOf(
                    "trip" to ui.label("vesc.metric.trip"),
                    "ride_time" to ui.label("vesc.metric.ride_time"),
                    "battery_current" to ui.label("vesc.metric.battery_current"),
                    "controller_temperature" to ui.label("vesc.metric.controller_temperature"),
                    "motor_temperature" to ui.label("vesc.metric.motor_temperature"),
                ).forEach { (key, label) -> addAccessibleMetric(parent, key, label, "—") }
            }
            DisplayKind.VESC -> {
                addAccessibleHeadroom(parent, ui.label("vesc.duty_headroom.label"))
                listOf(
                    "vesc_voltage" to ui.label("vesc.metric.battery_voltage"),
                    "motor_current" to ui.label("vesc.metric.motor_current"),
                    "board_angle" to ui.label("vesc.metric.board_angle"),
                    "controller_temperature" to ui.label("vesc.metric.controller"),
                ).forEach { (key, label) -> addAccessibleMetric(parent, key, label, "—") }
                footpadView = ui.text("", 16f, true, ui.muted).apply {
                    maxLines = 2; contentDescription = ui.label("footpad.title"); tag = "vesc.ride.footpad"
                }.also { parent.addView(it, LinearLayout.LayoutParams(-1, -2)) }
            }
            DisplayKind.UNKNOWN -> {
                listOf(
                    "battery" to context.getString(R.string.battery),
                    "voltage" to context.getString(R.string.voltage),
                    "power" to context.getString(R.string.power),
                    "temperature" to context.getString(R.string.temperature),
                ).forEach { (key, label) -> addAccessibleMetric(parent, key, label, "—") }
                if (showsBoardDistances()) {
                    addAccessibleMetric(parent, "board_trip", ui.label("vesc.metric.trip"), "—")
                    addAccessibleMetric(parent, "odometer", ui.label("ride.metric.odometer"), "—")
                }
            }
        }
    }

    private fun addAccessibleMetric(parent: LinearLayout, key: String, label: String, initial: String) {
        val cell = ui.column().apply { setPadding(0, ui.dp(8), 0, ui.dp(8)) }
        cell.addView(ui.text(label, 18f, color = ui.muted))
        val value = ui.text(initial, 30f, true).apply { maxLines = 3; tag = "ride.accessible.metric.$key" }
        readingValues[key] = value
        cell.addView(value, LinearLayout.LayoutParams(-1, -2))
        parent.addView(cell, LinearLayout.LayoutParams(-1, -2))
    }

    private fun addAccessibleHeadroom(parent: LinearLayout, label: String) {
        val cell = ui.column().apply { setPadding(0, ui.dp(8), 0, ui.dp(8)) }
        cell.addView(ui.text(label, 18f, color = ui.muted))
        val value = ui.text("—", 30f, true).apply { maxLines = 2; tag = "ride.accessible.metric.headroom" }
        readingValues["headroom"] = value
        cell.addView(value)
        gaugeView = HeadroomGauge(ui, barOnly = true).apply {
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }.also { cell.addView(it, LinearLayout.LayoutParams(-1, ui.dp(16))) }
        parent.addView(cell, LinearLayout.LayoutParams(-1, -2))
    }

    private fun createEuc(root: LinearLayout, landscape: Boolean) {
        val contentWidth = (geometryWidth - ui.dp(48)).coerceAtLeast(ui.dp(160))
        if (landscape) {
            val row = ui.row().apply { gravity = Gravity.CENTER }
            val slotWidthDp = contentWidth / resources.displayMetrics.density * 0.5f
            val speedPointSize = minOf(170f, slotWidthDp * 0.22f).toInt().coerceAtLeast(28)
            val speed = speedReading(
                maxTextWidthPx = contentWidth / 2 - ui.dp(40),
                maxPointSizeSp = speedPointSize,
                withGps = false,
            )
            row.addView(speed, LinearLayout.LayoutParams(0, -1, 1f))
            row.addView(createGauge(), LinearLayout.LayoutParams(0, -1, 1f))
            val side = ui.column()
            side.addView(ui.divider()); addEnergyRow(side)
            side.addView(ui.divider()); addSecondary(side)
            row.addView(side, LinearLayout.LayoutParams(0, -1, 1.1f))
            root.addView(row, LinearLayout.LayoutParams(-1, 0, 1f))
        } else {
            val primary = ui.column().apply { gravity = Gravity.CENTER }
            val speedPointSize = minOf(170f, contentWidth / resources.displayMetrics.density * 0.44f)
                .toInt().coerceAtLeast(28)
            val speed = speedReading(
                maxTextWidthPx = contentWidth - ui.dp(64),
                maxPointSizeSp = speedPointSize,
                withGps = true,
            )
            primary.addView(speed, LinearLayout.LayoutParams(-1, 0, 0.42f))
            primary.addView(ui.space(4))
            primary.addView(createGauge(), LinearLayout.LayoutParams(-1, 0, 0.58f))
            root.addView(primary, LinearLayout.LayoutParams(-1, 0, 1f))
            root.addView(ui.divider()); addEnergyRow(root); root.addView(ui.divider()); addSecondary(root)
        }
    }

    /** The accepted shared Ride structure: speed and energy, trip/time, then current/thermal. */
    private fun createStandardVesc(root: LinearLayout, landscape: Boolean) {
        val contentWidth = (geometryWidth - ui.dp(48)).coerceAtLeast(ui.dp(160))
        val primary = if (landscape) ui.row() else ui.column()
        primary.gravity = Gravity.CENTER
        val speed = ui.column().apply { gravity = Gravity.CENTER }
        val speedWidth = if (landscape) contentWidth / 2 else contentWidth
        val speedPointSize = minOf(170f, speedWidth / resources.displayMetrics.density * 0.44f)
            .toInt().coerceAtLeast(28)
        speed.addView(speedReading(maxTextWidthPx = speedWidth - ui.dp(64), maxPointSizeSp = speedPointSize))
        addTuneAction(speed)
        primary.addView(speed, LinearLayout.LayoutParams(if (landscape) 0 else -1,
            if (landscape) -1 else 0, 1f))
        val energy = ui.column().apply { gravity = Gravity.CENTER }
        addStandardEnergy(energy)
        primary.addView(energy, LinearLayout.LayoutParams(if (landscape) 0 else -1,
            if (landscape) -1 else 0, 1f))
        root.addView(primary, LinearLayout.LayoutParams(-1, 0, 1f))
        root.addView(ui.divider())
        root.addView(ui.row().apply {
            setPadding(0, ui.dp(14), 0, ui.dp(14))
            addInstrument(this, "trip", ui.label("vesc.metric.trip"), "—", "", 36f, 1f)
            addInstrument(this, "ride_time", ui.label("vesc.metric.ride_time"), "—", "", 36f, 1f, Gravity.END)
        }, LinearLayout.LayoutParams(-1, -2))
        root.addView(ui.divider())
        root.addView(ui.row().apply {
            addInstrument(this, "battery_current", ui.label("vesc.metric.battery_current"), "—", "", 23f, 1f)
            addInstrument(this, "controller_temperature", ui.label("vesc.metric.controller_temperature"), "—", "", 23f, 1f, Gravity.CENTER_HORIZONTAL)
            addInstrument(this, "motor_temperature", ui.label("vesc.metric.motor_temperature"), "—", "", 23f, 1f, Gravity.END)
        }, LinearLayout.LayoutParams(-1, -2))
    }

    private fun addStandardEnergy(parent: LinearLayout, accessible: Boolean = false) {
        val cell = ui.column().apply {
            gravity = Gravity.CENTER
            isClickable = true; isFocusable = true; minimumHeight = ui.dp(48)
            tag = "ride.readings.open"
            setPadding(0, ui.dp(8), 0, ui.dp(8))
            setOnClickListener { showDetails() }
        }
        energyLabelView = ui.text("", if (accessible) 18f else 20f, true).apply {
            gravity = Gravity.CENTER
        }.also { cell.addView(it) }
        val value = ui.text("—", if (accessible) 30f else 64f, true).apply {
            gravity = Gravity.CENTER
            tag = if (accessible) "ride.accessible.metric.energy" else "ride.metric.energy"
            if (accessible) maxLines = 3 else {
                setSingleLine(true)
                setAutoSizeTextTypeUniformWithConfiguration(24, 64, 1, android.util.TypedValue.COMPLEX_UNIT_SP)
            }
        }
        readingValues["energy"] = value
        cell.addView(value, LinearLayout.LayoutParams(-1, -2))
        parent.addView(cell, LinearLayout.LayoutParams(-1, -2))
    }

    private fun addTuneAction(parent: LinearLayout) {
        tuneView = ui.action(context.getString(R.string.tune), false, onOpenTune).apply {
            tag = "ride.open-tune"
        }.also { parent.addView(it, LinearLayout.LayoutParams(-2, -2)) }
    }

    private fun createVesc(root: LinearLayout, landscape: Boolean) {
        val hero = ui.column().apply { gravity = Gravity.CENTER }
        hero.addView(speedReading()); hero.addView(ui.space(14)); addHeadroomBar(hero, ui.label("vesc.duty_headroom.label"))
        val grid = vescMetricGrid()
        footpadView = ui.text("", 13f, true, ui.muted).apply {
            gravity = Gravity.CENTER; maxLines = 1; setSingleLine(true)
            contentDescription = ui.label("footpad.title")
            tag = "vesc.ride.footpad"
        }
        if (landscape) {
            root.addView(ui.row().apply {
                addView(hero, LinearLayout.LayoutParams(0, -1, 1f)); addView(grid, LinearLayout.LayoutParams(0, -1, 1.3f))
            }, LinearLayout.LayoutParams(-1, 0, 1f))
        } else {
            root.addView(hero, LinearLayout.LayoutParams(-1, 0, 0.8f)); root.addView(grid, LinearLayout.LayoutParams(-1, 0, 1.2f))
        }
        root.addView(footpadView, LinearLayout.LayoutParams(-1, ui.dp(24)))
    }

    private fun createUnknown(root: LinearLayout, landscape: Boolean) {
        val hero = ui.column().apply { gravity = Gravity.CENTER }
        hero.addView(speedReading())
        if (landscape) root.addView(ui.row().apply {
            addView(hero, LinearLayout.LayoutParams(0, -1, 1f)); addView(metricGrid(), LinearLayout.LayoutParams(0, -1, 1f))
        }, LinearLayout.LayoutParams(-1, 0, 1f))
        else { root.addView(hero, LinearLayout.LayoutParams(-1, 0, 0.7f)); root.addView(metricGrid(), LinearLayout.LayoutParams(-1, 0, 1.3f)) }
    }

    private fun speedReading(
        maxTextWidthPx: Int = ui.dp(280),
        maxPointSizeSp: Int = 170,
        withGps: Boolean = false,
    ): LinearLayout = ui.row().apply {
        gravity = Gravity.CENTER
        val readout = ui.row().apply { gravity = Gravity.CENTER_HORIZONTAL or Gravity.TOP; isBaselineAligned = !withGps }
        val speed = ui.text(context.getString(R.string.unavailable), maxPointSizeSp.toFloat(), true).apply {
            setSingleLine(true); maxLines = 1; maxWidth = maxTextWidthPx.coerceAtLeast(ui.dp(1))
            setHorizontallyScrolling(false)
            setAutoSizeTextTypeUniformWithConfiguration(28, maxPointSizeSp.coerceAtLeast(28), 1, android.util.TypedValue.COMPLEX_UNIT_SP)
        }
        speedView = speed
        speed.tag = "ride.hero.speed"
        readout.addView(speed, LinearLayout.LayoutParams(-2, -2))
        val unit = ui.text(" ${context.getString(R.string.speed_unit)}", 18f, true, ui.muted)
        speedUnitView = unit
        if (withGps) {
            val unitAndGps = ui.column().apply { gravity = Gravity.CENTER_VERTICAL; isBaselineAligned = false }
            unitAndGps.addView(unit)
            gpsSpeedView = ui.text("GPS --", 12f, true, ui.muted).apply {
                maxLines = 1
                setSingleLine(true)
                setHorizontallyScrolling(false)
                tag = "ride.gps.speed"
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
            }
            unitAndGps.addView(checkNotNull(gpsSpeedView))
            readout.addView(unitAndGps)
        } else {
            gpsSpeedView = null
            readout.addView(unit)
        }
        addView(readout, LinearLayout.LayoutParams(-2, -2))
    }

    private fun createGauge(): View {
        val column = ui.column().apply { gravity = Gravity.CENTER }
        ui.text(context.getString(R.string.pwm_headroom), 20f, true).apply {
            gravity = Gravity.CENTER; maxLines = 1; setSingleLine(true)
            minimumHeight = ui.dp(32)
            tag = "euc.ride.headroom.label"
            setHorizontallyScrolling(false)
            setAutoSizeTextTypeUniformWithConfiguration(14, 24, 1, android.util.TypedValue.COMPLEX_UNIT_SP)
        }.also { column.addView(it, LinearLayout.LayoutParams(-1, -2)) }
        column.addView(ui.space(12))
        gaugeView = HeadroomGauge(ui).apply {
            contentDescription = context.getString(R.string.pwm_headroom)
            tag = "euc.ride.headroom"
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
        }.also { column.addView(it, LinearLayout.LayoutParams(-1, -2)) }
        return column
    }

    private fun addEnergyRow(parent: LinearLayout) {
        val row = ui.row().apply { setPadding(0, ui.dp(14), 0, ui.dp(14)) }
        addInstrument(row, "range", context.getString(R.string.range), "—", context.getString(R.string.distance_unit), 52f, 1f)
        val batteryCell = ui.column().apply {
            gravity = Gravity.END; isClickable = true; isFocusable = true; contentDescription = context.getString(R.string.battery)
            tag = "ride.readings.open"
            setOnClickListener { showDetails() }
        }
        addInstrument(batteryCell, "battery", context.getString(R.string.battery) + "  ›", "—", "%", 52f, 0f, Gravity.END)
        batteryProgress = ProgressBar(context, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100; progressTintList = android.content.res.ColorStateList.valueOf(ui.foreground)
            progressBackgroundTintList = android.content.res.ColorStateList.valueOf(ui.stroke)
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }.also { batteryCell.addView(it, LinearLayout.LayoutParams(ui.dp(93), ui.dp(4))) }
        row.addView(batteryCell, LinearLayout.LayoutParams(0, -2, 1f))
        parent.addView(row)
    }

    private fun addSecondary(parent: LinearLayout) {
        val row = ui.row().apply { gravity = Gravity.CENTER_VERTICAL }
        addInstrument(row, "voltage", context.getString(R.string.voltage), "—", "", 23f, 1f)
        addInstrument(row, "power", context.getString(R.string.power), "—", "", 23f, 1f, Gravity.CENTER_HORIZONTAL)
        addInstrument(row, "temperature", context.getString(R.string.temperature), "—", "", 23f, 1f, Gravity.END)
        parent.addView(row, LinearLayout.LayoutParams(-1, -2))
    }

    private fun addHeadroomBar(parent: LinearLayout, label: String) {
        parent.addView(ui.row().apply {
            addView(ui.text(label, 13f, color = ui.muted), LinearLayout.LayoutParams(0, -2, 1f))
            val value = ui.text("—", 14f, true)
            readingValues["headroom"] = value
            addView(value)
        })
        parent.addView(ui.space(6)); gaugeView = HeadroomGauge(ui, barOnly = true).also {
            parent.addView(it, LinearLayout.LayoutParams(-1, ui.dp(12)))
        }
    }

    private fun showsBoardDistances(): Boolean =
        latestPresentation?.session?.identity?.protocol == MobileProtocolFamilyDto.BACKFIRE

    private fun boardDistanceText(reading: DistanceReading?): String =
        reading?.value?.value?.let { RideMetricFormatting.distance(context, it.toDouble() / 1_000.0) }
            ?: context.getString(R.string.unavailable)

    private fun setBoardDistance(key: String, reading: DistanceReading?) {
        readingValues[key]?.text = boardDistanceText(reading)
    }

    private fun metricGrid(): LinearLayout = ui.column().apply {
        listOf("battery" to context.getString(R.string.battery), "voltage" to context.getString(R.string.voltage),
            "power" to context.getString(R.string.power), "temperature" to context.getString(R.string.temperature))
            .chunked(2).forEach { pair ->
                addView(ui.row().apply { pair.forEach { (key, label) -> addInstrument(this, key, label, "—", "", 20f, 1f, carded = true) } },
                    LinearLayout.LayoutParams(-1, 0, 1f))
            }
        if (showsBoardDistances()) {
            addView(ui.row().apply {
                addInstrument(this, "board_trip", ui.label("vesc.metric.trip"), "—", "", 20f, 1f, carded = true)
                addInstrument(this, "odometer", ui.label("ride.metric.odometer"), "—", "", 20f, 1f, carded = true)
            }, LinearLayout.LayoutParams(-1, 0, 1f))
        }
    }

    private fun vescMetricGrid(): LinearLayout = ui.column().apply {
        listOf("vesc_voltage" to ui.label("vesc.metric.battery_voltage"),
            "motor_current" to ui.label("vesc.metric.motor_current"),
            "board_angle" to ui.label("vesc.metric.board_angle"),
            "controller_temperature" to ui.label("vesc.metric.controller"))
            .chunked(2).forEach { pair ->
                addView(ui.row().apply {
                    pair.forEach { (key, label) -> addInstrument(this, key, label, "—", "", 20f, 1f, carded = true) }
                }, LinearLayout.LayoutParams(-1, 0, 1f))
            }
    }

    private fun addInstrument(parent: LinearLayout, key: String, label: String, initial: String, unit: String,
        size: Float, weight: Float, alignment: Int = Gravity.START, carded: Boolean = false) {
        val cell = ui.column().apply {
            gravity = alignment
            if (carded) { background = ui.rounded(16); setPadding(ui.dp(10), ui.dp(6), ui.dp(10), ui.dp(6)) }
        }
        cell.addView(ui.text(label, 13f, color = ui.muted).apply {
            maxLines = 1; setSingleLine(true); gravity = alignment
        })
        val valueRow = ui.row().apply { isBaselineAligned = true; gravity = alignment or Gravity.TOP }
        val value = ui.text(initial, size, true).apply {
            setSingleLine(true); maxLines = 1
            setHorizontallyScrolling(false)
            setAutoSizeTextTypeUniformWithConfiguration(16, size.toInt().coerceAtLeast(16), 1, android.util.TypedValue.COMPLEX_UNIT_SP)
        }
        readingValues[key] = value
        value.tag = "ride.metric.$key"
        valueRow.addView(value)
        if (unit.isNotEmpty()) valueRow.addView(ui.text(" $unit", if (size > 30) 16f else 12f, color = ui.muted))
        cell.addView(valueRow)
        val horizontal = parent.orientation == LinearLayout.HORIZONTAL
        parent.addView(cell, LinearLayout.LayoutParams(if (horizontal) 0 else -1,
            if (carded) -1 else -2, if (horizontal) weight else 0f).apply {
            if (carded) setMargins(ui.dp(4), ui.dp(4), ui.dp(4), ui.dp(4))
        })
    }

    private fun updateSurface(speed: String, telemetryFresh: Boolean, headroom: MobileRiderHeadroomValueDto?, headroomText: String,
        battery: String, voltage: String, power: String, temperature: String, batteryReading: BatteryLevelReading?,
        vescVoltage: String, motorCurrent: String, boardAngle: String, vescTemperature: String, footpad: String) {
        headingView?.text = identityTitle
        headingView?.contentDescription = identityTitle
        statusView?.text = statusText
        emptyStatusView?.text = statusText
        closeView?.contentDescription = context.getString(if (active) R.string.disconnect else R.string.choose_device)
        statusDot?.background = android.graphics.drawable.GradientDrawable().apply {
            shape = android.graphics.drawable.GradientDrawable.OVAL
            setColor(if (warningStatus || !active) ui.orange else ui.muted)
        }
        statusView?.contentDescription = statusText
        speedView?.text = speed
        speedUnitView?.text = " ${RideMetricFormatting.speedUnit(context)}"
        val percent = (headroom as? MobileRiderHeadroomValueDto.Available)?.permille?.toInt()
        gaugeView?.visibility = if (telemetryFresh) View.VISIBLE else View.GONE
        gaugeView?.update(if (telemetryFresh) headroom else null, if (telemetryFresh) percent else null, headroomText)
        readingValues["headroom"]?.text = if (telemetryFresh) headroomText else context.getString(R.string.unavailable)
        val accessibleText = resources.configuration.fontScale >= 1.5f
        readingValues["range"]?.text = if (accessibleText) "${context.getString(R.string.unavailable)} ${context.getString(R.string.distance_unit)}"
            else context.getString(R.string.unavailable)
        readingValues["battery"]?.text = if (accessibleText) "$battery %" else battery
        setQuantity("voltage", voltage)
        setQuantity("power", power)
        setQuantity("temperature", temperature)
        setQuantity("vesc_voltage", vescVoltage)
        setQuantity("motor_current", motorCurrent)
        setQuantity("board_angle", boardAngle)
        setQuantity("controller_temperature", vescTemperature)
        footpadView?.text = footpad
        footpadView?.contentDescription = if (footpad.isEmpty()) ui.label("footpad.title") else "${ui.label("footpad.title")}: $footpad"
        batteryProgress?.progress = batteryReading?.value?.value?.toInt()?.coerceIn(0, 100) ?: 0
        val batteryCell = readingValues["battery"]?.parent?.parent as? View
        batteryCell?.contentDescription = if (batteryReading == null) context.getString(R.string.battery)
            else "${context.getString(R.string.battery)} $battery%"
        updatePhoneSpeed()
    }

    private fun updatePhoneSpeed() {
        val view = gpsSpeedView ?: return
        val readback = phoneSpeedReadback
        val reading = readback?.snapshot?.gpsSpeed
        val value = reading?.let { RideMetricFormatting.speed(it.value.value.toLong()) }
            ?: ui.label("ride.hero.value.unavailable")
        view.text = "GPS $value"
        val detailKey = when (readback?.freshness) {
            MobilePhoneLocationFreshnessDto.FRESH -> "gps.detail.fresh"
            MobilePhoneLocationFreshnessDto.STALE -> "gps.detail.stale"
            else -> "gps.detail.unavailable"
        }
        val label = ui.label("euc.metric.gps_speed")
        val unit = if (reading == null) "" else RideMetricFormatting.speedUnit(context)
        val valueText = if (reading == null) ui.label("metric.availability.unavailable")
            else "$value $unit, ${ui.label(detailKey)}"
        view.contentDescription = "$label: $valueText"
        view.setTextColor(ui.muted)
    }

    private fun setQuantity(key: String, value: String) {
        val boundary = value.lastIndexOf(' ')
        readingValues[key]?.text = if (boundary < 0) value else SpannableString(value).apply {
            setSpan(RelativeSizeSpan(0.6f), boundary + 1, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            setSpan(ForegroundColorSpan(ui.muted), boundary + 1, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
    }

    private fun showDetails() {
        if (details.isEmpty()) return
        AlertDialog.Builder(context).setTitle(context.getString(R.string.ride_readings))
            .setMessage(details.joinToString("\n") { "${it.first}    ${it.second}" })
            .setPositiveButton(context.getString(R.string.done), null).show()
    }

    private fun chargeEstimateDisplayValue(state: MobileChargeEstimateStateDto): String = when (state.kind) {
        MobileChargeEstimateStateKindDto.FULL -> ui.label("charge.estimate.value.full")
        MobileChargeEstimateStateKindDto.BALANCING -> ui.label("charge.estimate.value.balancing")
        MobileChargeEstimateStateKindDto.AVAILABLE -> state.estimate?.expected?.let(::durationText)
            ?: ui.label("metric.availability.unavailable")
        MobileChargeEstimateStateKindDto.COLLECTING_SAMPLES -> ui.label("charge.estimate.value.collecting")
        MobileChargeEstimateStateKindDto.STALE,
        MobileChargeEstimateStateKindDto.UNAVAILABLE,
        MobileChargeEstimateStateKindDto.FAILED -> ui.label("euc.status.charging")
    }

    private fun chargeEstimateDisplayDetail(state: MobileChargeEstimateStateDto): String = when (state.kind) {
        MobileChargeEstimateStateKindDto.FULL -> ui.label("charge.estimate.value.full")
        MobileChargeEstimateStateKindDto.BALANCING -> ui.label("charge.estimate.value.balancing")
        MobileChargeEstimateStateKindDto.AVAILABLE -> state.estimate?.let { estimate ->
            formatLabel(
                "charge.estimate.detail.available",
                ui.label(estimateKindKey(estimate.kind)),
                ui.label(confidenceKey(estimate.confidence)),
            )
        } ?: ui.label("charge.estimate.detail.unavailable")
        MobileChargeEstimateStateKindDto.COLLECTING_SAMPLES -> if (state.samples == 1.toUShort()) {
            ui.label("charge.estimate.detail.collecting.singular")
        } else formatLabel("charge.estimate.detail.collecting.plural", state.samples.toInt())
        MobileChargeEstimateStateKindDto.STALE -> ui.label("charge.estimate.detail.stale")
        MobileChargeEstimateStateKindDto.UNAVAILABLE -> state.unavailableReason?.let { reason ->
            ui.label("charge.estimate.unavailable.${unavailableReasonSuffix(reason)}")
        } ?: ui.label("charge.estimate.detail.unavailable")
        MobileChargeEstimateStateKindDto.FAILED -> ui.label("charge.estimate.detail.failed")
    }

    private fun durationText(duration: MobileDurationDto): String {
        val minutes = duration.milliseconds / 60_000UL
        if (minutes == 0UL) return ui.label("charge.estimate.duration.under_minute")
        val hours = minutes / 60UL
        return if (hours == 0UL) formatLabel("charge.estimate.duration.minutes", minutes.toLong())
        else formatLabel("charge.estimate.duration.hours_minutes", hours.toLong(), (minutes % 60UL).toLong())
    }

    private fun formatLabel(key: String, vararg args: Any): String {
        val pattern = ui.label(key)
            .replace(Regex("%([1-9]\\$)?lld"), "%${'$'}1d")
            .replace(Regex("%([1-9]\\$)?@"), "%${'$'}1s")
        return String.format(Locale.getDefault(), pattern, *args)
    }

    private fun estimateKindKey(kind: MobileEstimateKindDto): String = when (kind) {
        MobileEstimateKindDto.AT_PRESENT_CURRENT -> "charge.estimate.kind.present_current"
        MobileEstimateKindDto.PROFILE_BACKED_TIME_TO_FULL -> "charge.estimate.kind.profile_backed"
        MobileEstimateKindDto.OBSERVED_TAPER_TIME_TO_FULL -> "charge.estimate.kind.observed_taper"
        MobileEstimateKindDto.OBSERVED_PROGRESS_TIME_TO_FULL -> "charge.estimate.kind.observed_progress"
    }

    private fun confidenceKey(confidence: MobileEstimateConfidenceDto): String = when (confidence) {
        MobileEstimateConfidenceDto.LOW -> "charge.estimate.confidence.low"
        MobileEstimateConfidenceDto.MEDIUM -> "charge.estimate.confidence.medium"
        MobileEstimateConfidenceDto.HIGH -> "charge.estimate.confidence.high"
    }

    private fun unavailableReasonSuffix(reason: MobileChargeEstimateUnavailableReasonDto): String = when (reason) {
        MobileChargeEstimateUnavailableReasonDto.NOT_CHARGING -> "not_charging"
        MobileChargeEstimateUnavailableReasonDto.CURRENT_MISSING -> "current_missing"
        MobileChargeEstimateUnavailableReasonDto.CURRENT_DIRECTION_UNVERIFIED -> "current_direction_unverified"
        MobileChargeEstimateUnavailableReasonDto.CURRENT_TOO_SMALL -> "current_too_small"
        MobileChargeEstimateUnavailableReasonDto.BATTERY_LEVEL_MISSING -> "battery_level_missing"
        MobileChargeEstimateUnavailableReasonDto.CAPACITY_MISSING -> "capacity_missing"
        MobileChargeEstimateUnavailableReasonDto.UNSUPPORTED_PROFILE -> "unsupported_profile"
        MobileChargeEstimateUnavailableReasonDto.UNSTABLE_CURRENT -> "unstable_current"
        MobileChargeEstimateUnavailableReasonDto.STALE_INPUT -> "stale_input"
        MobileChargeEstimateUnavailableReasonDto.TEMPERATURE_OUT_OF_MODEL -> "temperature_out_of_model"
        MobileChargeEstimateUnavailableReasonDto.CONTRADICTORY_INPUTS -> "contradictory_inputs"
    }

    private fun format(value: Double, digits: Int): String = String.format(Locale.getDefault(), "%.$digits" + "f", value)
}

private class HeadroomGauge(private val ui: CutoutUi, private val barOnly: Boolean = false) : View(ui.context) {
    private var value: MobileRiderHeadroomValueDto? = null
    private var percentage: Int? = null
    private var display = "—"
    private val track = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.ROUND; color = ui.stroke }
    private val accent = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.ROUND; color = if (ui.dark) ui.yellow else ui.foreground }
    private val primary = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = accent.color; textAlign = Paint.Align.CENTER; typeface = android.graphics.Typeface.create("sans-serif", android.graphics.Typeface.BOLD) }
    private val unit = Paint(primary)
    private val endpoint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = ui.muted; textAlign = Paint.Align.CENTER; typeface = android.graphics.Typeface.create("sans-serif-medium", 0) }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        if (barOnly) {
            super.onMeasure(widthMeasureSpec, heightMeasureSpec)
            return
        }
        val availableWidth = MeasureSpec.getSize(widthMeasureSpec)
        val availableHeight = MeasureSpec.getSize(heightMeasureSpec)
        val width = minOf(
            ui.dp(360),
            availableWidth,
            ((availableHeight - ui.dp(22)).coerceAtLeast(0)) * 2,
        )
        val arcHeight = (width / 2 - ui.dp(6)).coerceAtLeast(0)
        val desiredHeight = arcHeight + ui.dp(33)
        setMeasuredDimension(
            resolveSize(width, widthMeasureSpec),
            resolveSize(desiredHeight, heightMeasureSpec),
        )
    }

    fun update(value: MobileRiderHeadroomValueDto?, percentage: Int?, display: String) {
        this.value = value; this.percentage = percentage; this.display = display
        contentDescription = "${context.getString(R.string.pwm_headroom)} $display"
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (barOnly) {
            val y = height / 2f; track.strokeWidth = ui.dp(8).toFloat(); accent.strokeWidth = track.strokeWidth
            canvas.drawLine(0f, y, width.toFloat(), y, track)
            percentage?.let { canvas.drawLine(0f, y, width * (it / 1000f).coerceIn(0f, 1f), y, accent) }
            return
        }
        // Match Swift's 0..100 semicircle while fitting the fixed area at large font scales.
        val line = ui.dp(10).toFloat()
        // The title and 12pt spacing are siblings in the centered parent column.
        // This view contributes the arc frame, its 12pt gap, and endpoint row.
        val arcWidth = (minOf(ui.dp(360), width, ((height - ui.dp(22)) * 2).coerceAtLeast(0)) - ui.dp(12))
            .coerceAtLeast(0).toFloat()
        val arcHeight = (height - ui.dp(33)).coerceAtLeast(0).toFloat()
        val diameter = arcWidth
        if (diameter <= line * 2) return
        // Keep the full 10dp stroke inside the view at the top of the semicircle.
        val centerY = arcHeight + line / 2
        val rect = RectF((width - diameter) / 2f, centerY - diameter / 2f, (width + diameter) / 2f, centerY + diameter / 2f)
        track.strokeWidth = line; accent.strokeWidth = line
        canvas.drawArc(rect, 180f, 180f, false, track)
        percentage?.let { canvas.drawArc(rect, 180f, 180f * (it / 1000f).coerceIn(0f, 1f), false, accent) }
        val size = minOf(ui.dp(84).toFloat(), width * 0.23f, height * 0.42f).coerceAtLeast(ui.dp(22).toFloat())
        primary.textSize = minOf(size * resources.displayMetrics.scaledDensity / resources.displayMetrics.density,
            width * 0.30f)
        endpoint.textSize = 12f * resources.displayMetrics.scaledDensity
        val baseline = centerY + ui.dp(3).toFloat()
        if (percentage == null) canvas.drawText(display, width / 2f, baseline, primary)
        else {
            val number = display.removeSuffix("%")
            unit.textSize = primary.textSize * 0.4f
            val numberWidth = primary.measureText(number)
            val unitWidth = unit.measureText("%")
            val gap = ui.dp(4).toFloat()
            val left = (width - numberWidth - unitWidth - gap) / 2f
            canvas.drawText(number, left + numberWidth / 2f, baseline, primary)
            canvas.drawText("%", left + numberWidth + gap + unitWidth / 2f, baseline, unit)
        }
        val endBaseline = centerY + ui.dp(24).toFloat()
        endpoint.textAlign = Paint.Align.LEFT
        canvas.drawText("0", rect.left, endBaseline, endpoint)
        endpoint.textAlign = Paint.Align.RIGHT
        canvas.drawText("100", rect.right, endBaseline, endpoint)
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
    }
}
