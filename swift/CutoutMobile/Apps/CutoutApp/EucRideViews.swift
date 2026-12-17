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
    var scenePreferences: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset)
    var efficiencyProjection: MobileRideEfficiencyProjectionDto? = nil
    var operatingProjection: MobileHorizonOperatingProjectionDto? = nil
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
    var onSaveScenePreferences: ((MobileHorizonScenePreferencesDto) -> Void)? = nil

    private var speedReadout: RideHeroReadout {
        .euc(state: rideState, now: now, useMetricUnits: effectivePreferences.useMetricUnits)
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
        eucGpsSpeedTile(from: phoneLocationReadback, at: now, useMetricUnits: effectivePreferences.useMetricUnits)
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
                useMetricUnits: preferences.useMetricUnits,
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
        let summary = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: rideState?.telemetry,
            legacyTiles: dashboardTiles,
            rideDistanceMillimetres: rideDistanceMillimetres,
            isStale: isTelemetryStale,
            useMetricUnits: preferences.useMetricUnits,
            now: now
        )
        let gpsText = gpsSpeedTile.metricValue == .unavailable ? nil : gpsSpeedTile.value
        let heroSpeed = RideCockpitHeroSpeed.from(
            readout: speedReadout,
            captionText: localizedAppText("euc.speed.caption"),
            gpsText: gpsText,
            useMetricUnits: preferences.useMetricUnits,
            clearsVisualValue: isTelemetryStale
        )

        let telemetry = rideState?.telemetry
        let vehicleContext: String? =
            telemetry?.controllerTemperature.map {
                "Controller \(RideUnits.temperatureText(millicelsius: $0.value, fractionDigits: 0))\(RideUnits.temperatureUnit)"
            }
            ?? telemetry?.motorTemperature.map {
                "Motor \(RideUnits.temperatureText(millicelsius: $0.value, fractionDigits: 0))\(RideUnits.temperatureUnit)"
            }
        let powerMilliwatts: Int64? = telemetry?.powerPresentation.power?.value ?? telemetry?.power?.value
        let speedMmPerS: UInt32? = telemetry?.speed.map { UInt32(clamping: $0.value) }
        let isCharging: Bool =
            operatingProjection?.usesChargeHero == true
            || telemetry?.operatingState == .charging
            || telemetry?.chargeMode == .charging
        let headroomAccessibilityValue: String =
            if headroomIsStale {
                PevDashboardMetricValue.unavailable.accessibilityText
            } else if let text = safetyBars.first?.metricValue.accessibilityText {
                text
            } else if let latest = projection.latestHeadroomPermille {
                RideUnits.permillePercentText(Int(latest)) + "%"
            } else {
                PevDashboardMetricValue.unavailable.accessibilityText
            }
        let batteryPercent: Int? =
            telemetry?.batteryLevelReported.map { Int($0.value) }
            ?? telemetry?.batteryLevelEstimated.map { Int($0.value) }
            ?? rideState?.controllerOnlyEstimatePercent.map { Int($0.value) }
        let isBatteryEstimated: Bool =
            telemetry?.batteryLevelReported == nil && telemetry?.batteryLevelEstimated != nil
        let packVoltageText: String? = telemetry?.voltage.map {
            RideUnits.voltageText(millivolts: $0.value, fractionDigits: 1)
        }
        let additionalTiles = readings.filter {
            $0.kind != .tripDistance && $0.kind != .power && $0.kind != .temperature
        }
        let resolvedRideDistanceMm: UInt64? =
            isTelemetryStale ? nil : (rideDistanceMillimetres ?? telemetry?.tripDistance?.value)

        RideHorizonCockpitView(
            heroSpeed: heroSpeed,
            vehicleKind: .electricUnicycle,
            vehicleContext: vehicleContext,
            powerMilliwatts: powerMilliwatts,
            speedMmPerS: speedMmPerS,
            isCharging: isCharging,
            scenePreferences: scenePreferences,
            efficiencyProjection: efficiencyProjection,
            rangeLearningEligible: RideCockpitTelemetryFormatter.rangeLearningEligible(
                telemetry: telemetry,
                isLive: rideState?.phase == .live,
                isStale: isTelemetryStale,
                now: now
            ),
            projection: projection,
            isStale: isTelemetryStale,
            warningTitle: warningTitle,
            headroomLabel: localizedAppText("ride.safety.pwm_headroom"),
            headroomAccessibilityValue: headroomAccessibilityValue,
            headroomAccessibilityIdentifier: "euc.ride.headroom",
            batteryPercent: batteryPercent,
            isBatteryEstimated: isBatteryEstimated,
            packVoltageText: packVoltageText,
            cellSpreadMillivolts: bmsSnapshot?.cellDelta?.value,
            tripMetric: summary.trip,
            powerMetric: summary.power,
            temperatureMetric: summary.temperature,
            additionalTiles: additionalTiles,
            showSessionStrip: preferences.showSessionStrip,
            showEstimatedRange: preferences.showEstimatedRange,
            rideDistanceMillimetres: resolvedRideDistanceMm,
            sessionPeaks: sessionPeaks,
            useMetricUnits: preferences.useMetricUnits,
            operatingProjection: operatingProjection,
            onOpenReadings: { showsReadings = true }
        ) {
            RideHorizonTopBar(
                title: titleText,
                statusText: captureStatusText ?? phaseText,
                isWarning: statusTone == .warning,
                isRecordingOrLive: statusTone != .warning,
                inkColor: RideHorizonSceneColors.resolve(scenePreferences).ink,
                logoColor: RideHorizonSceneColors.resolve(scenePreferences).isDay
                    ? RideHorizonSceneColors.resolve(scenePreferences).ink
                    : RideHorizonSceneColors.resolve(scenePreferences).accent,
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
                    onUpdate: onSaveDisplayPreferences,
                    scenePreferences: scenePreferences,
                    onUpdateScene: onSaveScenePreferences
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
    at now: MonotonicMilliseconds,
    useMetricUnits: Bool = false
) -> PevDashboardTile {
    let speed = readback.speed.millimetersPerSecond
    let display = speed.map {
        RideUnits.speedText(millimetersPerSecond: Int64($0), useMetricUnits: useMetricUnits)
    }
    return PevDashboardTile(
        kind: .gpsSpeed,
        label: localizedAppText("euc.metric.gps_speed"),
        metricValue: display.map { .available(display: $0, accessibility: $0) } ?? .unavailable,
        unit: display == nil ? "" : RideUnits.speedUnit(useMetricUnits: useMetricUnits),
        detail: readback.detail(at: now),
        accent: readback.freshness(at: now) == .fresh ? .cyan : .yellow
    )
}
