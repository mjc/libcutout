import CutoutMobile
import CutoutMobileFFI

struct VescRideScreenPresentation {
    let snapshot: VescRideSnapshot?
    let telemetry: TelemetrySnapshot?
    let phase: SessionConnectionPhase
    let now: MonotonicMilliseconds
    let connectionStatusText: String?

    init(
        snapshot: VescRideSnapshot?,
        telemetry: TelemetrySnapshot? = nil,
        phase: SessionConnectionPhase,
        now: MonotonicMilliseconds,
        connectionStatusText: String?
    ) {
        self.snapshot = snapshot
        self.telemetry = telemetry
        self.phase = phase
        self.now = now
        self.connectionStatusText = connectionStatusText
    }

    /// Use the same selection as the visual warning. The retained switch reason on a
    /// parked board stays in diagnostics and cannot trigger a spoken alert.
    func warningAnnouncement(isStale: Bool) -> String? {
        guard phase == .live, !isStale, let snapshot, warningCard != nil else { return nil }
        return snapshot.warning == .none
            ? snapshot.stopReason.accessibilityAnnouncement
            : snapshot.warning.accessibilityAnnouncement
    }

    /// Resolved VESC Ride (Refloat, Float, or Standard VESC) owns its Horizon header. Discovery and setup retain the app shell.
    static func usesOwnHeader(
        application: VescApplication?,
        classificationRequirement: MobileVehicleClassificationRequirementDto?
    ) -> Bool {
        switch classificationRequirement {
        case .pending?, .userSelectionRequired?: false
        case .resolved?, nil:
            application == .absent || application == .refloat || application == .float
        }
    }

    static func shouldOfferDrivetrainRecovery(
        phase: SessionConnectionPhase,
        speedIsAvailable: Bool,
        isVescProtocol: Bool?,
        classificationRequirement: MobileVehicleClassificationRequirementDto?,
        isDriveVehicle: Bool,
        hasDrivetrainEditor: Bool
    ) -> Bool {
        phase == .live
            && !speedIsAvailable
            && isVescProtocol != false
            && classificationRequirement == .resolved
            && isDriveVehicle
            && hasDrivetrainEditor
    }

    /// Only feed a fresh board observation into Horizon's state projection.
    /// A retained aggregate telemetry value must not turn a connecting state
    /// into an apparent stopped sample.
    static func freshBoardSpeedMillimetresPerSecond(
        readout: RideHeroReadout,
        snapshot: VescRideSnapshot?
    ) -> UInt32? {
        guard case .available(_, _, .fresh, _) = readout,
            let boardSpeed = snapshot?.boardSpeed
        else { return nil }
        return boardSpeed.value.magnitude
    }

    static func vehicleContext(
        vehicleKind: VehicleKind,
        telemetry: TelemetrySnapshot?,
        now: MonotonicMilliseconds
    ) -> String? {
        guard let telemetry else { return nil }

        switch vehicleKind {
        case .electricUnicycle:
            return freshTemperatureContext(
                value: telemetry.controllerTemperature,
                source: telemetry.controllerTemperatureSource,
                quality: telemetry.controllerTemperatureQuality,
                observedAt: telemetry.controllerTemperatureObservedAt,
                now: now,
                key: "ride.horizon.context.controller_temperature"
            )
        case .onewheel:
            return nil
        case .eskate, .scooter, .unknown:
            return nil
        case .ebike:
            guard let level = telemetry.ebikeAssistLevel,
                telemetry.ebikeAssistLevelSource == .reported,
                telemetry.ebikeAssistLevelQuality == .known,
                RideDisplayPolicy.telemetryIsFresh(
                    observedAt: telemetry.ebikeAssistLevelObservedAt,
                    now: now
                )
            else { return nil }
            return localizedAppText("ride.horizon.context.assist_level", Int64(level))
        case .emoto:
            return freshTemperatureContext(
                value: telemetry.motorTemperature,
                source: telemetry.motorTemperatureSource,
                quality: telemetry.motorTemperatureQuality,
                observedAt: telemetry.motorTemperatureObservedAt,
                now: now,
                key: "ride.horizon.context.motor_temperature"
            )
                ?? freshTemperatureContext(
                    value: telemetry.controllerTemperature,
                    source: telemetry.controllerTemperatureSource,
                    quality: telemetry.controllerTemperatureQuality,
                    observedAt: telemetry.controllerTemperatureObservedAt,
                    now: now,
                    key: "ride.horizon.context.controller_temperature"
                )
        }
    }

