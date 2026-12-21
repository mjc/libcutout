package lol.cutout

import android.animation.ValueAnimator
import android.app.AlertDialog
import android.content.Context
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.LayerDrawable
import android.graphics.drawable.RippleDrawable
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.Space
import android.widget.TextView
import uniffi.cutout_mobile_ffi.BatteryLevelReading
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.DistanceReading
import uniffi.cutout_mobile_ffi.MobileBmsSnapshotDto
import uniffi.cutout_mobile_ffi.MobileChargeEstimateStateDto
import uniffi.cutout_mobile_ffi.MobileChargeEstimatePhaseDto
import uniffi.cutout_mobile_ffi.MobileChargeEstimateUnavailableReasonDto
import uniffi.cutout_mobile_ffi.MobileChargeModeDto
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileDurationDto
import uniffi.cutout_mobile_ffi.MobileEstimateConfidenceDto
import uniffi.cutout_mobile_ffi.MobileEstimateKindDto
import uniffi.cutout_mobile_ffi.MobileFootpadAdcReadingDto
import uniffi.cutout_mobile_ffi.MobileFootpadContactState
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryV2Dto
import uniffi.cutout_mobile_ffi.MobileHorizonBatteryReadingDto
import uniffi.cutout_mobile_ffi.MobileHorizonConnectionConditionDto
import uniffi.cutout_mobile_ffi.MobileDeviceIdentityDto
import uniffi.cutout_mobile_ffi.MobileHorizonConnectionStateDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeInputDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadContactSummaryDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeModeDto
import uniffi.cutout_mobile_ffi.MobileHorizonMarginInputDto
import uniffi.cutout_mobile_ffi.MobileHorizonMarginSeverityDto
import uniffi.cutout_mobile_ffi.MobileHorizonOperatingInputDto
import uniffi.cutout_mobile_ffi.MobileHorizonOperatingLabelDto
import uniffi.cutout_mobile_ffi.MobileHorizonOperatingProjectionDto
import uniffi.cutout_mobile_ffi.MobileHorizonOperatingTrackerHandle
import uniffi.cutout_mobile_ffi.MobileHorizonWarningSeverityDto
import uniffi.cutout_mobile_ffi.MobileHorizonRangeLearningInputDto
import uniffi.cutout_mobile_ffi.MobileHorizonRangeSlotDecisionDto
import uniffi.cutout_mobile_ffi.MobileHorizonRangeSlotInputDto
import uniffi.cutout_mobile_ffi.MobileHorizonRideLayoutInputDto
import uniffi.cutout_mobile_ffi.MobileHorizonRideLayoutProjectionDto
import uniffi.cutout_mobile_ffi.MobileHorizonRideModeDto
import uniffi.cutout_mobile_ffi.MobileHorizonSeasonDto
import uniffi.cutout_mobile_ffi.MobileHorizonSkyTimeDto
import uniffi.cutout_mobile_ffi.MobileHorizonScenePreferencesDto
import uniffi.cutout_mobile_ffi.MobileRideEfficiencyProjectionDto
import uniffi.cutout_mobile_ffi.MobileRideEfficiencyTrackerHandle
import uniffi.cutout_mobile_ffi.MobileRideEfficiencyStatusDto
import uniffi.cutout_mobile_ffi.MobileRideTelemetryDisplayUnitDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTraceProjectionDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTrendDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationFreshnessDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationReadbackDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileRideCockpitTracker
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowFreshnessDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowInputDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowStateDto
import uniffi.cutout_mobile_ffi.MobileRideDisplayPreferencesDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSnapshotDto
import uniffi.cutout_mobile_ffi.MobileRideSessionPeaksDto
import uniffi.cutout_mobile_ffi.MobileRideTelemetryTileKindDto
import uniffi.cutout_mobile_ffi.MobileRiderAccelerationGuidanceDto
import uniffi.cutout_mobile_ffi.MobileRiderDashboardMetricDescriptorDto
import uniffi.cutout_mobile_ffi.MobileRiderPowerSourceDto
import uniffi.cutout_mobile_ffi.MobileRiderHeadroomValueDto
import uniffi.cutout_mobile_ffi.MobileRiderSafetyMetricDescriptorDto
import uniffi.cutout_mobile_ffi.MobileRiderThermalReadbackDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationQueryStateDto
import uniffi.cutout_mobile_ffi.VescBatteryType
import uniffi.cutout_mobile_ffi.MobileVescRideOperatingModeDto
import uniffi.cutout_mobile_ffi.MobileVescRideStopReasonDto
import uniffi.cutout_mobile_ffi.MobileVescRideWarningDto
import uniffi.cutout_mobile_ffi.RideOperatingState
import uniffi.cutout_mobile_ffi.mobileDefaultRideDisplayPreferences
import uniffi.cutout_mobile_ffi.mobileNormalizeRideDisplayPreferences
import uniffi.cutout_mobile_ffi.mobileResolveHorizonConnectionCondition
import uniffi.cutout_mobile_ffi.mobileResolveHorizonMarginSeverity
import uniffi.cutout_mobile_ffi.mobileResolveHorizonRangeSlotDecision
import uniffi.cutout_mobile_ffi.mobileResolveHorizonRideLayout
import uniffi.cutout_mobile_ffi.mobileResolveHorizonVehicleKind
import uniffi.cutout_mobile_ffi.mobileRiderDashboardProjection
import uniffi.cutout_mobile_ffi.mobileProjectHorizonPowerFlow
import uniffi.cutout_mobile_ffi.mobileProjectHorizonFootpadRidgeTimed
import uniffi.cutout_mobile_ffi.mobileRideShowsFootpadStop
import uniffi.cutout_mobile_ffi.recordingMatchesConnectedVehicle
import uniffi.cutout_mobile_ffi.rideAngleDisplay
import uniffi.cutout_mobile_ffi.rideCurrentDisplay
import uniffi.cutout_mobile_ffi.rideEfficiencyDisplayForUnits
import uniffi.cutout_mobile_ffi.rideHorizonPowerFlowDisplay
import uniffi.cutout_mobile_ffi.ridePermillePercentLabel
import uniffi.cutout_mobile_ffi.rideTemperatureDisplay
import uniffi.cutout_mobile_ffi.rideVoltageDisplay
import uniffi.cutout_mobile_ffi.telemetrySampleIsFresh
import java.util.Locale
import kotlin.math.roundToInt

internal data class RideDetailReading(val label: String, val value: String)

