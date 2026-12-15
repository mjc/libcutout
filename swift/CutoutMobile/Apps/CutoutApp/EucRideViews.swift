import Accessibility
import CutoutMobile
import CutoutMobileFFI
import SwiftUI

struct EucRideScreenView: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @State private var showsDisplaySettings = false
    let rideState: EucRideScreenState?
    let rideTitle: String?
    let now: MonotonicMilliseconds
    let captureStatusText: String?
    let connectionStatusText: String
    let phoneLocationReadback: PhoneLocationReadback
    var disconnect: (() -> Void)? = nil
    var bmsSnapshot: BmsSnapshot? = nil
    var displayPreferences: MobileRideDisplayPreferencesDto? = nil
    var headroomProjection: MobileHeadroomTraceProjectionDto? = nil
    var sessionPeaks: MobileRideSessionPeaksDto = MobileRideSessionPeaksDto(
        maxSpeedMmPerS: nil,
        minHeadroomPermille: nil,
        peakPwmPermille: nil,
        startBatteryPercent: nil,
        latestBatteryPercent: nil,
        batteryUsedPercent: nil,
        maxPowerMilliwatts: nil,
        maxTemperatureMillicelsius: nil
    )
    var rideDistanceMillimetres: UInt64? = nil
    var isLoadingDisplayPreferences: Bool = false
    var displayPreferencesLoadError: String? = nil
    var displayPreferencesError: String? = nil
    var forceTelemetryStale: Bool = false
    var onRetryLoadDisplayPreferences: (() -> Void)? = nil
    var onSaveDisplayPreferences: ((MobileRideDisplayPreferencesDto) -> Void)? = nil

    private var speedReadout: RideHeroReadout {
        .euc(state: rideState, now: now)
    }

    var phaseText: String {
        guard let rideState, rideState.phase == .live else { return connectionStatusText }
        if rideState.operatingState == .charging {
            switch rideState.chargeEstimate.kind {
            case .full, .balancing: return rideState.chargeEstimate.displayValue
            default: return pevLocalizedText("euc.status.charging")
            }
        }
        if !headroomIsStale, rideState.warningState.severity == .reduceAcceleration {
            return rideState.warningState.title
        }
        return rideState.operatingState == .unknown
            ? pevLocalizedText("euc.status.connected") : rideState.statusText
    }

    private var titleText: String {
        rideTitle ?? localizedAppText("euc.ride.untitled")
    }

    var statusTone: PevDashboardStatusPillTone {
        guard let rideState, rideState.phase == .live else { return .warning }
        return (!headroomIsStale && rideState.warningState.severity == .reduceAcceleration)
            ? .warning : .eucRide
    }

    private var warningState: EucRideWarningState? {
        guard let rideState else {
            return nil
        }
        return rideState.warningState
    }

    private var currentTelemetry: Bool {
        guard let rideState, rideState.phase == .live else { return false }
        return RideDisplayPolicy.telemetryIsFresh(
            observedAt: rideState.telemetry?.at ?? rideState.displayState.lastUpdate,
            now: now
        )
    }

    var safetyBars: [PevSafetyBar] {
        guard currentTelemetry, let rideState else { return [] }
        return liveSafetyBars(for: rideState)
    }

    private var dashboardTiles: [PevDashboardTile] {
        let state = rideState ?? EucRideScreenState(phase: .starting, displayState: RideDisplayState())
        let snapshot = isTelemetryStale ? TelemetrySnapshot() : (state.telemetry ?? TelemetrySnapshot())
        let tiles = liveDashboardTiles(from: state, telemetry: snapshot)
        guard isTelemetryStale else { return tiles }
        return tiles.map { tile in
            PevDashboardTile(
                kind: tile.kind,
                label: tile.label,
                metricValue: .unavailable,
                unit: tile.unit,
                detail: "",
                accent: tile.accent
            )
        }
    }

    private var gpsSpeedTile: PevDashboardTile {
        eucGpsSpeedTile(from: phoneLocationReadback, at: now)
    }

    private var isTelemetryStale: Bool {
        if forceTelemetryStale { return true }
        guard let rideState, rideState.phase == .live else { return false }
        return rideState.updateAge(
            at: now,
            staleAfter: RideTelemetryFreshnessPolicy.staleAfter
        ).freshness == .stale
    }

    private var headroomIsStale: Bool {
        isTelemetryStale || (headroomProjection?.isStale == true)
    }

    private var effectivePreferences: MobileRideDisplayPreferencesDto {
        displayPreferences ?? mobileDefaultRideDisplayPreferences(vehicleKind: .electricUnicycle)
    }

    private var cockpitPalette: RideCockpitPaletteTokens {
        RideCockpitPaletteTokens.resolve(
            palette: effectivePreferences.palette,
            colorScheme: colorScheme,
            contrast: colorSchemeContrast
        )
    }

    private var warningTitle: String? {
        guard let rideState, rideState.phase == .live,
            !headroomIsStale,
            rideState.warningState.severity == .reduceAcceleration
        else { return nil }
        return rideState.warningState.title
    }

    var body: some View {
        Group {
            if dynamicTypeSize.isAccessibilitySize {
                accessibleDashboard
            } else {
                EucRideInstruments(
                    title: titleText, subtitle: phaseText, statusTone: statusTone,
                    captureStatusText: captureStatusText, speed: speedReadout,
                    headroom: safetyBars.first,
                    headroomNumber: safetyBars.first == nil
                        ? nil : rideState?.pwmHeadroomPermille.map(RideUnits.permillePercentText),
                    batteryProgress: rideState?.controllerOnlyEstimatePercent.map { Double($0.value) / 100 },
                    tiles: dashboardTiles, gpsSpeed: gpsSpeedTile, disconnect: disconnect,
                    telemetry: rideState?.telemetry,
                    bmsSnapshot: bmsSnapshot,
                    phoneLocationReadback: phoneLocationReadback,
                    now: now,
                    displayPreferences: displayPreferences,
                    headroomProjection: headroomProjection,
                    sessionPeaks: sessionPeaks,
                    rideDistanceMillimetres: rideDistanceMillimetres,
                    isStale: isTelemetryStale,
                    warningTitle: warningTitle,
                    isLoadingDisplayPreferences: isLoadingDisplayPreferences,
                    displayPreferencesLoadError: displayPreferencesLoadError,
                    displayPreferencesError: displayPreferencesError,
                    onRetryLoadDisplayPreferences: onRetryLoadDisplayPreferences,
                    onSaveDisplayPreferences: onSaveDisplayPreferences
                )
            }
        }
        .accessibilityElement(children: .contain)
        .sheet(isPresented: $showsDisplaySettings) {
            if let onSaveDisplayPreferences {
                RideDisplaySettingsSheet(
                    vehicleKind: .electricUnicycle,
                    preferences: effectivePreferences,
                    isLoading: isLoadingDisplayPreferences,
                    loadError: displayPreferencesLoadError,
                    saveError: displayPreferencesError,
                    onRetryLoad: onRetryLoadDisplayPreferences,
                    onUpdate: onSaveDisplayPreferences
                )
            }
        }
        .onChange(of: warningState?.severity) { _, severity in
            if let announcement = severity?.accessibilityAnnouncement {
                AccessibilityNotification.Announcement(announcement).post()
            }
        }
    }

    var accessibilityCockpitState:
        (
            isStale: Bool,
            clearsVisualValue: Bool,
            warningTitle: String?,
            exposesCustomize: Bool
        )
    {
        return (
            isStale: isTelemetryStale,
            clearsVisualValue: isTelemetryStale,
            warningTitle: warningTitle,
            exposesCustomize: onSaveDisplayPreferences != nil
        )
    }

    private var accessibleDashboard: some View {
        PevRideDashboardShell(
            heroStyle: .electricUnicycle,
            title: titleText,
            subtitle: phaseText,
            statusTone: statusTone,
            captureStatusText: captureStatusText,
            speedReadout: speedReadout,
            speedCaption: localizedAppText("euc.speed.caption"),
            gpsSpeed: gpsSpeedTile,
            palette: cockpitPalette,
            isStale: isTelemetryStale,
            clearsVisualValue: isTelemetryStale,
            warningTitle: warningTitle,
            onOpenDisplaySettings: onSaveDisplayPreferences != nil ? { showsDisplaySettings = true } : nil
        ) {
            EucRideReadingsSection(
                safetyBars: headroomIsStale ? [] : safetyBars,
                tiles: dashboardTiles,
                gpsSpeed: gpsSpeedTile
            )
        }
    }
}

private struct EucRideReadingsSection: View {
    let safetyBars: [PevSafetyBar]
    let tiles: [PevDashboardTile]
    let gpsSpeed: PevDashboardTile

    var body: some View {
        PevRideAccessibleReadings(
            headroomLabel: localizedAppText("ride.safety.pwm_headroom"),
            headroom: safetyBars.first?.metricValue ?? .unavailable,
            headroomProgress: safetyBars.first?.progress,
            tiles: tiles + [gpsSpeed]
        )
    }
}

func eucGpsSpeedTile(
    from readback: PhoneLocationReadback,
    at now: MonotonicMilliseconds
) -> PevDashboardTile {
    return PevDashboardTile(
        kind: .gpsSpeed,
        label: localizedAppText("euc.metric.gps_speed"),
        metricValue: readback.speedMetricValue,
        unit: readback.speedUnit,
        detail: readback.detail(at: now),
        accent: readback.freshness(at: now) == .fresh ? .cyan : .yellow
    )
}