    static func thermalWarningTitle(
        warning: VescRideWarning?,
        telemetry: TelemetrySnapshot?,
        now: MonotonicMilliseconds,
        isStale: Bool,
        fallbackTitle: String? = nil
    ) -> String? {
        let value: Temperature?
        let source: ReadbackSource?
        let quality: ReadbackQuality?
        let observedAt: MonotonicMilliseconds?
        let titleKey: String
        let fallbackKey: String
        guard let warning else { return fallbackTitle }
        switch warning {
        case .motorTemperature:
            value = telemetry?.motorTemperature
            source = telemetry?.motorTemperatureSource
            quality = telemetry?.motorTemperatureQuality
            observedAt = telemetry?.motorTemperatureObservedAt
            titleKey = "ride.horizon.warning.motor_temperature"
            fallbackKey = "vesc.warning.motor_temperature"
        case .mosfetTemperature:
            value = telemetry?.controllerTemperature
            source = telemetry?.controllerTemperatureSource
            quality = telemetry?.controllerTemperatureQuality
            observedAt = telemetry?.controllerTemperatureObservedAt
            titleKey = "ride.horizon.warning.controller_temperature"
            fallbackKey = "vesc.warning.mosfet_temperature"
        default:
            return fallbackTitle
        }

        guard !isStale,
            let value,
            source == .reported,
            quality == .known,
            RideDisplayPolicy.telemetryIsFresh(observedAt: observedAt, now: now)
        else {
            return fallbackTitle ?? localizedAppText(fallbackKey)
        }
        return localizedAppText(
            titleKey,
            rideTemperatureDisplay(millicelsius: value.value).text,
            RideUnits.temperatureUnit
        )
    }

    private static func freshTemperatureContext(
        value: Temperature?,
        source: ReadbackSource?,
        quality: ReadbackQuality?,
        observedAt: MonotonicMilliseconds?,
        now: MonotonicMilliseconds,
        key: String
    ) -> String? {
        guard let value,
            source == .reported,
            quality == .known,
            RideDisplayPolicy.telemetryIsFresh(observedAt: observedAt, now: now)
        else {
            return nil
        }
        return localizedAppText(key, rideTemperatureDisplay(millicelsius: value.value).text)
    }

    var title: String {
        snapshot?.title ?? VescRideSnapshot.defaultTitle
    }

    var subtitle: String {
        if phase != .live {
            return connectionStatusText ?? phase.displayText
        }
        if let warningCard { return warningCard.title }
        guard let snapshot, snapshot.operatingState != .unknown else {
            return connectionStatusText ?? pevLocalizedText("euc.status.connected")
        }
        return vescRideSubtitle(snapshot)
    }

    var statusTone: RideStatusTone {
        guard phase == .live else { return .warning }
        return warningCard == nil ? .vescRide : .warning
    }

    var speedReadout: RideHeroReadout {
        .vesc(snapshot: snapshot, now: now)
    }

    var warningCard: PevWarningCard? {
        guard let snapshot else { return nil }
        switch snapshot.warning {
        case .lowVoltage:
            return warningCard("vesc.warning.low_voltage")
        case .highVoltage:
            return warningCard("vesc.warning.high_voltage")
        case .mosfetTemperature:
            return warningCard("vesc.warning.mosfet_temperature")
        case .motorTemperature:
            return warningCard("vesc.warning.motor_temperature")
        case .current:
            return warningCard("vesc.warning.current")
        case .dutyPushback:
            return warningCard("vesc.warning.duty_pushback", showsFootpad: true)
        case .speedPushback:
            return warningCard("vesc.warning.duty_pushback")
        case .temperaturePushback:
            return warningCard("vesc.warning.temperature_pushback")
        case .wheelslip:
            return warningCard("vesc.warning.wheelslip")
        case .sensors:
            return warningCard("vesc.warning.sensors", showsFootpad: true)
        case .lowBattery:
            return warningCard("vesc.warning.low_battery")
        case .error:
            return warningCard("vesc.warning.error")
        case .bmsConnection:
            return warningCard("vesc.warning.error")
        case .none:
            return stopWarningCard
        case .unknown:
            return nil
        }
    }

    var dashboardSupport: VescRideDashboardSupport {
        VescRideSnapshot.dashboardSupport(
            for: snapshot,
            phase: phase,
            at: now,
            staleAfter: RideTelemetryFreshnessPolicy.staleAfter
        )
    }

