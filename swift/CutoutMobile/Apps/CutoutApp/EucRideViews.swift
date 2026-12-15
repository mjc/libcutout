import Accessibility
import CutoutMobile
import CutoutMobileFFI
import SwiftUI

struct EucRideScreenView: View {
    @State private var showsDisplaySettings = false
    @State private var showsReadings = false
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

    var statusTone: RideStatusTone {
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

    private var warningTitle: String? {
        guard let rideState, rideState.phase == .live,
            !headroomIsStale,
            rideState.warningState.severity == .reduceAcceleration
        else { return nil }
        return rideState.warningState.title
    }

    private func currentTileReadings(preferences: MobileRideDisplayPreferencesDto) -> [RideCockpitTileReading] {
        if rideState?.telemetry != nil {
            return RideCockpitTelemetryFormatter.tileReadings(
                for: preferences.tiles,
                telemetry: rideState?.telemetry,
                bmsSnapshot: bmsSnapshot,
                phoneLocation: phoneLocationReadback,
                now: now,
                isStale: isTelemetryStale,
                speedUnit: speedReadout.displayUnit ?? RideUnits.speedUnit,
                rideDistanceMillimetres: rideDistanceMillimetres
            )
        }
        return RideCockpitTelemetryFormatter.tileReadings(
            for: preferences.tiles,
            legacyTiles: dashboardTiles,
            gpsSpeed: gpsSpeedTile,
            isStale: isTelemetryStale
        )
    }

    var body: some View {
        let preferences = effectivePreferences
        let projection =
            headroomProjection
            ?? RideCockpitTelemetryFormatter.singleSampleProjection(
                headroomPermille: isTelemetryStale ? nil : rideState?.pwmHeadroomPermille.map { Int($0) },
                isStale: headroomIsStale,
                alarmThresholdPermille: preferences.alarmHeadroomPermille
            )
        let readings = currentTileReadings(preferences: preferences)
        let speedUnit = speedReadout.displayUnit ?? RideUnits.speedUnit
        let summary = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: rideState?.telemetry,
            legacyTiles: dashboardTiles,
            rideDistanceMillimetres: rideDistanceMillimetres,
            isStale: isTelemetryStale,
            speedUnit: speedUnit
        )
        let gpsText = gpsSpeedTile.metricValue == .unavailable ? nil : gpsSpeedTile.value
        let heroSpeed = RideCockpitHeroSpeed.from(
            readout: speedReadout,
            captionText: localizedAppText("euc.speed.caption"),
            gpsText: gpsText,
            clearsVisualValue: isTelemetryStale
        )

        RideHorizonCockpitView(
            heroSpeed: heroSpeed,
            projection: projection,
            isStale: isTelemetryStale,
            warningTitle: warningTitle,
            headroomLabel: localizedAppText("ride.safety.pwm_headroom"),
            headroomAccessibilityValue: headroomIsStale
                ? PevDashboardMetricValue.unavailable.accessibilityText
                : safetyBars.first?.metricValue.accessibilityText
                    ?? projection.latestHeadroomPermille.map { RideUnits.permillePercentText(Int($0)) + "%" }
                    ?? PevDashboardMetricValue.unavailable.accessibilityText,
            headroomAccessibilityIdentifier: "euc.ride.headroom",
            batteryPercent: rideState?.telemetry?.batteryLevelReported.map { Int($0.value) }
                ?? rideState?.telemetry?.batteryLevelEstimated.map { Int($0.value) }
                ?? rideState?.controllerOnlyEstimatePercent.map { Int($0.value) },
            isBatteryEstimated: rideState?.telemetry?.batteryLevelReported == nil
                && rideState?.telemetry?.batteryLevelEstimated != nil,
            packVoltageText: rideState?.telemetry?.voltage.map {
                RideUnits.voltageText(millivolts: $0.value, fractionDigits: 1)
            },
            cellSpreadMillivolts: bmsSnapshot?.cellDelta?.value,
            tripMetric: summary.trip,
            powerMetric: summary.power,
            temperatureMetric: summary.temperature,
            additionalTiles: readings.filter {
                $0.kind != .tripDistance && $0.kind != .power && $0.kind != .temperature
            },
            showSessionStrip: preferences.showSessionStrip,
            rideDistanceMillimetres: isTelemetryStale
                ? nil : (rideDistanceMillimetres ?? rideState?.telemetry?.tripDistance?.value),
            sessionPeaks: sessionPeaks,
            speedUnit: speedUnit,
            onOpenReadings: { showsReadings = true }
        ) {
            RideHorizonTopBar(
                title: titleText,
                statusText: captureStatusText ?? phaseText,
                isWarning: statusTone == .warning,
                isRecordingOrLive: statusTone != .warning,
                onOpenDisplaySettings: onSaveDisplayPreferences != nil ? { showsDisplaySettings = true } : nil,
                onDisconnect: disconnect
            )
        }
        .accessibilityElement(children: .contain)
        .sheet(isPresented: $showsReadings) {
            PevRideReadingsDetail(tiles: dashboardTiles + [gpsSpeedTile], footpadText: nil)
        }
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
