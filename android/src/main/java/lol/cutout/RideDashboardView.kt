package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.RippleDrawable
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.SpannableString
import android.text.Spanned
import android.text.TextUtils
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.Space
import android.widget.TextView
import uniffi.cutout_mobile_ffi.BatteryLevelReading
import uniffi.cutout_mobile_ffi.DistanceReading
import uniffi.cutout_mobile_ffi.MobileBmsSnapshotDto
import uniffi.cutout_mobile_ffi.MobileChargeEstimateStateDto
import uniffi.cutout_mobile_ffi.MobileChargeEstimateStateKindDto
import uniffi.cutout_mobile_ffi.MobileChargeEstimateUnavailableReasonDto
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileDurationDto
import uniffi.cutout_mobile_ffi.MobileEstimateConfidenceDto
import uniffi.cutout_mobile_ffi.MobileEstimateKindDto
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTraceProjectionDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTrendDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationFreshnessDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationReadbackDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileRideCockpitTracker
import uniffi.cutout_mobile_ffi.MobileRideDisplayPreferencesDto
import uniffi.cutout_mobile_ffi.MobileRideFaceStyleDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSnapshotDto
import uniffi.cutout_mobile_ffi.MobileRideSessionPeaksDto
import uniffi.cutout_mobile_ffi.MobileRideTelemetryTileKindDto
import uniffi.cutout_mobile_ffi.MobileRiderAccelerationGuidanceDto
import uniffi.cutout_mobile_ffi.MobileRiderDashboardMetricDescriptorDto
import uniffi.cutout_mobile_ffi.MobileRiderHeadroomValueDto
import uniffi.cutout_mobile_ffi.MobileRiderSafetyMetricDescriptorDto
import uniffi.cutout_mobile_ffi.MobileRiderThermalReadbackDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationQueryStateDto
import uniffi.cutout_mobile_ffi.MobileVescRideOperatingModeDto
import uniffi.cutout_mobile_ffi.MobileVescRideStopReasonDto
import uniffi.cutout_mobile_ffi.MobileVescRideWarningDto
import uniffi.cutout_mobile_ffi.RideOperatingState
import uniffi.cutout_mobile_ffi.mobileDefaultRideDisplayPreferences
import uniffi.cutout_mobile_ffi.mobileNormalizeRideDisplayPreferences
import uniffi.cutout_mobile_ffi.mobileRiderDashboardProjection
import uniffi.cutout_mobile_ffi.recordingMatchesConnectedVehicle
import uniffi.cutout_mobile_ffi.ridePermillePercentLabel
import uniffi.cutout_mobile_ffi.rideSpeedDisplay
import uniffi.cutout_mobile_ffi.telemetrySampleIsFresh
import java.util.Locale
import kotlin.math.roundToInt

internal data class RideDetailReading(val label: String, val value: String)

