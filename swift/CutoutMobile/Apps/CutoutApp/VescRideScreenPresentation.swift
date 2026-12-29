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
        let input = telemetry.map { telemetry in
            let controller = temperatureReading(
                value: telemetry.controllerTemperature,
                source: telemetry.controllerTemperatureSource,
                quality: telemetry.controllerTemperatureQuality,
                observedAt: telemetry.controllerTemperatureObservedAt
            )
            let motor = temperatureReading(
                value: telemetry.motorTemperature,
                source: telemetry.motorTemperatureSource,
                quality: telemetry.motorTemperatureQuality,
                observedAt: telemetry.motorTemperatureObservedAt
            )
            let assist = assistLevelReading(
                value: telemetry.ebikeAssistLevel,
                source: telemetry.ebikeAssistLevelSource,
                quality: telemetry.ebikeAssistLevelQuality,
                observedAt: telemetry.ebikeAssistLevelObservedAt
            )
            return MobileRideVehicleContextInputDto(
                controllerTemperature: controller.0,
                controllerTemperatureObservedAtMs: controller.1,
                motorTemperature: motor.0,
                motorTemperatureObservedAtMs: motor.1,
                ebikeAssistLevel: assist.0,
                ebikeAssistLevelObservedAtMs: assist.1
            )
        }
        guard
            let context = mobileProjectRideVehicleContext(
                vehicleKind: vehicleKind,
                input: input,
                nowMs: now.rawValue
            )
        else { return nil }

        switch context {
        case .controllerTemperature(let valueMillicelsius):
            return localizedAppText(
                "ride.horizon.context.controller_temperature",
                rideTemperatureDisplay(millicelsius: valueMillicelsius).text
            )
        case .motorTemperature(let valueMillicelsius):
            return localizedAppText(
                "ride.horizon.context.motor_temperature",
                rideTemperatureDisplay(millicelsius: valueMillicelsius).text
            )
        case .assistLevel(let level):
            return localizedAppText("ride.horizon.context.assist_level", Int64(level))
        }
    }

    static func thermalWarningTitle(
        warning: VescRideWarning?,
        telemetry: TelemetrySnapshot?,
        now: MonotonicMilliseconds,
        isStale: Bool,
        fallbackTitle: String? = nil
    ) -> String? {
        guard let warning else { return fallbackTitle }
        let controller = temperatureReading(
            value: telemetry?.controllerTemperature,
            source: telemetry?.controllerTemperatureSource,
            quality: telemetry?.controllerTemperatureQuality,
            observedAt: telemetry?.controllerTemperatureObservedAt
        )
        let motor = temperatureReading(
            value: telemetry?.motorTemperature,
            source: telemetry?.motorTemperatureSource,
            quality: telemetry?.motorTemperatureQuality,
            observedAt: telemetry?.motorTemperatureObservedAt
        )
        let projection = mobileProjectRideTemperature(
            input: MobileRideTemperatureInputDto(
                warning: warning,
                hasTypedTelemetry: telemetry != nil,
                controllerTemperature: controller.0,
                controllerTemperatureObservedAtMs: controller.1,
                motorTemperature: motor.0,
                motorTemperatureObservedAtMs: motor.1,
                batteryTemperature: nil,
                batteryTemperatureObservedAtMs: nil,
                legacyControllerTemperatureMillicelsius: nil,
                legacyMotorTemperatureMillicelsius: nil,
                legacyObservedAtMs: nil
            ),
            isStale: isStale,
            nowMs: now.rawValue
        )
        let titleKey: String
        let fallbackKey: String
        switch projection.component {
        case .motor:
            titleKey = "ride.horizon.warning.motor_temperature"
            fallbackKey = "vesc.warning.motor_temperature"
        case .controller:
            titleKey = "ride.horizon.warning.controller_temperature"
            fallbackKey = "vesc.warning.mosfet_temperature"
        case .hottest, .unavailable:
            return fallbackTitle
        }
        guard let valueMillicelsius = projection.valueMillicelsius else {
            return fallbackTitle ?? localizedAppText(fallbackKey)
        }
        return localizedAppText(
            titleKey,
            rideTemperatureDisplay(millicelsius: valueMillicelsius).text,
            RideUnits.temperatureUnit
        )
    }

    private static func temperatureReading(
        value: Temperature?,
        source: ReadbackSource?,
        quality: ReadbackQuality?,
        observedAt: MonotonicMilliseconds?
    ) -> (TemperatureReading?, MobileMonotonicMillisDto?) {
        guard let value, let source, let quality else { return (nil, nil) }
        return (
            TemperatureReading(
                value: value,
                source: source,
                quality: quality,
                verification: .unverified
            ),
            observedAt.map { MobileMonotonicMillisDto(milliseconds: $0.rawValue) }
        )
    }

    private static func assistLevelReading(
        value: UInt8?,
        source: ReadbackSource?,
        quality: ReadbackQuality?,
        observedAt: MonotonicMilliseconds?
    ) -> (EbikeAssistLevelReading?, MobileMonotonicMillisDto?) {
        guard let value, let source, let quality else { return (nil, nil) }
        return (
            EbikeAssistLevelReading(
                value: EbikeAssistLevel(value: value),
                source: source,
                quality: quality,
                verification: .unverified
            ),
            observedAt.map { MobileMonotonicMillisDto(milliseconds: $0.rawValue) }
        )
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
        guard let snapshot,
            let card = mobileRideWarningCard(
                vehicleKind: snapshot.rideVehicle.vehicleKind,
                warning: snapshot.warning, stop: snapshot.stopReason,
                operatingState: snapshot.operatingState, speedMmPerS: snapshot.boardSpeed?.value
            )
        else { return nil }
        let detail = localizedAppText(card.detailKey)
        return PevWarningCard(
            title: localizedAppText(card.titleKey),
            detail: card.showsFootpad ? (footpadText ?? detail) : detail
        )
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