/** Resolves the single authoritative Horizon vehicle kind without promoting `Unknown` from footpad data. */
internal fun resolveHorizonVehicleKind(identity: MobileDeviceIdentityDto?): MobileVehicleKindDto? {
    identity ?: return null
    val isRefloatPackage = identity.protocol == MobileProtocolFamilyDto.VESC &&
        identity.vescApplication == MobileVescApplicationDiscoveryDto.REFLOAT
    return mobileResolveHorizonVehicleKind(
        vehicleKind = identity.vehicleKind,
        isRefloatPackage = isRefloatPackage,
        hasFootpad = false,
    )
}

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
        val horizonRideMode: MobileHorizonRideModeDto,
        val resolvedVehicleKind: MobileVehicleKindDto,
        val connectionGeneration: ULong?,
        val platformIdentifier: String?,
    )

    private enum class FontScaleClass { STANDARD, SCALED, LARGE }

    private val ui = CutoutUi(context)
    private var cockpitTracker: MobileRideCockpitTracker? = null
    private var sessionState: CutoutSessionStateHandle? = null
    private var sessionStateRequested = false
    private var efficiencyTracker: MobileRideEfficiencyTrackerHandle? = null
    private var demoEfficiencyTracker: MobileRideEfficiencyTrackerHandle? = null
    private var lastDemoEfficiencySnapshot: MobileTelemetrySnapshotDto? = null
    private var lastDemoEfficiencyAtMs: ULong? = null
    private var trackedAttemptToken: MobileConnectionAttemptTokenDto? = null
    private var trackedResolvedVehicleKind: MobileVehicleKindDto? = null
    private var lastObservedSnapshot: MobileTelemetrySnapshotDto? = null
    private var lastObservedAtMs: ULong? = null
    private var lastEfficiencySnapshot: MobileTelemetrySnapshotDto? = null
    private var lastEfficiencyAtMs: ULong? = null
    private var lastBatteryPackRevision: ULong? = null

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
    private var customizeView: ImageView? = null
    private var closeView: TextView? = null
    private var emptyStatusView: TextView? = null
    private var warningBanner: CockpitWarningBanner? = null
    private var horizonHeroContainer: View? = null
    private var horizonBackdropAccessibilityHost: View? = null
    private var horizonHeaderView: View? = null
    private var horizonSpeedContainerView: View? = null
    private var horizonTopInsetPx: Int = 0
    private var horizonBackdropDrawable: HorizonBackdropDrawable? = null
    private var horizonAnimator: ValueAnimator? = null
    private var horizonAnimationStale = true
    private val horizonMetricUnitViews = mutableMapOf<String, TextView>()
    private var horizonWashDrawable: HorizonWarningWashDrawable? = null
    private var horizonEdgeView: HorizonWarningEdgeView? = null
    private var currentHorizonAlertLevel: HorizonAlertLevel = HorizonAlertLevel.NONE
    internal var hostOwnsWarningChrome: Boolean = false
    internal var onHorizonChromeChanged: (() -> Unit)? = null
    private var horizonBatteryView: HorizonBatteryView? = null
    private var horizonHeadroomView: HorizonHeadroomView? = null
    private var horizonPendingInstrumentView: LinearLayout? = null
    private var horizonTripValueView: TextView? = null
    private var horizonPowerValueView: TextView? = null
    private var horizonBalanceSummary = false
    private var horizonTempValueView: TextView? = null
    private var horizonEfficiencyValueView: TextView? = null
    private var horizonRangeValueView: TextView? = null
    private var horizonRangeLabelView: TextView? = null
    private var horizonStatusPill: TextView? = null
    private var horizonPowerFlowView: HorizonPowerFlowView? = null
    private var resolvedVehicleKind = MobileVehicleKindDto.UNKNOWN
    private var horizonRideMode = MobileHorizonRideModeDto.UNAVAILABLE
    private var horizonRideLayoutProjection: MobileHorizonRideLayoutProjectionDto? = null
    private var horizonSeason = MobileHorizonSeasonDto.SUMMER
    private var horizonSkyTime = MobileHorizonSkyTimeDto.SUNSET
    private var sceneIdentity: String? = null
    private var lastSceneInk: Int? = null
    private var lastSceneLogoColor: Int? = null
    private var lastDemoBannerStyled = false
    private var horizonDisclosureRow: View? = null
    private var horizonMoreReadingsContainer: LinearLayout? = null
    private var horizonMoreReadingsExpanded = false
    private var lastKnownHorizonTripMm: ULong? = null
    private var speedView: TextView? = null
    private var horizonSpeedStackView: View? = null
    private var horizonUnitView: TextView? = null
    private var horizonStateLabelView: TextView? = null
    private var horizonChargingArcView: HorizonChargingArcView? = null
    private var horizonStandardSummaryRow: View? = null
    private var horizonChargeSummaryRow: LinearLayout? = null
    private var horizonChargeVoltageView: TextView? = null
    private var horizonChargeRightLabelView: TextView? = null
    private var horizonChargeRightValueView: TextView? = null
    private var horizonChargeRightSubtitleView: TextView? = null
    private var horizonChargeRightBar: HorizonBatteryBarView? = null
    private var operatingTracker: MobileHorizonOperatingTrackerHandle? = null
    private var lastOperatingToken: MobileConnectionAttemptTokenDto? = null
    private var lastOperatingInput: MobileHorizonOperatingInputDto? = null
    private var lastOperatingProjection: MobileHorizonOperatingProjectionDto? = null
    private var restoredBannerVisible = false
    private val restoredBannerHideRunnable = Runnable {
        restoredBannerVisible = false
        latestPresentation?.let { render(it, latestChargeEstimate) }
    }
    private var phoneSpeedReadback: MobilePhoneLocationReadbackDto? = null
    private var footpadCockpitView: CockpitFootpadView? = null
    private var sessionStripView: CockpitSessionStripView? = null
    private var tileDeckView: CockpitTileDeckView? = null
    private var recordingSnapshot: MobileRideMapCoreSnapshotDto? = null
    private var classificationRequirement: MobileVehicleClassificationRequirementDto? = null
    private var applicationDiscoveryFailed = false
    private var detachedAfterAttach = false
    private var demoState: DemoDashboardState? = null
    private var demoBannerView: LinearLayout? = null
    private var demoBannerBadgeView: TextView? = null
    private var demoDropoutButton: TextView? = null
    private var demoExitButton: TextView? = null
    private var demoParkedButton: TextView? = null
    private var demoChargingButton: TextView? = null

    private enum class DisplayKind { EUC, STANDARD_VESC, VESC, UNKNOWN }

    init {
        setBackgroundColor(HorizonTokens.CANVAS)
    }

    private fun requireTracker(): MobileRideCockpitTracker =
        cockpitTracker ?: MobileRideCockpitTracker().also { cockpitTracker = it }

    private fun resolveSessionState(): CutoutSessionStateHandle? {
        sessionState?.let { return it }
        val app = context.applicationContext as? CutoutApplication ?: return null
        if (Looper.myLooper() != Looper.getMainLooper()) {
            return app.sessionStateForNativeOwner().also { sessionState = it }
        }
        if (!sessionStateRequested && !detachedAfterAttach) {
            sessionStateRequested = true
            app.rides.withDatabase({ app.sessionStateForNativeOwner() }) { result ->
                result.onSuccess { handle ->
                    sessionState = handle
                    if (!detachedAfterAttach && demoState == null && latestPresentation?.sessionBacked == true) {
                        latestPresentation?.let { render(it, latestChargeEstimate) }
                    }
                }.onFailure {
                    sessionStateRequested = false
                }
            }
        }
        return null
    }

    private fun closeTracker() {
        cockpitTracker?.close()
        cockpitTracker = null
        trackedAttemptToken = null
        lastObservedSnapshot = null
        lastObservedAtMs = null
        lastEfficiencySnapshot = null
        lastEfficiencyAtMs = null
        efficiencyTracker?.close()
        efficiencyTracker = null
        operatingTracker?.close()
        operatingTracker = null
        lastOperatingToken = null
        lastOperatingInput = null
        lastOperatingProjection = null
        restoredBannerVisible = false
        removeCallbacks(restoredBannerHideRunnable)
    }

    private fun closeDemoEfficiencyTracker() {
        demoEfficiencyTracker?.close()
        demoEfficiencyTracker = null
        lastDemoEfficiencySnapshot = null
        lastDemoEfficiencyAtMs = null
    }

    private var phoneDriveButtons = false
    internal val phoneDriveArtHeight: Int get() = horizonHeroContainer?.height ?: height

    internal fun revealPhoneDriveArt() {
        val scroll = horizonHeroContainer?.parent?.parent as? ScrollView ?: return
        scroll.scrollTo(0, 0)
    }

    internal fun setPhoneDriveButtons(visible: Boolean) {
        if (visible == phoneDriveButtons) return
        phoneDriveButtons = visible
        updateHorizonDisclosureState()
    }

    internal fun isHorizonChromeActive(): Boolean =
        surfaceKey?.showInstruments == true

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

    private fun effectivePalette(showInstruments: Boolean = surfaceKey?.showInstruments ?: false): RideCockpitPalette =
        HorizonTokens.PALETTE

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

    fun currentScenePreferences(): MobileHorizonScenePreferencesDto =
        MobileHorizonScenePreferencesDto(horizonSeason, horizonSkyTime)

    fun applyScenePreferences(preferences: MobileHorizonScenePreferencesDto, expectedDeviceIdentity: String? = null) {
        if (expectedDeviceIdentity != null && sceneIdentity != null && sceneIdentity != expectedDeviceIdentity) return
        val sceneChanged = horizonSeason != preferences.season || horizonSkyTime != preferences.skyTime
        horizonSeason = preferences.season
        horizonSkyTime = preferences.skyTime
        horizonBackdropDrawable?.setScene(horizonSeason, horizonSkyTime)
        updateHorizonSceneInk()
        if (sceneChanged) onHorizonChromeChanged?.invoke()
    }

    private fun resetScenePreferences() {
        horizonSeason = MobileHorizonSeasonDto.SUMMER
        horizonSkyTime = MobileHorizonSkyTimeDto.SUNSET
        horizonBackdropDrawable?.setScene(horizonSeason, horizonSkyTime)
        updateHorizonSceneInk()
    }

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
        val sceneTargetChanged = sceneIdentity != deviceIdentity
        sceneIdentity = deviceIdentity
        if (sceneTargetChanged) {
            resetScenePreferences()
        }
        app.rides.withDatabase({ it.horizonScenePreferences(deviceIdentity) }) { result ->
            if (detachedAfterAttach || sceneIdentity != deviceIdentity) return@withDatabase
            result.onSuccess { applyScenePreferences(it, deviceIdentity) }
        }
    }

    /** Renders an isolated Demo Mode telemetry frame without persisting or touching live BLE state. */
    fun renderDemo(state: DemoDashboardState) {
        val previousDemo = demoState
        if (previousDemo == null || previousDemo.profile != state.profile || demoEfficiencyTracker == null) {
            loadingPreferencesTarget = null
            loadingPreferencesGeneration += 1
            lastKnownHorizonTripMm = null
            closeDemoEfficiencyTracker()
            demoEfficiencyTracker = MobileRideEfficiencyTrackerHandle()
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
            lastKnownHorizonTripMm = null
            closeDemoEfficiencyTracker()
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
        if (activeDemo == null && demoState != null) closeDemoEfficiencyTracker()
        if (activeDemo == null) {
            latestPresentation = value
            latestChargeEstimate = chargeEstimate
            latestVehicleNickname = vehicleNickname
        }
        val identity = value.session?.identity
        val connection = value.session?.connection
        val token = connection?.token
        active = connection?.transport?.let { it != MobileConnectionTransportStateDto.DISCONNECTED } == true

        if (activeDemo == null && value.sessionBacked) {
            cockpitTracker?.reset()
            cockpitTracker?.close()
            cockpitTracker = null
        }

        val tracker: MobileRideCockpitTracker? = if (activeDemo != null || !active || token == null) {
            cancelStalenessRefresh()
            if (activeDemo == null) {
                lastKnownHorizonTripMm = null
            }
            if (trackedAttemptToken != null) {
                cockpitTracker?.reset()
                efficiencyTracker?.reset()
                trackedAttemptToken = null
                trackedResolvedVehicleKind = null
                lastObservedSnapshot = null
                lastObservedAtMs = null
                lastEfficiencySnapshot = null
                lastEfficiencyAtMs = null
                lastBatteryPackRevision = null
            }
            if (activeDemo != null) {
                closeTracker()
            }
            null
        } else {
            val activeTracker = if (value.sessionBacked) {
                null
            } else if (detachedAfterAttach) {
                cockpitTracker
            } else {
                requireTracker()
            }
            if (!detachedAfterAttach && efficiencyTracker == null) {
                efficiencyTracker = MobileRideEfficiencyTrackerHandle()
            }
            if (trackedAttemptToken != token) {
                val previousPlatform = trackedAttemptToken?.platformIdentifier
                cancelStalenessRefresh()
                activeTracker?.reset()
                efficiencyTracker?.reset()
                if (lastOperatingToken != token) {
                    operatingTracker?.reset()
                    lastOperatingInput = null
                    lastOperatingProjection = null
                    restoredBannerVisible = false
                    removeCallbacks(restoredBannerHideRunnable)
                    lastOperatingToken = token
                }
                trackedAttemptToken = token
                lastObservedSnapshot = null
                lastObservedAtMs = null
                lastEfficiencySnapshot = null
                lastEfficiencyAtMs = null
                lastBatteryPackRevision = null
                lastKnownHorizonTripMm = null
                if (previousPlatform != null && previousPlatform != token.platformIdentifier) {
                    customPreferencesLoaded = false
                    lastDefaultVehicleKind = null
                    sceneIdentity = token.platformIdentifier
                    resetScenePreferences()
                }
            }
            activeTracker
        }

        val incomingVehicleKind = resolveHorizonVehicleKind(identity) ?: MobileVehicleKindDto.UNKNOWN
        if (trackedAttemptToken == token && trackedResolvedVehicleKind != null &&
            trackedResolvedVehicleKind != incomingVehicleKind
        ) {
            tracker?.reset()
            efficiencyTracker?.reset()
            operatingTracker?.reset()
            lastObservedSnapshot = null
            lastObservedAtMs = null
            lastEfficiencySnapshot = null
            lastEfficiencyAtMs = null
            lastOperatingInput = null
            lastOperatingProjection = null
            restoredBannerVisible = false
            removeCallbacks(restoredBannerHideRunnable)
        }
        trackedResolvedVehicleKind = incomingVehicleKind.takeIf { trackedAttemptToken == token && token != null }

        val batteryPackRevision = value.batterySetup?.packRevision
        if (batteryPackRevision != null && batteryPackRevision != lastBatteryPackRevision) {
            efficiencyTracker?.reset()
            lastEfficiencySnapshot = null
            lastEfficiencyAtMs = null
        }
        if (batteryPackRevision != null) lastBatteryPackRevision = batteryPackRevision

        resolvedVehicleKind = MobileVehicleKindDto.UNKNOWN
        horizonRideMode = MobileHorizonRideModeDto.UNAVAILABLE
        horizonRideLayoutProjection = null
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
        val projection = snapshot?.let(::mobileRiderDashboardProjection)
        val metrics = projection?.dashboardMetrics.orEmpty()
        val powerMetric = metrics.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.Power>().firstOrNull()
        val preferredBatteryReading = snapshot?.batteryLevelReported ?: snapshot?.batteryLevelEstimated
        val preferredBatteryObservedAt = snapshot?.let {
            if (it.batteryLevelReported != null) it.batteryLevelReportedObservedAtMs?.milliseconds
            else it.batteryLevelEstimatedObservedAtMs?.milliseconds
        }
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
                MobileVehicleKindDto.ONEWHEEL,
                MobileVehicleKindDto.ESKATE,
                MobileVehicleKindDto.SCOOTER,
                MobileVehicleKindDto.EBIKE,
                MobileVehicleKindDto.EMOTO,
                MobileVehicleKindDto.UNKNOWN,
                -> DisplayKind.UNKNOWN
            }
            MobileProtocolFamilyDto.BACKFIRE, null -> DisplayKind.UNKNOWN
        }
        val telemetryFresh: Boolean
        val traceProjection: MobileHeadroomTraceProjectionDto
        val sessionPeaks: MobileRideSessionPeaksDto
        val isStaleTelemetry: Boolean
        val headroomStale: Boolean
        val nowMs = activeDemo?.monotonicNowMs
            ?: SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val charging = snapshot?.operatingState == RideOperatingState.CHARGING ||
            snapshot?.chargeMode?.value == MobileChargeModeDto.CHARGING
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
            if (readiness == MobileConnectionReadinessDto.VERIFIED &&
                snapshot != null &&
                telemetryFresh &&
                !detachedAfterAttach &&
                active &&
                token != null
            ) {
                val observedAt = snapshot.atMs?.milliseconds ?: nowMs
                if (snapshot != lastObservedSnapshot || observedAt != lastObservedAtMs) {
                    tracker?.observeSnapshot(snapshot, observedAt)
                    lastObservedSnapshot = snapshot
                    lastObservedAtMs = observedAt
                }
            }
            if (value.sessionBacked) {
                val sessionHandle = resolveSessionState()
                traceProjection = sessionHandle?.deviceCockpitHeadroomTrace(
                    nowMs,
                    TELEMETRY_STALE_AFTER_MS,
                    displayPreferences.alarmHeadroomPermille,
                ) ?: emptyTraceProjection(displayPreferences.alarmHeadroomPermille)
                sessionPeaks = sessionHandle?.deviceCockpitSessionPeaks() ?: EMPTY_SESSION_PEAKS
            } else {
                traceProjection = tracker?.projectHeadroomTrace(
                    nowMs,
                    TELEMETRY_STALE_AFTER_MS,
                    displayPreferences.alarmHeadroomPermille,
                ) ?: emptyTraceProjection(displayPreferences.alarmHeadroomPermille)
                sessionPeaks = tracker?.sessionPeaks() ?: EMPTY_SESSION_PEAKS
            }
            isStaleTelemetry = snapshot != null && !telemetryFresh
            headroomStale = snapshot != null && (!telemetryFresh || traceProjection.isStale)
        }
        val liveTelemetryFresh = !isStaleTelemetry && telemetryFresh
        val headroomFresh = liveTelemetryFresh && !headroomStale
        val liveSnapshot = snapshot.takeIf { liveTelemetryFresh }
        val liveBms = value.bms.takeIf { readiness == MobileConnectionReadinessDto.VERIFIED && liveTelemetryFresh }
        val speedObservedAt = liveSnapshot?.speedObservedAtMs?.milliseconds
        val speedFresh = liveSnapshot?.speed != null &&
            speedObservedAt?.let { telemetrySampleIsFresh(it, nowMs) } == true

        val flowSnapshot = snapshot.takeIf { readiness == MobileConnectionReadinessDto.VERIFIED }
        val footpadSnapshot = flowSnapshot.takeIf { activeDemo?.inDropout != true }
        val powerFlow = projectHorizonPowerFlow(flowSnapshot, nowMs)
        if (activeDemo == null && active && readiness == MobileConnectionReadinessDto.VERIFIED && flowSnapshot != null) {
            val expirationDeadlines = mutableListOf<ULong>()
            fun addFreshDeadline(observedAtMs: ULong?, maxAgeMs: ULong) {
                observedAtMs ?: return
                if (observedAtMs <= nowMs && nowMs - observedAtMs <= maxAgeMs) {
                    expirationDeadlines += observedAtMs + maxAgeMs + 1UL
                }
            }
            addFreshDeadline(flowSnapshot.atMs?.milliseconds, TELEMETRY_STALE_AFTER_MS)
            addFreshDeadline(flowSnapshot.speedObservedAtMs?.milliseconds, TELEMETRY_STALE_AFTER_MS)
            addFreshDeadline(flowSnapshot.controllerTemperatureObservedAtMs?.milliseconds, TELEMETRY_STALE_AFTER_MS)
            addFreshDeadline(flowSnapshot.motorTemperatureObservedAtMs?.milliseconds, TELEMETRY_STALE_AFTER_MS)
            addFreshDeadline(flowSnapshot.batteryTemperatureObservedAtMs?.milliseconds, TELEMETRY_STALE_AFTER_MS)
            addFreshDeadline(flowSnapshot.ebikeAssistLevelObservedAtMs?.milliseconds, TELEMETRY_STALE_AFTER_MS)
            addFreshDeadline(preferredBatteryObservedAt, TELEMETRY_STALE_AFTER_MS)
            addFreshDeadline(flowSnapshot.footpadContactObservedAtMs?.milliseconds, TELEMETRY_STALE_AFTER_MS)
            addFreshDeadline(flowSnapshot.footpadAdc1ObservedAtMs?.milliseconds, TELEMETRY_STALE_AFTER_MS)
            addFreshDeadline(flowSnapshot.footpadAdc2ObservedAtMs?.milliseconds, TELEMETRY_STALE_AFTER_MS)
            addFreshDeadline(flowSnapshot.pwmObservedAtMs?.milliseconds, TELEMETRY_STALE_AFTER_MS)
            addFreshDeadline(flowSnapshot.powerObservedAtMs?.milliseconds, POWER_FLOW_FRESHNESS_MS)
            addFreshDeadline(flowSnapshot.batteryCurrentObservedAtMs?.milliseconds, POWER_FLOW_FRESHNESS_MS)
            addFreshDeadline(flowSnapshot.voltageObservedAtMs?.milliseconds, POWER_FLOW_FRESHNESS_MS)
            val nextExpiration = expirationDeadlines.minOrNull()
            if (nextExpiration != null) scheduleStalenessRefreshAt(nextExpiration, nowMs)
            else cancelStalenessRefresh()
        } else {
            cancelStalenessRefresh()
        }

        val acceptedPowerSource = when (powerFlow.powerSource) {
            MobileRiderPowerSourceDto.REPORTED,
            MobileRiderPowerSourceDto.CALCULATED,
            MobileRiderPowerSourceDto.CALCULATED_PACK_CURRENT,
            -> true
            MobileRiderPowerSourceDto.ESTIMATED,
            null,
            -> false
        }
        val flowDirectionResolved = when (powerFlow.state) {
            MobileHorizonPowerFlowStateDto.DRAW,
            MobileHorizonPowerFlowStateDto.COASTING,
            MobileHorizonPowerFlowStateDto.REGEN,
            MobileHorizonPowerFlowStateDto.IDLE,
            MobileHorizonPowerFlowStateDto.STOPPED_ZERO,
            -> true
            MobileHorizonPowerFlowStateDto.CHARGING,
            MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION,
            MobileHorizonPowerFlowStateDto.UNAVAILABLE,
            -> false
        }
        val flowStateCanIntegrate = powerFlow.powerFreshness == MobileHorizonPowerFlowFreshnessDto.FRESH &&
            powerFlow.currentFreshness == MobileHorizonPowerFlowFreshnessDto.FRESH &&
            powerFlow.powerDomain == uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto.BATTERY_PACK &&
            acceptedPowerSource && flowDirectionResolved
        val efficiencyInputsFresh = !charging && speedFresh && flowStateCanIntegrate &&
            powerFlow.powerMilliwatts != null
        val efficiencyTrackerForFrame = if (activeDemo != null) {
            demoEfficiencyTracker
        } else {
            efficiencyTracker
        }
        if (activeDemo != null) {
            val demoSnapshot = liveSnapshot
            val sampleChanged = demoSnapshot != lastDemoEfficiencySnapshot ||
                nowMs != lastDemoEfficiencyAtMs
            if (sampleChanged) {
                if (demoSnapshot != null && efficiencyInputsFresh) {
                    val sampleAt = listOfNotNull(
                        powerFlow.powerObservedAtMs,
                        powerFlow.speedObservedAtMs,
                    ).maxOrNull()
                    val speedMmPerS = demoSnapshot.speed?.value?.value?.toLong()?.let {
                        kotlin.math.abs(it).coerceAtMost(UInt.MAX_VALUE.toLong()).toUInt()
                    }
                    val tracker = demoEfficiencyTracker
                    if (tracker != null && sampleAt != null && speedMmPerS != null) {
                        tracker.recordSample(
                            sampleAt,
                            checkNotNull(powerFlow.powerMilliwatts),
                            speedMmPerS,
                            preferredBatteryReading?.value?.value,
                            demoSnapshot.packCapacityWh,
                            preferredBatteryObservedAt,
                        )
                    } else tracker?.pause()
                } else {
                    demoEfficiencyTracker?.pause()
                }
                lastDemoEfficiencySnapshot = demoSnapshot
                lastDemoEfficiencyAtMs = nowMs
            } else if (!efficiencyInputsFresh) {
                demoEfficiencyTracker?.pause()
            }
        } else if (active && readiness == MobileConnectionReadinessDto.VERIFIED &&
            !detachedAfterAttach && liveSnapshot != null
        ) {
            val observedAt = liveSnapshot.atMs?.milliseconds ?: nowMs
            val sampleChanged = liveSnapshot != lastEfficiencySnapshot || observedAt != lastEfficiencyAtMs
            if (sampleChanged) {
                if (efficiencyInputsFresh) {
                    val sampleAt = listOfNotNull(
                        powerFlow.powerObservedAtMs,
                        powerFlow.speedObservedAtMs,
                    ).maxOrNull()
                    val speedMmPerS = liveSnapshot.speed?.value?.value?.toLong()?.let {
                        kotlin.math.abs(it).coerceAtMost(UInt.MAX_VALUE.toLong()).toUInt()
                    }
                    if (sampleAt != null && speedMmPerS != null) {
                        val tracker = efficiencyTracker ?: MobileRideEfficiencyTrackerHandle().also { efficiencyTracker = it }
                        tracker.recordSample(
                            sampleAt,
                            checkNotNull(powerFlow.powerMilliwatts),
                            speedMmPerS,
                            preferredBatteryReading?.value?.value,
                            liveSnapshot.packCapacityWh,
                            preferredBatteryObservedAt,
                        )
                    } else efficiencyTracker?.pause()
                } else efficiencyTracker?.pause()
                lastEfficiencySnapshot = liveSnapshot
                lastEfficiencyAtMs = observedAt
            } else if (!efficiencyInputsFresh) {
                efficiencyTracker?.pause()
            }
        } else {
            efficiencyTrackerForFrame?.pause()
        }

        // Confirmed VESC faults are available before application discovery has
        // resolved Refloat versus standard VESC. Keep warning eligibility tied
        // to the protocol identity; `displayKind == VESC` is reserved for
        // Refloat-specific instruments and controls.
        val activeVescWarning = if (identity?.protocol == MobileProtocolFamilyDto.VESC && liveSnapshot != null) {
            val isFootpadStop = liveSnapshot.vescWarning == MobileVescRideWarningDto.NONE &&
                liveSnapshot.vescStopReason in setOf(
                    MobileVescRideStopReasonDto.SWITCH_HALF,
                    MobileVescRideStopReasonDto.SWITCH_FULL,
                )
            if (isFootpadStop && !mobileRideShowsFootpadStop(
                    liveSnapshot.operatingState,
                    liveSnapshot.speed?.value?.value,
                )
            ) null else vescWarningTitle(liveSnapshot)
        } else null
        val activeRideWarningSeverity = activeVescWarning?.let { flowSnapshot?.rideWarningSeverity }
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
                DisplayKind.EUC, DisplayKind.STANDARD_VESC, DisplayKind.UNKNOWN -> eucStatus(liveSnapshot.operatingState)
                DisplayKind.VESC -> vescStatus(liveSnapshot)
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
            when (chargeEstimate?.phase) {
                MobileChargeEstimatePhaseDto.Full -> statusText = ui.label("charge.estimate.value.full")
                MobileChargeEstimatePhaseDto.Balancing -> statusText = ui.label("charge.estimate.value.balancing")
                is MobileChargeEstimatePhaseDto.CollectingSamples,
                is MobileChargeEstimatePhaseDto.Available,
                is MobileChargeEstimatePhaseDto.Unavailable,
                MobileChargeEstimatePhaseDto.Stale,
                is MobileChargeEstimatePhaseDto.Failed,
                null,
                -> Unit
            }
        }

        val battery = if (liveTelemetryFresh) {
            metrics.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.BatteryLevel>()
                .firstOrNull()?.reading
        } else null
        val voltage = if (liveTelemetryFresh) {
            metrics.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.PackVoltage>().firstOrNull()?.voltage
        } else null
        val power = powerMetric?.power.takeIf { liveTelemetryFresh }
        val powerFresh = powerFlow.powerFreshness == MobileHorizonPowerFlowFreshnessDto.FRESH
        val thermal = if (liveTelemetryFresh) {
            metrics.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.Thermal>().firstOrNull()?.readback
        } else null

        val rideLayoutInput = MobileHorizonRideLayoutInputDto(
            connectionGeneration = token?.generation ?: 0uL,
            vehicleKind = identity?.vehicleKind ?: MobileVehicleKindDto.UNKNOWN,
            isRefloatPackage = identity?.protocol == MobileProtocolFamilyDto.VESC &&
                identity.vescApplication == MobileVescApplicationDiscoveryDto.REFLOAT,
            speedAvailable = speedFresh,
            batteryAvailable = (snapshot?.batteryLevelReported ?: snapshot?.batteryLevelEstimated) != null,
            headroomAvailable = false,
            powerAvailable = powerFlow.state != MobileHorizonPowerFlowStateDto.UNAVAILABLE,
            footpadAvailable = flowSnapshot?.footpad != null,
        )
        val classifiedLayout = mobileResolveHorizonRideLayout(rideLayoutInput)
        val headroom = if (headroomFresh && classifiedLayout.mode == MobileHorizonRideModeDto.BALANCE) {
            projection
                ?.safetyMetrics.orEmpty()
                .filterIsInstance<MobileRiderSafetyMetricDescriptorDto.PwmHeadroom>()
                .firstOrNull()?.value
        } else null

        val rideLayout = if (headroom is MobileRiderHeadroomValueDto.Available) {
            mobileResolveHorizonRideLayout(rideLayoutInput.copy(headroomAvailable = true))
        } else {
            classifiedLayout
        }
        horizonRideLayoutProjection = rideLayout
        resolvedVehicleKind = rideLayout.resolvedVehicleKind
        horizonRideMode = rideLayout.mode
        val sessionGeneration = token?.generation
        val contextSessionIsCurrent =
            active &&
                connection?.readiness == MobileConnectionReadinessDto.VERIFIED &&
                identity?.classificationRequirement == MobileVehicleClassificationRequirementDto.RESOLVED &&
                sessionGeneration != null &&
                connection.generation == sessionGeneration &&
                (activeDemo != null || trackedAttemptToken == token) &&
                rideLayout.connectionGeneration == sessionGeneration
        val contextVehicleKind = identity?.vehicleKind.takeIf { contextSessionIsCurrent }

        val useMetricUnits = displayPreferences.useMetricUnits
        val rideSpeedUnit = RideMetricFormatting.rideSpeedUnit(context, useMetricUnits)
        val speedMmPerSecond = liveSnapshot?.speed?.takeIf { speedFresh }?.value?.value?.toLong()
        val speed = speedMmPerSecond?.let { RideMetricFormatting.rideSpeed(it, useMetricUnits) } ?: "—"
        val batteryText = battery?.let { (if (it.source == MobileValueSourceDto.ESTIMATED) "≈" else "") + it.value.value }
            ?: context.getString(R.string.unavailable)
        val unavailable = context.getString(R.string.unavailable)
        val voltageText = voltage?.let { rideVoltageDisplay(it.value).let { d -> "${d.text} ${d.unitSymbol}" } } ?: unavailable
        val powerText = power?.let { RideMetricFormatting.power(context, it.value) } ?: unavailable
        val thermalText = thermal?.maximum?.let { rideTemperatureDisplay(it.value).let { d -> "${d.text} ${d.unitSymbol}" } } ?: unavailable
        val componentTemperatureWarning = liveSnapshot?.vescWarning == MobileVescRideWarningDto.MOTOR_TEMPERATURE ||
            liveSnapshot?.vescWarning == MobileVescRideWarningDto.MOSFET_TEMPERATURE
        val promotedTemperatureLabel = when (liveSnapshot?.vescWarning) {
            MobileVescRideWarningDto.MOTOR_TEMPERATURE -> ui.label("vesc.metric.motor_temperature")
            MobileVescRideWarningDto.MOSFET_TEMPERATURE -> ui.label("vesc.metric.controller_temperature")
            else -> context.getString(R.string.temperature)
        }
        val fallbackTemperatureValue = liveSnapshot?.let { currentSnapshot ->
            val componentSpecific = when (currentSnapshot.vescWarning) {
                MobileVescRideWarningDto.MOTOR_TEMPERATURE -> currentSnapshot.motorTemperature
                    ?.takeIf {
                        it.source == MobileValueSourceDto.REPORTED && it.quality == MobileValueQualityDto.KNOWN &&
                            telemetrySampleIsFresh(currentSnapshot.motorTemperatureObservedAtMs?.milliseconds, nowMs)
                    }?.value?.value
                MobileVescRideWarningDto.MOSFET_TEMPERATURE -> currentSnapshot.controllerTemperature
                    ?.takeIf {
                        it.source == MobileValueSourceDto.REPORTED && it.quality == MobileValueQualityDto.KNOWN &&
                            telemetrySampleIsFresh(currentSnapshot.controllerTemperatureObservedAtMs?.milliseconds, nowMs)
                    }?.value?.value
                else -> null
            }
            if (componentTemperatureWarning) componentSpecific else {
                listOfNotNull(
                    currentSnapshot.controllerTemperature?.takeIf {
                        telemetrySampleIsFresh(currentSnapshot.controllerTemperatureObservedAtMs?.milliseconds, nowMs)
                    }?.value?.value,
                    currentSnapshot.motorTemperature?.takeIf {
                        telemetrySampleIsFresh(currentSnapshot.motorTemperatureObservedAtMs?.milliseconds, nowMs)
                    }?.value?.value,
                    currentSnapshot.batteryTemperature?.takeIf {
                        telemetrySampleIsFresh(currentSnapshot.batteryTemperatureObservedAtMs?.milliseconds, nowMs)
                    }?.value?.value,
                ).maxOrNull()
            }
        }
        val fallbackTemperatureText = if (liveTelemetryFresh) {
            fallbackTemperatureValue?.let { rideTemperatureDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" } } ?: unavailable
        } else unavailable
        val headroomText = (headroom as? MobileRiderHeadroomValueDto.Available)?.let {
            "${ridePermillePercentLabel(it.permille.toLong()).text}%"
        } ?: unavailable
        val vescVoltageText = liveSnapshot?.voltage?.value?.value?.let {
            rideVoltageDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" }
        } ?: unavailable
        val motorCurrentText = liveSnapshot?.motorCurrent?.value?.value?.let {
            rideCurrentDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" }
        } ?: unavailable
        val boardAngleText = liveSnapshot?.pitch?.value?.value?.let {
            rideAngleDisplay(it).let { d -> "${d.text}${d.unitSymbol}" }
        } ?: unavailable
        val vescTemperatureText = liveSnapshot?.controllerTemperature?.value?.value?.let {
            rideTemperatureDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" }
        } ?: unavailable
        val footpadTelemetry = footpadSnapshot?.footpad
        val footpadContactFresh = footpadTelemetry != null &&
            footpadSnapshot.footpadContactObservedAtMs?.milliseconds?.let { telemetrySampleIsFresh(it, nowMs) } == true
        val footpadText = when {
            footpadTelemetry == null -> ""
            footpadContactFresh && footpadTelemetry.contactState != null -> footpadText(footpadTelemetry)
            else -> context.getString(R.string.ride_footpad_contact_unavailable)
        }
        val vescMotorConfiguration = value.vescMotorConfiguration.takeIf {
            displayKind in setOf(DisplayKind.VESC, DisplayKind.STANDARD_VESC) && value.session?.connection?.token != null &&
                readiness == MobileConnectionReadinessDto.VERIFIED
        }
        val efficiencyProjection = efficiencyTrackerForFrame?.projection(
            nowMs,
            !liveTelemetryFresh || !efficiencyInputsFresh,
        )
        val efficiencyText = formatEfficiencyProjection(efficiencyProjection, useMetricUnits)
        val rangeLearningInput = MobileHorizonRangeLearningInputDto(
            isLive = (activeDemo != null && !activeDemo.inDropout) ||
                (active && readiness == MobileConnectionReadinessDto.VERIFIED && liveSnapshot != null),
            isStale = !liveTelemetryFresh,
            operatingState = liveSnapshot?.operatingState,
            chargeMode = liveSnapshot?.chargeMode?.value,
            packCapacityWh = liveSnapshot?.packCapacityWh,
            batteryReported = liveSnapshot?.batteryLevelReported?.let { reading ->
                MobileHorizonBatteryReadingDto(
                    percent = reading.value.value,
                    observedAtMs = liveSnapshot.batteryLevelReportedObservedAtMs?.milliseconds,
                )
            },
            batteryEstimated = liveSnapshot?.batteryLevelEstimated?.let { reading ->
                MobileHorizonBatteryReadingDto(
                    percent = reading.value.value,
                    observedAtMs = liveSnapshot.batteryLevelEstimatedObservedAtMs?.milliseconds,
                )
            },
            nowMs = nowMs,
        )
        val rangeSlotDecision = mobileResolveHorizonRangeSlotDecision(
            MobileHorizonRangeSlotInputDto(
                showEstimatedRange = displayPreferences.showEstimatedRange,
                warning = liveSnapshot?.vescWarning,
                learning = rangeLearningInput,
                efficiencyStatus = efficiencyProjection?.status,
                estimatedRangeMeters = efficiencyProjection?.estimatedRangeMeters,
            ),
        )
        val rangeText = when (rangeSlotDecision) {
            MobileHorizonRangeSlotDecisionDto.SHOW_RANGE -> efficiencyProjection?.estimatedRangeMeters?.let {
                RideMetricFormatting.rideDistance(context, it.toLong() * 1_000L, useMetricUnits)
            } ?: context.getString(R.string.ride_efficiency_unavailable)
            MobileHorizonRangeSlotDecisionDto.LEARNING_ELIGIBLE ->
                context.getString(R.string.ride_efficiency_learning)
            MobileHorizonRangeSlotDecisionDto.HIDE_FOR_THERMAL_WARNING,
            MobileHorizonRangeSlotDecisionDto.UNAVAILABLE,
            -> context.getString(R.string.ride_efficiency_unavailable)
        }
        val efficiencyIsStale = snapshot != null &&
            (!liveTelemetryFresh || (!charging && !efficiencyInputsFresh))

        val guidanceWarning = if (headroomFresh &&
            horizonRideMode == MobileHorizonRideModeDto.BALANCE &&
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
        val showRange = displayPreferences.showEstimatedRange &&
            rangeSlotDecision != MobileHorizonRangeSlotDecisionDto.HIDE_FOR_THERMAL_WARNING

        details = buildList {
            add(RideDetailReading(context.getString(R.string.speed), "$speed $rideSpeedUnit"))
            add(
                RideDetailReading(
                    context.getString(R.string.ride_horizon_efficiency),
                    if (efficiencyIsStale) context.getString(R.string.ride_efficiency_stale) else efficiencyText,
                ),
            )
            if (showRange) {
                add(
                    RideDetailReading(
                        context.getString(R.string.ride_horizon_estimated_range),
                        if (efficiencyIsStale) context.getString(R.string.ride_efficiency_stale) else rangeText,
                    ),
                )
            } else {
                add(RideDetailReading(promotedTemperatureLabel, fallbackTemperatureText))
            }
            if (liveTelemetryFresh && horizonRideMode == MobileHorizonRideModeDto.BALANCE) {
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
                        liveSnapshot?.motorTemperature?.value?.value?.let {
                            rideTemperatureDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" }
                        } ?: unavailable,
                    ),
                )
                add(RideDetailReading(ui.label("vesc.metric.trip"), recordingTripText()))
                add(RideDetailReading(ui.label("vesc.metric.ride_time"), recordingDurationText()))
            }
            if (identity?.protocol == MobileProtocolFamilyDto.CATALOG && liveSnapshot != null) {
                liveSnapshot.batteryCurrent?.value?.let { current ->
                    add(
                        RideDetailReading(
                            context.getString(R.string.ride_tile_battery_current),
                            TelemetryValueFormatting.current(context, current),
                        ),
                    )
                }
                if (liveSnapshot.motorCurrent?.value != null) {
                    add(RideDetailReading(context.getString(R.string.ride_tile_motor_current), motorCurrentText))
                }
                if (liveSnapshot.controllerTemperature?.value != null) {
                    add(RideDetailReading(context.getString(R.string.ride_tile_controller_temperature), vescTemperatureText))
                }
                liveSnapshot.motorTemperature?.value?.value?.let { temp ->
                    add(
                        RideDetailReading(
                            context.getString(R.string.ride_tile_motor_temperature),
                            rideTemperatureDisplay(temp).let { d -> "${d.text} ${d.unitSymbol}" },
                        ),
                    )
                }
            }
            vescMotorConfiguration?.seriesCells?.let { cells ->
                add(RideDetailReading(ui.label("vesc.configuration.mc.si_battery_cells"), "${cells}S"))
            }
            vescMotorConfiguration?.batteryType?.let { type ->
                val choice = when (type) {
                    VescBatteryType.LI_ION -> ui.label("vesc.configuration.choice.mc.si_battery_type.0")
                    VescBatteryType.LI_IRON -> ui.label("vesc.configuration.choice.mc.si_battery_type.1")
                    VescBatteryType.LEAD_ACID -> ui.label("vesc.configuration.choice.mc.si_battery_type.2")
                    VescBatteryType.OTHER -> null
                }
                choice?.let { add(RideDetailReading(ui.label("vesc.configuration.mc.si_battery_type"), it)) }
            }
            vescMotorConfiguration?.configuredCapacityMah?.let { capacity ->
                val capacityText = preciseFormat(capacity.toDouble() / 1000.0) + " Ah"
                val energyText = vescMotorConfiguration.ratedPackEnergyWh?.let { " · $it Wh" }.orEmpty()
                add(RideDetailReading(ui.label("vesc.configuration.mc.si_battery_ah"), capacityText + energyText))
            }
            vescMotorConfiguration?.wheelDiameterMicrometres?.let { diameter ->
                add(RideDetailReading(ui.label("vesc.drivetrain.wheel_diameter"), preciseFormat(diameter.toDouble() / 1000.0) + " mm"))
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
                        val hasDuration = when (estimate?.phase) {
                            is MobileChargeEstimatePhaseDto.Available,
                            is MobileChargeEstimatePhaseDto.CollectingSamples -> true
                            MobileChargeEstimatePhaseDto.Full,
                            MobileChargeEstimatePhaseDto.Balancing,
                            MobileChargeEstimatePhaseDto.Stale,
                            is MobileChargeEstimatePhaseDto.Unavailable,
                            is MobileChargeEstimatePhaseDto.Failed,
                            null,
                            -> false
                        }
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
                        if (displayKind != DisplayKind.STANDARD_VESC && showRange) {
                            add(RideDetailReading(context.getString(R.string.temperature), thermalText))
                        }
                    is MobileRiderDashboardMetricDescriptorDto.LimpHomeRange -> Unit
                }
            }
        }

        val showInstruments = when (classificationRequirement) {
            MobileVehicleClassificationRequirementDto.PENDING,
            MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED ->
                true
            MobileVehicleClassificationRequirementDto.RESOLVED, null ->
                readiness == MobileConnectionReadinessDto.VERIFIED || snapshot != null || displayKind != DisplayKind.UNKNOWN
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
            footpadSnapshot = footpadSnapshot,
            powerFlow = powerFlow,
            bms = liveBms,
            speed = speed,
            speedFresh = speedFresh,
            powerAvailable = powerFresh,
            telemetryFresh = liveTelemetryFresh,
            headroomFresh = headroomFresh,
            traceProjection = traceProjection,
            sessionPeaks = sessionPeaks,
            headroom = headroom,
            voltageText = voltageText,
            powerText = power?.let { rideHorizonPowerFlowDisplay(it.value).let { d -> "${d.text} ${d.unitSymbol}" } } ?: unavailable,
            thermalText = thermalText,
            batteryReading = battery,
            vescVoltage = vescVoltageText,
            footpad = footpadText,
            nowMs = nowMs,
            bannerWarning = bannerWarning,
            activeRideWarningSeverity = activeRideWarningSeverity,
            contextVehicleKind = contextVehicleKind,
            thermalReadback = thermal,
            efficiencyText = efficiencyText,
            showRange = showRange,
            finalMetricText = if (showRange) rangeText else fallbackTemperatureText,
            finalMetricLabel = if (showRange) context.getString(R.string.ride_horizon_estimated_range) else promotedTemperatureLabel,
        )

        refreshOpenDetailsDialog()
    }

    /** Present the connected vehicle's Rust recording. Another open ride stays off these instruments. */
    fun renderRecording(value: MobileRideMapCoreSnapshotDto?) {
        recordingSnapshot = value
        if (demoState != null) return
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
                val peaks = if (latestPresentation?.sessionBacked == true) {
                    resolveSessionState()?.deviceCockpitSessionPeaks() ?: EMPTY_SESSION_PEAKS
                } else {
                    cockpitTracker?.sessionPeaks() ?: EMPTY_SESSION_PEAKS
                }
                strip.update(effectivePalette(), recordingTripText(), peaks, displayPreferences.useMetricUnits)
            }
        }
        val current = latestPresentation
        val readiness = current?.session?.connection?.readiness
        val rawSnapshot = current?.telemetry.takeIf { readiness == MobileConnectionReadinessDto.VERIFIED }
        val nowMs = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        val liveFresh = rawSnapshot != null && telemetrySampleIsFresh(rawSnapshot.atMs?.milliseconds, nowMs)
        val snapshot = rawSnapshot.takeIf { liveFresh }
        val tripText = resolveHorizonTripText(snapshot, null, liveFresh)
        setHorizonQuantity(horizonTripValueView, tripText)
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
            return RideMetricFormatting.rideDistance(context, activeDemo.frame.tripDistanceMm, displayPreferences.useMetricUnits)
        }
        val snapshot = recordingForThisVehicle()
        val statistics = snapshot?.liveActivityStatistics
        return if (snapshot != null && snapshot.summary.pointCount > 0UL && statistics != null) {
            RideMetricFormatting.rideDistance(context, statistics.distanceMillimetres, displayPreferences.useMetricUnits)
        } else {
            context.getString(R.string.unavailable)
        }
    }

    private fun recordingDurationText(): String = recordingForThisVehicle()?.liveActivityStatistics
        ?.let { RideMetricFormatting.duration(it.durationMilliseconds) } ?: context.getString(R.string.unavailable)

    /** Apply the independent Rust-normalized phone GPS speed readback. */
    fun renderPhoneSpeed(value: MobilePhoneLocationReadbackDto) {
        phoneSpeedReadback = value
        if (demoState != null) return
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
        syncHorizonAnimator()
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
            val normalTimestamps = listOfNotNull(
                atMs,
                snapshot?.speedObservedAtMs?.milliseconds,
                snapshot?.controllerTemperatureObservedAtMs?.milliseconds,
                snapshot?.motorTemperatureObservedAtMs?.milliseconds,
                snapshot?.batteryTemperatureObservedAtMs?.milliseconds,
                snapshot?.ebikeAssistLevelObservedAtMs?.milliseconds,
                snapshot?.let {
                    if (it.batteryLevelReported != null) it.batteryLevelReportedObservedAtMs?.milliseconds
                    else it.batteryLevelEstimatedObservedAtMs?.milliseconds
                },
                snapshot?.pwmObservedAtMs?.milliseconds,
                snapshot?.footpadContactObservedAtMs?.milliseconds,
                snapshot?.footpadAdc1ObservedAtMs?.milliseconds,
                snapshot?.footpadAdc2ObservedAtMs?.milliseconds,
            )
            val powerTimestamps = listOfNotNull(
                snapshot?.powerObservedAtMs?.milliseconds,
                snapshot?.batteryCurrentObservedAtMs?.milliseconds,
                snapshot?.voltageObservedAtMs?.milliseconds,
            )
            val anyExpired = normalTimestamps.any { !telemetrySampleIsFresh(it, nowMs) } ||
                powerTimestamps.any { !powerFlowSampleIsFresh(it, nowMs) }
            if (anyExpired) {
                render(current, latestChargeEstimate)
            } else {
                val nextExpiration = normalTimestamps.map { it + TELEMETRY_STALE_AFTER_MS + 1UL } +
                    powerTimestamps.map { it + POWER_FLOW_FRESHNESS_MS + 1UL }
                nextExpiration.minOrNull()?.let { scheduleStalenessRefreshAt(it, nowMs) }
            }
        }
    }

    override fun onVisibilityChanged(changedView: View, visibility: Int) {
        super.onVisibilityChanged(changedView, visibility)
        syncHorizonAnimator()
    }

    override fun onWindowVisibilityChanged(visibility: Int) {
        super.onWindowVisibilityChanged(visibility)
        syncHorizonAnimator()
    }

    override fun onDetachedFromWindow() {
        detachedAfterAttach = true
        horizonAnimator?.cancel()
        horizonAnimator = null
        loadingPreferencesTarget = null
        loadingPreferencesGeneration += 1
        cancelStalenessRefresh()
        removeCallbacks(restoredBannerHideRunnable)
        detailsDialog?.dismiss()
        detailsDialog = null
        horizonBackdropDrawable?.release()
        closeTracker()
        closeDemoEfficiencyTracker()
        super.onDetachedFromWindow()
    }

    private fun cancelStalenessRefresh() {
        stalenessHandler.removeCallbacks(stalenessRefreshRunnable)
    }

    private fun scheduleStalenessRefreshAt(staleAtMs: ULong, nowMs: ULong) {
        cancelStalenessRefresh()
        val delayMs = if (staleAtMs > nowMs) (staleAtMs - nowMs).toLong() else 1L
        stalenessHandler.postDelayed(stalenessRefreshRunnable, delayMs)
    }

    private fun powerFlowSampleIsFresh(observedAtMs: ULong, nowMs: ULong): Boolean =
        observedAtMs <= nowMs && nowMs - observedAtMs <= POWER_FLOW_FRESHNESS_MS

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
                val factor = if (landscape) 0.45f else 0.92f
                speedView?.maxWidth = (contentWidth * factor).roundToInt().coerceAtLeast(ui.dp(100))
            }
            if (showInstruments && !landscape) {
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
        val surfaceToken = demoState?.presentation?.session?.connection?.token
            ?: latestPresentation?.session?.connection?.token
        return SurfaceKey(
            displayKind = displayKind,
            showInstruments = showInstruments,
            landscape = landscape,
            fontScaleClass = fontScaleClass,
            classificationRequirement = classificationRequirement,
            applicationDiscoveryFailed = applicationDiscoveryFailed,
            boardDistances = showsBoardDistances(),
            isDemo = demoState != null,
            horizonRideMode = horizonRideMode,
            resolvedVehicleKind = resolvedVehicleKind,
            connectionGeneration = surfaceToken?.generation,
            platformIdentifier = surfaceToken?.platformIdentifier,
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

    private fun horizonFootpadContactLabel(summary: MobileHorizonFootpadContactSummaryDto): String = when (summary) {
        MobileHorizonFootpadContactSummaryDto.BOTH_ACTIVE -> ui.label("footpad.contact.both")
        MobileHorizonFootpadContactSummaryDto.LEFT_ONLY -> ui.label("footpad.contact.left")
        MobileHorizonFootpadContactSummaryDto.RIGHT_ONLY -> ui.label("footpad.contact.right")
        MobileHorizonFootpadContactSummaryDto.NO_CONTACT -> ui.label("footpad.contact.none")
        MobileHorizonFootpadContactSummaryDto.UNAVAILABLE -> context.getString(R.string.ride_footpad_contact_unavailable)
    }

    private fun footpadChannelDescription(
        milliunits: Int?,
        scaleMaxMilliunits: UShort?,
        observedAtMs: ULong?,
        nowMs: ULong,
        normalizedPermille: UShort,
        mode: MobileHorizonFootpadRidgeModeDto,
    ): String {
        val available = mode == MobileHorizonFootpadRidgeModeDto.ANALOG &&
            milliunits != null &&
            scaleMaxMilliunits?.let { it > 0.toUShort() } == true &&
            observedAtMs?.let { telemetrySampleIsFresh(it, nowMs) } == true
        if (!available) return context.getString(R.string.ride_footpad_channel_unavailable)
        if (normalizedPermille == 0.toUShort()) {
            return context.getString(R.string.ride_footpad_channel_zero)
        }
        val wholePercent = normalizedPermille.toInt() / 10
        val tenthsPercent = normalizedPermille.toInt() % 10
        return context.getString(R.string.ride_footpad_channel_percent, wholePercent, tenthsPercent)
    }

    private fun createSurface(showInstruments: Boolean, landscape: Boolean) {
        removeAllViews()
        horizonAnimator?.cancel()
        horizonAnimator = null
        horizonAnimationStale = true
        horizonBackdropDrawable?.release()
        horizonBackdropDrawable = null
        headingPillView = null
        headingLogoView = null
        headingView = null
        horizonBatteryView = null
        horizonHeadroomView = null
        horizonPendingInstrumentView = null
        horizonPowerFlowView = null
        horizonTripValueView = null
        horizonPowerValueView = null
        horizonTempValueView = null
        horizonEfficiencyValueView = null
        horizonRangeValueView = null
        horizonRangeLabelView = null
        horizonStatusPill = null
        horizonDisclosureRow = null
        horizonMoreReadingsContainer = null
        footpadCockpitView = null
        sessionStripView = null
        tileDeckView = null
        warningBanner = null
        horizonHeroContainer = null
        horizonBackdropAccessibilityHost = null
        horizonHeaderView = null
        horizonSpeedContainerView = null
        horizonWashDrawable = null
        horizonEdgeView = null
        currentHorizonAlertLevel = HorizonAlertLevel.NONE
        speedView = null
        emptyStatusView = null
        demoBannerView = null
        demoBannerBadgeView = null
        demoDropoutButton = null
        demoExitButton = null
        demoParkedButton = null
        demoChargingButton = null
        lastSceneInk = null
        lastSceneLogoColor = null
        lastDemoBannerStyled = false

        val palette = HorizonTokens.PALETTE
        val isDemo = demoState != null
        val root = ui.column().apply {
            setPadding(ui.dp(16), ui.dp(4), ui.dp(16), ui.dp(10))
        }
        addView(root, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))

        val header = ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ui.dp(20), 0, ui.dp(12), 0)
        }
        val leftPill = ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
        }.also { headingPillView = it }
        headingLogoView = ImageView(context).apply {
            setImageDrawable(HorizonLogoDrawable())
            scaleType = ImageView.ScaleType.FIT_CENTER
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
            tag = "ride.horizon.logo"
        }.also {
            leftPill.addView(it, LinearLayout.LayoutParams(ui.dp(26), ui.dp(24)).apply { marginEnd = ui.dp(12) })
        }
        headingView = ui.text(identityTitle, 18f, true, HorizonTokens.INK).apply {
            typeface = cockpitSemiboldTypeface()
            letterSpacing = -0.025f
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
            contentDescription = "$identityTitle, $statusText"
        }
        leftPill.addView(headingView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        header.addView(leftPill, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(8) })

        if (onOpenDisplaySettings != null && showInstruments && !isDemo &&
            classificationRequirement != MobileVehicleClassificationRequirementDto.PENDING &&
            classificationRequirement != MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED
        ) {
            customizeView = ImageView(context).apply {
                scaleType = ImageView.ScaleType.FIT_CENTER
                setImageDrawable(HorizonHeaderIconDrawable(HorizonHeaderIconKind.SLIDERS, HorizonTokens.INK, ui.dp(24)))
                background = RippleDrawable(ColorStateList.valueOf(0x22FFF5E8), null, null)
                contentDescription = context.getString(R.string.ride_display_customize)
                tag = "ride.customize-display"
                isClickable = true
                isFocusable = true
                accessibilityDelegate = HorizonScreenChrome.buttonRoleDelegate
                setOnClickListener { onOpenDisplaySettings.invoke() }
            }.also { header.addView(it, LinearLayout.LayoutParams(ui.dp(44), ui.dp(44))) }
        } else {
            customizeView = null
        }

        val close = TextView(context).apply {
            text = "×"
            textSize = 22f
            gravity = Gravity.CENTER
            setTextColor(Color.TRANSPARENT)
            background = LayerDrawable(
                arrayOf(
                    RippleDrawable(ColorStateList.valueOf(0x22FFF5E8), null, null),
                    HorizonHeaderIconDrawable(HorizonHeaderIconKind.CLOSE, HorizonTokens.INK, ui.dp(24)),
                ),
            )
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
            accessibilityDelegate = HorizonScreenChrome.buttonRoleDelegate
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

        if (!showInstruments) {
            root.addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(44)))
            if (classificationRequirement == MobileVehicleClassificationRequirementDto.PENDING) {
                root.addView(
                    buildClassificationPendingBanner(palette, centered = true),
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
                )
                return
            }
            if (classificationRequirement == MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED) {
                root.addView(
                    buildClassificationSelectionBanner(palette, centered = true),
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
                )
                return
            }
            val empty = ui.column().apply { gravity = Gravity.CENTER }
            empty.addView(ui.icon(CutoutSymbol.RIDE, palette.muted, 40))
            empty.addView(ui.space(12))
            emptyStatusView = ui.text(statusText, 20f, true, palette.ink).also { empty.addView(it) }
            empty.addView(ui.space(18))
            empty.addView(HorizonScreenChrome.buildActionButton(context, context.getString(R.string.choose_device), primary = true, minHeightDp = 48, onClick = onChooseDevice))
            root.addView(empty, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
            return
        }

        root.setPadding(0, 0, 0, 0)
        createHorizonSurface(root, header, landscape, isDemo, palette)
    }

    private fun buildClassificationPendingBanner(
        palette: RideCockpitPalette,
        centered: Boolean,
    ): LinearLayout = ui.column().apply {
        gravity = Gravity.CENTER
        tag = "device.type.application-check"
        if (!centered) setPadding(0, ui.dp(8), 0, ui.dp(8))
        if (!applicationDiscoveryFailed) addView(ProgressBar(context))
        emptyStatusView = ui.text(statusText, if (centered) 20f else 16f, true, palette.ink).apply {
            gravity = Gravity.CENTER
        }.also { addView(it) }
        if (applicationDiscoveryFailed) {
            addView(
                HorizonScreenChrome.buildActionButton(
                    context,
                    ui.label("device.type.back_to_connect"),
                    primary = false,
                    minHeightDp = 48,
                    onClick = onDisconnect,
                ),
            )
        }
    }

    private fun buildClassificationSelectionBanner(
        palette: RideCockpitPalette,
        centered: Boolean,
    ): LinearLayout = ui.column().apply {
        gravity = Gravity.CENTER
        tag = "device.type.selection"
        if (!centered) setPadding(0, ui.dp(8), 0, ui.dp(8))
        addView(ui.text(ui.label("device.type.choose.explanation"), if (centered) 18f else 15f, color = palette.muted).apply {
            gravity = Gravity.CENTER
        })
        addView(ui.space(if (centered) 16 else 10))
        addView(
            HorizonScreenChrome.buildActionButton(
                context,
                ui.label("device.type.choose"),
                primary = true,
                tag = "ride.choose-vehicle-kind",
                minHeightDp = 48,
                onClick = onChooseVehicleKind,
            ),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
    }

    private fun buildDemoBanner(palette: RideCockpitPalette): LinearLayout {
        val banner = ui.row().apply {
            tag = "demo_mode_banner"
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ui.dp(8), ui.dp(4), ui.dp(8), ui.dp(4))
            accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
        }.also { demoBannerView = it }
        val badge = ui.text(context.getString(R.string.demo_banner_badge), 11f, true).apply {
            setPadding(ui.dp(8), ui.dp(5), ui.dp(8), ui.dp(5))
            setSingleLine(true)
            maxLines = 1
        }.also { demoBannerBadgeView = it }
        val parked = ui.action("", primary = false) {
            demoState?.onSetParked?.invoke(demoState?.parked != true)
        }.apply {
            tag = "demo_mode_parked_toggle"
            textSize = 11.5f
            setSingleLine(true)
            maxLines = 1
            includeFontPadding = false
            minimumHeight = ui.dp(34)
            minHeight = ui.dp(34)
            setPadding(ui.dp(9), 0, ui.dp(9), 0)
        }.also { demoParkedButton = it }
        val charging = ui.action("", primary = false) {
            demoState?.onSetCharging?.invoke(demoState?.charging != true)
        }.apply {
            tag = "demo.charging"
            textSize = 11.5f
            setSingleLine(true)
            maxLines = 1
            includeFontPadding = false
            minimumHeight = ui.dp(34)
            minHeight = ui.dp(34)
            setPadding(ui.dp(9), 0, ui.dp(9), 0)
        }.also { demoChargingButton = it }
        val dropout = ui.action(context.getString(R.string.demo_signal_dropout), primary = false) {
            demoState?.onTriggerDropout?.invoke()
        }.apply {
            tag = "demo_trigger_dropout"
            textSize = 11.5f
            setSingleLine(true)
            maxLines = 1
            includeFontPadding = false
            minimumHeight = ui.dp(34)
            minHeight = ui.dp(34)
            setPadding(ui.dp(9), 0, ui.dp(9), 0)
        }.also { demoDropoutButton = it }
        val exit = ui.action(context.getString(R.string.demo_exit_button), primary = false) {
            demoState?.onExitDemo?.invoke()
        }.apply {
            tag = "demo_exit_button"
            textSize = 11.5f
            setSingleLine(true)
            maxLines = 1
            includeFontPadding = false
            minimumHeight = ui.dp(34)
            minHeight = ui.dp(34)
            setPadding(ui.dp(9), 0, ui.dp(9), 0)
        }.also { demoExitButton = it }
        banner.addView(badge, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = ui.dp(5) })
        banner.addView(parked, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = ui.dp(5) })
        banner.addView(charging, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = ui.dp(5) })
        banner.addView(dropout, LinearLayout.LayoutParams(0, -2, 1f).apply { marginEnd = ui.dp(5) })
        banner.addView(exit, LinearLayout.LayoutParams(-2, -2))
        styleDemoBanner(palette)
        return banner
    }

    private fun styleDemoBanner(palette: RideCockpitPalette) {
        if (demoBannerView == null) return
        val parkedLabel = context.getString(if (demoState?.parked == true) R.string.demo_parked else R.string.demo_riding)
        demoParkedButton?.apply {
            if (text.toString() != parkedLabel) {
                text = parkedLabel
            }
            val expectedDescription = "Vehicle state: $parkedLabel. Tap to change."
            if (contentDescription?.toString() != expectedDescription) {
                contentDescription = expectedDescription
            }
        }
        val supportsCharging = demoState?.supportsCharging == true
        val chargingLabel = context.getString(
            if (demoState?.charging == true) R.string.demo_charging else R.string.demo_charge,
        )
        demoChargingButton?.apply {
            visibility = if (supportsCharging) View.VISIBLE else View.GONE
            if (text.toString() != chargingLabel) {
                text = chargingLabel
            }
            val expectedDescription = "Vehicle state: $chargingLabel. Tap to change."
            if (contentDescription?.toString() != expectedDescription) {
                contentDescription = expectedDescription
            }
        }
        if (lastDemoBannerStyled) return
        lastDemoBannerStyled = true
        demoBannerView?.background = null
        demoBannerBadgeView?.apply {
            background = cockpitCardDrawable(context, HorizonChromeColors.PEACH, HorizonChromeColors.PEACH, radiusDp = 14f, strokeDp = 0f)
            setTextColor(HorizonChromeColors.BANNER_INK)
        }
        demoParkedButton?.apply {
            setTextColor(HorizonChromeColors.INK)
            background = cockpitCardDrawable(
                context,
                HorizonChromeColors.ELEVATED_SURFACE,
                HorizonChromeColors.DIVIDER,
                radiusDp = 17f,
                strokeDp = 1f,
            )
        }
        demoChargingButton?.apply {
            setTextColor(HorizonChromeColors.INK)
            background = cockpitCardDrawable(
                context,
                HorizonChromeColors.ELEVATED_SURFACE,
                HorizonChromeColors.DIVIDER,
                radiusDp = 17f,
                strokeDp = 1f,
            )
        }
        demoDropoutButton?.apply {
            setTextColor(HorizonChromeColors.INK)
            background = RippleDrawable(
                ColorStateList.valueOf(0x22FFF5E8),
                cockpitCardDrawable(
                    context,
                    HorizonChromeColors.ELEVATED_SURFACE,
                    HorizonChromeColors.DIVIDER,
                    radiusDp = 17f,
                    strokeDp = 1f,
                ),
                null,
            )
        }
        demoExitButton?.apply {
            setTextColor(HorizonChromeColors.BANNER_INK)
            background = RippleDrawable(
                ColorStateList.valueOf(0x2217121E),
                cockpitCardDrawable(
                    context,
                    HorizonChromeColors.PEACH,
                    HorizonChromeColors.PEACH,
                    radiusDp = 17f,
                    strokeDp = 0f,
                ),
                null,
            )
        }
    }

    private fun createHorizonSurface(
        root: LinearLayout,
        header: LinearLayout,
        landscape: Boolean,
        isDemo: Boolean,
        palette: RideCockpitPalette,
    ) {
        val effectiveWidth = if (geometryWidth > 0) geometryWidth else resources.displayMetrics.widthPixels
        val backdrop = HorizonBackdropDrawable(context, season = horizonSeason, skyTime = horizonSkyTime).also { horizonBackdropDrawable = it }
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
                tag = "ride.horizon.backdrop"
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
            }.also { horizonBackdropAccessibilityHost = it }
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
                tag = "ride.horizon.backdrop"
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
            }.also {
                horizonHeroContainer = it
                horizonBackdropAccessibilityHost = it
            }
            val headerTop = horizonTopInsetPx + (12f * sy).roundToInt()
            horizonHeaderView = header
            heroContainer.addView(
                header,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(44), Gravity.TOP).apply {
                    topMargin = headerTop
                },
            )
            val maxSpeedWidth = (effectiveWidth - ui.dp(24)).coerceAtLeast(ui.dp(140))
            val speedPointSizeSp = ((effectiveWidth / resources.displayMetrics.density) * (139f / 390f))
                .roundToInt()
                .coerceIn(96, 154)
            val speedBlock = horizonSpeedBlock(maxTextWidthPx = maxSpeedWidth, maxPointSizeSp = speedPointSizeSp)
                .also { horizonSpeedContainerView = it }
            val demoBannerTop = headerTop + ui.dp(46)
            val speedTop = if (isDemo) {
                maxOf(horizonTopInsetPx + (108f * sy).roundToInt(), demoBannerTop + ui.dp(44))
            } else {
                horizonTopInsetPx + (62f * sy).roundToInt()
            }
            heroContainer.addView(
                speedBlock,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP).apply {
                    topMargin = speedTop
                },
            )
            if (isDemo) {
                heroContainer.addView(
                    buildDemoBanner(palette),
                    FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP).apply {
                        leftMargin = ui.dp(16)
                        rightMargin = ui.dp(16)
                        topMargin = demoBannerTop
                    },
                )
            }
            warning.minimumHeight = (34f * sy).roundToInt()
            val warningTop = maxOf(
                horizonTopInsetPx + (240f * sy).roundToInt(),
                horizonTopInsetPx + (244f * sy).roundToInt(),
            )
            heroContainer.addView(
                warning,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP).apply {
                    topMargin = warningTop
                },
            )
            content.addView(heroContainer, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, heroHeightPx))

            val lowerPanel = ui.column().apply {
                setBackgroundColor(Color.TRANSPARENT)
                setPadding(ui.dp(24), ui.dp(8), ui.dp(24), ui.dp(24))
            }
            populateHorizonLowerPanel(lowerPanel)
            content.addView(lowerPanel, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))

            scroll.addView(
                content,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            root.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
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
        val headerTop = horizonTopInsetPx + (12f * sy).roundToInt()
        (horizonHeaderView?.layoutParams as? FrameLayout.LayoutParams)?.let { params ->
            if (params.topMargin != headerTop) {
                params.topMargin = headerTop
                horizonHeaderView?.layoutParams = params
                changed = true
            }
        }
        val demoBannerTop = headerTop + ui.dp(46)
        (demoBannerView?.layoutParams as? FrameLayout.LayoutParams)?.let { params ->
            if (params.topMargin != demoBannerTop) {
                params.topMargin = demoBannerTop
                demoBannerView?.layoutParams = params
                changed = true
            }
        }
        val effectiveWidth = widthPx.coerceAtLeast(ui.dp(140))
        val speedPointSizeSp = ((effectiveWidth / resources.displayMetrics.density) * (139f / 390f))
            .roundToInt()
            .coerceIn(96, 154)
        val speedTop = if (isDemo) {
            maxOf(horizonTopInsetPx + (108f * sy).roundToInt(), demoBannerTop + ui.dp(44))
        } else {
            horizonTopInsetPx + (62f * sy).roundToInt()
        }
        (horizonSpeedContainerView?.layoutParams as? FrameLayout.LayoutParams)?.let { params ->
            if (params.topMargin != speedTop) {
                params.topMargin = speedTop
                horizonSpeedContainerView?.layoutParams = params
                changed = true
            }
        }
        (warningBanner?.layoutParams as? FrameLayout.LayoutParams)?.let { params ->
            val targetTop = maxOf(
                horizonTopInsetPx + (240f * sy).roundToInt(),
                horizonTopInsetPx + (244f * sy).roundToInt(),
            )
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
        val maxShare = if (isDemo) 0.72f else (470f / 722f)
        return horizonTopInsetPx + minOf(naturalHeroHeight, (safeH * maxShare).roundToInt()).coerceAtLeast(ui.dp(300))
    }

    private fun horizonSpeedBlock(maxTextWidthPx: Int, maxPointSizeSp: Int): FrameLayout = FrameLayout(context).apply {
        // Match SVG baselines independently of Android font ascent and descent.
        // Larger accessibility text retains its natural height and can scroll.
        val speedStack = object : FrameLayout(context) {
            override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
                super.onLayout(changed, left, top, right, bottom)
                val scale = (right - left).toFloat() / ui.dp(390)
                val speed = speedView ?: return
                val unit = horizonUnitView ?: return
                val subtitle = unit.parent as? LinearLayout ?: return
                val speedY = (ui.dp(129) * scale).roundToInt() - speed.baseline
                speed.layout(speed.left, speedY, speed.right, speedY + speed.measuredHeight)
                val subtitleY = if (resources.configuration.fontScale > 1.1f) speed.bottom
                    else (ui.dp(161) * scale).roundToInt() - unit.baseline
                subtitle.layout(subtitle.left, subtitleY, subtitle.right, subtitleY + subtitle.measuredHeight)
                val pill = horizonStatusPill ?: return
                val pillY = maxOf((ui.dp(182) * scale).roundToInt(), subtitle.bottom + ui.dp(6))
                pill.layout(pill.left, pillY, pill.right, pillY + pill.measuredHeight)
            }
        }.apply {
            minimumHeight = ui.dp(222)
            clipChildren = false
            clipToPadding = false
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
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )

            val subtitleRow = ui.row().apply { gravity = Gravity.CENTER_HORIZONTAL }
            val unit = ui.text(
                RideMetricFormatting.rideSpeedUnit(context, displayPreferences.useMetricUnits),
                21f,
                true,
                HorizonTokens.INK,
            ).apply {
                tag = "ride.hero.speed.unit"
                horizonUnitView = this
                typeface = cockpitSemiboldTypeface()
                includeFontPadding = false
                gravity = Gravity.CENTER
                setSingleLine(true)
                maxLines = 1
                setShadowLayer(4f, 0f, 1.5f, HORIZON_TEXT_SHADOW)
            }
            val stateLabel = ui.text(
                "",
                21f,
                true,
                HorizonTokens.INK,
            ).apply {
                tag = "ride.hero.speed.state"
                horizonStateLabelView = this
                typeface = cockpitSemiboldTypeface()
                includeFontPadding = false
                gravity = Gravity.CENTER
                setSingleLine(true)
                maxLines = 1
                setShadowLayer(4f, 0f, 1.5f, HORIZON_TEXT_SHADOW)
            }
            subtitleRow.addView(unit)
            subtitleRow.addView(stateLabel)
            addView(
                subtitleRow,
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply { topMargin = ui.dp(142) },
            )
            horizonStatusPill = ui.text("", 16f, true, HorizonTokens.INK).apply {
                gravity = Gravity.CENTER
                setPadding(ui.dp(16), ui.dp(6), ui.dp(16), ui.dp(6))
                background = cockpitCardDrawable(context, 0xB51B1B24.toInt(), 0x00FFFFFF, radiusDp = 14f, strokeDp = 0f)
                visibility = GONE
                tag = "ride.hero.context"
            }
            addView(horizonStatusPill, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply { topMargin = ui.dp(182) })
        }.also { horizonSpeedStackView = it }
        val chargingArc = HorizonChargingArcView(context).apply {
            visibility = GONE
            tag = "ride.hero.charging_arc"
        }.also { horizonChargingArcView = it }
        addView(chargingArc, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(186), Gravity.CENTER_HORIZONTAL or Gravity.TOP))
        addView(speedStack, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER_HORIZONTAL or Gravity.TOP))
    }

    private fun updateHorizonSceneInk() {
        val backdrop = horizonBackdropDrawable
        val ink = backdrop?.sceneInk() ?: HorizonTokens.INK
        val isDay = ink == 0xFF102238.toInt()
        val logoColor = if (isDay) ink else (backdrop?.sceneAccent() ?: HorizonTokens.PEACH)
        if (lastSceneInk != ink) {
            lastSceneInk = ink
            headingView?.setTextColor(ink)
            speedView?.setTextColor(ink)
            horizonUnitView?.setTextColor(ink)
            horizonStateLabelView?.setTextColor(ink)
            horizonChargingArcView?.setSceneInk(ink, isDay)
            val ripple = ColorStateList.valueOf(cockpitColorWithAlpha(ink, .13f))
            customizeView?.apply {
                setImageDrawable(HorizonHeaderIconDrawable(HorizonHeaderIconKind.SLIDERS, ink, ui.dp(24)))
                background = RippleDrawable(ripple, null, null)
                setPadding(0, 0, 0, 0)
            }
            closeView?.apply {
                setTextColor(Color.TRANSPARENT)
                background = LayerDrawable(arrayOf(
                    RippleDrawable(ripple, null, null),
                    HorizonHeaderIconDrawable(HorizonHeaderIconKind.CLOSE, ink, ui.dp(24)),
                ))
            }
        }
        if (lastSceneLogoColor != logoColor) {
            lastSceneLogoColor = logoColor
            headingLogoView?.setImageDrawable(HorizonLogoDrawable(logoColor))
        }
    }

    private fun populateHorizonLowerPanel(panel: LinearLayout) {
        val summary = ui.row().apply { gravity = Gravity.CENTER_VERTICAL; minimumHeight = ui.dp(108) }
        val railGap = if (horizonRideLayoutProjection?.showsPowerFlow == true) 26 else 42
        if (horizonRideLayoutProjection?.showsPowerFlow == true) {
            horizonPowerFlowView = HorizonPowerFlowView(context).also { flow ->
                summary.addView(flow, LinearLayout.LayoutParams(0, ui.dp(108), 166f).apply { marginEnd = ui.dp(railGap) })
            }
            horizonHeadroomView = null
        } else if (horizonRideLayoutProjection?.showsHeadroom == true) {
            val headroom = HorizonHeadroomView(context).also { horizonHeadroomView = it }
            summary.addView(headroom, LinearLayout.LayoutParams(0, ui.dp(108), 1f).apply { marginEnd = ui.dp(railGap) })
            horizonPowerFlowView = null
        } else if (
            classificationRequirement == MobileVehicleClassificationRequirementDto.PENDING ||
            classificationRequirement == MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED
        ) {
            val pending = buildHorizonPendingInstrument().also { horizonPendingInstrumentView = it }
            summary.addView(pending, LinearLayout.LayoutParams(0, ui.dp(108), 1f).apply { marginEnd = ui.dp(railGap) })
            horizonPowerFlowView = null
            horizonHeadroomView = null
        } else {
            horizonPowerFlowView = null
            horizonHeadroomView = null
            horizonPendingInstrumentView = null
        }
        val battery = HorizonBatteryView(context, ::showDetails).also { horizonBatteryView = it }
        summary.addView(battery, LinearLayout.LayoutParams(0, ui.dp(108), if (horizonRideLayoutProjection?.showsPowerFlow == true) 150f else 1f))
        horizonStandardSummaryRow = summary
        panel.addView(summary, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        if (classificationRequirement == MobileVehicleClassificationRequirementDto.PENDING) {
            panel.addView(
                buildClassificationPendingBanner(HorizonTokens.PALETTE, centered = false),
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(18)
                },
            )
        } else if (classificationRequirement == MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED) {
            panel.addView(
                buildClassificationSelectionBanner(HorizonTokens.PALETTE, centered = false),
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(18)
                },
            )
        }

        val chargeSummary = object : LinearLayout(context) {
            override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
                super.onLayout(changed, left, top, right, bottom)
                if (resources.configuration.fontScale > 1.1f) return
                for (i in 0 until childCount) {
                    val col = getChildAt(i) as? LinearLayout ?: continue
                    col.layout(col.left, 0, col.right, height)
                    for (j in 0 until col.childCount) {
                        val child = col.getChildAt(j)
                        val baseline = when (j) { 0 -> 15; 1 -> 72; else -> 104 }
                        val y = if (child is TextView) ui.dp(baseline) - child.baseline else ui.dp(95)
                        child.layout(child.left, y, child.right, y + child.measuredHeight)
                    }
                }
            }
        }.apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ui.dp(108)
            visibility = GONE
            val leftCol = ui.column().apply {
                addView(ui.text("Pack voltage", 16f, false, HorizonTokens.MUTED))
                addView(
                    ui.text("—", 47f, true, HorizonTokens.INK).apply {
                        fontFeatureSettings = "tnum"
                        tag = "ride.horizon.charge.voltage"
                    }.also { horizonChargeVoltageView = it },
                )
            }
            val rightCol = ui.column().apply {
                gravity = Gravity.END
                addView(
                    ui.text(context.getString(R.string.ride_horizon_charge_power), 16f, false, HorizonTokens.MUTED).apply {
                        gravity = Gravity.END
                    }.also { horizonChargeRightLabelView = it },
                )
                addView(
                    ui.text("—", 47f, true, HorizonTokens.INK).apply {
                        gravity = Gravity.END
                        fontFeatureSettings = "tnum"
                    }.also { horizonChargeRightValueView = it },
                )
                addView(
                    ui.text("Unavailable", 14f, false, HorizonTokens.MUTED).apply {
                        gravity = Gravity.END
                    }.also { horizonChargeRightSubtitleView = it },
                )
                addView(
                    HorizonBatteryBarView(context).apply {
                        visibility = GONE
                    }.also { horizonChargeRightBar = it },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(10)).apply {
                        topMargin = ui.dp(4)
                    },
                )
            }
            addView(leftCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(18) })
            addView(rightCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }.also { horizonChargeSummaryRow = it }
        panel.addView(chargeSummary, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        panel.addView(
            View(context).apply { setBackgroundColor(HorizonTokens.DIVIDER) },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(1).coerceAtLeast(1)).apply {
                topMargin = ui.dp(23)
                bottomMargin = ui.dp(14)
            },
        )

        val metricsRow = object : LinearLayout(context) {
            override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
                super.onLayout(changed, left, top, right, bottom)
                // Coordinates are relative to the 24-point inset and divider + 15.
                // Accessibility sizes use the natural flowing measurement instead.
                if (resources.configuration.fontScale > 1.1f) return
                val balance = horizonBalanceSummary
                val anchors = if (balance) floatArrayOf(29f, 119f, 215f, 308f)
                    else floatArrayOf(0f, 117f, 342f)
                val scale = width / 342f
                val visibleCells = (0 until childCount).map { getChildAt(it) }.filter { it.visibility != GONE }
                for ((index, child) in visibleCells.withIndex()) {
                    val cell = child as? LinearLayout ?: continue
                    val anchor = anchors.getOrElse(index) { 342f } * scale
                    val alignment = if (balance) Gravity.CENTER_HORIZONTAL
                        else if (index == visibleCells.lastIndex) Gravity.END else Gravity.START
                    for (childIndex in 0 until cell.childCount) {
                        val text = cell.getChildAt(childIndex) as? TextView ?: continue
                        text.gravity = alignment
                        val baseline = when (childIndex) {
                            0 -> if (balance) 14f else 23f
                            1 -> if (balance) 50f else 63f
                            else -> 73f
                        }
                        val cellWidth = if (childIndex != 1) cell.width else if (alignment == Gravity.CENTER_HORIZONTAL) {
                            minOf(cell.width, (2f * minOf(anchor, width - anchor)).roundToInt())
                        } else if (alignment == Gravity.END) minOf(cell.width, anchor.roundToInt())
                        else minOf(cell.width, (width - anchor).roundToInt())
                        text.measure(
                            View.MeasureSpec.makeMeasureSpec(cellWidth.coerceAtLeast(1), View.MeasureSpec.EXACTLY),
                            View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED),
                        )
                        val x = when (alignment) {
                            Gravity.CENTER_HORIZONTAL -> (anchor - cellWidth / 2f).roundToInt()
                            Gravity.END -> (anchor - cellWidth).roundToInt()
                            else -> anchor.roundToInt()
                        }.coerceIn(0, (width - cellWidth).coerceAtLeast(0))
                        val y = ui.dp(baseline.toInt()) - text.baseline
                        text.layout(x - cell.left, y, x - cell.left + cellWidth, y + text.measuredHeight)
                    }
                }
            }
        }.apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.TOP
            minimumHeight = ui.dp(82)
            clipChildren = false
            clipToPadding = false
        }
        horizonMetricUnitViews.clear()
        horizonTripValueView = addHorizonMetricCell(metricsRow, R.string.ride_tile_trip_distance, "ride.horizon.metric.trip", weight = 1f, addStartGap = false)
        if (horizonRideLayoutProjection?.showsPowerFlow == true) {
            horizonPowerValueView = null
            horizonTempValueView = null
        } else if (horizonRideLayoutProjection?.showsHeadroom == true) {
            horizonPowerValueView = addHorizonMetricCell(metricsRow, R.string.ride_tile_power, "ride.horizon.metric.power", weight = 1f, addStartGap = false)
            horizonTempValueView = null
        } else {
            horizonPowerValueView = null
            horizonTempValueView = null
        }
        if (horizonRideLayoutProjection?.showsEfficiencyAndRange == true) {
            horizonEfficiencyValueView = addHorizonMetricCellWithLabel(
                metricsRow,
                context.getString(R.string.ride_horizon_efficiency),
                "ride.horizon.metric.efficiency",
            )
            horizonRangeValueView = addHorizonMetricCellWithLabel(
                metricsRow,
                context.getString(R.string.ride_horizon_estimated_range),
                "ride.horizon.metric.range",
            ) { label -> horizonRangeLabelView = label }
        } else {
            horizonEfficiencyValueView = null
            horizonRangeValueView = null
            horizonRangeLabelView = null
        }

        val classificationPending = classificationRequirement == MobileVehicleClassificationRequirementDto.PENDING ||
            classificationRequirement == MobileVehicleClassificationRequirementDto.USER_SELECTION_REQUIRED
        if (classificationPending) {
            // Keep shared readings such as trip visible, but do not offer the
            // vehicle-specific expandable controls before Rust resolves type.
            horizonMoreReadingsExpanded = false
            horizonDisclosureRow = null
            panel.addView(metricsRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        } else {

            val disclosureRow = ui.row().apply {
                gravity = Gravity.CENTER_VERTICAL
                background = RippleDrawable(ColorStateList.valueOf(0x18FFF5E8), null, null)
                minimumHeight = ui.dp(44)
                isClickable = true
                isFocusable = true
                tag = "ride.horizon.more_readings"
                setOnClickListener { toggleHorizonMoreReadings() }
                addView(metricsRow, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            }.also { horizonDisclosureRow = it }
            panel.addView(disclosureRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }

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

    private fun buildHorizonPendingInstrument(): LinearLayout {
        val label = context.getString(R.string.ride_horizon_pending_controls)
        val unavailable = context.getString(R.string.ride_horizon_instrument_unavailable)
        val detail = context.getString(R.string.ride_horizon_pending_vehicle_type)
        return ui.column().apply {
            minimumHeight = ui.dp(108)
            setPadding(0, ui.dp(2), 0, ui.dp(4))
            tag = "ride.horizon.pending.instrument"
            contentDescription = "$label, $unavailable, $detail"
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
            isFocusable = true
            addView(
                ui.text(label, 15.5f, false, HorizonTokens.MUTED).apply {
                    tag = "ride.horizon.pending.label"
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            addView(
                ui.text(unavailable, 29f, true, HorizonTokens.INK).apply {
                    tag = "ride.horizon.pending.value"
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            addView(
                ui.text(detail, 13f, false, HorizonTokens.MUTED).apply {
                    tag = "ride.horizon.pending.detail"
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
    }

    private fun addHorizonMetricCell(
        parent: LinearLayout,
        labelRes: Int,
        valueTag: String,
        weight: Float = 1f,
        addStartGap: Boolean,
        onLabelCreated: (TextView) -> Unit = {},
    ): TextView {
        val cell = ui.column().apply { gravity = Gravity.CENTER; clipChildren = false; clipToPadding = false }
        val label = ui.text(context.getString(labelRes), 15f, false, HorizonTokens.MUTED).apply {
            gravity = Gravity.CENTER
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            includeFontPadding = false
            maxLines = if (resources.configuration.fontScale > 1.1f) 3 else 1
            ellipsize = TextUtils.TruncateAt.END
        }
        onLabelCreated(label)
        val value = ui.text(context.getString(R.string.unavailable), 29f, false, HorizonTokens.INK).apply {
            includeFontPadding = false
            gravity = Gravity.CENTER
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
            setAutoSizeTextTypeUniformWithConfiguration(14, 29, 1, TypedValue.COMPLEX_UNIT_SP)
            tag = valueTag
        }
        val unit = ui.text("", 15f, false, HorizonTokens.MUTED).apply {
            includeFontPadding = false
            gravity = Gravity.CENTER
            maxLines = 1
            setSingleLine(true)
            tag = "$valueTag.unit"
        }
        horizonMetricUnitViews[valueTag] = unit
        cell.addView(label, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        cell.addView(
            value,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(4)
            },
        )
        cell.addView(unit, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        parent.addView(
            cell,
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, weight).apply {
                if (addStartGap) marginStart = ui.dp(8)
            },
        )
        return value
    }

    private fun addHorizonMetricCellWithLabel(
        parent: LinearLayout,
        title: String,
        valueTag: String,
        onLabelCreated: (TextView) -> Unit = {},
    ): TextView = addHorizonMetricCell(
        parent,
        R.string.power,
        valueTag,
        weight = 1f,
        addStartGap = false,
    ) { label ->
        label.text = title
        label.tag = "$valueTag.label"
        onLabelCreated(label)
    }

    private fun toggleHorizonMoreReadings() {
        horizonMoreReadingsExpanded = !horizonMoreReadingsExpanded
        updateHorizonDisclosureState()
    }

    private fun updateHorizonDisclosureState() {
        val hasDisclosureContent = displayPreferences.tiles.isNotEmpty() || displayPreferences.showSessionStrip
        val row = horizonDisclosureRow ?: return
        val container = horizonMoreReadingsContainer ?: return
        row.visibility = if (phoneDriveButtons) GONE else VISIBLE
        if (phoneDriveButtons || !hasDisclosureContent) {
            row.isClickable = false
            row.isFocusable = false
            row.contentDescription = null
            container.visibility = GONE
            return
        }
        row.isClickable = true
        row.isFocusable = true
        val label = context.getString(
            if (horizonMoreReadingsExpanded) R.string.ride_horizon_hide_readings else R.string.ride_horizon_more_readings,
        )
        row.contentDescription = label
        container.visibility = if (horizonMoreReadingsExpanded) VISIBLE else GONE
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
        reading?.value?.value?.let { RideMetricFormatting.rideDistance(context, it, displayPreferences.useMetricUnits) }
            ?: context.getString(R.string.unavailable)

    private fun projectHorizonPowerFlow(
        snapshot: MobileTelemetrySnapshotDto?,
        nowMs: ULong,
    ): MobileHorizonPowerFlowDto {
        val reportedPowerFallback = snapshot?.let { telemetry ->
            telemetry.power?.takeIf {
                telemetry.powerDomain == uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto.BATTERY_PACK &&
                    it.source == MobileValueSourceDto.REPORTED
            }
        }
        val projectedPowerMetric = snapshot?.let(::mobileRiderDashboardProjection)?.dashboardMetrics
            ?.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.Power>()
            ?.firstOrNull()
        return mobileProjectHorizonPowerFlow(
            MobileHorizonPowerFlowInputDto(
                powerMilliwatts = projectedPowerMetric?.power?.value ?: snapshot?.power?.value?.value,
                powerSource = projectedPowerMetric?.source,
                powerDomain = snapshot?.powerDomain
                    ?: uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto.UNKNOWN,
                powerObservedAtMs = snapshot?.powerObservedAtMs?.milliseconds,
                reportedPowerFallbackMilliwatts = reportedPowerFallback?.value?.value,
                reportedPowerFallbackObservedAtMs = reportedPowerFallback?.let {
                    snapshot.powerObservedAtMs?.milliseconds
                },
                batteryCurrent = snapshot?.batteryCurrent?.value,
                batteryCurrentObservedAtMs = snapshot?.batteryCurrentObservedAtMs?.milliseconds,
                voltageObservedAtMs = snapshot?.voltageObservedAtMs?.milliseconds,
                operatingState = snapshot?.operatingState ?: RideOperatingState.UNKNOWN,
                speedMmPerS = snapshot?.speed?.value?.value?.toLong()
                    ?.let { kotlin.math.abs(it).coerceAtMost(UInt.MAX_VALUE.toLong()).toUInt() },
                speedObservedAtMs = snapshot?.speedObservedAtMs?.milliseconds,
                nowMs = nowMs,
            ),
        )
    }

    private fun updateSurface(
        palette: RideCockpitPalette,
        snapshot: MobileTelemetrySnapshotDto?,
        footpadSnapshot: MobileTelemetrySnapshotDto?,
        powerFlow: MobileHorizonPowerFlowDto,
        bms: MobileBmsSnapshotDto?,
        speed: String,
        speedFresh: Boolean,
        powerAvailable: Boolean,
        telemetryFresh: Boolean,
        headroomFresh: Boolean,
        traceProjection: MobileHeadroomTraceProjectionDto,
        sessionPeaks: MobileRideSessionPeaksDto,
        headroom: MobileRiderHeadroomValueDto?,
        voltageText: String,
        powerText: String,
        thermalText: String,
        batteryReading: BatteryLevelReading?,
        vescVoltage: String,
        footpad: String,
        nowMs: ULong,
        bannerWarning: String?,
        activeRideWarningSeverity: MobileHorizonWarningSeverityDto?,
        contextVehicleKind: MobileVehicleKindDto?,
        thermalReadback: MobileRiderThermalReadbackDto?,
        efficiencyText: String,
        showRange: Boolean,
        finalMetricText: String,
        finalMetricLabel: String,
    ) {
        horizonAnimationStale = !telemetryFresh
        syncHorizonAnimator()
        contentDescription = statusText
        val useHorizon = surfaceKey?.showInstruments == true
        updateHorizonSceneInk()
        headingPillView?.background = null
        headingPillView?.setPadding(0, 0, 0, 0)
        headingLogoView?.visibility = VISIBLE
        headingView?.text = identityTitle
        headingView?.contentDescription = "$identityTitle, $statusText"
        emptyStatusView?.text = statusText
        emptyStatusView?.setTextColor(HorizonTokens.INK)
        closeView?.contentDescription = context.getString(
            when {
                demoState != null -> R.string.demo_exit_button
                active -> R.string.disconnect
                else -> R.string.choose_device
            },
        )
        styleDemoBanner(HorizonTokens.PALETTE)

        val isBalanceMode = horizonRideLayoutProjection?.allowsHeadroomWarnings == true
        val liveHeadroomPermille = if (isBalanceMode && headroomFresh) {
            (headroom as? MobileRiderHeadroomValueDto.Available)?.permille?.toInt()
                ?: traceProjection.latestHeadroomPermille?.toInt()
        } else {
            null
        }
        val alarmBoundary = displayPreferences.alarmHeadroomPermille.toInt()
        val bannerSeverity = mobileResolveHorizonMarginSeverity(
            MobileHorizonMarginInputDto(
                headroomPermille = liveHeadroomPermille?.coerceIn(0, 1_000)?.toUShort(),
                alarmThresholdPermille = displayPreferences.alarmHeadroomPermille,
                trend = if (isBalanceMode) traceProjection.trend else MobileHeadroomTrendDto.UNAVAILABLE,
                isStale = !telemetryFresh && bannerWarning != null,
                hasActiveWarning = bannerWarning != null,
            ),
        )
        val horizonLevel = when (activeRideWarningSeverity) {
            MobileHorizonWarningSeverityDto.CAUTION -> {
                warningBanner?.updateHorizon(bannerWarning, activeRideWarningSeverity)
                HorizonAlertLevel.CAUTION
            }
            MobileHorizonWarningSeverityDto.CRITICAL -> {
                warningBanner?.updateHorizon(bannerWarning, activeRideWarningSeverity)
                HorizonAlertLevel.ALARM
            }
            null -> when (bannerSeverity) {
                MobileHorizonMarginSeverityDto.STALE -> {
                    warningBanner?.updateHorizon(bannerWarning, HorizonTokens.STALE_BAND)
                    HorizonAlertLevel.STALE
                }
                MobileHorizonMarginSeverityDto.ALARM -> {
                    val alarmMsg = bannerWarning ?: context.getString(R.string.ride_cockpit_headroom_alarm)
                    warningBanner?.updateHorizon(alarmMsg, HorizonTokens.WARNING_ALARM)
                    HorizonAlertLevel.ALARM
                }
                MobileHorizonMarginSeverityDto.CAUTION -> {
                    warningBanner?.updateHorizon(
                        context.getString(R.string.ride_cockpit_low_headroom),
                        HorizonTokens.WARNING_CAUTION,
                    )
                    HorizonAlertLevel.CAUTION
                }
                MobileHorizonMarginSeverityDto.HEALTHY,
                MobileHorizonMarginSeverityDto.UNAVAILABLE,
                -> {
                    warningBanner?.updateHorizon(null, HorizonTokens.CORAL)
                    HorizonAlertLevel.NONE
                }
            }
        }
        val previousLevel = currentHorizonAlertLevel
        currentHorizonAlertLevel = if (useHorizon) horizonLevel else HorizonAlertLevel.NONE
        val connectionState = when {
            demoState != null -> MobileHorizonConnectionStateDto.Demo(isLost = demoState?.inDropout == true)
            latestPresentation?.session?.connection?.readiness != MobileConnectionReadinessDto.VERIFIED -> when (latestPresentation?.phase) {
                NativePhase.CONNECTING,
                NativePhase.DISCOVERING,
                NativePhase.IDENTIFYING,
                -> MobileHorizonConnectionStateDto.Connecting
                NativePhase.IDLE,
                null,
                -> MobileHorizonConnectionStateDto.Disconnected
            }
            latestPresentation?.telemetry == null -> MobileHorizonConnectionStateDto.WaitingForData
            else -> MobileHorizonConnectionStateDto.VerifiedTelemetry(isStale = !telemetryFresh)
        }
        val condition = mobileResolveHorizonConnectionCondition(connectionState)
        val batteryPercent = batteryReading?.value?.value?.toInt()?.coerceIn(0, 100)
        val currentFootpadSnapshot = footpadSnapshot.takeUnless {
            condition == MobileHorizonConnectionConditionDto.SIGNAL_LOST
        }
        val footpadTelemetry = currentFootpadSnapshot?.footpad.takeIf { horizonRideLayoutProjection?.showsFootpad == true }
        val footpadContactFresh = currentFootpadSnapshot?.footpadContactObservedAtMs?.milliseconds
            ?.let { telemetrySampleIsFresh(it, nowMs) } == true
        val footpadContact = footpadTelemetry?.contactState.takeIf { footpadContactFresh }
        val footpadActive = when (footpadContact) {
            MobileFootpadContactState.LEFT,
            MobileFootpadContactState.RIGHT,
            MobileFootpadContactState.BOTH,
            -> true
            MobileFootpadContactState.NONE,
            null,
            -> false
        }
        val operatingPowerMw = if (powerFlow.powerFreshness != MobileHorizonPowerFlowFreshnessDto.FRESH) {
            null
        } else {
            when (powerFlow.state) {
                MobileHorizonPowerFlowStateDto.DRAW,
                MobileHorizonPowerFlowStateDto.COASTING,
                MobileHorizonPowerFlowStateDto.REGEN,
                MobileHorizonPowerFlowStateDto.IDLE,
                MobileHorizonPowerFlowStateDto.STOPPED_ZERO,
                -> powerFlow.powerMilliwatts
                MobileHorizonPowerFlowStateDto.CHARGING,
                MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION,
                MobileHorizonPowerFlowStateDto.UNAVAILABLE,
                -> null
            }
        }
        val opInput = MobileHorizonOperatingInputDto(
            condition = condition,
            vehicleKind = resolvedVehicleKind,
            operatingState = snapshot?.operatingState,
            chargeMode = snapshot?.chargeMode?.value,
            speedMmPerS = snapshot?.speed?.takeIf { speedFresh }?.value?.value?.toLong()
                ?.let { kotlin.math.abs(it).toUInt() },
            powerMilliwatts = operatingPowerMw,
            batteryPercent = batteryPercent?.toUByte(),
            isRefloatPackage = displayKind == DisplayKind.VESC,
            footpadActive = footpadActive,
        )
        val tracker = operatingTracker ?: MobileHorizonOperatingTrackerHandle().also { operatingTracker = it }
        val opProjection = if (lastOperatingInput == opInput && lastOperatingProjection != null) {
            lastOperatingProjection!!
        } else {
            val next = tracker.update(opInput)
            lastOperatingInput = opInput
            lastOperatingProjection = next
            if (next.isRestoredTransition) {
                restoredBannerVisible = true
                removeCallbacks(restoredBannerHideRunnable)
                postDelayed(restoredBannerHideRunnable, 2500L)
            } else if (next.isMissing) {
                restoredBannerVisible = false
                removeCallbacks(restoredBannerHideRunnable)
            }
            next
        }

        val effectiveMissing = opProjection.isMissing || !telemetryFresh
        val suppressWarning = effectiveMissing && activeRideWarningSeverity == null
        if (suppressWarning) {
            warningBanner?.updateHorizon(null, HorizonTokens.CORAL)
        }
        horizonStateLabelView?.accessibilityLiveRegion = if (effectiveMissing) {
            View.ACCESSIBILITY_LIVE_REGION_ASSERTIVE
        } else View.ACCESSIBILITY_LIVE_REGION_POLITE
        horizonBackdropDrawable?.setAlertLevel(if (suppressWarning) HorizonAlertLevel.NONE else currentHorizonAlertLevel)
        horizonWashDrawable?.setAlertLevel(if (suppressWarning) HorizonAlertLevel.NONE else currentHorizonAlertLevel)
        horizonEdgeView?.setAlertLevel(if (hostOwnsWarningChrome || suppressWarning) HorizonAlertLevel.NONE else currentHorizonAlertLevel)
        if (previousLevel != currentHorizonAlertLevel) onHorizonChromeChanged?.invoke()

        horizonBackdropDrawable?.setOperatingVisuals(
            moving = opProjection.isMoving,
            charging = opProjection.usesChargeHero && !effectiveMissing,
            percent = batteryPercent,
            sparkActive = opProjection.chargeSparkActive,
            offline = effectiveMissing,
            restoredTrigger = opProjection.isRestoredTransition,
        )

        val unitString = RideMetricFormatting.rideSpeedUnit(context, displayPreferences.useMetricUnits)
        horizonUnitView?.text = unitString
        val showChargeHero = opProjection.usesChargeHero && !effectiveMissing
        horizonSpeedStackView?.visibility = if (showChargeHero) GONE else VISIBLE
        horizonChargingArcView?.visibility = if (showChargeHero) VISIBLE else GONE
        if (showChargeHero) {
            horizonChargingArcView?.setProgress(batteryPercent, opProjection.displayText)
        }
        horizonUnitView?.visibility = if (effectiveMissing) GONE else VISIBLE
        horizonStateLabelView?.text = if (effectiveMissing) opProjection.displayText else "  ·  ${opProjection.displayText}"
        speedView?.text = speed
        val controllerTemperature = snapshot?.controllerTemperature?.takeIf { reading ->
            reading.source == MobileValueSourceDto.REPORTED &&
                reading.quality == MobileValueQualityDto.KNOWN &&
                snapshot.controllerTemperatureObservedAtMs?.milliseconds
                    ?.let { observed -> telemetrySampleIsFresh(observed, nowMs) } == true
        }
        val motorTemperature = snapshot?.motorTemperature?.takeIf { reading ->
            reading.source == MobileValueSourceDto.REPORTED &&
                reading.quality == MobileValueQualityDto.KNOWN &&
                snapshot.motorTemperatureObservedAtMs?.milliseconds
                    ?.let { observed -> telemetrySampleIsFresh(observed, nowMs) } == true
        }
        val controllerTemperatureText = controllerTemperature?.value?.value?.let {
            rideTemperatureDisplay(it).let { d -> "Controller ${d.text}${d.unitSymbol}" }
        }
        val motorTemperatureText = motorTemperature?.value?.value?.let {
            rideTemperatureDisplay(it).let { d -> "Motor ${d.text}${d.unitSymbol}" }
        }
        val ebikeAssistLevel = if (contextVehicleKind == MobileVehicleKindDto.EBIKE) {
            snapshot?.ebikeAssistLevel?.takeIf { reading ->
                reading.source == MobileValueSourceDto.REPORTED &&
                    reading.quality == MobileValueQualityDto.KNOWN &&
                    snapshot.ebikeAssistLevelObservedAtMs?.milliseconds
                        ?.let { observed -> telemetrySampleIsFresh(observed, nowMs) } == true
            }?.value?.value?.toInt()
        } else null
        val contextText = when {
            effectiveMissing -> null
            bannerWarning != null || horizonLevel != HorizonAlertLevel.NONE -> null
            restoredBannerVisible -> context.getString(R.string.ride_horizon_signal_restored)
            contextVehicleKind == null -> null
            else -> when (contextVehicleKind) {
                MobileVehicleKindDto.ELECTRIC_UNICYCLE -> controllerTemperatureText
                MobileVehicleKindDto.EMOTO -> motorTemperatureText ?: controllerTemperatureText
                MobileVehicleKindDto.EBIKE -> ebikeAssistLevel?.let {
                    context.getString(R.string.ride_horizon_ebike_assist_level, it)
                }
                MobileVehicleKindDto.ONEWHEEL,
                MobileVehicleKindDto.ESKATE,
                MobileVehicleKindDto.SCOOTER,
                MobileVehicleKindDto.UNKNOWN,
                -> null
            }
        }
        horizonStatusPill?.apply { text = contextText.orEmpty(); visibility = if (contextText == null || effectiveMissing) GONE else VISIBLE }

        if (opProjection.usesChargePanel && !effectiveMissing) {
            horizonStandardSummaryRow?.visibility = GONE
            horizonChargeSummaryRow?.visibility = VISIBLE
            val activeVoltage = if (displayKind == DisplayKind.VESC) vescVoltage else voltageText
            horizonChargeVoltageView?.text = android.text.SpannableStringBuilder(activeVoltage).apply {
                val unitStart = activeVoltage.lastIndexOf(' ')
                if (unitStart >= 0) setSpan(android.text.style.RelativeSizeSpan(0.58f), unitStart, length, android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            if (opProjection.label == MobileHorizonOperatingLabelDto.CHARGING_STOPPED) {
                horizonChargeRightLabelView?.setText(R.string.battery)
                horizonChargeRightValueView?.text = batteryPercent?.let { "$it%" } ?: "—"
                horizonChargeRightSubtitleView?.visibility = GONE
                horizonChargeRightBar?.visibility = VISIBLE
                horizonChargeRightBar?.update(batteryPercent)
            } else {
                horizonChargeRightLabelView?.setText(R.string.ride_horizon_charge_power)
                horizonChargeRightValueView?.text = "—"
                horizonChargeRightSubtitleView?.visibility = VISIBLE
                horizonChargeRightBar?.visibility = GONE
            }
        } else {
            horizonChargeSummaryRow?.visibility = GONE
            horizonStandardSummaryRow?.visibility = VISIBLE
        }

        horizonBatteryView?.update(
            batteryPercent = if (effectiveMissing) null else batteryPercent,
            batteryEstimated = batteryReading?.source == MobileValueSourceDto.ESTIMATED,
            voltageText = if (effectiveMissing) context.getString(R.string.unavailable) else if (displayKind == DisplayKind.VESC) vescVoltage else voltageText,
            cellSpreadMv = if (effectiveMissing) null else bms?.cellDelta?.value?.value,
        )
        val liveHeadroom = if (isBalanceMode && headroomFresh && !effectiveMissing) {
            (headroom as? MobileRiderHeadroomValueDto.Available)?.permille?.toInt()
                ?: traceProjection.latestHeadroomPermille?.toInt()
        } else null
        val supportsHeadroom = horizonRideLayoutProjection?.showsHeadroom == true
        val headroomSeverity = mobileResolveHorizonMarginSeverity(
            MobileHorizonMarginInputDto(
                headroomPermille = liveHeadroom?.coerceIn(0, 1_000)?.toUShort(),
                alarmThresholdPermille = displayPreferences.alarmHeadroomPermille,
                trend = if (isBalanceMode) traceProjection.trend else MobileHeadroomTrendDto.UNAVAILABLE,
                isStale = !headroomFresh || effectiveMissing,
                hasActiveWarning = false,
            ),
        )
        val headroomAlert = when (headroomSeverity) {
            MobileHorizonMarginSeverityDto.STALE,
            MobileHorizonMarginSeverityDto.UNAVAILABLE,
            -> HorizonAlertLevel.STALE
            MobileHorizonMarginSeverityDto.ALARM -> HorizonAlertLevel.ALARM
            MobileHorizonMarginSeverityDto.CAUTION -> HorizonAlertLevel.CAUTION
            MobileHorizonMarginSeverityDto.HEALTHY -> HorizonAlertLevel.NONE
        }
        horizonHeadroomView?.update(liveHeadroom, alarmBoundary, headroomAlert, !headroomFresh || effectiveMissing, supportsHeadroom && horizonRideLayoutProjection?.showsHeadroom == true)
        val balanceSummary = horizonRideLayoutProjection?.showsHeadroom == true &&
            !effectiveMissing && !opProjection.usesChargePanel && !opProjection.usesChargeHero
        if (horizonBalanceSummary != balanceSummary) {
            horizonBalanceSummary = balanceSummary
            (horizonTripValueView?.parent?.parent as? View)?.requestLayout()
        }
        (horizonPowerValueView?.parent as? View)?.visibility = if (balanceSummary) VISIBLE else GONE
        val unavailable = context.getString(R.string.unavailable)
        setHorizonQuantity(horizonTripValueView, resolveHorizonTripText(snapshot, demoState, telemetryFresh))
        setHorizonQuantity(
            horizonPowerValueView,
            if (!effectiveMissing && telemetryFresh && powerAvailable) powerText else unavailable,
        )
        setHorizonQuantity(horizonEfficiencyValueView, if (effectiveMissing) unavailable else efficiencyText)
        horizonRangeLabelView?.text = finalMetricLabel
        setHorizonQuantity(horizonRangeValueView, if (effectiveMissing || (opProjection.usesChargePanel && showRange)) unavailable else finalMetricText)
        horizonTempValueView?.visibility = if (horizonRideLayoutProjection?.showsHeadroom == true) VISIBLE else GONE

        if (horizonRideLayoutProjection?.showsPowerFlow == true) {
            val flowUnavailable = condition == MobileHorizonConnectionConditionDto.DATA_STALE ||
                condition == MobileHorizonConnectionConditionDto.SIGNAL_LOST
            horizonPowerFlowView?.update(
                powerFlow.takeUnless { flowUnavailable },
                if (flowUnavailable) context.getString(R.string.unavailable) else formatPowerFlow(powerFlow),
                signalLost = condition == MobileHorizonConnectionConditionDto.SIGNAL_LOST,
            )
        }

        val ridgeFootpad = footpadTelemetry?.let { telemetry ->
            MobileFootpadTelemetryV2Dto(
                state = telemetry.state,
                contactState = telemetry.contactState,
                adc1 = telemetry.adc1Milliunits?.let { milliunits ->
                    MobileFootpadAdcReadingDto(milliunits, telemetry.adc1ScaleMaxMilliunits)
                },
                adc2 = telemetry.adc2Milliunits?.let { milliunits ->
                    MobileFootpadAdcReadingDto(milliunits, telemetry.adc2ScaleMaxMilliunits)
                },
            )
        }
        val ridgeProjection = mobileProjectHorizonFootpadRidgeTimed(
            MobileHorizonFootpadRidgeInputDto(
                vehicleKind = resolvedVehicleKind,
                footpad = ridgeFootpad,
                contactObservedAtMs = currentFootpadSnapshot?.footpadContactObservedAtMs?.milliseconds,
                adc1ObservedAtMs = currentFootpadSnapshot?.footpadAdc1ObservedAtMs?.milliseconds,
                adc2ObservedAtMs = currentFootpadSnapshot?.footpadAdc2ObservedAtMs?.milliseconds,
                nowMs = nowMs,
            ),
        )
        val footpadContactLabel = horizonFootpadContactLabel(ridgeProjection.contactSummary)
        val leftChannelDescription = footpadChannelDescription(
            footpadTelemetry?.adc1Milliunits,
            footpadTelemetry?.adc1ScaleMaxMilliunits,
            currentFootpadSnapshot?.footpadAdc1ObservedAtMs?.milliseconds,
            nowMs,
            ridgeProjection.leftGlowPermille,
            ridgeProjection.mode,
        )
        val rightChannelDescription = footpadChannelDescription(
            footpadTelemetry?.adc2Milliunits,
            footpadTelemetry?.adc2ScaleMaxMilliunits,
            currentFootpadSnapshot?.footpadAdc2ObservedAtMs?.milliseconds,
            nowMs,
            ridgeProjection.rightGlowPermille,
            ridgeProjection.mode,
        )
        horizonBackdropAccessibilityHost?.contentDescription = if (
            ridgeProjection.mode == MobileHorizonFootpadRidgeModeDto.HIDDEN
        ) {
            null
        } else {
            context.getString(
                R.string.ride_footpad_accessibility_summary,
                footpadContactLabel,
                leftChannelDescription,
                rightChannelDescription,
            )
        }
        horizonBackdropDrawable?.setFootpadRidge(
            ridgeProjection,
            opProjection.padGlowEngaged,
            context.getString(
                when (ridgeProjection.contactSummary) {
                    MobileHorizonFootpadContactSummaryDto.BOTH_ACTIVE -> R.string.ride_footpad_both
                    MobileHorizonFootpadContactSummaryDto.LEFT_ONLY -> R.string.ride_footpad_left
                    MobileHorizonFootpadContactSummaryDto.RIGHT_ONLY -> R.string.ride_footpad_right
                    MobileHorizonFootpadContactSummaryDto.NO_CONTACT -> R.string.ride_footpad_none
                    MobileHorizonFootpadContactSummaryDto.UNAVAILABLE -> R.string.ride_footpad_contact_unavailable
                },
            ),
        )

        footpadCockpitView?.update(palette, footpadTelemetry.takeIf { footpadContactFresh }, footpad)
        footpadCockpitView?.visibility = GONE
        sessionStripView?.let { strip ->
            if (displayPreferences.showSessionStrip) {
                strip.visibility = VISIBLE
                strip.update(palette, recordingTripText(), sessionPeaks, displayPreferences.useMetricUnits)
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
        updateHorizonDisclosureState()
    }

    private fun resolveHorizonTripText(
        snapshot: MobileTelemetrySnapshotDto?,
        activeDemo: DemoDashboardState?,
        telemetryFresh: Boolean,
    ): String {
        val recorded = recordingForThisVehicle()
            ?.takeIf { it.summary.pointCount > 0UL }
            ?.liveActivityStatistics?.distanceMillimetres
        val distance = recorded ?: activeDemo?.frame?.tripDistanceMm
            ?: snapshot?.tripDistance?.value?.value?.takeIf { telemetryFresh }
            ?: lastKnownHorizonTripMm
            ?: return context.getString(R.string.unavailable)
        lastKnownHorizonTripMm = distance
        return RideMetricFormatting.rideDistance(context, distance, displayPreferences.useMetricUnits)
    }

    private fun setHorizonQuantity(view: TextView?, value: String) {
        val target = view ?: return
        target.setTextColor(HorizonTokens.INK)
        val boundary = value.lastIndexOf(' ')
        val key = target.tag as? String
        if (!horizonBalanceSummary) {
            horizonMetricUnitViews[key]?.apply {
                text = ""
                visibility = GONE
            }
            if (boundary < 0) {
                target.text = value
            } else {
                val span = android.text.SpannableStringBuilder(value)
                span.setSpan(
                    android.text.style.ForegroundColorSpan(HorizonTokens.MUTED),
                    boundary,
                    value.length,
                    android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                )
                span.setSpan(
                    android.text.style.RelativeSizeSpan(0.58f),
                    boundary,
                    value.length,
                    android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                )
                target.text = span
            }
            return
        }
        horizonMetricUnitViews[key]?.visibility = VISIBLE
        target.text = if (boundary < 0) value else value.substring(0, boundary)
        horizonMetricUnitViews[key]?.text = if (boundary < 0) "" else value.substring(boundary + 1)
    }

    private fun syncHorizonAnimator() {
        val canAnimate = isAttachedToWindow && isShown && windowVisibility == View.VISIBLE &&
            horizonBackdropDrawable != null && !horizonAnimationStale &&
            android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O && ValueAnimator.areAnimatorsEnabled()
        if (!canAnimate) {
            horizonAnimator?.takeIf { it.isStarted && !it.isPaused }?.pause()
            return
        }
        val animator = horizonAnimator ?: ValueAnimator.ofFloat(0f, 7f).apply {
            duration = 7_000L
            repeatCount = ValueAnimator.INFINITE
            addUpdateListener { value -> horizonBackdropDrawable?.phaseSeconds = value.animatedValue as Float }
        }.also { horizonAnimator = it }
        if (animator.isPaused) animator.resume() else if (!animator.isStarted) animator.start()
    }

    private fun formatEfficiencyProjection(
        projection: MobileRideEfficiencyProjectionDto?,
        useMetricUnits: Boolean,
    ): String {
        val status = projection?.status ?: return context.getString(R.string.ride_efficiency_unavailable)
        return when (status) {
            MobileRideEfficiencyStatusDto.RECOVERING -> context.getString(R.string.ride_efficiency_recovering)
            MobileRideEfficiencyStatusDto.UNAVAILABLE -> context.getString(R.string.ride_efficiency_unavailable)
            MobileRideEfficiencyStatusDto.LEARNING -> context.getString(R.string.ride_efficiency_unavailable)
            MobileRideEfficiencyStatusDto.READY,
            -> {
                val whPerMile = projection.whPerMileTenths
                val whPerKm = projection.whPerKmTenths
                val formatted = when {
                    whPerMile != null && whPerKm != null ->
                        rideEfficiencyDisplayForUnits(whPerMile, whPerKm, useMetricUnits)
                    useMetricUnits && whPerKm != null ->
                        rideEfficiencyDisplayForUnits(0u, whPerKm, true)
                    !useMetricUnits && whPerMile != null ->
                        rideEfficiencyDisplayForUnits(whPerMile, 0u, false)
                    else -> null
                } ?: return context.getString(R.string.ride_efficiency_unavailable)
                val unit = when (formatted.unit) {
                    MobileRideTelemetryDisplayUnitDto.WATT_HOURS_PER_KILOMETRE ->
                        context.getString(R.string.ride_efficiency_wh_per_km)
                    MobileRideTelemetryDisplayUnitDto.WATT_HOURS_PER_MILE ->
                        context.getString(R.string.ride_efficiency_wh_per_mile)
                    MobileRideTelemetryDisplayUnitDto.WATT_HOURS,
                    MobileRideTelemetryDisplayUnitDto.FEET,
                    MobileRideTelemetryDisplayUnitDto.METRES,
                    MobileRideTelemetryDisplayUnitDto.WATTS,
                    MobileRideTelemetryDisplayUnitDto.KILOWATTS,
                    MobileRideTelemetryDisplayUnitDto.VOLTS,
                    MobileRideTelemetryDisplayUnitDto.AMPS,
                    MobileRideTelemetryDisplayUnitDto.DEGREES_CELSIUS,
                    MobileRideTelemetryDisplayUnitDto.DEGREES,
                    MobileRideTelemetryDisplayUnitDto.GRAVITY_G,
                    -> formatted.unitSymbol
                }
                context.getString(R.string.ride_efficiency_value, formatted.text, unit)
            }
        }
    }

    private fun formatPowerFlow(flow: MobileHorizonPowerFlowDto): String {
        val milliwatts = flow.powerMilliwatts ?: return "—"
        return rideHorizonPowerFlowDisplay(milliwatts).let { "${it.text} ${it.unitSymbol}" }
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
                snapshot?.voltage?.value?.value?.let {
                    rideVoltageDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" }
                } ?: unavailable
            MobileRideTelemetryTileKindDto.BATTERY_CURRENT ->
                snapshot?.batteryCurrent?.value?.let { TelemetryValueFormatting.current(context, it) } ?: unavailable
            MobileRideTelemetryTileKindDto.MOTOR_CURRENT ->
                snapshot?.motorCurrent?.value?.value?.let {
                    rideCurrentDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" }
                } ?: unavailable
            MobileRideTelemetryTileKindDto.POWER -> {
                val power = snapshot?.let(::mobileRiderDashboardProjection)?.dashboardMetrics
                    ?.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.Power>()?.firstOrNull()?.power
                    ?: snapshot?.power?.value
                power?.let { RideMetricFormatting.power(context, it.value) } ?: unavailable
            }
            MobileRideTelemetryTileKindDto.TEMPERATURE -> {
                val maxTemp = thermal?.maximum ?: snapshot?.controllerTemperature?.value
                    ?: snapshot?.motorTemperature?.value ?: snapshot?.batteryTemperature?.value
                maxTemp?.let { rideTemperatureDisplay(it.value).let { d -> "${d.text} ${d.unitSymbol}" } } ?: unavailable
            }
            MobileRideTelemetryTileKindDto.CONTROLLER_TEMPERATURE ->
                snapshot?.controllerTemperature?.value?.value?.let {
                    rideTemperatureDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" }
                } ?: unavailable
            MobileRideTelemetryTileKindDto.MOTOR_TEMPERATURE ->
                snapshot?.motorTemperature?.value?.value?.let {
                    rideTemperatureDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" }
                } ?: unavailable
            MobileRideTelemetryTileKindDto.PITCH ->
                snapshot?.pitch?.value?.value?.let {
                    rideAngleDisplay(it).let { d -> "${d.text}${d.unitSymbol}" }
                } ?: unavailable
            MobileRideTelemetryTileKindDto.ROLL ->
                snapshot?.roll?.value?.value?.let {
                    rideAngleDisplay(it).let { d -> "${d.text}${d.unitSymbol}" }
                } ?: unavailable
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
                            "${RideMetricFormatting.rideSpeed(it.toLong(), displayPreferences.useMetricUnits)} ${RideMetricFormatting.rideSpeedUnit(context, displayPreferences.useMetricUnits)}"
                        } ?: unavailable
                }
            MobileRideTelemetryTileKindDto.CELL_SPREAD ->
                bms?.cellDelta?.value?.value?.let { "$it mV" } ?: unavailable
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
        HorizonScreenChrome.styleDialog(context, dialog)
    }

    private fun chargeEstimateDisplayValue(state: MobileChargeEstimateStateDto): String = when (val phase = state.phase) {
        MobileChargeEstimatePhaseDto.Full -> ui.label("charge.estimate.value.full")
        MobileChargeEstimatePhaseDto.Balancing -> ui.label("charge.estimate.value.balancing")
        is MobileChargeEstimatePhaseDto.Available -> phase.estimate.expected.let(::durationText)
        is MobileChargeEstimatePhaseDto.CollectingSamples -> ui.label("charge.estimate.value.collecting")
        MobileChargeEstimatePhaseDto.Stale,
        is MobileChargeEstimatePhaseDto.Unavailable,
        is MobileChargeEstimatePhaseDto.Failed -> ui.label("euc.status.charging")
    }

    private fun chargeEstimateDisplayDetail(state: MobileChargeEstimateStateDto): String = when (val phase = state.phase) {
        MobileChargeEstimatePhaseDto.Full -> ui.label("charge.estimate.value.full")
        MobileChargeEstimatePhaseDto.Balancing -> ui.label("charge.estimate.value.balancing")
        is MobileChargeEstimatePhaseDto.Available -> phase.estimate.let { estimate ->
            formatLabel(
                "charge.estimate.detail.available",
                ui.label(estimateKindKey(estimate.kind)),
                ui.label(confidenceKey(estimate.confidence)),
            )
        }
        is MobileChargeEstimatePhaseDto.CollectingSamples -> if (phase.samples == 1.toUShort()) {
            ui.label("charge.estimate.detail.collecting.singular")
        } else formatLabel("charge.estimate.detail.collecting.plural", phase.samples.toInt())
        MobileChargeEstimatePhaseDto.Stale -> ui.label("charge.estimate.detail.stale")
        is MobileChargeEstimatePhaseDto.Unavailable -> ui.label("charge.estimate.unavailable.${unavailableReasonSuffix(phase.reason)}")
        is MobileChargeEstimatePhaseDto.Failed -> ui.label("charge.estimate.detail.failed")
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

    private fun preciseFormat(value: Double): String = format(value, 3).trimEnd('0').trimEnd('.', ',')

    companion object {
        private const val TELEMETRY_STALE_AFTER_MS = 2_000UL
        // Keep in sync with Rust's CONNECTED_WHEEL_MOTION_FRESHNESS_MS.
        private const val POWER_FLOW_FRESHNESS_MS = 5_000UL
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