/** A fixed Ride instrument surface backed by Rust-selected dashboard, cockpit, and safety projections. */
class RideDashboardView(
    context: Context,
    private val onDisconnect: () -> Unit,
    private val onChooseDevice: () -> Unit,
    private val onOpenTune: () -> Unit = {},
    private val onChooseVehicleKind: () -> Unit = {},
    private val onOpenDisplaySettings: (() -> Unit)? = null,
) : FrameLayout(context) {
    private data class DisplayPreferenceTarget(
        val deviceIdentity: String,
        val vehicleKind: MobileVehicleKindDto,
    )

    private data class SurfaceKey(
        val displayKind: DisplayKind,
        val showInstruments: Boolean,
        val landscape: Boolean,
        val fontScaleClass: FontScaleClass,
        val classificationRequirement: MobileVehicleClassificationRequirementDto?,
        val applicationDiscoveryFailed: Boolean,
        val boardDistances: Boolean,
        val isDemo: Boolean,
    )

    private enum class FontScaleClass { STANDARD, SCALED, LARGE }

    private val ui = CutoutUi(context)
    private var cockpitTracker: MobileRideCockpitTracker? = null
    private var trackedAttemptToken: MobileConnectionAttemptTokenDto? = null
    private var lastObservedSnapshot: MobileTelemetrySnapshotDto? = null
    private var lastObservedAtMs: ULong? = null

    private var displayPreferences: MobileRideDisplayPreferencesDto =
        mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ELECTRIC_UNICYCLE)
    private var customPreferencesLoaded = false
    private var lastDefaultVehicleKind: MobileVehicleKindDto? = null
    private var loadingPreferencesTarget: DisplayPreferenceTarget? = null
    private var loadingPreferencesGeneration: Long = 0L

    private var surfaceKey: SurfaceKey? = null
    private var latestPresentation: BlePresentation? = null
    private var latestChargeEstimate: MobileChargeEstimateStateDto? = null
    private var latestVehicleNickname: String? = null
    private val stalenessHandler = Handler(Looper.getMainLooper())
    private val stalenessRefreshRunnable = Runnable {
        val current = latestPresentation ?: return@Runnable
        if (active) {
            render(current, latestChargeEstimate)
        }
    }
    private var geometryWidth = 0
    private var geometryHeight = 0
    private var identityTitle = ""
    private var statusText = ""
    private var active = false
    private var warningStatus = false
    private var displayKind = DisplayKind.UNKNOWN
    private var details: List<RideDetailReading> = emptyList()
    private var detailsDialog: AlertDialog? = null

    private var headingPillView: LinearLayout? = null
    private var headingView: TextView? = null
    private var headingDot: View? = null
    private var statusPillView: LinearLayout? = null
    private var statusView: TextView? = null
    private var statusDot: View? = null
    private var customizeView: ImageView? = null
    private var closeView: TextView? = null
    private var emptyStatusView: TextView? = null
    private var warningBanner: CockpitWarningBanner? = null
    private var heroWellView: LinearLayout? = null
    private var heroTopPlateView: LinearLayout? = null
    private var heroSpeedRowView: LinearLayout? = null
    private var heroHeadroomSummaryView: LinearLayout? = null
    private var heroHeadroomCaptionView: TextView? = null
    private var heroHeadroomPercentView: TextView? = null
    private var heroHeadroomLabel: String = ""
    private var speedView: TextView? = null
    private var speedUnitView: TextView? = null
    private var gpsSpeedView: TextView? = null
    private var phoneSpeedReadback: MobilePhoneLocationReadbackDto? = null
    private var headroomCockpitView: HeadroomCockpitView? = null
    private var batteryBarView: CockpitBatteryBarView? = null
    private var footpadCockpitView: CockpitFootpadView? = null
    private var sessionStripView: CockpitSessionStripView? = null
    private var tileDeckView: CockpitTileDeckView? = null
    private var accessibleHeadroomBar: View? = null
    private var accessibleFootpadView: TextView? = null
    private var readingValues = mutableMapOf<String, TextView>()
    private var recordingSnapshot: MobileRideMapCoreSnapshotDto? = null
    private var energyLabelView: TextView? = null
    private var energyCardView: View? = null
    private var tuneView: Button? = null
    private var tripLabelView: TextView? = null
    private var rideTimeLabelView: TextView? = null
    private var primaryDividerTop: View? = null
    private var classificationRequirement: MobileVehicleClassificationRequirementDto? = null
    private var applicationDiscoveryFailed = false
    private var detachedAfterAttach = false
    private var demoState: DemoDashboardState? = null
    private var demoBannerView: LinearLayout? = null
    private var demoBannerBadgeView: TextView? = null
    private var demoBannerMessageView: TextView? = null
    private var demoDropoutButton: Button? = null
    private var demoExitButton: Button? = null

    private enum class DisplayKind { EUC, STANDARD_VESC, VESC, UNKNOWN }

    init {
        setBackgroundColor(activePalette().canvas)
    }

    private fun requireTracker(): MobileRideCockpitTracker =
        cockpitTracker ?: MobileRideCockpitTracker().also { cockpitTracker = it }

    private fun closeTracker() {
        cockpitTracker?.close()
        cockpitTracker = null
        trackedAttemptToken = null
        lastObservedSnapshot = null
        lastObservedAtMs = null
    }

    private fun activePalette(): RideCockpitPalette =
        RideCockpitPalette.resolve(displayPreferences.palette, ui)

    /** Applies updated Ride display preferences immediately on the visible cockpit surface. */
    fun applyDisplayPreferences(preferences: MobileRideDisplayPreferencesDto) {
        loadingPreferencesGeneration += 1
        displayPreferences = mobileNormalizeRideDisplayPreferences(preferences)
        customPreferencesLoaded = true
        setBackgroundColor(activePalette().canvas)
        val activeDemo = demoState
        if (activeDemo != null) {
            renderDemo(activeDemo)
        } else {
            latestPresentation?.let { render(it, latestChargeEstimate) }
        }
    }

    /**
     * Applies saved preferences only if [expectedDeviceIdentity] still matches the active vehicle,
     * avoiding cross-vehicle async save races while surviving same-vehicle kind settlement.
     */
    fun applyDisplayPreferences(
        preferences: MobileRideDisplayPreferencesDto,
        expectedDeviceIdentity: String,
        expectedVehicleKind: MobileVehicleKindDto,
    ): Boolean {
        if (demoState != null) return false
        val loadingIdentity = loadingPreferencesTarget?.deviceIdentity
        if (loadingIdentity != null && loadingIdentity != expectedDeviceIdentity) return false
        val activeIdentity = latestPresentation?.let { current ->
            current.session?.connection?.token?.platformIdentifier
                ?: current.selectedVehicleIdentifier
                ?: RideDisplaySettingsDialog.DEFAULT_DEVICE_IDENTITY
        }
        if (activeIdentity != null && activeIdentity != expectedDeviceIdentity) return false
        loadingPreferencesTarget = DisplayPreferenceTarget(expectedDeviceIdentity, expectedVehicleKind)
        applyDisplayPreferences(preferences)
        return true
    }

    fun currentDisplayPreferences(): MobileRideDisplayPreferencesDto = displayPreferences

    /** Resets dashboard display preferences to defaults for [vehicleKind] without clearing saved DB state. */
    fun resetDisplayPreferences(vehicleKind: MobileVehicleKindDto = MobileVehicleKindDto.ELECTRIC_UNICYCLE) {
        loadingPreferencesTarget = null
        loadingPreferencesGeneration += 1
        displayPreferences = mobileDefaultRideDisplayPreferences(vehicleKind)
        customPreferencesLoaded = false
        lastDefaultVehicleKind = vehicleKind
        setBackgroundColor(activePalette().canvas)
        latestPresentation?.let { render(it, latestChargeEstimate) }
    }

    /** Loads per-device persisted display preferences from the shared Rust database. */
    fun loadDisplayPreferences(
        app: CutoutApplication,
        deviceIdentity: String,
        vehicleKind: MobileVehicleKindDto,
        onLoadFailed: (() -> Unit)? = null,
    ) {
        val target = DisplayPreferenceTarget(deviceIdentity, vehicleKind)
        val targetChanged = loadingPreferencesTarget != target
        loadingPreferencesTarget = target
        loadingPreferencesGeneration += 1
        val generation = loadingPreferencesGeneration
        if (targetChanged) {
            displayPreferences = mobileDefaultRideDisplayPreferences(vehicleKind)
            customPreferencesLoaded = false
            lastDefaultVehicleKind = vehicleKind
            setBackgroundColor(activePalette().canvas)
            val activeDemo = demoState
            if (activeDemo != null) {
                renderDemo(activeDemo)
            } else {
                latestPresentation?.let { render(it, latestChargeEstimate) }
            }
        }
        app.rides.withDatabase({ it.rideDisplayPreferences(deviceIdentity, vehicleKind) }) { result ->
            if (detachedAfterAttach || loadingPreferencesTarget != target || loadingPreferencesGeneration != generation) {
                return@withDatabase
            }
            result.onSuccess { loaded ->
                applyDisplayPreferences(loaded)
            }.onFailure {
                loadingPreferencesTarget = null
                onLoadFailed?.invoke()
            }
        }
    }

    /** Renders an isolated Demo Mode telemetry frame without persisting or touching live BLE state. */
    fun renderDemo(state: DemoDashboardState) {
        if (demoState == null) {
            loadingPreferencesTarget = null
            loadingPreferencesGeneration += 1
        }
        demoState = state
        renderPresentation(state.presentation, null, null, state)
    }

    fun render(
        value: BlePresentation,
        chargeEstimate: MobileChargeEstimateStateDto? = null,
        vehicleNickname: String? = latestVehicleNickname,
    ) {
        demoState = null
        renderPresentation(value, chargeEstimate, vehicleNickname, null)
    }

    private fun renderPresentation(
        value: BlePresentation,
        chargeEstimate: MobileChargeEstimateStateDto?,
        vehicleNickname: String?,
        activeDemo: DemoDashboardState?,
    ) {
        if (activeDemo == null) {
            latestPresentation = value
            latestChargeEstimate = chargeEstimate
            latestVehicleNickname = vehicleNickname
        }
        val identity = value.session?.identity
        val connection = value.session?.connection
        val token = connection?.token
        active = connection?.transport?.let { it != MobileConnectionTransportStateDto.DISCONNECTED } == true

        val tracker: MobileRideCockpitTracker? = if (activeDemo != null || !active || token == null) {
            cancelStalenessRefresh()
            if (trackedAttemptToken != null) {
                cockpitTracker?.reset()
                trackedAttemptToken = null
                lastObservedSnapshot = null
                lastObservedAtMs = null
            }
            if (activeDemo != null) {
                closeTracker()
            }
            null
        } else {
            val activeTracker = if (detachedAfterAttach) cockpitTracker else requireTracker()
            if (trackedAttemptToken != token) {
                val previousPlatform = trackedAttemptToken?.platformIdentifier
                cancelStalenessRefresh()
                activeTracker?.reset()
                trackedAttemptToken = token
                lastObservedSnapshot = null
                lastObservedAtMs = null
                if (previousPlatform != null && previousPlatform != token.platformIdentifier) {
                    customPreferencesLoaded = false
                    lastDefaultVehicleKind = null
                }
            }
            activeTracker
        }

        val vehicleKind = identity?.vehicleKind
        if (!customPreferencesLoaded && vehicleKind != null && vehicleKind != lastDefaultVehicleKind) {
            lastDefaultVehicleKind = vehicleKind
            displayPreferences = mobileDefaultRideDisplayPreferences(vehicleKind)
        }

        val palette = activePalette()
        setBackgroundColor(palette.canvas)

        identityTitle = vehicleNickname?.trim()?.takeIf(String::isNotBlank)
            ?: identity?.model
            ?: token?.platformIdentifier?.let { id -> value.devices.firstOrNull { it.id == id }?.name }
            ?: if (identity?.protocol == MobileProtocolFamilyDto.VESC) context.getString(R.string.ride_vesc_default_title)
            else context.getString(R.string.find_pev)
        val readiness = connection?.readiness
        val snapshot = value.telemetry.takeIf { readiness == MobileConnectionReadinessDto.VERIFIED }
        classificationRequirement = identity?.classificationRequirement
        applicationDiscoveryFailed = when (identity?.vescApplicationQuery) {
            is MobileVescApplicationQueryStateDto.KnownUnsent,
            is MobileVescApplicationQueryStateDto.PartialUncertain,
            -> true
            is MobileVescApplicationQueryStateDto.AwaitingResponse,
            MobileVescApplicationQueryStateDto.NotRequested,
            is MobileVescApplicationQueryStateDto.Queued,
            MobileVescApplicationQueryStateDto.Resolved,
            is MobileVescApplicationQueryStateDto.ResponseExpired,
            null,
            -> false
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
        val telemetryFresh: Boolean
        val traceProjection: MobileHeadroomTraceProjectionDto
        val sessionPeaks: MobileRideSessionPeaksDto
        val isStaleTelemetry: Boolean
        val headroomStale: Boolean
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        if (activeDemo != null) {
            telemetryFresh = !activeDemo.inDropout
            traceProjection = activeDemo.traceProjection
            sessionPeaks = activeDemo.sessionPeaks
            isStaleTelemetry = activeDemo.inDropout
            headroomStale = activeDemo.inDropout || (displayKind != DisplayKind.UNKNOWN && traceProjection.isStale)
        } else {
            telemetryFresh = telemetrySampleIsFresh(
                snapshot?.atMs?.milliseconds,
                nowMs,
            )
            if (readiness == MobileConnectionReadinessDto.VERIFIED && snapshot != null && telemetryFresh && tracker != null) {
                val observedAt = snapshot.atMs?.milliseconds ?: nowMs
                if (snapshot != lastObservedSnapshot || observedAt != lastObservedAtMs) {
                    tracker.observeSnapshot(snapshot, observedAt)
                    lastObservedSnapshot = snapshot
                    lastObservedAtMs = observedAt
                }
            }
            traceProjection = tracker?.projectHeadroomTrace(
                nowMs,
                TELEMETRY_STALE_AFTER_MS,
                displayPreferences.alarmHeadroomPermille,
            ) ?: emptyTraceProjection(displayPreferences.alarmHeadroomPermille)
            sessionPeaks = tracker?.sessionPeaks() ?: EMPTY_SESSION_PEAKS
            isStaleTelemetry = snapshot != null && !telemetryFresh
            headroomStale = snapshot != null && (!telemetryFresh || traceProjection.isStale)
        }
        val liveTelemetryFresh = !isStaleTelemetry && telemetryFresh
        val headroomFresh = liveTelemetryFresh && !headroomStale
        val liveSnapshot = snapshot.takeIf { liveTelemetryFresh }
        val liveBms = value.bms.takeIf { readiness == MobileConnectionReadinessDto.VERIFIED && liveTelemetryFresh }
        val speedObservedAt = liveSnapshot?.speedObservedAtMs?.milliseconds
        val speedFresh = liveSnapshot?.speed != null &&
            (activeDemo != null || speedObservedAt == null || telemetrySampleIsFresh(speedObservedAt, nowMs))

        if (activeDemo == null && active && readiness == MobileConnectionReadinessDto.VERIFIED && liveSnapshot != null) {
            val expiringTimestamps = buildList {
                liveSnapshot.atMs?.milliseconds?.takeIf { telemetrySampleIsFresh(it, nowMs) }?.let(::add)
                if (speedFresh) {
                    speedObservedAt?.let(::add)
                }
                if (headroomFresh) {
                    liveSnapshot.pwmObservedAtMs?.milliseconds
                        ?.takeIf { telemetrySampleIsFresh(it, nowMs) }
                        ?.let(::add)
                }
            }
            val earliestObservedAt = expiringTimestamps.minOrNull()
                ?: liveSnapshot.atMs?.milliseconds
                ?: lastObservedAtMs
                ?: nowMs
            scheduleStalenessRefresh(earliestObservedAt, nowMs)
        } else {
            cancelStalenessRefresh()
        }

        val activeVescWarning = if (displayKind == DisplayKind.VESC && liveSnapshot != null) vescWarningTitle(liveSnapshot) else null
        warningStatus = activeVescWarning != null || isStaleTelemetry ||
            (activeDemo != null && !activeDemo.inDropout && activeDemo.frame.warningActive)

        statusText = when {
            activeDemo != null && isStaleTelemetry -> context.getString(R.string.ride_cockpit_telemetry_lost)
            activeDemo != null -> context.getString(R.string.demo_status_active)
            value.problem || readiness == MobileConnectionReadinessDto.FAILED -> context.getString(R.string.connection_failed)
            classificationRequirement == MobileVehicleClassificationRequirementDto.PENDING ->
                ui.label(if (applicationDiscoveryFailed) "device.type.discovery_failed" else "device.type.discovery_pending")
            classificationRequirement == MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED ->
                ui.label("device.type.choose")
            readiness == MobileConnectionReadinessDto.VERIFIED && isStaleTelemetry ->
                context.getString(R.string.ride_cockpit_telemetry_lost)
            readiness == MobileConnectionReadinessDto.VERIFIED && liveSnapshot != null -> when (displayKind) {
                DisplayKind.EUC, DisplayKind.STANDARD_VESC -> eucStatus(liveSnapshot.operatingState)
                DisplayKind.VESC -> vescStatus(liveSnapshot)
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
            liveSnapshot?.operatingState == RideOperatingState.CHARGING
        ) {
            when (chargeEstimate?.kind) {
                MobileChargeEstimateStateKindDto.FULL -> statusText = ui.label("charge.estimate.value.full")
                MobileChargeEstimateStateKindDto.BALANCING -> statusText = ui.label("charge.estimate.value.balancing")
                MobileChargeEstimateStateKindDto.AVAILABLE,
                MobileChargeEstimateStateKindDto.COLLECTING_SAMPLES,
                MobileChargeEstimateStateKindDto.STALE,
                MobileChargeEstimateStateKindDto.UNAVAILABLE,
                MobileChargeEstimateStateKindDto.FAILED,
                null,
                -> Unit
            }
        }

        val projection = snapshot?.let(::mobileRiderDashboardProjection)
        val metrics = projection?.dashboardMetrics.orEmpty()
        val battery = if (liveTelemetryFresh) {
            metrics.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.BatteryLevel>()
                .firstOrNull()?.reading
        } else null
        val voltage = if (liveTelemetryFresh) {
            metrics.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.PackVoltage>().firstOrNull()?.voltage
        } else null
        val power = if (liveTelemetryFresh) {
            metrics.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.Power>().firstOrNull()?.power
        } else null
        val thermal = if (liveTelemetryFresh) {
            metrics.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.Thermal>().firstOrNull()?.readback
        } else null

        val headroom = if (headroomFresh) {
            projection?.takeIf { displayKind == DisplayKind.EUC || displayKind == DisplayKind.VESC }
                ?.safetyMetrics.orEmpty()
                .filterIsInstance<MobileRiderSafetyMetricDescriptorDto.PwmHeadroom>()
                .firstOrNull()?.value
        } else null

        val speedQuantity = liveSnapshot?.speed?.takeIf { speedFresh }?.let { rideSpeedDisplay(it.value.value.toLong()) }
        val speed = speedQuantity?.text ?: ui.label("ride.hero.value.unavailable")
        val batteryText = battery?.let { (if (it.source == MobileValueSourceDto.ESTIMATED) "≈" else "") + it.value.value }
            ?: context.getString(R.string.unavailable)
        val unavailable = context.getString(R.string.unavailable)
        val voltageText = voltage?.let { format(it.value.toDouble() / 1000, 1) + " V" } ?: unavailable
        val powerText = power?.let { RideMetricFormatting.power(context, it.value) } ?: unavailable
        val thermalText = thermal?.maximum?.let { format(it.value.toDouble() / 1000, 0) + " °C" } ?: unavailable
        val headroomText = (headroom as? MobileRiderHeadroomValueDto.Available)?.let {
            "${ridePermillePercentLabel(it.permille.toLong()).text}%"
        } ?: unavailable
        val vescVoltageText = liveSnapshot?.voltage?.value?.value?.let { format(it.toDouble() / 1000, 1) + " V" } ?: unavailable
        val motorCurrentText = liveSnapshot?.motorCurrent?.value?.value?.let { format(it.toDouble() / 1000, 1) + " A" } ?: unavailable
        val boardAngleText = liveSnapshot?.pitch?.value?.value?.let { format(it.toDouble() / 1000, 1) + "°" } ?: unavailable
        val vescTemperatureText = liveSnapshot?.controllerTemperature?.value?.value?.let { format(it.toDouble() / 1000, 1) + " °C" } ?: unavailable
        val footpadText = liveSnapshot?.footpad?.let(::footpadText).orEmpty()

        val guidanceWarning = if (headroomFresh &&
            (displayKind == DisplayKind.EUC || displayKind == DisplayKind.VESC) &&
            projection?.accelerationGuidance == MobileRiderAccelerationGuidanceDto.REDUCE_ACCELERATION
        ) {
            ui.label("euc.warning.reduce_acceleration")
        } else null
        val demoWarning = if (activeDemo != null && !isStaleTelemetry && activeDemo.frame.warningActive) {
            val raw = activeDemo.frame.warningMessage?.takeIf(String::isNotBlank)
            if (raw == null || raw == "Reduce acceleration") ui.label("euc.warning.reduce_acceleration") else raw
        } else null
        val staleWarning = if (isStaleTelemetry) context.getString(R.string.ride_cockpit_telemetry_lost) else null
        val bannerWarning = staleWarning ?: activeVescWarning ?: guidanceWarning ?: demoWarning

        details = buildList {
            add(RideDetailReading(context.getString(R.string.speed), "$speed ${RideMetricFormatting.speedUnit(context)}"))
            if (liveTelemetryFresh && (displayKind == DisplayKind.EUC || displayKind == DisplayKind.VESC)) {
                add(RideDetailReading(context.getString(R.string.pwm_headroom), headroomText))
            }
            if (displayKind == DisplayKind.VESC) {
                add(RideDetailReading(ui.label("vesc.metric.battery_voltage"), vescVoltageText))
                add(RideDetailReading(ui.label("vesc.metric.motor_current"), motorCurrentText))
                add(RideDetailReading(ui.label("vesc.metric.board_angle"), boardAngleText))
                add(RideDetailReading(ui.label("vesc.metric.controller"), vescTemperatureText))
                if (footpadText.isNotEmpty()) add(RideDetailReading(ui.label("footpad.title"), footpadText))
            }
            if (displayKind == DisplayKind.STANDARD_VESC) {
                add(RideDetailReading(ui.label("vesc.metric.pack_voltage"), vescVoltageText))
                add(
                    RideDetailReading(
                        ui.label("vesc.metric.battery_current"),
                        liveSnapshot?.batteryCurrent?.value?.let { TelemetryValueFormatting.current(context, it) } ?: unavailable,
                    ),
                )
                add(RideDetailReading(ui.label("vesc.metric.motor_current"), motorCurrentText))
                add(RideDetailReading(ui.label("vesc.metric.controller_temperature"), vescTemperatureText))
                add(
                    RideDetailReading(
                        ui.label("vesc.metric.motor_temperature"),
                        liveSnapshot?.motorTemperature?.value?.value?.let { format(it.toDouble() / 1000, 1) + " °C" } ?: unavailable,
                    ),
                )
                add(RideDetailReading(ui.label("vesc.metric.trip"), recordingTripText()))
                add(RideDetailReading(ui.label("vesc.metric.ride_time"), recordingDurationText()))
            }
            if (showsBoardDistances()) {
                add(RideDetailReading(ui.label("vesc.metric.trip"), boardDistanceText(liveSnapshot?.tripDistance)))
                add(RideDetailReading(ui.label("ride.metric.odometer"), boardDistanceText(liveSnapshot?.distance)))
            } else if (liveSnapshot?.distance != null) {
                add(RideDetailReading(ui.label("ride.metric.odometer"), boardDistanceText(liveSnapshot.distance)))
            }
            metrics.forEach { metric ->
                when (metric) {
                    is MobileRiderDashboardMetricDescriptorDto.BatteryLevel ->
                        add(RideDetailReading(context.getString(R.string.battery), if (battery != null) "$batteryText%" else unavailable))
                    is MobileRiderDashboardMetricDescriptorDto.ChargeEstimate -> {
                        val estimate = chargeEstimate.takeIf { liveTelemetryFresh }
                        val hasDuration = estimate?.kind == MobileChargeEstimateStateKindDto.AVAILABLE ||
                            estimate?.kind == MobileChargeEstimateStateKindDto.COLLECTING_SAMPLES
                        val label = ui.label(if (hasDuration) "ride.metric.charge" else "euc.status.charging")
                        val estimateVal = if (!liveTelemetryFresh) {
                            unavailable
                        } else {
                            estimate?.let(::chargeEstimateDisplayValue) ?: ui.label("euc.status.charging")
                        }
                        val detail = if (!liveTelemetryFresh) "" else estimate?.let(::chargeEstimateDisplayDetail).orEmpty()
                        add(RideDetailReading(label, if (detail.isEmpty()) estimateVal else "$estimateVal · $detail"))
                    }
                    is MobileRiderDashboardMetricDescriptorDto.PackVoltage ->
                        if (displayKind != DisplayKind.STANDARD_VESC) add(RideDetailReading(context.getString(R.string.voltage), voltageText))
                    is MobileRiderDashboardMetricDescriptorDto.Power ->
                        if (displayKind != DisplayKind.STANDARD_VESC) add(RideDetailReading(context.getString(R.string.power), powerText))
                    is MobileRiderDashboardMetricDescriptorDto.Thermal ->
                        if (displayKind != DisplayKind.STANDARD_VESC) add(RideDetailReading(context.getString(R.string.temperature), thermalText))
                    is MobileRiderDashboardMetricDescriptorDto.LimpHomeRange -> Unit
                }
            }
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

        updateSurface(
            palette = palette,
            snapshot = liveSnapshot,
            bms = liveBms,
            speed = speed,
            telemetryFresh = liveTelemetryFresh,
            headroomFresh = headroomFresh,
            traceProjection = traceProjection,
            sessionPeaks = sessionPeaks,
            headroom = headroom,
            headroomText = headroomText,
            batteryText = batteryText,
            voltageText = voltageText,
            powerText = powerText,
            thermalText = thermalText,
            batteryReading = battery,
            vescVoltage = vescVoltageText,
            motorCurrent = motorCurrentText,
            boardAngle = boardAngleText,
            vescTemperature = vescTemperatureText,
            footpad = footpadText,
            bannerWarning = bannerWarning,
            thermalReadback = thermal,
        )

        if (displayKind == DisplayKind.STANDARD_VESC) {
            energyLabelView?.text = if (battery == null) ui.label("vesc.metric.pack_voltage") else context.getString(R.string.battery)
            setQuantity("energy", if (battery == null) vescVoltageText else "$batteryText %", palette)
            tuneView?.text = if (!speedFresh) ui.label("vesc.drivetrain.set") else context.getString(R.string.tune)
            updateRecordingReadings()
        }
        if (showsBoardDistances()) {
            setBoardDistance("board_trip", liveSnapshot?.tripDistance)
            setBoardDistance("odometer", liveSnapshot?.distance)
        }
        refreshOpenDetailsDialog()
    }

    /** Present the connected vehicle's Rust recording. Another open ride stays off these instruments. */
    fun renderRecording(value: MobileRideMapCoreSnapshotDto?) {
        recordingSnapshot = value
        if (demoState != null) return
        updateRecordingReadings()
        if (displayKind == DisplayKind.STANDARD_VESC) {
            details = details.map { reading ->
                when (reading.label) {
                    ui.label("vesc.metric.trip") -> reading.copy(value = recordingTripText())
                    ui.label("vesc.metric.ride_time") -> reading.copy(value = recordingDurationText())
                    else -> reading
                }
            }
            refreshOpenDetailsDialog()
        }
        sessionStripView?.let { strip ->
            if (strip.visibility == VISIBLE) {
                val peaks = cockpitTracker?.sessionPeaks() ?: EMPTY_SESSION_PEAKS
                strip.update(activePalette(), recordingTripText(), peaks, RideMetricFormatting.speedUnit(context))
            }
        }
        val current = latestPresentation
        if (current != null && tileDeckView != null) {
            val readiness = current.session?.connection?.readiness
            val rawSnapshot = current.telemetry.takeIf { readiness == MobileConnectionReadinessDto.VERIFIED }
            val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
            val liveFresh = rawSnapshot != null && telemetrySampleIsFresh(rawSnapshot.atMs?.milliseconds, nowMs)
            val snapshot = rawSnapshot.takeIf { liveFresh }
            val thermal = snapshot?.let(::mobileRiderDashboardProjection)?.dashboardMetrics
                ?.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.Thermal>()?.firstOrNull()?.readback
            val bms = current.bms.takeIf { readiness == MobileConnectionReadinessDto.VERIFIED && liveFresh }
            tileDeckView?.update(
                palette = activePalette(),
                tiles = displayPreferences.tiles,
                standardVesc = displayKind == DisplayKind.STANDARD_VESC,
                boardDistances = showsBoardDistances(),
            ) { tile -> formatTileValue(tile, snapshot, bms, thermal) }
        }
    }

    private fun recordingForThisVehicle(): MobileRideMapCoreSnapshotDto? {
        val connected = latestPresentation?.session?.connection?.token?.platformIdentifier ?: return null
        val snapshot = recordingSnapshot ?: return null
        return snapshot.takeIf { recordingMatchesConnectedVehicle(it.associatedVehicle, connected) }
    }

    private fun recordingTripText(): String {
        val activeDemo = demoState
        if (activeDemo != null) {
            if (activeDemo.inDropout) return context.getString(R.string.unavailable)
            return RideMetricFormatting.distance(context, activeDemo.frame.tripDistanceMm.toDouble() / 1_000.0)
        }
        val snapshot = recordingForThisVehicle()
        val statistics = snapshot?.liveActivityStatistics
        return if (snapshot != null && snapshot.summary.pointCount > 0UL && statistics != null) {
            RideMetricFormatting.distance(context, statistics.distanceMillimetres.toDouble() / 1000)
        } else {
            context.getString(R.string.unavailable)
        }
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
        if (demoState != null) return
        updatePhoneSpeed()
        val current = latestPresentation ?: return
        val readiness = current.session?.connection?.readiness
        val rawSnapshot = current.telemetry.takeIf { readiness == MobileConnectionReadinessDto.VERIFIED }
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val telemetryFresh = telemetrySampleIsFresh(rawSnapshot?.atMs?.milliseconds, nowMs)
        val liveFresh = rawSnapshot != null && telemetryFresh
        if (rawSnapshot != null && !liveFresh) {
            render(current, latestChargeEstimate)
            return
        }
        val snapshot = rawSnapshot.takeIf { liveFresh }
        val thermal = snapshot?.let(::mobileRiderDashboardProjection)?.dashboardMetrics
            ?.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.Thermal>()?.firstOrNull()?.readback
        val bms = current.bms.takeIf { readiness == MobileConnectionReadinessDto.VERIFIED && liveFresh }
        tileDeckView?.update(
            palette = activePalette(),
            tiles = displayPreferences.tiles,
            standardVesc = displayKind == DisplayKind.STANDARD_VESC,
            boardDistances = showsBoardDistances(),
        ) { tile -> formatTileValue(tile, snapshot, bms, thermal) }
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        detachedAfterAttach = false
        if (demoState != null) return
        val current = latestPresentation ?: return
        if (cockpitTracker == null) {
            render(current, latestChargeEstimate)
            return
        }
        if (active && lastObservedAtMs != null) {
            val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
            val snapshot = current.telemetry.takeIf {
                current.session?.connection?.readiness == MobileConnectionReadinessDto.VERIFIED
            }
            val atMs = snapshot?.atMs?.milliseconds ?: lastObservedAtMs
            val speedObservedAt = snapshot?.speedObservedAtMs?.milliseconds
            val pwmObservedAt = snapshot?.pwmObservedAtMs?.milliseconds
            val anyExpired = (atMs != null && !telemetrySampleIsFresh(atMs, nowMs)) ||
                (speedObservedAt != null && !telemetrySampleIsFresh(speedObservedAt, nowMs)) ||
                (pwmObservedAt != null && !telemetrySampleIsFresh(pwmObservedAt, nowMs))
            if (anyExpired) {
                render(current, latestChargeEstimate)
            } else {
                val earliest = listOfNotNull(atMs, speedObservedAt, pwmObservedAt)
                    .filter { telemetrySampleIsFresh(it, nowMs) }
                    .minOrNull()
                if (earliest != null) {
                    scheduleStalenessRefresh(earliest, nowMs)
                }
            }
        }
    }

    override fun onDetachedFromWindow() {
        detachedAfterAttach = true
        loadingPreferencesTarget = null
        loadingPreferencesGeneration += 1
        cancelStalenessRefresh()
        detailsDialog?.dismiss()
        detailsDialog = null
        closeTracker()
        super.onDetachedFromWindow()
    }

    private fun cancelStalenessRefresh() {
        stalenessHandler.removeCallbacks(stalenessRefreshRunnable)
    }

    private fun scheduleStalenessRefresh(observedAtMs: ULong, nowMs: ULong) {
        cancelStalenessRefresh()
        val staleAtMs = observedAtMs + TELEMETRY_STALE_AFTER_MS + 1UL
        val delayMs = if (staleAtMs > nowMs) (staleAtMs - nowMs).toLong() else 1L
        stalenessHandler.postDelayed(stalenessRefreshRunnable, delayMs)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        geometryWidth = w
        geometryHeight = h
        if (w <= 0 || h <= 0) return
        val currentKey = surfaceKey
        val presentation = latestPresentation ?: return
        val showInstruments = currentKey?.showInstruments ?: false
        val landscape = w > h
        if (surfaceKey(showInstruments, landscape) == currentKey) {
            if (w != oldw) {
                val contentWidth = resolvedContentWidthPx()
                val factor = if (landscape) 0.29f else 0.62f
                speedView?.maxWidth = (contentWidth * factor).roundToInt().coerceAtLeast(ui.dp(100))
            }
            return
        }
        val activeDemo = demoState
        if (activeDemo != null) renderDemo(activeDemo)
        else render(presentation, latestChargeEstimate)
        val childWidth = (w - paddingLeft - paddingRight).coerceAtLeast(0)
        val childHeight = (h - paddingTop - paddingBottom).coerceAtLeast(0)
        val widthSpec = MeasureSpec.makeMeasureSpec(childWidth, MeasureSpec.EXACTLY)
        val heightSpec = MeasureSpec.makeMeasureSpec(childHeight, MeasureSpec.EXACTLY)
        for (i in 0 until childCount) {
            val child = getChildAt(i)
            child.measure(widthSpec, heightSpec)
            child.layout(paddingLeft, paddingTop, paddingLeft + childWidth, paddingTop + childHeight)
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        val activeDemo = demoState
        if (activeDemo != null) renderDemo(activeDemo)
        else latestPresentation?.let { render(it, latestChargeEstimate) }
    }

    private fun surfaceKey(showInstruments: Boolean, landscape: Boolean): SurfaceKey {
        val fontScaleClass = when {
            resources.configuration.fontScale >= 1.5f -> FontScaleClass.LARGE
            resources.configuration.fontScale >= 1.2f -> FontScaleClass.SCALED
            else -> FontScaleClass.STANDARD
        }
        return SurfaceKey(
            displayKind = displayKind,
            showInstruments = showInstruments,
            landscape = landscape,
            fontScaleClass = fontScaleClass,
            classificationRequirement = classificationRequirement,
            applicationDiscoveryFailed = applicationDiscoveryFailed,
            boardDistances = showsBoardDistances(),
            isDemo = demoState != null,
        )
    }

    private fun resolvedContentWidthPx(): Int {
        val effectiveWidth = if (geometryWidth > 0) geometryWidth else resources.displayMetrics.widthPixels
        return (effectiveWidth - ui.dp(36)).coerceAtLeast(ui.dp(160))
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
            MobileVescRideOperatingModeDto.NORMAL,
            MobileVescRideOperatingModeDto.UNKNOWN,
            null,
            -> Unit
        }
        return when (snapshot.operatingState) {
            RideOperatingState.PARKED -> ui.label("vesc.debug.state.parked")
            RideOperatingState.STANDING -> ui.label("vesc.debug.state.standing")
            RideOperatingState.RIDING -> ui.label("vesc.debug.state.riding")
            RideOperatingState.CHARGING -> ui.label("vesc.debug.state.charging")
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
            MobileVescRideStopReasonDto.NONE,
            null,
            -> null
        }
        MobileVescRideWarningDto.UNKNOWN,
        null,
        -> null
    }

    private fun footpadText(footpad: MobileFootpadTelemetryDto): String = TelemetryValueFormatting.footpad(ui, footpad)

    private fun createSurface(showInstruments: Boolean, landscape: Boolean) {
        removeAllViews()
        readingValues.clear()
        headingPillView = null
        headingView = null
        headingDot = null
        statusPillView = null
        statusDot = null
        statusView = null
        heroWellView = null
        heroTopPlateView = null
        heroSpeedRowView = null
        heroHeadroomSummaryView = null
        heroHeadroomCaptionView = null
        heroHeadroomPercentView = null
        heroHeadroomLabel = ""
        headroomCockpitView = null
        batteryBarView = null
        footpadCockpitView = null
        sessionStripView = null
        tileDeckView = null
        accessibleHeadroomBar = null
        accessibleFootpadView = null
        warningBanner = null
        energyLabelView = null
        energyCardView = null
        tuneView = null
        tripLabelView = null
        rideTimeLabelView = null
        primaryDividerTop = null
        speedView = null
        speedUnitView = null
        gpsSpeedView = null
        emptyStatusView = null
        demoBannerView = null
        demoBannerBadgeView = null
        demoBannerMessageView = null
        demoDropoutButton = null
        demoExitButton = null

        val palette = activePalette()
        val isDemo = demoState != null
        val root = ui.column().apply { setPadding(ui.dp(16), ui.dp(4), ui.dp(16), ui.dp(10)) }
        addView(root, LayoutParams(-1, -1))

        val header = ui.row().apply { gravity = Gravity.CENTER_VERTICAL }
        val leftPill = ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ui.dp(10), ui.dp(5), ui.dp(11), ui.dp(5))
            background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 999f)
        }.also { headingPillView = it }
        headingDot = View(context).apply {
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(palette.safe)
            }
        }
        headingView = ui.text(identityTitle, 12.5f, true, palette.ink).apply {
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
            contentDescription = identityTitle
        }
        leftPill.addView(checkNotNull(headingDot), LinearLayout.LayoutParams(ui.dp(7), ui.dp(7)).apply { marginEnd = ui.dp(6) })
        leftPill.addView(headingView, LinearLayout.LayoutParams(-2, -2))

        val statusPill = ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ui.dp(9), ui.dp(4), ui.dp(9), ui.dp(4))
            background = cockpitCardDrawable(
                context,
                cockpitColorWithAlpha(palette.safe, 0.14f),
                cockpitColorWithAlpha(palette.safe, 0.34f),
                radiusDp = 999f,
            )
        }.also { statusPillView = it }
        statusDot = View(context).apply {
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(palette.safe)
            }
        }
        statusView = ui.text(statusText, 11f, true, palette.safe).apply {
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        statusPill.addView(statusDot, LinearLayout.LayoutParams(ui.dp(6), ui.dp(6)).apply { marginEnd = ui.dp(5) })
        statusPill.addView(statusView, LinearLayout.LayoutParams(-2, -2))

        val leftContainer = FrameLayout(context)
        leftContainer.addView(
            leftPill,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.START or Gravity.CENTER_VERTICAL),
        )
        header.addView(leftContainer, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(8) })
        header.addView(statusPill, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ui.dp(4) })

        if (onOpenDisplaySettings != null && showInstruments && !isDemo) {
            customizeView = ImageView(context).apply {
                setImageDrawable(CutoutIcon(CutoutSymbol.SETTINGS, palette.ink))
                setPadding(ui.dp(12), ui.dp(12), ui.dp(12), ui.dp(12))
                background = headerIconBackground(palette)
                contentDescription = context.getString(R.string.ride_display_customize)
                tag = "ride.customize-display"
                isClickable = true
                isFocusable = true
                accessibilityDelegate = object : AccessibilityDelegate() {
                    override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                        super.onInitializeAccessibilityNodeInfo(host, info)
                        info.className = Button::class.java.name
                    }
                }
                setOnClickListener { onOpenDisplaySettings.invoke() }
            }.also { header.addView(it, LinearLayout.LayoutParams(ui.dp(44), ui.dp(44))) }
        } else {
            customizeView = null
        }

        val close = TextView(context).apply {
            text = "×"
            textSize = 18f
            gravity = Gravity.CENTER
            setTextColor(palette.ink)
            background = headerIconBackground(palette)
            contentDescription = context.getString(
                when {
                    isDemo -> R.string.demo_exit_button
                    active -> R.string.disconnect
                    else -> R.string.choose_device
                },
            )
            tag = "dashboard.disconnect"
            isClickable = true
            isFocusable = true
            accessibilityDelegate = object : AccessibilityDelegate() {
                override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                    super.onInitializeAccessibilityNodeInfo(host, info)
                    info.className = Button::class.java.name
                }
            }
            setOnClickListener {
                val activeDemo = demoState
                when {
                    activeDemo != null -> activeDemo.onExitDemo()
                    active -> onDisconnect()
                    else -> onChooseDevice()
                }
            }
        }
        closeView = close
        header.addView(close, LinearLayout.LayoutParams(ui.dp(44), ui.dp(44)))
        root.addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(44)))

        if (isDemo) {
            val banner = buildDemoBanner(palette).also { demoBannerView = it }
            root.addView(banner, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(6) })
        }

        if (classificationRequirement == MobileVehicleClassificationRequirementDto.PENDING) {
            val discovery = ui.column().apply {
                gravity = Gravity.CENTER
                tag = "device.type.application-check"
            }
            if (!applicationDiscoveryFailed) discovery.addView(ProgressBar(context))
            emptyStatusView = ui.text(statusText, 20f, true, palette.ink).apply {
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
            choice.addView(ui.text(ui.label("device.type.choose.explanation"), 18f, color = palette.muted).apply {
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
            empty.addView(ui.icon(CutoutSymbol.RIDE, palette.muted, 40))
            empty.addView(ui.space(12))
            emptyStatusView = ui.text(statusText, 20f, true, palette.ink).also { empty.addView(it) }
            empty.addView(ui.space(18))
            empty.addView(ui.action(context.getString(R.string.choose_device), true, onChooseDevice))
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
            warningBanner = CockpitWarningBanner(context).also {
                readings.addView(it, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(10) })
            }
            scroll.addView(readings, FrameLayout.LayoutParams(-1, -2))
            root.addView(scroll, LinearLayout.LayoutParams(-1, 0, 1f))
            createAccessibleReadings(readings)
            if (isDemo) {
                root.addView(buildDemoControlsBar(palette), LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) })
            }
            return
        }

        warningBanner = CockpitWarningBanner(context).also {
            root.addView(it, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(6) })
        }

        when (displayKind) {
            DisplayKind.EUC -> createEuc(root, landscape)
            DisplayKind.STANDARD_VESC -> createStandardVesc(root, landscape)
            DisplayKind.VESC -> createVesc(root, landscape)
            DisplayKind.UNKNOWN -> createUnknown(root, landscape)
        }
        if (isDemo) {
            root.addView(buildDemoControlsBar(palette), LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) })
        }
    }

    private fun buildDemoBanner(palette: RideCockpitPalette): LinearLayout {
        val banner = ui.row().apply {
            tag = "demo_mode_banner"
            setPadding(ui.dp(10), ui.dp(6), ui.dp(10), ui.dp(6))
            accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
            contentDescription = "${context.getString(R.string.demo_banner_badge)}: ${context.getString(R.string.demo_banner_message)}"
        }
        val badge = ui.text(context.getString(R.string.demo_banner_badge), 11.5f, true).apply {
            setPadding(ui.dp(8), ui.dp(3), ui.dp(8), ui.dp(3))
        }.also { demoBannerBadgeView = it }
        val msg = ui.text(context.getString(R.string.demo_banner_message), 12.5f, true).apply {
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }.also { demoBannerMessageView = it }
        banner.addView(badge, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = ui.dp(8) })
        banner.addView(msg, LinearLayout.LayoutParams(0, -2, 1f))
        styleDemoBanner(palette)
        return banner
    }

    private fun styleDemoBanner(palette: RideCockpitPalette) {
        demoBannerView?.background = cockpitCardDrawable(context, palette.card, palette.caution, radiusDp = 12f, strokeDp = 1.5f)
        demoBannerBadgeView?.apply {
            background = cockpitCardDrawable(context, palette.caution, palette.caution, radiusDp = 6f, strokeDp = 0f)
            setTextColor(cockpitContrastInk(palette.caution))
        }
        demoBannerMessageView?.setTextColor(palette.ink)
        demoDropoutButton?.apply {
            setTextColor(palette.ink)
            background = RippleDrawable(
                ColorStateList.valueOf(if (palette.dark) 0x33FFFFFF else 0x22000000),
                cockpitCardDrawable(context, palette.card, palette.caution, radiusDp = 14f, strokeDp = 1.5f),
                null,
            )
        }
        demoExitButton?.apply {
            setTextColor(palette.ink)
            background = RippleDrawable(
                ColorStateList.valueOf(if (palette.dark) 0x33FFFFFF else 0x22000000),
                cockpitCardDrawable(context, palette.card, palette.alert, radiusDp = 14f, strokeDp = 1.5f),
                null,
            )
        }
    }

    private fun buildDemoControlsBar(palette: RideCockpitPalette): LinearLayout {
        val stacked = resources.configuration.fontScale >= 1.4f
        val bar = LinearLayout(context).apply {
            tag = "demo_controls_bar"
            orientation = if (stacked) LinearLayout.VERTICAL else LinearLayout.HORIZONTAL
        }
        val dropoutBtn = ui.gloveButton(
            title = context.getString(R.string.demo_trigger_dropout),
            fill = palette.card,
            textColor = palette.ink,
            borderColor = palette.caution,
            borderWidthDp = 1.5f,
            minHeightDp = 56,
        ) {
            demoState?.onTriggerDropout?.invoke()
        }.apply {
            tag = "demo_trigger_dropout"
            contentDescription = context.getString(R.string.demo_trigger_dropout)
        }.also { demoDropoutButton = it }

        val exitBtn = ui.gloveButton(
            title = context.getString(R.string.demo_exit_button),
            fill = palette.card,
            textColor = palette.ink,
            borderColor = palette.alert,
            borderWidthDp = 1.5f,
            minHeightDp = 56,
        ) {
            demoState?.onExitDemo?.invoke()
        }.apply {
            tag = "demo_exit_button"
            contentDescription = context.getString(R.string.demo_exit_button)
        }.also { demoExitButton = it }

        val firstParams = if (stacked) LinearLayout.LayoutParams(-1, -2) else LinearLayout.LayoutParams(0, -2, 1f)
        val secondParams = if (stacked) {
            LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) }
        } else {
            LinearLayout.LayoutParams(0, -2, 1f).apply { marginStart = ui.dp(10) }
        }
        bar.addView(dropoutBtn, firstParams)
        bar.addView(exitBtn, secondParams)
        return bar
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
                accessibleFootpadView = ui.text("", 16f, true, ui.muted).apply {
                    maxLines = 2
                    contentDescription = ui.label("footpad.title")
                    tag = "vesc.ride.footpad"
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
        accessibleHeadroomBar = AccessibleHeadroomBar(ui).apply {
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        }.also { cell.addView(it, LinearLayout.LayoutParams(-1, ui.dp(16))) }
        parent.addView(cell, LinearLayout.LayoutParams(-1, -2))
    }

    private fun buildIntegratedHeroWell(
        palette: RideCockpitPalette,
        cockpit: HeadroomCockpitView,
        headroomCaption: String,
        speedPointSize: Int,
        maxTextWidthPx: Int,
        footpad: CockpitFootpadView? = null,
    ): LinearLayout {
        heroHeadroomLabel = headroomCaption
        val heroWell = ui.column().apply {
            setPadding(ui.dp(13), ui.dp(10), ui.dp(13), ui.dp(11))
            background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 20f)
        }.also { heroWellView = it }

        val topRow = ui.row().apply {
            gravity = Gravity.BOTTOM
        }.also { heroTopPlateView = it }
        val trendFirst = displayPreferences.faceStyle == MobileRideFaceStyleDto.TRAIL_MAP

        val speedRow = speedReading(
            maxTextWidthPx = maxTextWidthPx,
            maxPointSizeSp = speedPointSize,
            withGps = true,
            alignStart = !trendFirst,
        ).apply {
            tag = "ride.hero.speed.row"
            if (trendFirst) gravity = Gravity.END or Gravity.BOTTOM
        }.also { heroSpeedRowView = it }

        val rightStats = ui.column().apply {
            gravity = if (trendFirst) Gravity.START else Gravity.END
            tag = "ride.hero.headroom.summary"
        }.also { heroHeadroomSummaryView = it }
        val caption = ui.text(headroomCaption, 10.5f, true, palette.muted).apply {
            maxLines = 1
            gravity = if (trendFirst) Gravity.START else Gravity.END
        }.also { heroHeadroomCaptionView = it }
        val pct = ui.text(context.getString(R.string.unavailable), 27f, true, palette.safe).apply {
            maxLines = 1
            gravity = if (trendFirst) Gravity.START else Gravity.END
            fontFeatureSettings = "tnum"
        }.also { heroHeadroomPercentView = it }
        rightStats.addView(caption, LinearLayout.LayoutParams(-2, -2))
        rightStats.addView(pct, LinearLayout.LayoutParams(-2, -2))
        if (trendFirst) {
            topRow.addView(rightStats, LinearLayout.LayoutParams(-2, -2))
            topRow.addView(speedRow, LinearLayout.LayoutParams(0, -2, 1f))
        } else {
            topRow.addView(speedRow, LinearLayout.LayoutParams(0, -2, 1f))
            topRow.addView(rightStats, LinearLayout.LayoutParams(-2, -2))
        }

        heroWell.addView(topRow, LinearLayout.LayoutParams(-1, -2))
        cockpit.setIntegratedInHero(true)
        heroWell.addView(cockpit, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
        if (footpad != null) {
            heroWell.addView(footpad, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
        }
        return heroWell
    }

    private fun createEuc(root: LinearLayout, landscape: Boolean) {
        val palette = activePalette()
        val contentWidth = resolvedContentWidthPx()
        val cockpit = HeadroomCockpitView(context).apply {
            tag = "euc.ride.headroom"
            contentDescription = context.getString(R.string.pwm_headroom)
        }.also { headroomCockpitView = it }
        val batteryBar = CockpitBatteryBarView(context, ::showDetails).also { batteryBarView = it }
        val sessionStrip = CockpitSessionStripView(context).also { sessionStripView = it }
        val tileDeck = CockpitTileDeckView(context).also { tileDeckView = it }

        if (landscape) {
            val row = ui.row().apply { gravity = Gravity.TOP }
            val slotWidthPx = (contentWidth * 0.44f).roundToInt()
            val heroWell = buildIntegratedHeroWell(
                palette = palette,
                cockpit = cockpit,
                headroomCaption = context.getString(R.string.pwm_headroom),
                speedPointSize = 46,
                maxTextWidthPx = (slotWidthPx * 0.65f).roundToInt(),
            )
            row.addView(heroWell, LinearLayout.LayoutParams(0, -2, 1f).apply { marginEnd = ui.dp(10) })

            val rightCol = ui.column()
            rightCol.addView(batteryBar, LinearLayout.LayoutParams(-1, -2))
            rightCol.addView(tileDeck, LinearLayout.LayoutParams(-1, 0, 1f).apply { topMargin = ui.dp(6) })
            rightCol.addView(sessionStrip, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
            row.addView(rightCol, LinearLayout.LayoutParams(0, -1, 1.15f))
            root.addView(row, LinearLayout.LayoutParams(-1, 0, 1f))
        } else {
            val heroWell = buildIntegratedHeroWell(
                palette = palette,
                cockpit = cockpit,
                headroomCaption = context.getString(R.string.pwm_headroom),
                speedPointSize = 56,
                maxTextWidthPx = (contentWidth * 0.62f).roundToInt(),
            )
            root.addView(heroWell, LinearLayout.LayoutParams(-1, -2))
            root.addView(batteryBar, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
            root.addView(tileDeck, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
            root.addView(sessionStrip, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
        }
    }

    private fun createVesc(root: LinearLayout, landscape: Boolean) {
        val palette = activePalette()
        val contentWidth = resolvedContentWidthPx()
        val cockpit = HeadroomCockpitView(context).apply {
            tag = "euc.ride.headroom"
            contentDescription = ui.label("vesc.duty_headroom.label")
        }.also { headroomCockpitView = it }
        val batteryBar = CockpitBatteryBarView(context, ::showDetails).also { batteryBarView = it }
        val footpad = CockpitFootpadView(context).also { footpadCockpitView = it }
        val sessionStrip = CockpitSessionStripView(context).also { sessionStripView = it }
        val tileDeck = CockpitTileDeckView(context).also { tileDeckView = it }

        if (landscape) {
            val row = ui.row().apply { gravity = Gravity.TOP }
            val slotWidthPx = (contentWidth * 0.44f).roundToInt()
            val heroWell = buildIntegratedHeroWell(
                palette = palette,
                cockpit = cockpit,
                headroomCaption = ui.label("vesc.duty_headroom.label"),
                speedPointSize = 46,
                maxTextWidthPx = (slotWidthPx * 0.65f).roundToInt(),
                footpad = footpad,
            )
            row.addView(heroWell, LinearLayout.LayoutParams(0, -2, 1f).apply { marginEnd = ui.dp(10) })

            val rightCol = ui.column()
            rightCol.addView(batteryBar, LinearLayout.LayoutParams(-1, -2))
            rightCol.addView(tileDeck, LinearLayout.LayoutParams(-1, 0, 1f).apply { topMargin = ui.dp(6) })
            rightCol.addView(sessionStrip, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
            row.addView(rightCol, LinearLayout.LayoutParams(0, -1, 1.15f))
            root.addView(row, LinearLayout.LayoutParams(-1, 0, 1f))
        } else {
            val heroWell = buildIntegratedHeroWell(
                palette = palette,
                cockpit = cockpit,
                headroomCaption = ui.label("vesc.duty_headroom.label"),
                speedPointSize = 56,
                maxTextWidthPx = (contentWidth * 0.62f).roundToInt(),
                footpad = footpad,
            )
            root.addView(heroWell, LinearLayout.LayoutParams(-1, -2))
            root.addView(batteryBar, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
            root.addView(tileDeck, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
            root.addView(sessionStrip, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
        }
    }

    /** Preserves the standard-VESC speed/energy/trip/time structure with cockpit palettes and tile deck. */
    private fun createStandardVesc(root: LinearLayout, landscape: Boolean) {
        val contentWidth = resolvedContentWidthPx()
        val primary = if (landscape) ui.row() else ui.column()
        primary.gravity = Gravity.CENTER
        val speed = ui.column().apply { gravity = Gravity.CENTER }
        val speedWidth = if (landscape) contentWidth / 2 else contentWidth
        val speedPointSize = minOf(128f, speedWidth / resources.displayMetrics.density * 0.36f)
            .toInt().coerceAtLeast(28)
        speed.addView(speedReading(maxTextWidthPx = speedWidth - ui.dp(48), maxPointSizeSp = speedPointSize))
        addTuneAction(speed)
        primary.addView(speed, LinearLayout.LayoutParams(if (landscape) 0 else -1, if (landscape) -1 else 0, 1f))
        val energy = ui.column().apply { gravity = Gravity.CENTER }
        addStandardEnergy(energy)
        primary.addView(energy, LinearLayout.LayoutParams(if (landscape) 0 else -1, if (landscape) -1 else 0, 1f))
        root.addView(primary, LinearLayout.LayoutParams(-1, 0, 1f))

        primaryDividerTop = ui.divider().also { root.addView(it) }
        root.addView(ui.row().apply {
            setPadding(0, ui.dp(8), 0, ui.dp(8))
            tripLabelView = addInstrument(this, "trip", ui.label("vesc.metric.trip"), "—", "", 28f, 1f)
            rideTimeLabelView = addInstrument(this, "ride_time", ui.label("vesc.metric.ride_time"), "—", "", 28f, 1f, Gravity.END)
        }, LinearLayout.LayoutParams(-1, -2))

        sessionStripView = CockpitSessionStripView(context).also {
            // Keep the live ride summary as the last content row, directly above
            // MainActivity's compact music player and navigation dock.
            it.visibility = if (displayPreferences.showSessionStrip) VISIBLE else GONE
        }
        tileDeckView = CockpitTileDeckView(context).also {
            root.addView(it, LinearLayout.LayoutParams(-1, -2))
        }
        root.addView(checkNotNull(sessionStripView), LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
    }

    private fun createUnknown(root: LinearLayout, landscape: Boolean) {
        val contentWidth = resolvedContentWidthPx()
        val batteryBar = CockpitBatteryBarView(context, ::showDetails).also { batteryBarView = it }
        val sessionStrip = CockpitSessionStripView(context).also { sessionStripView = it }
        val tileDeck = CockpitTileDeckView(context).also { tileDeckView = it }

        if (landscape) {
            val row = ui.row().apply { gravity = Gravity.CENTER }
            val speedPointSize = minOf(128f, contentWidth / resources.displayMetrics.density * 0.25f).toInt().coerceAtLeast(28)
            row.addView(
                speedReading(maxTextWidthPx = contentWidth / 2 - ui.dp(32), maxPointSizeSp = speedPointSize, withGps = true),
                LinearLayout.LayoutParams(0, -1, 1f).apply { marginEnd = ui.dp(10) },
            )
            val rightCol = ui.column()
            rightCol.addView(batteryBar, LinearLayout.LayoutParams(-1, -2))
            rightCol.addView(tileDeck, LinearLayout.LayoutParams(-1, 0, 1f).apply { topMargin = ui.dp(6) })
            rightCol.addView(sessionStrip, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
            row.addView(rightCol, LinearLayout.LayoutParams(0, -1, 1.15f))
            root.addView(row, LinearLayout.LayoutParams(-1, 0, 1f))
        } else {
            val speedPointSize = minOf(132f, contentWidth / resources.displayMetrics.density * 0.36f).toInt().coerceAtLeast(28)
            val hero = ui.column().apply { gravity = Gravity.CENTER }
            hero.addView(
                speedReading(maxTextWidthPx = contentWidth - ui.dp(48), maxPointSizeSp = speedPointSize, withGps = true),
                LinearLayout.LayoutParams(-1, -2),
            )
            root.addView(hero, LinearLayout.LayoutParams(-1, 0, 1f))
            root.addView(batteryBar, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
            root.addView(tileDeck, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
            root.addView(sessionStrip, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
        }
    }

    private fun addStandardEnergy(parent: LinearLayout, accessible: Boolean = false) {
        val cell = ui.column().apply {
            gravity = Gravity.CENTER
            isClickable = true
            isFocusable = true
            minimumHeight = ui.dp(48)
            tag = "ride.readings.open"
            setPadding(ui.dp(12), ui.dp(8), ui.dp(12), ui.dp(8))
            setOnClickListener { showDetails() }
        }.also { energyCardView = it }
        energyLabelView = ui.text("", if (accessible) 18f else 18f, true).apply {
            gravity = Gravity.CENTER
        }.also { cell.addView(it) }
        val value = ui.text("—", if (accessible) 30f else 54f, true).apply {
            gravity = Gravity.CENTER
            tag = if (accessible) "ride.accessible.metric.energy" else "ride.metric.energy"
            if (accessible) maxLines = 3 else {
                setSingleLine(true)
                setAutoSizeTextTypeUniformWithConfiguration(22, 54, 1, TypedValue.COMPLEX_UNIT_SP)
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

    private fun speedReading(
        maxTextWidthPx: Int = ui.dp(280),
        maxPointSizeSp: Int = 140,
        withGps: Boolean = false,
        alignStart: Boolean = false,
    ): LinearLayout = ui.row().apply {
        gravity = if (alignStart) Gravity.START or Gravity.BOTTOM else Gravity.CENTER
        val readout = ui.row().apply {
            gravity = if (alignStart) Gravity.START or Gravity.BOTTOM else Gravity.CENTER_HORIZONTAL or Gravity.TOP
            isBaselineAligned = !withGps
        }
        val speed = ui.text(context.getString(R.string.unavailable), maxPointSizeSp.toFloat(), true, activePalette().ink).apply {
            setSingleLine(true)
            maxLines = 1
            maxWidth = maxTextWidthPx.coerceAtLeast(ui.dp(1))
            fontFeatureSettings = "tnum"
            setHorizontallyScrolling(false)
            val maxSp = maxPointSizeSp.coerceAtLeast(28)
            if (maxSp > 28) setAutoSizeTextTypeUniformWithConfiguration(28, maxSp, 1, TypedValue.COMPLEX_UNIT_SP)
        }
        speedView = speed
        speed.tag = "ride.hero.speed"
        readout.addView(speed, LinearLayout.LayoutParams(-2, -2))
        val unit = ui.text(" ${context.getString(R.string.speed_unit)}", 16f, true, activePalette().muted)
        speedUnitView = unit
        if (withGps) {
            val unitAndGps = ui.column().apply { gravity = Gravity.CENTER_VERTICAL; isBaselineAligned = false }
            unitAndGps.addView(unit)
            gpsSpeedView = ui.text("GPS --", 12f, true, activePalette().muted).apply {
                maxLines = 1
                setSingleLine(true)
                setHorizontallyScrolling(false)
                tag = "ride.gps.speed"
                importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
            }
            unitAndGps.addView(checkNotNull(gpsSpeedView))
            readout.addView(unitAndGps)
        } else {
            gpsSpeedView = null
            readout.addView(unit)
        }
        addView(readout, LinearLayout.LayoutParams(-2, -2))
    }

    private fun showsBoardDistances(): Boolean = when ((demoState?.presentation ?: latestPresentation)?.session?.identity?.protocol) {
        MobileProtocolFamilyDto.BACKFIRE, MobileProtocolFamilyDto.CATALOG -> true
        MobileProtocolFamilyDto.VETERAN_LEAPERKIM_NOSFET,
        MobileProtocolFamilyDto.BEGODE_GOTWAY,
        MobileProtocolFamilyDto.VESC,
        null,
        -> false
    }

    private fun boardDistanceText(reading: DistanceReading?): String =
        reading?.value?.value?.let { RideMetricFormatting.distance(context, it.toDouble() / 1_000.0) }
            ?: context.getString(R.string.unavailable)

    private fun setBoardDistance(key: String, reading: DistanceReading?) {
        readingValues[key]?.text = boardDistanceText(reading)
    }

    private fun addInstrument(
        parent: LinearLayout,
        key: String,
        label: String,
        initial: String,
        unit: String,
        size: Float,
        weight: Float,
        alignment: Int = Gravity.START,
    ): TextView {
        val cell = ui.column().apply { gravity = alignment }
        val labelView = ui.text(label, 12.5f, color = activePalette().muted).apply {
            maxLines = 1
            setSingleLine(true)
            gravity = alignment
        }
        cell.addView(labelView)
        val valueRow = ui.row().apply { isBaselineAligned = true; gravity = alignment or Gravity.TOP }
        val value = ui.text(initial, size, true, activePalette().ink).apply {
            setSingleLine(true)
            maxLines = 1
            fontFeatureSettings = "tnum"
            setHorizontallyScrolling(false)
            val maxSizeSp = size.toInt().coerceAtLeast(16)
            if (maxSizeSp > 16) setAutoSizeTextTypeUniformWithConfiguration(16, maxSizeSp, 1, TypedValue.COMPLEX_UNIT_SP)
        }
        readingValues[key] = value
        value.tag = "ride.metric.$key"
        valueRow.addView(value)
        if (unit.isNotEmpty()) valueRow.addView(ui.text(" $unit", if (size > 30) 16f else 12f, color = activePalette().muted))
        cell.addView(valueRow)
        val horizontal = parent.orientation == LinearLayout.HORIZONTAL
        parent.addView(cell, LinearLayout.LayoutParams(if (horizontal) 0 else -1, -2, if (horizontal) weight else 0f))
        return labelView
    }

    private fun updateSurface(
        palette: RideCockpitPalette,
        snapshot: MobileTelemetrySnapshotDto?,
        bms: MobileBmsSnapshotDto?,
        speed: String,
        telemetryFresh: Boolean,
        headroomFresh: Boolean,
        traceProjection: MobileHeadroomTraceProjectionDto,
        sessionPeaks: MobileRideSessionPeaksDto,
        headroom: MobileRiderHeadroomValueDto?,
        headroomText: String,
        batteryText: String,
        voltageText: String,
        powerText: String,
        thermalText: String,
        batteryReading: BatteryLevelReading?,
        vescVoltage: String,
        motorCurrent: String,
        boardAngle: String,
        vescTemperature: String,
        footpad: String,
        bannerWarning: String?,
        thermalReadback: MobileRiderThermalReadbackDto?,
    ) {
        val headerPillColor = if (warningStatus || !active || !telemetryFresh) palette.caution else palette.safe
        headingPillView?.background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 999f)
        headingDot?.background = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(headerPillColor)
        }
        headingView?.text = identityTitle
        headingView?.setTextColor(palette.ink)
        headingView?.contentDescription = identityTitle
        statusPillView?.background = cockpitCardDrawable(
            context,
            cockpitColorWithAlpha(headerPillColor, 0.14f),
            cockpitColorWithAlpha(headerPillColor, 0.34f),
            radiusDp = 999f,
        )
        statusDot?.background = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(headerPillColor)
        }
        statusView?.text = statusText
        statusView?.setTextColor(headerPillColor)
        statusView?.contentDescription = statusText
        emptyStatusView?.text = statusText
        emptyStatusView?.setTextColor(palette.ink)
        closeView?.setTextColor(palette.ink)
        closeView?.background = headerIconBackground(palette)
        closeView?.contentDescription = context.getString(
            when {
                demoState != null -> R.string.demo_exit_button
                active -> R.string.disconnect
                else -> R.string.choose_device
            },
        )
        customizeView?.setImageDrawable(CutoutIcon(CutoutSymbol.SETTINGS, palette.ink))
        customizeView?.background = headerIconBackground(palette)
        styleDemoBanner(palette)

        warningBanner?.update(bannerWarning, palette)

        speedView?.text = speed
        speedView?.setTextColor(if (speed == ui.label("ride.hero.value.unavailable")) palette.muted else palette.ink)
        speedUnitView?.text = " ${RideMetricFormatting.speedUnit(context)}"
        speedUnitView?.setTextColor(palette.muted)

        val isMechanical = displayPreferences.faceStyle == MobileRideFaceStyleDto.MECHANICAL_COUNTER
        val isTrailMap = displayPreferences.faceStyle == MobileRideFaceStyleDto.TRAIL_MAP
        updateHeroTopPlateOrder(trendFirst = isTrailMap)
        val singlePercentHeroBody =
            displayPreferences.faceStyle == MobileRideFaceStyleDto.ROAD_SIGN ||
                displayPreferences.faceStyle == MobileRideFaceStyleDto.SWEPT_ARC
        val liveHeadroomPermille = if (headroomFresh) {
            (headroom as? MobileRiderHeadroomValueDto.Available)?.permille?.toInt()
                ?: traceProjection.latestHeadroomPermille?.toInt()
        } else {
            null
        }
        val alarmBoundary = displayPreferences.alarmHeadroomPermille.toInt()
        val headroomStateColor = when {
            !headroomFresh -> palette.caution
            bannerWarning != null || (liveHeadroomPermille != null && liveHeadroomPermille <= alarmBoundary) -> palette.alert
            liveHeadroomPermille == null -> palette.muted
            liveHeadroomPermille <= alarmBoundary + 120 -> palette.caution
            else -> palette.safe
        }
        heroWellView?.let { well ->
            heroTopPlateView?.let { topRow ->
                val statsView = heroHeadroomPercentView?.parent as? View
                val speedRow = speedView?.parent?.parent as? View
                if (statsView != null && speedRow != null && statsView.parent === topRow && speedRow.parent === topRow) {
                    val wantsStatsFirst = !isMechanical && isTrailMap
                    val currentFirst = topRow.getChildAt(0)
                    if (wantsStatsFirst && currentFirst !== statsView) {
                        topRow.removeView(statsView)
                        topRow.addView(statsView, 0)
                    } else if (!wantsStatsFirst && currentFirst === statsView) {
                        topRow.removeView(statsView)
                        topRow.addView(statsView)
                    }
                    (statsView as? LinearLayout)?.gravity = if (wantsStatsFirst) Gravity.START else Gravity.END
                    (speedRow as? LinearLayout)?.gravity =
                        if (wantsStatsFirst) Gravity.END or Gravity.BOTTOM else Gravity.START or Gravity.BOTTOM
                    topRow.gravity = if (wantsStatsFirst) Gravity.TOP else Gravity.BOTTOM
                }
                val captionGravity = if (!isMechanical && isTrailMap) Gravity.START else Gravity.END
                heroHeadroomCaptionView?.gravity = captionGravity
                heroHeadroomPercentView?.gravity = captionGravity
            }

            if (isMechanical) {
                well.background = null
                well.setPadding(0, 0, 0, 0)
                heroTopPlateView?.setPadding(ui.dp(13), ui.dp(10), ui.dp(13), ui.dp(10))
                heroTopPlateView?.background = cockpitCardDrawable(
                    context,
                    if (palette.dark) MECHANICAL_PLATE_DARK else MECHANICAL_PLATE_LIGHT,
                    palette.stroke,
                    radiusDp = 16f,
                    strokeDp = 1.5f,
                )
                heroHeadroomCaptionView?.text = context.getString(R.string.speed).uppercase()
                heroHeadroomCaptionView?.setTextColor(palette.muted)
                heroHeadroomPercentView?.visibility = GONE
            } else {
                well.setPadding(ui.dp(13), ui.dp(10), ui.dp(13), ui.dp(11))
                well.background = cockpitCardDrawable(
                    context,
                    palette.card,
                    if (bannerWarning != null || (headroomFresh && liveHeadroomPermille != null && liveHeadroomPermille <= alarmBoundary)) {
                        palette.alert
                    } else {
                        palette.stroke
                    },
                    radiusDp = 20f,
                )
                heroTopPlateView?.setPadding(0, 0, 0, 0)
                heroTopPlateView?.background = null
                heroHeadroomCaptionView?.text = if (isTrailMap) {
                    context.getString(R.string.ride_cockpit_headroom_last_10s)
                } else {
                    heroHeadroomLabel
                }
                heroHeadroomCaptionView?.setTextColor(palette.muted)
                heroHeadroomPercentView?.visibility = VISIBLE
                if (singlePercentHeroBody) {
                    heroHeadroomPercentView?.textSize = 14f
                    heroHeadroomPercentView?.text = when {
                        !headroomFresh -> context.getString(R.string.ride_cockpit_telemetry_lost)
                        liveHeadroomPermille == null -> context.getString(R.string.ride_cockpit_standby)
                        else -> cockpitHeadroomTrendLabel(context, traceProjection.trend)
                    }
                } else if (isTrailMap) {
                    heroHeadroomPercentView?.textSize = 19f
                    heroHeadroomPercentView?.text = if (headroomFresh && liveHeadroomPermille != null) {
                        context.getString(R.string.ride_cockpit_headroom_remaining_format, (liveHeadroomPermille / 10f).roundToInt())
                    } else if (!headroomFresh) {
                        context.getString(R.string.ride_cockpit_telemetry_lost)
                    } else {
                        context.getString(R.string.unavailable)
                    }
                } else {
                    heroHeadroomPercentView?.textSize = 27f
                    heroHeadroomPercentView?.text = if (headroomFresh && liveHeadroomPermille != null) {
                        "${(liveHeadroomPermille / 10f).roundToInt()}%"
                    } else {
                        context.getString(R.string.unavailable)
                    }
                }
                heroHeadroomPercentView?.setTextColor(headroomStateColor)
            }
        }

        headroomCockpitView?.update(
            faceStyle = displayPreferences.faceStyle,
            palette = palette,
            traceProjection = traceProjection,
            headroomValue = headroom,
            telemetryFresh = headroomFresh,
            showEnvelopeRibbon = displayPreferences.showEnvelopeRibbon,
            alarmHeadroomPermille = displayPreferences.alarmHeadroomPermille,
            warningActive = bannerWarning != null,
        )

        val percent = (headroom as? MobileRiderHeadroomValueDto.Available)?.permille?.toInt()
        (accessibleHeadroomBar as? AccessibleHeadroomBar)?.update(palette, percent)
        readingValues["headroom"]?.text = if (headroomFresh) headroomText else context.getString(R.string.unavailable)

        val accessibleText = resources.configuration.fontScale >= 1.5f
        if (accessibleText) {
            readingValues["range"]?.text = "${context.getString(R.string.unavailable)} ${context.getString(R.string.distance_unit)}"
            readingValues["battery"]?.text = "$batteryText %"
            setQuantity("voltage", voltageText, palette)
            setQuantity("power", powerText, palette)
            setQuantity("temperature", thermalText, palette)
            setQuantity("vesc_voltage", vescVoltage, palette)
            setQuantity("motor_current", motorCurrent, palette)
            setQuantity("board_angle", boardAngle, palette)
            setQuantity("controller_temperature", vescTemperature, palette)
            setQuantity("battery_current", snapshot?.batteryCurrent?.value
                ?.let { TelemetryValueFormatting.current(context, it) } ?: context.getString(R.string.unavailable), palette)
            setQuantity("motor_temperature", snapshot?.motorTemperature?.value?.value
                ?.let { format(it.toDouble() / 1000, 1) + " °C" } ?: context.getString(R.string.unavailable), palette)
            accessibleFootpadView?.text = footpad
            accessibleFootpadView?.contentDescription = if (footpad.isEmpty()) ui.label("footpad.title") else "${ui.label("footpad.title")}: $footpad"
        } else {
            val batteryPercent = batteryReading?.value?.value?.toInt()?.coerceIn(0, 100)
            val batteryEstimated = batteryReading?.source == MobileValueSourceDto.ESTIMATED
            val cardVoltage = if (displayKind == DisplayKind.VESC) vescVoltage else voltageText
            val cellSpreadMv = bms?.cellDelta?.value?.value
            batteryBarView?.update(
                palette = palette,
                batteryPercent = batteryPercent,
                batteryEstimated = batteryEstimated,
                voltageText = cardVoltage,
                cellSpreadMv = cellSpreadMv,
            )

            footpadCockpitView?.update(palette, snapshot?.footpad, footpad)

            sessionStripView?.let { strip ->
                if (displayPreferences.showSessionStrip) {
                    strip.visibility = VISIBLE
                    strip.update(palette, recordingTripText(), sessionPeaks, RideMetricFormatting.speedUnit(context))
                } else {
                    strip.visibility = GONE
                }
            }

            tileDeckView?.update(
                palette = palette,
                tiles = displayPreferences.tiles,
                standardVesc = displayKind == DisplayKind.STANDARD_VESC,
                boardDistances = showsBoardDistances(),
            ) { tile -> formatTileValue(tile, snapshot, bms, thermalReadback) }

            energyCardView?.background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 16f)
            energyLabelView?.setTextColor(palette.muted)
            primaryDividerTop?.setBackgroundColor(palette.stroke)
            tripLabelView?.setTextColor(palette.muted)
            rideTimeLabelView?.setTextColor(palette.muted)
            readingValues["trip"]?.setTextColor(palette.ink)
            readingValues["ride_time"]?.setTextColor(palette.ink)
            tuneView?.let { button ->
                button.setTextColor(palette.ink)
                button.background = RippleDrawable(
                    ColorStateList.valueOf(if (palette.dark) 0x33FFFFFF else 0x22000000),
                    cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 14f),
                    null,
                )
            }
        }

        updatePhoneSpeed(palette)
    }

    /** Trail Map leads with headroom and trend on the left, then places speed on the right. */
    private fun updateHeroTopPlateOrder(trendFirst: Boolean) {
        val row = heroTopPlateView ?: return
        val speed = heroSpeedRowView ?: return
        val summary = heroHeadroomSummaryView ?: return
        speed.gravity = if (trendFirst) Gravity.END or Gravity.BOTTOM else Gravity.START or Gravity.BOTTOM
        summary.gravity = if (trendFirst) Gravity.START else Gravity.END
        (summary.getChildAt(0) as? TextView)?.gravity = if (trendFirst) Gravity.START else Gravity.END
        (summary.getChildAt(1) as? TextView)?.gravity = if (trendFirst) Gravity.START else Gravity.END

        val first = if (trendFirst) summary else speed
        if (row.getChildAt(0) === first) return
        row.removeAllViews()
        if (trendFirst) {
            row.addView(summary, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            row.addView(speed, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        } else {
            row.addView(speed, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            row.addView(summary, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
    }

    private fun formatTileValue(
        tile: MobileRideTelemetryTileKindDto,
        snapshot: MobileTelemetrySnapshotDto?,
        bms: MobileBmsSnapshotDto?,
        thermal: MobileRiderThermalReadbackDto?,
    ): String {
        val unavailable = context.getString(R.string.unavailable)
        if (snapshot == null && tile != MobileRideTelemetryTileKindDto.GPS_SPEED && tile != MobileRideTelemetryTileKindDto.CELL_SPREAD) {
            return unavailable
        }
        return when (tile) {
            MobileRideTelemetryTileKindDto.PACK_VOLTAGE ->
                snapshot?.voltage?.value?.value?.let { format(it.toDouble() / 1000.0, 1) + " V" } ?: unavailable
            MobileRideTelemetryTileKindDto.BATTERY_CURRENT ->
                snapshot?.batteryCurrent?.value?.let { TelemetryValueFormatting.current(context, it) } ?: unavailable
            MobileRideTelemetryTileKindDto.MOTOR_CURRENT ->
                snapshot?.motorCurrent?.value?.value?.let { format(it.toDouble() / 1000.0, 1) + " A" } ?: unavailable
            MobileRideTelemetryTileKindDto.POWER -> {
                val power = snapshot?.let(::mobileRiderDashboardProjection)?.dashboardMetrics
                    ?.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.Power>()?.firstOrNull()?.power
                    ?: snapshot?.power?.value
                power?.let { RideMetricFormatting.power(context, it.value) } ?: unavailable
            }
            MobileRideTelemetryTileKindDto.TEMPERATURE -> {
                val maxTemp = thermal?.maximum ?: snapshot?.controllerTemperature?.value
                    ?: snapshot?.motorTemperature?.value ?: snapshot?.batteryTemperature?.value
                maxTemp?.let { format(it.value.toDouble() / 1000.0, 0) + " °C" } ?: unavailable
            }
            MobileRideTelemetryTileKindDto.CONTROLLER_TEMPERATURE ->
                snapshot?.controllerTemperature?.value?.value?.let { format(it.toDouble() / 1000.0, 1) + " °C" } ?: unavailable
            MobileRideTelemetryTileKindDto.MOTOR_TEMPERATURE ->
                snapshot?.motorTemperature?.value?.value?.let { format(it.toDouble() / 1000.0, 1) + " °C" } ?: unavailable
            MobileRideTelemetryTileKindDto.PITCH ->
                snapshot?.pitch?.value?.value?.let { format(it.toDouble() / 1000.0, 1) + "°" } ?: unavailable
            MobileRideTelemetryTileKindDto.ROLL ->
                snapshot?.roll?.value?.value?.let { format(it.toDouble() / 1000.0, 1) + "°" } ?: unavailable
            MobileRideTelemetryTileKindDto.ODOMETER -> boardDistanceText(snapshot?.distance)
            MobileRideTelemetryTileKindDto.TRIP_DISTANCE ->
                if (snapshot?.tripDistance != null || showsBoardDistances()) {
                    boardDistanceText(snapshot?.tripDistance)
                } else {
                    recordingTripText()
                }
            MobileRideTelemetryTileKindDto.GPS_SPEED ->
                if (demoState != null) {
                    unavailable
                } else {
                    phoneSpeedReadback
                        ?.takeIf { it.freshness == MobilePhoneLocationFreshnessDto.FRESH }
                        ?.snapshot?.gpsSpeed?.value?.value?.let {
                            "${RideMetricFormatting.speed(it.toLong())} ${RideMetricFormatting.speedUnit(context)}"
                        } ?: unavailable
                }
            MobileRideTelemetryTileKindDto.CELL_SPREAD ->
                bms?.cellDelta?.value?.value?.let { "$it mV" } ?: unavailable
        }
    }

    private fun updatePhoneSpeed(palette: RideCockpitPalette = activePalette()) {
        val view = gpsSpeedView ?: return
        val readback = if (demoState != null) null else phoneSpeedReadback
        val reading = readback?.snapshot?.gpsSpeed
        val value = reading?.let { RideMetricFormatting.speed(it.value.value.toLong()) }
            ?: ui.label("ride.hero.value.unavailable")
        view.text = "GPS $value"
        val detailKey = when (readback?.freshness) {
            MobilePhoneLocationFreshnessDto.FRESH -> "gps.detail.fresh"
            MobilePhoneLocationFreshnessDto.STALE -> "gps.detail.stale"
            MobilePhoneLocationFreshnessDto.UNAVAILABLE, null -> "gps.detail.unavailable"
        }
        val label = ui.label("euc.metric.gps_speed")
        val unit = if (reading == null) "" else RideMetricFormatting.speedUnit(context)
        val valueText = if (reading == null) ui.label("metric.availability.unavailable")
        else "$value $unit, ${ui.label(detailKey)}"
        view.contentDescription = "$label: $valueText"
        view.setTextColor(palette.muted)
    }

    private fun setQuantity(key: String, value: String, palette: RideCockpitPalette = activePalette()) {
        val boundary = value.lastIndexOf(' ')
        readingValues[key]?.setTextColor(palette.ink)
        readingValues[key]?.text = if (boundary < 0) value else SpannableString(value).apply {
            setSpan(RelativeSizeSpan(0.6f), boundary + 1, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            setSpan(ForegroundColorSpan(palette.muted), boundary + 1, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
    }

    internal fun currentDetailsSnapshot(): List<RideDetailReading> = details

    private fun formattedDetailsMessage(): String =
        details.joinToString("\n") { "${it.label}    ${it.value}" }

    private fun refreshOpenDetailsDialog() {
        val openDialog = detailsDialog ?: return
        if (!openDialog.isShowing) {
            detailsDialog = null
            return
        }
        openDialog.setMessage(formattedDetailsMessage())
    }

    private fun showDetails() {
        if (details.isEmpty()) return
        detailsDialog?.dismiss()
        val dialog = AlertDialog.Builder(context).setTitle(context.getString(R.string.ride_readings))
            .setMessage(formattedDetailsMessage())
            .setPositiveButton(context.getString(R.string.done), null)
            .create()
        dialog.setOnDismissListener {
            if (detailsDialog === dialog) {
                detailsDialog = null
            }
        }
        detailsDialog = dialog
        dialog.show()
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

    private fun headerIconBackground(palette: RideCockpitPalette): InsetDrawable =
        InsetDrawable(cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 999f), ui.dp(4))

    private fun format(value: Double, digits: Int): String = String.format(Locale.getDefault(), "%.$digits" + "f", value)

    companion object {
        private const val TELEMETRY_STALE_AFTER_MS = 2_000UL
        private const val MECHANICAL_PLATE_DARK = 0xFF0E1310.toInt()
        private const val MECHANICAL_PLATE_LIGHT = 0xFFE4E7DC.toInt()
        private fun emptyTraceProjection(alarmThresholdPermille: UShort) = MobileHeadroomTraceProjectionDto(
            windowMs = 10_000u,
            points = emptyList(),
            latestHeadroomPermille = null,
            trailingGapMs = null,
            isStale = false,
            trend = MobileHeadroomTrendDto.UNAVAILABLE,
            alarmThresholdPermille = alarmThresholdPermille,
        )
        private val EMPTY_SESSION_PEAKS = MobileRideSessionPeaksDto(
            null, null, null, null, null, null, null, null,
        )
    }
}

private class AccessibleHeadroomBar(private val ui: CutoutUi) : View(ui.context) {
    private var percentage: Int? = null
    private val track = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        color = ui.stroke
        strokeWidth = ui.dp(8).toFloat()
    }
    private val accent = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        color = if (ui.dark) ui.yellow else ui.foreground
        strokeWidth = ui.dp(8).toFloat()
    }

    fun update(palette: RideCockpitPalette, percentage: Int?) {
        this.percentage = percentage
        track.color = palette.stroke
        accent.color = palette.accent
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val y = height / 2f
        canvas.drawLine(0f, y, width.toFloat(), y, track)
        percentage?.let { canvas.drawLine(0f, y, width * (it / 1000f).coerceIn(0f, 1f), y, accent) }
    }
}