    var dashboardTiles: [PevDashboardTile] {
        guard let snapshot else { return [] }
        if usesStandardInstruments { return standardDashboardTiles }
        return [
            PevDashboardTile(
                kind: .batteryVoltage,
                label: localizedAppText("vesc.metric.battery_voltage"),
                metricValue: snapshot.batteryVoltageMetricValue,
                unit: RideUnits.voltageUnit,
                detail: batteryDetail,
                accent: .yellow
            ),
            PevDashboardTile(
                kind: .motorCurrent,
                label: localizedAppText("vesc.metric.motor_current"),
                metricValue: snapshot.motorCurrentMetricValue,
                unit: RideUnits.currentUnit,
                detail: motorCurrentDetail,
                accent: .orange
            ),
            PevDashboardTile(
                kind: .boardAngle,
                label: localizedAppText("vesc.metric.board_angle"),
                metricValue: snapshot.boardAngleMetricValue,
                unit: RideUnits.angleUnit,
                detail: boardAngleDetail ?? localizedAppText("vesc.board_angle.unavailable"),
                accent: .cyan
            ),
            PevDashboardTile(
                kind: .controller,
                label: localizedAppText("vesc.metric.controller"),
                metricValue: snapshot.controllerTemperatureMetricValue,
                unit: RideUnits.temperatureUnit,
                detail: controllerTemperatureDetail,
                accent: .green
            ),
        ]
    }

    /// Application discovery is independent of physical class. Standard telemetry never
    /// acquires Refloat balance instruments from a manually selected skateboard class.
    var usesStandardInstruments: Bool { snapshot?.application == .absent }

    var standardEnergyTile: PevDashboardTile {
        standardDashboardTiles.first { $0.kind == .batteryLevel }
            ?? standardDashboardTiles[0]
    }

