package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.LayerDrawable
import android.graphics.drawable.RippleDrawable
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.SpannableString
import android.text.Spanned
import android.text.TextUtils
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.text.style.StyleSpan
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
    private var headingLogoView: ImageView? = null
    private var headingView: TextView? = null
    private var headingDot: View? = null
    private var statusPillView: LinearLayout? = null
    private var statusView: TextView? = null
    private var statusDot: View? = null
    private var customizeView: ImageView? = null
    private var closeView: TextView? = null
    private var emptyStatusView: TextView? = null
    private var warningBanner: CockpitWarningBanner? = null
    private var horizonHeroContainer: View? = null
    private var horizonHeaderView: View? = null
    private var horizonSpeedContainerView: View? = null
    private var horizonTopInsetPx: Int = 0
    private var horizonBackdropDrawable: HorizonBackdropDrawable? = null
    private var horizonWashDrawable: HorizonWarningWashDrawable? = null
    private var horizonEdgeView: HorizonWarningEdgeView? = null
    private var currentHorizonAlertLevel: HorizonAlertLevel = HorizonAlertLevel.NONE
    internal var hostOwnsWarningChrome: Boolean = false
    internal var onHorizonChromeChanged: (() -> Unit)? = null
    private var horizonBatteryView: HorizonBatteryView? = null
    private var horizonTripValueView: TextView? = null
    private var horizonPowerValueView: TextView? = null
    private var horizonTempValueView: TextView? = null
    private var horizonDisclosureRow: View? = null
    private var horizonDisclosureChevron: TextView? = null
    private var horizonMoreReadingsContainer: LinearLayout? = null
    private var horizonMoreReadingsExpanded = false
    private var lastKnownHorizonTripText: String? = null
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

    private fun isHorizonSurface(): Boolean =
        (displayKind == DisplayKind.EUC || displayKind == DisplayKind.VESC) &&
            resources.configuration.fontScale < 1.5f

    internal fun isHorizonChromeActive(): Boolean =
        (surfaceKey?.showInstruments == true) && isHorizonSurface()

    internal fun horizonAlertLevel(): HorizonAlertLevel =
        if (isHorizonChromeActive()) currentHorizonAlertLevel else HorizonAlertLevel.NONE

    internal fun setHorizonTopInset(topPx: Int) {
        val safeTop = topPx.coerceAtLeast(0)
        if (horizonTopInsetPx == safeTop) return
        horizonTopInsetPx = safeTop
        if (isHorizonChromeActive() && geometryWidth > 0 && geometryHeight > 0 && geometryWidth <= geometryHeight) {
            updateHorizonHeroLayout(geometryWidth, geometryHeight)
        }
    }

    private fun activePalette(): RideCockpitPalette =
        RideCockpitPalette.resolve(displayPreferences.palette, ui)

    private fun effectivePalette(showInstruments: Boolean = surfaceKey?.showInstruments ?: false): RideCockpitPalette =
        if (showInstruments && isHorizonSurface()) HorizonTokens.PALETTE else activePalette()

    /** Applies updated Ride display preferences immediately on the visible cockpit surface. */
    fun applyDisplayPreferences(preferences: MobileRideDisplayPreferencesDto) {
        loadingPreferencesGeneration += 1
        displayPreferences = mobileNormalizeRideDisplayPreferences(preferences)
        customPreferencesLoaded = true
        setBackgroundColor(effectivePalette().canvas)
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
        setBackgroundColor(effectivePalette().canvas)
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
            setBackgroundColor(effectivePalette().canvas)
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
            lastKnownHorizonTripText = null
        }
        demoState = state
        renderPresentation(state.presentation, null, null, state)
    }

    fun render(
        value: BlePresentation,
        chargeEstimate: MobileChargeEstimateStateDto? = null,
        vehicleNickname: String? = latestVehicleNickname,
    ) {
        if (demoState != null) {
            lastKnownHorizonTripText = null
        }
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
            if (activeDemo == null) {
                lastKnownHorizonTripText = null
            }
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
                    lastKnownHorizonTripText = null
                }
            }
            activeTracker
        }

        val vehicleKind = identity?.vehicleKind
        if (!customPreferencesLoaded && vehicleKind != null && vehicleKind != lastDefaultVehicleKind) {
            lastDefaultVehicleKind = vehicleKind
            displayPreferences = mobileDefaultRideDisplayPreferences(vehicleKind)
        }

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
        val palette = effectivePalette(showInstruments)
        setBackgroundColor(palette.canvas)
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
            if (displayPreferences.showSessionStrip) {
                val peaks = cockpitTracker?.sessionPeaks() ?: EMPTY_SESSION_PEAKS
                strip.update(effectivePalette(), recordingTripText(), peaks, RideMetricFormatting.speedUnit(context))
            }
        }
        val current = latestPresentation
        val readiness = current?.session?.connection?.readiness
        val rawSnapshot = current?.telemetry.takeIf { readiness == MobileConnectionReadinessDto.VERIFIED }
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val liveFresh = rawSnapshot != null && telemetrySampleIsFresh(rawSnapshot.atMs?.milliseconds, nowMs)
        val snapshot = rawSnapshot.takeIf { liveFresh }
        if (isHorizonSurface()) {
            val tripText = resolveHorizonTripText(
                snapshot = snapshot,
                activeDemo = null,
                telemetryFresh = liveFresh,
            )
            setHorizonQuantity(horizonTripValueView, tripText)
        }
        if (current != null && tileDeckView != null) {
            val thermal = snapshot?.let(::mobileRiderDashboardProjection)?.dashboardMetrics
                ?.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.Thermal>()?.firstOrNull()?.readback
            val bms = current.bms.takeIf { readiness == MobileConnectionReadinessDto.VERIFIED && liveFresh }
            tileDeckView?.update(
                palette = effectivePalette(),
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
            palette = effectivePalette(),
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
        horizonBackdropDrawable?.release()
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
            var needsRelayout = false
            if (w != oldw) {
                val contentWidth = resolvedContentWidthPx()
                val factor = if (showInstruments && isHorizonSurface()) {
                    if (landscape) 0.45f else 0.92f
                } else {
                    if (landscape) 0.29f else 0.62f
                }
                speedView?.maxWidth = (contentWidth * factor).roundToInt().coerceAtLeast(ui.dp(100))
            }
            if (showInstruments && isHorizonSurface() && !landscape) {
                if (updateHorizonHeroLayout(w, h)) {
                    needsRelayout = true
                }
            }
            if (needsRelayout) {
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
        horizonBackdropDrawable?.release()
        horizonBackdropDrawable = null
        headingPillView = null
        headingLogoView = null
        headingView = null
        headingDot = null
        statusPillView = null
        statusDot = null
        statusView = null
        horizonBatteryView = null
        horizonTripValueView = null
        horizonPowerValueView = null
        horizonTempValueView = null
        horizonDisclosureRow = null
        horizonDisclosureChevron = null
        horizonMoreReadingsContainer = null
        headroomCockpitView = null
        batteryBarView = null
        footpadCockpitView = null
        sessionStripView = null
        tileDeckView = null
        accessibleHeadroomBar = null
        accessibleFootpadView = null
        warningBanner = null
        horizonHeroContainer = null
        horizonHeaderView = null
        horizonSpeedContainerView = null
        horizonWashDrawable = null
        horizonEdgeView = null
        currentHorizonAlertLevel = HorizonAlertLevel.NONE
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

        val useHorizon = showInstruments && isHorizonSurface()
        val palette = effectivePalette(showInstruments)
        val isDemo = demoState != null
        val root = ui.column().apply {
            if (!useHorizon) {
                setPadding(ui.dp(16), ui.dp(4), ui.dp(16), ui.dp(10))
            }
        }
        addView(root, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))

        val header = ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
            if (useHorizon) {
                setPadding(ui.dp(18), ui.dp(6), ui.dp(14), ui.dp(4))
            }
        }
        val leftPill = ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
            if (useHorizon) {
                background = null
                setPadding(0, 0, 0, 0)
            } else {
                setPadding(ui.dp(10), ui.dp(5), ui.dp(11), ui.dp(5))
                background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 999f)
            }
        }.also { headingPillView = it }
        headingLogoView = if (useHorizon) {
            ImageView(context).apply {
                setImageDrawable(HorizonLogoDrawable())
                scaleType = ImageView.ScaleType.FIT_CENTER
                importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
            }.also {
                leftPill.addView(it, LinearLayout.LayoutParams(ui.dp(26), ui.dp(24)).apply { marginEnd = ui.dp(12) })
            }
        } else null
        headingDot = View(context).apply {
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(palette.safe)
            }
            visibility = if (useHorizon) GONE else VISIBLE
        }
        headingView = ui.text(identityTitle, if (useHorizon) 18f else 12.5f, true, palette.ink).apply {
            if (useHorizon) {
                typeface = cockpitSemiboldTypeface()
                letterSpacing = -0.025f
            }
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
            contentDescription = if (useHorizon) "$identityTitle, $statusText" else identityTitle
        }
        leftPill.addView(checkNotNull(headingDot), LinearLayout.LayoutParams(ui.dp(7), ui.dp(7)).apply { marginEnd = ui.dp(6) })
        leftPill.addView(headingView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        val statusPill = ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ui.dp(9), ui.dp(4), ui.dp(9), ui.dp(4))
            background = cockpitCardDrawable(
                context,
                cockpitColorWithAlpha(palette.safe, 0.14f),
                cockpitColorWithAlpha(palette.safe, 0.34f),
                radiusDp = 999f,
            )
            visibility = if (useHorizon) GONE else VISIBLE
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
        statusPill.addView(statusView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        val leftContainer = FrameLayout(context)
        leftContainer.addView(
            leftPill,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.START or Gravity.CENTER_VERTICAL),
        )
        header.addView(leftContainer, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(8) })
        header.addView(statusPill, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ui.dp(4) })

        if (useHorizon) {
            header.setPadding(ui.dp(20), 0, ui.dp(12), 0)
        }
        if (onOpenDisplaySettings != null && showInstruments && !isDemo) {
            customizeView = ImageView(context).apply {
                scaleType = ImageView.ScaleType.FIT_CENTER
                if (useHorizon) {
                    setImageDrawable(HorizonHeaderIconDrawable(HorizonHeaderIconKind.SLIDERS, HorizonTokens.INK, ui.dp(24)))
                    background = RippleDrawable(ColorStateList.valueOf(0x22FFF5E8), null, null)
                    setPadding(0, 0, 0, 0)
                } else {
                    setImageDrawable(CutoutIcon(CutoutSymbol.SETTINGS, palette.ink))
                    background = headerIconBackground(palette, horizon = false)
                    val iconPad = ui.dp(13)
                    setPadding(iconPad, iconPad, iconPad, iconPad)
                }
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
            textSize = if (useHorizon) 22f else 18f
            gravity = Gravity.CENTER
            if (useHorizon) {
                setTextColor(Color.TRANSPARENT)
                background = LayerDrawable(
                    arrayOf(
                        RippleDrawable(ColorStateList.valueOf(0x22FFF5E8), null, null),
                        HorizonHeaderIconDrawable(HorizonHeaderIconKind.CLOSE, HorizonTokens.INK, ui.dp(24)),
                    ),
                )
            } else {
                setTextColor(palette.ink)
                background = headerIconBackground(palette, horizon = false)
            }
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

        if (useHorizon) {
            createHorizonSurface(root, header, landscape, isDemo, palette)
            return
        }

        root.addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(44)))

        if (isDemo) {
            val banner = buildDemoBanner(palette).also { demoBannerView = it }
            root.addView(banner, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = ui.dp(6) })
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
            root.addView(discovery, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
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
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            root.addView(choice, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
            return
        }

        if (!showInstruments) {
            val empty = ui.column().apply { gravity = Gravity.CENTER }
            empty.addView(ui.icon(CutoutSymbol.RIDE, palette.muted, 40))
            empty.addView(ui.space(12))
            emptyStatusView = ui.text(statusText, 20f, true, palette.ink).also { empty.addView(it) }
            empty.addView(ui.space(18))
            empty.addView(ui.action(context.getString(R.string.choose_device), true, onChooseDevice))
            root.addView(empty, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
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
                readings.addView(it, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = ui.dp(10) })
            }
            scroll.addView(readings, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            root.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
            createAccessibleReadings(readings)
            if (isDemo) {
                root.addView(buildDemoControlsBar(palette), LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
            }
            return
        }

        warningBanner = CockpitWarningBanner(context).also {
            root.addView(it, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = ui.dp(6) })
        }

        when (displayKind) {
            DisplayKind.EUC, DisplayKind.VESC -> Unit
            DisplayKind.STANDARD_VESC -> createStandardVesc(root, landscape)
            DisplayKind.UNKNOWN -> createUnknown(root, landscape)
        }
        if (isDemo) {
            root.addView(buildDemoControlsBar(palette), LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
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

    private fun createHorizonSurface(
        root: LinearLayout,
        header: LinearLayout,
        landscape: Boolean,
        isDemo: Boolean,
        palette: RideCockpitPalette,
    ) {
        val effectiveWidth = if (geometryWidth > 0) geometryWidth else resources.displayMetrics.widthPixels
        val backdrop = HorizonBackdropDrawable(context).also { horizonBackdropDrawable = it }
        val wash = HorizonWarningWashDrawable(context).also { horizonWashDrawable = it }
        root.background = LayerDrawable(arrayOf(ColorDrawable(HorizonTokens.CANVAS), wash))
        val warning = CockpitWarningBanner(context).also { warningBanner = it }

        if (landscape) {
            root.addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(48)))
            if (isDemo) {
                root.addView(
                    buildDemoBanner(palette),
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        leftMargin = ui.dp(16)
                        rightMargin = ui.dp(16)
                        bottomMargin = ui.dp(4)
                    },
                )
            }
            val split = ui.row().apply { gravity = Gravity.TOP }
            val heroLeft = ui.column().apply {
                background = backdrop
            }
            val maxSpeedWidth = (effectiveWidth * 0.45f).roundToInt().coerceAtLeast(ui.dp(120))
            heroLeft.addView(
                horizonSpeedBlock(maxTextWidthPx = maxSpeedWidth, maxPointSizeSp = 96),
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(4)
                },
            )
            heroLeft.addView(
                warning,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(8)
                },
            )
            heroLeft.addView(
                Space(context).apply { minimumHeight = ui.dp(72) },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
            )
            split.addView(heroLeft, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1.05f))

            val rightScroll = ScrollView(context).apply {
                isFillViewport = true
                isVerticalScrollBarEnabled = false
                descendantFocusability = ViewGroup.FOCUS_AFTER_DESCENDANTS
            }
            val rightPanel = ui.column().apply {
                setBackgroundColor(Color.TRANSPARENT)
                setPadding(ui.dp(16), ui.dp(8), ui.dp(18), ui.dp(12))
            }
            populateHorizonLowerPanel(rightPanel)
            rightScroll.addView(
                rightPanel,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            split.addView(rightScroll, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f))
            root.addView(split, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        } else {
            val effectiveHeight = if (geometryHeight > 0) {
                geometryHeight
            } else {
                (resources.displayMetrics.heightPixels * 0.85f).roundToInt()
            }
            val heroHeightPx = computeHorizonHeroHeightPx(effectiveWidth, effectiveHeight, isDemo)
            val sy = (heroHeightPx - horizonTopInsetPx).coerceAtLeast(1) / 470f
            val scroll = ScrollView(context).apply {
                isFillViewport = true
                isVerticalScrollBarEnabled = false
                descendantFocusability = ViewGroup.FOCUS_AFTER_DESCENDANTS
            }
            val content = ui.column()
            val heroContainer = FrameLayout(context).apply {
                background = backdrop
                minimumHeight = ui.dp(295)
            }.also { horizonHeroContainer = it }
            horizonHeaderView = header
            heroContainer.addView(
                header,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(44), Gravity.TOP).apply {
                    topMargin = horizonTopInsetPx + (12f * sy).roundToInt()
                },
            )
            val maxSpeedWidth = (effectiveWidth - ui.dp(24)).coerceAtLeast(ui.dp(140))
            val speedPointSizeSp = ((effectiveWidth / resources.displayMetrics.density) * 0.382f)
                .roundToInt()
                .coerceIn(96, 154)
            val speedBlock = horizonSpeedBlock(maxTextWidthPx = maxSpeedWidth, maxPointSizeSp = speedPointSizeSp)
                .also { horizonSpeedContainerView = it }
            heroContainer.addView(
                speedBlock,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP).apply {
                    topMargin = horizonTopInsetPx + ((if (isDemo) 88f else 62f) * sy).roundToInt()
                },
            )
            if (isDemo) {
                heroContainer.addView(
                    buildDemoBanner(palette),
                    FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP).apply {
                        leftMargin = ui.dp(16)
                        rightMargin = ui.dp(16)
                        topMargin = horizonTopInsetPx + ui.dp(56)
                    },
                )
            }
            warning.minimumHeight = (34f * sy).roundToInt()
            heroContainer.addView(
                warning,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP).apply {
                    topMargin = horizonTopInsetPx + (240f * sy).roundToInt()
                },
            )
            content.addView(heroContainer, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, heroHeightPx))

            val lowerPanel = ui.column().apply {
                setBackgroundColor(Color.TRANSPARENT)
                setPadding(ui.dp(24), ui.dp(26), ui.dp(24), ui.dp(24))
            }
            populateHorizonLowerPanel(lowerPanel)
            content.addView(lowerPanel, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))

            scroll.addView(
                content,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            root.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        }

        if (isDemo) {
            val demoBar = buildDemoControlsBar(palette).apply {
                setPadding(ui.dp(16), ui.dp(6), ui.dp(16), ui.dp(8))
            }
            root.addView(demoBar, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }

        HorizonWarningEdgeView(context).also { edge ->
            horizonEdgeView = edge
            addView(edge, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        }
    }

    private fun updateHorizonHeroLayout(widthPx: Int, heightPx: Int): Boolean {
        val hero = horizonHeroContainer ?: return false
        val isDemo = demoState != null
        val targetHeight = computeHorizonHeroHeightPx(widthPx, heightPx, isDemo)
        val sy = (targetHeight - horizonTopInsetPx).coerceAtLeast(1) / 470f
        var changed = false
        hero.layoutParams?.let { params ->
            if (params.height != targetHeight) {
                params.height = targetHeight
                hero.layoutParams = params
                changed = true
            }
        }
        (horizonHeaderView?.layoutParams as? FrameLayout.LayoutParams)?.let { params ->
            val targetTop = horizonTopInsetPx + (12f * sy).roundToInt()
            if (params.topMargin != targetTop) {
                params.topMargin = targetTop
                horizonHeaderView?.layoutParams = params
                changed = true
            }
        }
        (horizonSpeedContainerView?.layoutParams as? FrameLayout.LayoutParams)?.let { params ->
            val targetTop = horizonTopInsetPx + ((if (isDemo) 88f else 62f) * sy).roundToInt()
            if (params.topMargin != targetTop) {
                params.topMargin = targetTop
                horizonSpeedContainerView?.layoutParams = params
                changed = true
            }
        }
        (warningBanner?.layoutParams as? FrameLayout.LayoutParams)?.let { params ->
            val targetTop = horizonTopInsetPx + (240f * sy).roundToInt()
            if (params.topMargin != targetTop) {
                params.topMargin = targetTop
                warningBanner?.layoutParams = params
                changed = true
            }
        }
        warningBanner?.minimumHeight = (34f * sy).roundToInt()
        return changed
    }

    private fun computeHorizonHeroHeightPx(widthPx: Int, heightPx: Int, isDemo: Boolean): Int {
        val safeW = widthPx.coerceAtLeast(ui.dp(320))
        val safeH = (heightPx - horizonTopInsetPx).coerceAtLeast(ui.dp(460))
        val naturalHeroHeight = (safeW * (470f / 390f)).roundToInt()
        val maxShare = if (isDemo) 0.55f else 0.625f
        return horizonTopInsetPx + minOf(naturalHeroHeight, (safeH * maxShare).roundToInt()).coerceAtLeast(ui.dp(300))
    }

    private fun horizonSpeedBlock(maxTextWidthPx: Int, maxPointSizeSp: Int): LinearLayout = ui.column().apply {
        gravity = Gravity.CENTER_HORIZONTAL
        setPadding(ui.dp(12), 0, ui.dp(12), 0)
        val speed = ui.text(context.getString(R.string.unavailable), maxPointSizeSp.toFloat(), true, HorizonTokens.INK).apply {
            typeface = cockpitSemiboldTypeface()
            includeFontPadding = false
            letterSpacing = -0.065f
            gravity = Gravity.CENTER
            setSingleLine(true)
            maxLines = 1
            maxWidth = maxTextWidthPx
            fontFeatureSettings = "tnum"
            setHorizontallyScrolling(false)
            setShadowLayer(8f, 0f, 2f, HORIZON_TEXT_SHADOW)
            setAutoSizeTextTypeUniformWithConfiguration(28, maxPointSizeSp.coerceAtLeast(32), 1, TypedValue.COMPLEX_UNIT_SP)
            tag = "ride.hero.speed"
        }.also { speedView = it }
        addView(
            speed,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = -ui.dp(10)
            },
        )

        val unit = ui.text(
            RideMetricFormatting.speedUnit(context),
            23f,
            true,
            HorizonTokens.INK,
        ).apply {
            typeface = cockpitSemiboldTypeface()
            includeFontPadding = false
            gravity = Gravity.CENTER
            setSingleLine(true)
            maxLines = 1
            setShadowLayer(4f, 0f, 1.5f, HORIZON_TEXT_SHADOW)
        }.also { speedUnitView = it }
        addView(
            unit,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = -ui.dp(16)
            },
        )

        val gps = ui.text("GPS --", 12f, true, HorizonTokens.MUTED).apply {
            visibility = GONE
            tag = "ride.gps.speed"
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        }.also { gpsSpeedView = it }
        addView(gps, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun populateHorizonLowerPanel(panel: LinearLayout) {
        val pairRow = ui.row().apply { gravity = Gravity.TOP }
        val headroomCaption = if (displayKind == DisplayKind.VESC) {
            ui.label("vesc.duty_headroom.label")
        } else {
            context.getString(R.string.pwm_headroom)
        }
        val cockpit = HeadroomCockpitView(context).apply {
            tag = "euc.ride.headroom"
            setIntegratedInHero(true)
            setHeadroomLabel(headroomCaption)
        }.also { headroomCockpitView = it }
        pairRow.addView(
            cockpit,
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginEnd = ui.dp(20)
            },
        )

        val battery = HorizonBatteryView(context, ::showDetails).also { horizonBatteryView = it }
        pairRow.addView(
            battery,
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f).apply {
                marginStart = ui.dp(20)
            },
        )
        panel.addView(pairRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        panel.addView(
            View(context).apply { setBackgroundColor(HorizonTokens.DIVIDER) },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(1).coerceAtLeast(1)).apply {
                topMargin = ui.dp(34)
                bottomMargin = ui.dp(30)
            },
        )

        val metricsRow = ui.row().apply { gravity = Gravity.TOP }
        horizonTripValueView = addHorizonMetricCell(metricsRow, R.string.ride_tile_trip_distance, "ride.horizon.metric.trip", weight = 1.08f, addStartGap = false)
        horizonPowerValueView = addHorizonMetricCell(metricsRow, R.string.ride_tile_power, "ride.horizon.metric.power", weight = 1.12f, addStartGap = true)
        horizonTempValueView = addHorizonMetricCell(metricsRow, R.string.ride_tile_temperature, "ride.horizon.metric.temp", weight = 0.80f, addStartGap = true)

        val chevron = ui.text("▾", 10f, false, cockpitColorWithAlpha(HorizonTokens.MUTED, 0.55f)).apply {
            gravity = Gravity.CENTER
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        }.also { horizonDisclosureChevron = it }

        val disclosureRow = ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
            background = RippleDrawable(ColorStateList.valueOf(0x18FFF5E8), null, null)
            minimumHeight = ui.dp(44)
            isClickable = true
            isFocusable = true
            tag = "ride.horizon.more_readings"
            setOnClickListener { toggleHorizonMoreReadings() }
            addView(metricsRow, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(
                chevron,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    marginStart = ui.dp(4)
                },
            )
        }.also { horizonDisclosureRow = it }
        panel.addView(disclosureRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        if (displayKind == DisplayKind.VESC) {
            footpadCockpitView = CockpitFootpadView(context).also {
                panel.addView(
                    it,
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(10)
                    },
                )
            }
        }

        val moreContainer = ui.column().apply {
            visibility = if (horizonMoreReadingsExpanded) VISIBLE else GONE
        }.also { horizonMoreReadingsContainer = it }
        tileDeckView = CockpitTileDeckView(context).also {
            moreContainer.addView(
                it,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(8)
                },
            )
        }
        sessionStripView = CockpitSessionStripView(context).also {
            moreContainer.addView(
                it,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(6)
                },
            )
        }
        panel.addView(moreContainer, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        updateHorizonDisclosureState()
    }

    private fun addHorizonMetricCell(
        parent: LinearLayout,
        labelRes: Int,
        valueTag: String,
        weight: Float = 1f,
        addStartGap: Boolean,
    ): TextView {
        val cell = ui.column().apply { gravity = Gravity.START }
        val label = ui.text(context.getString(labelRes), 15f, false, HorizonTokens.MUTED).apply {
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        val value = ui.text(context.getString(R.string.unavailable), 29f, false, HorizonTokens.INK).apply {
            typeface = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.P) {
                Typeface.create(Typeface.SANS_SERIF, 600, false)
            } else {
                Typeface.create("sans-serif-medium", Typeface.NORMAL)
            }
            letterSpacing = -0.04f
            maxLines = 1
            setSingleLine(true)
            fontFeatureSettings = "tnum"
            setHorizontallyScrolling(false)
            setAutoSizeTextTypeUniformWithConfiguration(18, 29, 1, TypedValue.COMPLEX_UNIT_SP)
            tag = valueTag
        }
        cell.addView(label, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        cell.addView(
            value,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(4)
            },
        )
        parent.addView(
            cell,
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, weight).apply {
                if (addStartGap) marginStart = ui.dp(8)
            },
        )
        return value
    }

    private fun toggleHorizonMoreReadings() {
        horizonMoreReadingsExpanded = !horizonMoreReadingsExpanded
        updateHorizonDisclosureState()
    }

    private fun updateHorizonDisclosureState() {
        val hasDisclosureContent = displayPreferences.tiles.isNotEmpty() || displayPreferences.showSessionStrip
        val row = horizonDisclosureRow ?: return
        val chevron = horizonDisclosureChevron ?: return
        val container = horizonMoreReadingsContainer ?: return
        if (!hasDisclosureContent) {
            row.isClickable = false
            row.isFocusable = false
            row.contentDescription = null
            chevron.visibility = GONE
            container.visibility = GONE
            return
        }
        row.isClickable = true
        row.isFocusable = true
        val label = context.getString(
            if (horizonMoreReadingsExpanded) R.string.ride_horizon_hide_readings else R.string.ride_horizon_more_readings,
        )
        chevron.visibility = if (horizonMoreReadingsExpanded) VISIBLE else GONE
        chevron.text = "▴"
        row.contentDescription = label
        container.visibility = if (horizonMoreReadingsExpanded) VISIBLE else GONE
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
        val useHorizon = (surfaceKey?.showInstruments == true) && isHorizonSurface()
        val headerPillColor = if (warningStatus || !active || !telemetryFresh) palette.caution else palette.safe
        if (useHorizon) {
            headingPillView?.background = null
            headingPillView?.setPadding(0, 0, 0, 0)
            headingDot?.visibility = GONE
            headingLogoView?.visibility = VISIBLE
            headingView?.text = identityTitle
            headingView?.setTextColor(HorizonTokens.INK)
            headingView?.contentDescription = "$identityTitle, $statusText"
            statusPillView?.visibility = GONE
        } else {
            headingPillView?.background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 999f)
            headingDot?.visibility = VISIBLE
            headingDot?.background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(headerPillColor)
            }
            headingLogoView?.visibility = GONE
            headingView?.text = identityTitle
            headingView?.setTextColor(palette.ink)
            headingView?.contentDescription = identityTitle
            statusPillView?.visibility = VISIBLE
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
        }
        statusView?.text = statusText
        statusView?.setTextColor(headerPillColor)
        statusView?.contentDescription = statusText
        emptyStatusView?.text = statusText
        emptyStatusView?.setTextColor(palette.ink)
        if (useHorizon) {
            customizeView?.apply {
                setImageDrawable(HorizonHeaderIconDrawable(HorizonHeaderIconKind.SLIDERS, HorizonTokens.INK, ui.dp(24)))
                background = RippleDrawable(ColorStateList.valueOf(0x22FFF5E8), null, null)
                setPadding(0, 0, 0, 0)
            }
            closeView?.apply {
                setTextColor(Color.TRANSPARENT)
                background = LayerDrawable(
                    arrayOf(
                        RippleDrawable(ColorStateList.valueOf(0x22FFF5E8), null, null),
                        HorizonHeaderIconDrawable(HorizonHeaderIconKind.CLOSE, HorizonTokens.INK, ui.dp(24)),
                    ),
                )
            }
        } else {
            closeView?.setTextColor(palette.ink)
            closeView?.background = headerIconBackground(palette, horizon = false)
            customizeView?.apply {
                setImageDrawable(CutoutIcon(CutoutSymbol.SETTINGS, palette.ink))
                background = headerIconBackground(palette, horizon = false)
                val iconPad = ui.dp(13)
                setPadding(iconPad, iconPad, iconPad, iconPad)
            }
        }
        closeView?.contentDescription = context.getString(
            when {
                demoState != null -> R.string.demo_exit_button
                active -> R.string.disconnect
                else -> R.string.choose_device
            },
        )
        styleDemoBanner(palette)

        val liveHeadroomPermille = if (headroomFresh) {
            (headroom as? MobileRiderHeadroomValueDto.Available)?.permille?.toInt()
                ?: traceProjection.latestHeadroomPermille?.toInt()
        } else {
            null
        }
        val alarmBoundary = displayPreferences.alarmHeadroomPermille.toInt()

        if (useHorizon) {
            val horizonLevel = when {
                !telemetryFresh && bannerWarning != null -> {
                    warningBanner?.updateHorizon(bannerWarning, HorizonTokens.STALE_BAND)
                    HorizonAlertLevel.STALE
                }
                bannerWarning != null || (headroomFresh && liveHeadroomPermille != null && liveHeadroomPermille <= alarmBoundary) -> {
                    val alarmMsg = bannerWarning ?: context.getString(R.string.ride_cockpit_headroom_alarm)
                    warningBanner?.updateHorizon(alarmMsg, HorizonTokens.CORAL)
                    HorizonAlertLevel.ALARM
                }
                headroomFresh && liveHeadroomPermille != null &&
                    (liveHeadroomPermille <= alarmBoundary + 120 || traceProjection.trend == MobileHeadroomTrendDto.DIPPING) -> {
                    warningBanner?.updateHorizon(context.getString(R.string.ride_cockpit_low_headroom), HorizonTokens.AMBER)
                    HorizonAlertLevel.CAUTION
                }
                else -> {
                    warningBanner?.updateHorizon(null, HorizonTokens.CORAL)
                    HorizonAlertLevel.NONE
                }
            }
            val previousLevel = currentHorizonAlertLevel
            currentHorizonAlertLevel = horizonLevel
            horizonBackdropDrawable?.setAlertLevel(horizonLevel)
            horizonWashDrawable?.setAlertLevel(horizonLevel)
            horizonEdgeView?.setAlertLevel(if (hostOwnsWarningChrome) HorizonAlertLevel.NONE else horizonLevel)
            if (previousLevel != horizonLevel) {
                onHorizonChromeChanged?.invoke()
            }
            speedView?.text = speed
            speedView?.setTextColor(HorizonTokens.INK)
            speedUnitView?.text = RideMetricFormatting.speedUnit(context)
            speedUnitView?.setTextColor(HorizonTokens.INK)
            headroomCockpitView?.setHeadroomLabel(
                if (displayKind == DisplayKind.VESC) ui.label("vesc.duty_headroom.label")
                else context.getString(R.string.pwm_headroom),
            )
        } else {
            val previousLevel = currentHorizonAlertLevel
            currentHorizonAlertLevel = HorizonAlertLevel.NONE
            horizonBackdropDrawable?.setAlertLevel(HorizonAlertLevel.NONE)
            horizonWashDrawable?.setAlertLevel(HorizonAlertLevel.NONE)
            horizonEdgeView?.setAlertLevel(HorizonAlertLevel.NONE)
            if (previousLevel != HorizonAlertLevel.NONE) {
                onHorizonChromeChanged?.invoke()
            }
            warningBanner?.update(bannerWarning, palette)
            speedView?.text = speed
            speedView?.setTextColor(if (speed == ui.label("ride.hero.value.unavailable")) palette.muted else palette.ink)
            speedUnitView?.text = " ${RideMetricFormatting.speedUnit(context)}"
            speedUnitView?.setTextColor(palette.muted)
        }

        headroomCockpitView?.update(
            faceStyle = displayPreferences.faceStyle,
            traceProjection = traceProjection,
            headroomValue = headroom,
            telemetryFresh = headroomFresh,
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
            horizonBatteryView?.update(
                batteryPercent = batteryPercent,
                batteryEstimated = batteryEstimated,
                voltageText = cardVoltage,
                cellSpreadMv = cellSpreadMv,
            )
            batteryBarView?.update(
                palette = palette,
                batteryPercent = batteryPercent,
                batteryEstimated = batteryEstimated,
                voltageText = cardVoltage,
                cellSpreadMv = cellSpreadMv,
            )

            if (useHorizon) {
                val unavailable = context.getString(R.string.unavailable)
                val tripText = resolveHorizonTripText(snapshot, demoState, telemetryFresh)
                setHorizonQuantity(horizonTripValueView, tripText)
                setHorizonQuantity(horizonPowerValueView, if (telemetryFresh) powerText else unavailable)
                setHorizonQuantity(horizonTempValueView, if (telemetryFresh) thermalText else unavailable)
            }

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

            if (useHorizon) {
                updateHorizonDisclosureState()
            }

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

    private fun resolveHorizonTripText(
        snapshot: MobileTelemetrySnapshotDto?,
        activeDemo: DemoDashboardState?,
        telemetryFresh: Boolean,
    ): String {
        val unavailable = context.getString(R.string.unavailable)
        val recording = recordingForThisVehicle()
        val stats = recording?.liveActivityStatistics
        if (recording != null && recording.summary.pointCount > 0UL && stats != null) {
            val recorded = RideMetricFormatting.distance(context, stats.distanceMillimetres.toDouble() / 1_000.0)
            lastKnownHorizonTripText = recorded
            return recorded
        }
        if (activeDemo != null) {
            val demoTrip = RideMetricFormatting.distance(context, activeDemo.frame.tripDistanceMm.toDouble() / 1_000.0)
            lastKnownHorizonTripText = demoTrip
            return demoTrip
        }
        if (telemetryFresh && snapshot?.tripDistance != null) {
            val boardTrip = boardDistanceText(snapshot.tripDistance)
            if (boardTrip != unavailable) {
                lastKnownHorizonTripText = boardTrip
            }
            return boardTrip
        }
        return lastKnownHorizonTripText ?: unavailable
    }

    private fun setHorizonQuantity(view: TextView?, value: String) {
        val target = view ?: return
        target.setTextColor(HorizonTokens.INK)
        val boundary = value.lastIndexOf(' ')
        target.text = if (boundary < 0) {
            value
        } else {
            SpannableString(value).apply {
                setSpan(StyleSpan(Typeface.NORMAL), boundary + 1, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                setSpan(RelativeSizeSpan(0.55f), boundary + 1, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                setSpan(ForegroundColorSpan(HorizonTokens.MUTED), boundary + 1, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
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

    private fun headerIconBackground(palette: RideCockpitPalette, horizon: Boolean = false): Drawable =
        if (horizon) {
            RippleDrawable(ColorStateList.valueOf(0x28FFF5E8), null, null)
        } else {
            InsetDrawable(
                cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 999f),
                ui.dp(4),
            )
        }

    private fun format(value: Double, digits: Int): String = String.format(Locale.getDefault(), "%.$digits" + "f", value)

    companion object {
        private const val TELEMETRY_STALE_AFTER_MS = 2_000UL
        private const val HORIZON_TEXT_SHADOW = 0x99161023.toInt()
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