    var standardSummaryTiles: [PevDashboardTile] {
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: RideUnits.speedUnit)
        func distanceTile(
            _ kind: PevDashboardTileKind, _ labelKey: String, _ distance: Distance?
        ) -> PevDashboardTile {
            let text = distance.map { RideUnits.distanceText(millimetres: $0.value, unit: distanceUnit) }
            return PevDashboardTile(
                kind: kind, label: localizedAppText(labelKey),
                metricValue: text.map { .available(display: $0, accessibility: $0) } ?? .unavailable,
                unit: distanceUnit, detail: "", accent: .cyan
            )
        }
        var tiles = [distanceTile(.tripDistance, "vesc.metric.trip", snapshot?.tripDistance)]
        if snapshot?.isVescProtocol == false {
            tiles.append(distanceTile(.odometer, "ride.metric.odometer", snapshot?.odometer))
        }
        let duration = snapshot?.rideDuration.map {
            RideUnits.durationText(milliseconds: $0.rawValue)
        }
        tiles.append(
            PevDashboardTile(
                kind: .rideDuration, label: localizedAppText("vesc.metric.ride_time"),
                metricValue: duration.map { .available(display: $0, accessibility: $0) } ?? .unavailable,
                unit: "", detail: "", accent: .cyan
            )
        )
        return tiles
    }

    var standardSecondaryTiles: [PevDashboardTile] {
        standardDashboardTiles.filter {
            $0.kind == .batteryCurrent || $0.kind == .controller || $0.kind == .motorTemperature
        }
    }

    private var standardDashboardTiles: [PevDashboardTile] {
        var tiles =
            [
                PevDashboardTile(
                    kind: .batteryVoltage, label: localizedAppText("vesc.metric.pack_voltage"),
                    metricValue: snapshot?.batteryVoltageMetricValue ?? .unavailable,
                    unit: RideUnits.voltageUnit, detail: "", accent: .yellow
                ),
                PevDashboardTile(
                    kind: .batteryCurrent, label: localizedAppText("vesc.metric.battery_current"),
                    // BatteryCurrent's presentation already contains its unit and direction.
                    metricValue: snapshot?.batteryCurrentMetricValue ?? .unavailable,
                    unit: "", detail: "", accent: .cyan
                ),
                PevDashboardTile(
                    kind: .motorCurrent, label: localizedAppText("vesc.metric.motor_current"),
                    metricValue: snapshot?.motorCurrentMetricValue ?? .unavailable,
                    unit: RideUnits.currentUnit, detail: motorCurrentDetail, accent: .orange
                ),
                PevDashboardTile(
                    kind: .controller, label: localizedAppText("vesc.metric.controller_temperature"),
                    metricValue: snapshot?.controllerTemperatureMetricValue ?? .unavailable,
                    unit: RideUnits.temperatureUnit, detail: "", accent: .green
                ),
                PevDashboardTile(
                    kind: .motorTemperature, label: localizedAppText("vesc.metric.motor_temperature"),
                    metricValue: snapshot?.motorTemperatureMetricValue ?? .unavailable,
                    unit: RideUnits.temperatureUnit, detail: "", accent: .green
                ),
            ] + standardSummaryTiles
        let batteryReading = telemetry.flatMap {
            RideCockpitTelemetryFormatter.horizonBatteryReading(telemetry: $0, now: now)
        }
        if let batteryReading {
            let text = RideUnits.percentText(batteryReading.percent)
            tiles.insert(
                PevDashboardTile(
                    kind: .batteryLevel, label: localizedAppText("ride.metric.battery"),
                    metricValue: .available(display: text, accessibility: text), unit: RideUnits.percentUnit,
                    detail: batteryReading.isEstimated ? localizedAppText("ride.detail.estimated") : "",
                    accent: .green
                ), at: 0
            )
        }
        return tiles
    }

    private var stopWarningCard: PevWarningCard? {
        guard let snapshot else { return nil }
        let stopReason = snapshot.stopReason
        let titleKey: String
        switch stopReason {
        case .none: return nil
        case .pitch: titleKey = "vesc.stop.pitch"
        case .roll: titleKey = "vesc.stop.roll"
        case .switchHalf:
            guard
                mobileRideShowsFootpadStop(
                    operatingState: snapshot.operatingState, speedMmPerS: snapshot.boardSpeed?.value
                )
            else { return nil }
            titleKey = "vesc.stop.switch_half"
        case .switchFull:
            guard
                mobileRideShowsFootpadStop(
                    operatingState: snapshot.operatingState, speedMmPerS: snapshot.boardSpeed?.value
                )
            else { return nil }
            titleKey = "vesc.stop.switch_full"
        case .reverse: titleKey = "vesc.stop.reverse"
        case .quickStop: titleKey = "vesc.stop.quick_stop"
        }
        return PevWarningCard(
            title: localizedAppText(titleKey),
            detail: localizedAppText("vesc.stop.detail")
        )
    }

    private func warningCard(_ titleKey: String, showsFootpad: Bool = false) -> PevWarningCard {
        PevWarningCard(
            title: localizedAppText(titleKey),
            detail: showsFootpad
                ? footpadText ?? localizedAppText("vesc.warning.live_telemetry")
                : localizedAppText("vesc.warning.live_telemetry")
        )
    }

    private var footpadText: String? {
        snapshot?.footpad?.summaryText
    }

    private var batteryDetail: String {
        guard let snapshot else { return "" }
        switch snapshot.batteryReadback {
        case .reported(let level, let current):
            let level = localizedAppText("ride.value.percent", level)
            if let current {
                return localizedAppText("vesc.battery_detail.reported_current", level, current)
            }
            return localizedAppText("vesc.battery_detail.reported_unavailable", level)
        case .estimated(let level, let current):
            let level = localizedAppText("ride.value.percent", level)
            if let current {
                return localizedAppText("vesc.battery_detail.estimated_current", level, current)
            }
            return localizedAppText("vesc.battery_detail.estimated_unavailable", level)
        case .unavailable(let current):
            if let current {
                return localizedAppText("vesc.battery_detail.unavailable_current", current)
            }
            return localizedAppText("vesc.battery_detail.unavailable_unavailable")
        }
    }

    private var motorCurrentDetail: String {
        guard let snapshot else {
            return localizedAppText("vesc.current.unavailable")
        }
        switch snapshot.motorCurrentDetail {
        case .available(let powerFlow):
            return powerFlowDetail(powerFlow, fallback: localizedAppText("vesc.phase_current"))
        case .unavailable:
            return localizedAppText("vesc.current.unavailable")
        }
    }

    private var boardAngleDetail: String? {
        guard let snapshot else { return nil }
        switch snapshot.boardAngleReadback {
        case .available(let orientation, let balanceAngle):
            let direction =
                switch orientation {
                case .noseDown: "nose_down"
                case .level: "level"
                case .noseUp: "nose_up"
                }
            if let balanceAngle {
                return localizedAppText("vesc.board_angle.\(direction)_with_balance", balanceAngle)
            }
            return localizedAppText("vesc.board_angle.\(direction)")
        case .unavailable:
            return nil
        }
    }

    private var controllerTemperatureDetail: String {
        guard let snapshot else {
            return localizedAppText("vesc.motor_temperature.unavailable")
        }
        switch snapshot.controllerTemperatureReadback {
        case .available(let motorTemperature):
            return localizedAppText(
                "vesc.motor_temperature.available",
                motorTemperature,
                RideUnits.temperatureUnit
            )
        case .unavailable:
            return localizedAppText("vesc.motor_temperature.unavailable")
        }
    }
}
