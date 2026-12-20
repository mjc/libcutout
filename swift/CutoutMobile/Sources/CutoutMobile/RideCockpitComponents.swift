import CutoutMobileFFI
import SwiftUI

/// Formatted telemetry value for one configurable cockpit tile.
public struct RideCockpitTileReading: Identifiable, Equatable, Sendable {
    public let kind: MobileRideTelemetryTileKindDto
    public let label: String
    public let value: String
    public let unit: String
    public let accessibilityValue: String
    public let isAvailable: Bool

    public var id: MobileRideTelemetryTileKindDto { kind }

    public init(
        kind: MobileRideTelemetryTileKindDto,
        label: String,
        value: String,
        unit: String,
        accessibilityValue: String,
        isAvailable: Bool
    ) {
        self.kind = kind
        self.label = label
        self.value = value
        self.unit = unit
        self.accessibilityValue = accessibilityValue
        self.isAvailable = isAvailable
    }
}

/// Shared formatting and telemetry conversion for the configurable Ride cockpit.
public enum RideCockpitTelemetryFormatter {
    public static let unavailablePlaceholder = "—"

    public static func horizonRangeLearningInput(
        telemetry: TelemetrySnapshot?,
        isLive: Bool,
        isStale: Bool,
        now: MonotonicMilliseconds
    ) -> MobileHorizonRangeLearningInputDto {
        let chargeMode: MobileChargeModeDto? = telemetry?.chargeMode.map { mode in
            switch mode {
            case .unknown: .unknown
            case .charging: .charging
            case .notCharging: .notCharging
            }
        }
        let batteryReported: MobileHorizonBatteryReadingDto? = telemetry.flatMap { telemetry in
            guard let reading = telemetry.batteryLevelReported,
                RideDisplayPolicy.telemetryIsFresh(
                    observedAt: telemetry.batteryLevelReportedObservedAt,
                    now: now
                )
            else { return nil }
            return MobileHorizonBatteryReadingDto(
                percent: reading.value,
                observedAtMs: telemetry.batteryLevelReportedObservedAt?.rawValue
            )
        }
        let batteryEstimated: MobileHorizonBatteryReadingDto? = telemetry.flatMap { telemetry in
            guard let reading = telemetry.batteryLevelEstimated,
                RideDisplayPolicy.telemetryIsFresh(
                    observedAt: telemetry.batteryLevelEstimatedObservedAt,
                    now: now
                )
            else { return nil }
            return MobileHorizonBatteryReadingDto(
                percent: reading.value,
                observedAtMs: telemetry.batteryLevelEstimatedObservedAt?.rawValue
            )
        }
        return MobileHorizonRangeLearningInputDto(
            isLive: isLive,
            isStale: isStale,
            operatingState: telemetry?.operatingState,
            chargeMode: chargeMode,
            packCapacityWh: telemetry?.packCapacityWh,
            batteryReported: batteryReported,
            batteryEstimated: batteryEstimated,
            nowMs: now.rawValue
        )
    }

    public static func rangeLearningEligible(
        telemetry: TelemetrySnapshot?,
        isLive: Bool,
        isStale: Bool,
        now: MonotonicMilliseconds
    ) -> Bool {
        mobileHorizonRangeLearningEligible(
            input: horizonRangeLearningInput(
                telemetry: telemetry,
                isLive: isLive,
                isStale: isStale,
                now: now
            )
        )
    }

    /// Whether the selected power source still has a fresh observation.
    public static func powerIsFresh(telemetry: TelemetrySnapshot?, now: MonotonicMilliseconds) -> Bool {
        guard let telemetry else { return false }
        let isMetricFresh: (MonotonicMilliseconds?) -> Bool = { observedAt in
            RideDisplayPolicy.telemetryIsFresh(observedAt: observedAt ?? telemetry.at ?? now, now: now)
        }
        return switch telemetry.powerPresentation {
        case .calculatedPackCurrent(_):
            isMetricFresh(telemetry.voltageObservedAt) && isMetricFresh(telemetry.batteryCurrentObservedAt)
        case .calculated, .estimated, .reported:
            isMetricFresh(telemetry.powerObservedAt)
        case .unavailable:
            false
        }
    }

    /// Selects the newest usable battery provenance by source priority, considering each
    /// battery source's own observation clock. Aggregate telemetry freshness is not a substitute.
    public static func horizonBatteryReading(
        telemetry: TelemetrySnapshot?,
        now: MonotonicMilliseconds
    ) -> (percent: Int, isEstimated: Bool)? {
        guard let telemetry else { return nil }

        if let reported = telemetry.batteryLevelReported,
            RideDisplayPolicy.telemetryIsFresh(
                observedAt: telemetry.batteryLevelReportedObservedAt,
                now: now
            )
        {
            return (Int(reported.value), false)
        }

        if let estimated = telemetry.batteryLevelEstimated,
            RideDisplayPolicy.telemetryIsFresh(
                observedAt: telemetry.batteryLevelEstimatedObservedAt,
                now: now
            )
        {
            return (Int(estimated.value), true)
        }

        return nil
    }

    /// Converts directional controller speed to nonnegative ride distance speed without signed overflow.
    public static func unsignedSpeedMagnitude(from speedMmPerS: Int32) -> UInt32 {
        speedMmPerS.magnitude
    }

    public static func title(for kind: MobileRideTelemetryTileKindDto) -> String {
        switch kind {
        case .packVoltage: pevLocalizedText("ride.cockpit.tile.pack_voltage")
        case .batteryCurrent: pevLocalizedText("ride.cockpit.tile.battery_current")
        case .motorCurrent: pevLocalizedText("ride.cockpit.tile.motor_current")
        case .power: pevLocalizedText("ride.cockpit.tile.power")
        case .temperature: pevLocalizedText("ride.cockpit.tile.temperature")
        case .controllerTemperature: pevLocalizedText("ride.cockpit.tile.controller_temperature")
        case .motorTemperature: pevLocalizedText("ride.cockpit.tile.motor_temperature")
        case .pitch: pevLocalizedText("ride.cockpit.tile.pitch")
        case .roll: pevLocalizedText("ride.cockpit.tile.roll")
        case .odometer: pevLocalizedText("ride.cockpit.tile.odometer")
        case .tripDistance: pevLocalizedText("ride.cockpit.tile.trip_distance")
        case .gpsSpeed: pevLocalizedText("ride.cockpit.tile.gps_speed")
        case .cellSpread: pevLocalizedText("ride.cockpit.tile.cell_spread")
        }
    }

    public static func shortTitle(for kind: MobileRideTelemetryTileKindDto) -> String {
        switch kind {
        case .packVoltage: pevLocalizedText("ride.cockpit.tile.short.pack_voltage")
        case .batteryCurrent: pevLocalizedText("ride.cockpit.tile.short.battery_current")
        case .motorCurrent: pevLocalizedText("ride.cockpit.tile.short.motor_current")
        case .power: pevLocalizedText("ride.cockpit.tile.short.power")
        case .temperature: pevLocalizedText("ride.cockpit.tile.short.temperature")
        case .controllerTemperature: pevLocalizedText("ride.cockpit.tile.short.controller_temperature")
        case .motorTemperature: pevLocalizedText("ride.cockpit.tile.short.motor_temperature")
        case .pitch: pevLocalizedText("ride.cockpit.tile.short.pitch")
        case .roll: pevLocalizedText("ride.cockpit.tile.short.roll")
        case .odometer: pevLocalizedText("ride.cockpit.tile.short.odometer")
        case .tripDistance: pevLocalizedText("ride.cockpit.tile.short.trip_distance")
        case .gpsSpeed: pevLocalizedText("ride.cockpit.tile.short.gps_speed")
        case .cellSpread: pevLocalizedText("ride.cockpit.tile.short.cell_spread")
        }
    }

    public static func trackerValues(from telemetry: TelemetrySnapshot) -> MobileRideCockpitValuesDto {
        let batteryPercent = (telemetry.batteryLevelReported ?? telemetry.batteryLevelEstimated)?.value
        let currentMilliamps: Int32? = telemetry.batteryCurrent.flatMap { current in
            switch current {
            case .zero: 0
            case .currentOut(let milliamps): Int32(clamping: milliamps)
            case .currentIn(let milliamps): -Int32(clamping: milliamps)
            case .unknown: nil
            }
        }
        let maxTempMillicelsius = [
            telemetry.controllerTemperature?.value,
            telemetry.motorTemperature?.value,
            telemetry.batteryTemperature?.value,
        ]
        .compactMap { $0 }
        .max()

        return MobileRideCockpitValuesDto(
            speedMmPerS: telemetry.speed?.value,
            pwmPermille: telemetry.pwm?.permille,
            pwmObservedAtMs: telemetry.pwmObservedAt?.rawValue,
            batteryPercent: batteryPercent,
            voltageMillivolts: telemetry.voltage?.value,
            batteryCurrentMilliamps: currentMilliamps,
            powerMilliwatts: telemetry.powerPresentation.power?.value ?? telemetry.power?.value,
            temperatureMillicelsius: maxTempMillicelsius
        )
    }

    public static func tileReadings(
        for kinds: [MobileRideTelemetryTileKindDto],
        telemetry: TelemetrySnapshot?,
        bmsSnapshot: BmsSnapshot?,
        phoneLocation: PhoneLocationReadback,
        now: MonotonicMilliseconds,
        isStale: Bool,
        useMetricUnits: Bool = false,
        rideDistanceMillimetres: UInt64? = nil
    ) -> [RideCockpitTileReading] {
        let distanceUnit = RideUnits.distanceUnit(useMetricUnits: useMetricUnits)
        return kinds.map { kind in
            tileReading(
                kind: kind,
                telemetry: isStale ? nil : telemetry,
                bmsSnapshot: isStale ? nil : bmsSnapshot,
                phoneLocation: phoneLocation,
                now: now,
                distanceUnit: distanceUnit,
                useMetricUnits: useMetricUnits,
                rideDistanceMillimetres: isStale ? nil : rideDistanceMillimetres
            )
        }
    }

    public static func tileReadings(
        for kinds: [MobileRideTelemetryTileKindDto],
        legacyTiles: [PevDashboardTile],
        gpsSpeed: PevDashboardTile,
        isStale: Bool
    ) -> [RideCockpitTileReading] {
        kinds.map { kind in
            if isStale {
                return unavailableReading(kind: kind)
            }
            let matchedTile: PevDashboardTile?
            switch kind {
            case .packVoltage:
                matchedTile = legacyTiles.first { $0.kind == .packVoltage || $0.kind == .batteryVoltage }
            case .batteryCurrent:
                matchedTile = legacyTiles.first { $0.kind == .batteryCurrent }
            case .motorCurrent:
                matchedTile = legacyTiles.first { $0.kind == .motorCurrent }
            case .power:
                matchedTile = legacyTiles.first { $0.kind == .power }
            case .temperature, .controllerTemperature:
                matchedTile = legacyTiles.first { $0.kind == .thermal || $0.kind == .controller }
            case .motorTemperature:
                matchedTile = legacyTiles.first { $0.kind == .motorTemperature }
            case .pitch:
                matchedTile = legacyTiles.first { $0.kind == .boardAngle }
            case .odometer:
                matchedTile = legacyTiles.first { $0.kind == .odometer }
            case .tripDistance:
                matchedTile = legacyTiles.first { $0.kind == .tripDistance }
            case .gpsSpeed:
                matchedTile = gpsSpeed
            case .roll, .cellSpread:
                matchedTile = nil
            }
            guard let tile = matchedTile, case .available(let display, _) = tile.metricValue else {
                return unavailableReading(kind: kind)
            }
            return availableReading(kind: kind, value: display, unit: tile.unit)
        }
    }

    public static func tileReadings(
        for kinds: [MobileRideTelemetryTileKindDto],
        vescSnapshot: VescRideSnapshot?,
        telemetry: TelemetrySnapshot?,
        bmsSnapshot: BmsSnapshot?,
        phoneLocation: PhoneLocationReadback,
        now: MonotonicMilliseconds,
        isStale: Bool,
        useMetricUnits: Bool = false,
        rideDistanceMillimetres: UInt64? = nil
    ) -> [RideCockpitTileReading] {
        let distanceUnit = RideUnits.distanceUnit(useMetricUnits: useMetricUnits)
        let activeVesc = isStale ? nil : vescSnapshot
        let activeTelemetry = isStale ? nil : telemetry
        let activeBms = isStale ? nil : bmsSnapshot
        return kinds.map { kind in
            if let vescSnapshot = activeVesc {
                switch kind {
                case .packVoltage:
                    if let voltage = vescSnapshot.batteryVoltage {
                        return availableReading(
                            kind: kind,
                            value: RideUnits.voltageText(millivolts: voltage.value, fractionDigits: 1),
                            unit: RideUnits.voltageUnit
                        )
                    }
                case .batteryCurrent:
                    if let current = vescSnapshot.batteryCurrent {
                        return batteryCurrentReading(kind: kind, current: current)
                    }
                case .motorCurrent:
                    if let motorCurrent = vescSnapshot.motorCurrent {
                        return availableReading(
                            kind: kind,
                            value: RideUnits.currentText(milliamps: motorCurrent.value, fractionDigits: 1),
                            unit: RideUnits.currentUnit
                        )
                    }
                case .power:
                    if RideCockpitTelemetryFormatter.powerIsFresh(telemetry: telemetry, now: now),
                        let power = telemetry?.powerPresentation.power
                    {
                        return availableReading(
                            kind: kind,
                            value: RideUnits.powerText(milliwatts: power.value),
                            unit: RideUnits.powerUnit
                        )
                    }
                case .temperature:
                    let maxTemp = [
                        vescSnapshot.controllerTemperature?.value,
                        vescSnapshot.motorTemperature?.value,
                        telemetry?.batteryTemperature?.value,
                    ]
                    .compactMap { $0 }
                    .max()
                    if let maxTemp {
                        return availableReading(
                            kind: kind,
                            value: RideUnits.temperatureText(millicelsius: maxTemp, fractionDigits: 0),
                            unit: RideUnits.temperatureUnit
                        )
                    }
                case .controllerTemperature:
                    if let temp = vescSnapshot.controllerTemperature {
                        return availableReading(
                            kind: kind,
                            value: RideUnits.temperatureText(millicelsius: temp.value, fractionDigits: 0),
                            unit: RideUnits.temperatureUnit
                        )
                    }
                case .motorTemperature:
                    if let temp = vescSnapshot.motorTemperature {
                        return availableReading(
                            kind: kind,
                            value: RideUnits.temperatureText(millicelsius: temp.value, fractionDigits: 0),
                            unit: RideUnits.temperatureUnit
                        )
                    }
                case .pitch:
                    if let angle = vescSnapshot.boardAngle {
                        return availableReading(
                            kind: kind,
                            value: RideUnits.angleText(millidegrees: angle.value, fractionDigits: 1),
                            unit: RideUnits.angleUnit
                        )
                    }
                case .roll:
                    if let angle = vescSnapshot.roll ?? telemetry?.roll {
                        return availableReading(
                            kind: kind,
                            value: RideUnits.angleText(millidegrees: angle.value, fractionDigits: 1),
                            unit: RideUnits.angleUnit
                        )
                    }
                case .odometer:
                    if let odometer = vescSnapshot.odometer ?? telemetry?.distance {
                        return availableReading(
                            kind: kind,
                            value: RideUnits.distanceText(
                                millimeters: odometer.value,
                                useMetricUnits: useMetricUnits
                            ),
                            unit: distanceUnit
                        )
                    }
                case .tripDistance:
                    if let tripMm = vescSnapshot.tripDistance?.value
                        ?? telemetry?.tripDistance?.value
                        ?? rideDistanceMillimetres
                    {
                        return availableReading(
                            kind: kind,
                            value: RideUnits.distanceText(
                                millimeters: tripMm,
                                useMetricUnits: useMetricUnits
                            ),
                            unit: distanceUnit
                        )
                    }
                case .gpsSpeed, .cellSpread:
                    break
                }
            }
            return tileReading(
                kind: kind,
                telemetry: activeTelemetry,
                bmsSnapshot: activeBms,
                phoneLocation: phoneLocation,
                now: now,
                distanceUnit: distanceUnit,
                useMetricUnits: useMetricUnits,
                rideDistanceMillimetres: isStale ? nil : rideDistanceMillimetres
            )
        }
    }

    private static func tileReading(
        kind: MobileRideTelemetryTileKindDto,
        telemetry: TelemetrySnapshot?,
        bmsSnapshot: BmsSnapshot?,
        phoneLocation: PhoneLocationReadback,
        now: MonotonicMilliseconds,
        distanceUnit: String,
        useMetricUnits: Bool = false,
        rideDistanceMillimetres: UInt64? = nil
    ) -> RideCockpitTileReading {
        switch kind {
        case .packVoltage:
            guard let voltage = telemetry?.voltage else { return unavailableReading(kind: kind) }
            return availableReading(
                kind: kind,
                value: RideUnits.voltageText(millivolts: voltage.value, fractionDigits: 1),
                unit: RideUnits.voltageUnit
            )
        case .batteryCurrent:
            guard let current = telemetry?.batteryCurrent else { return unavailableReading(kind: kind) }
            return batteryCurrentReading(kind: kind, current: current)
        case .motorCurrent:
            guard let motorCurrent = telemetry?.motorCurrent else { return unavailableReading(kind: kind) }
            return availableReading(
                kind: kind,
                value: RideUnits.currentText(milliamps: motorCurrent.value, fractionDigits: 1),
                unit: RideUnits.currentUnit
            )
        case .power:
            guard RideCockpitTelemetryFormatter.powerIsFresh(telemetry: telemetry, now: now),
                let power = telemetry?.powerPresentation.power
            else {
                return unavailableReading(kind: kind)
            }
            return availableReading(
                kind: kind,
                value: RideUnits.powerText(milliwatts: power.value),
                unit: RideUnits.powerUnit
            )
        case .temperature:
            let maxTemp = [
                telemetry?.controllerTemperature?.value,
                telemetry?.motorTemperature?.value,
                telemetry?.batteryTemperature?.value,
            ]
            .compactMap { $0 }
            .max()
            guard let maxTemp else { return unavailableReading(kind: kind) }
            return availableReading(
                kind: kind,
                value: RideUnits.temperatureText(millicelsius: maxTemp, fractionDigits: 0),
                unit: RideUnits.temperatureUnit
            )
        case .controllerTemperature:
            guard let temp = telemetry?.controllerTemperature else { return unavailableReading(kind: kind) }
            return availableReading(
                kind: kind,
                value: RideUnits.temperatureText(millicelsius: temp.value, fractionDigits: 0),
                unit: RideUnits.temperatureUnit
            )
        case .motorTemperature:
            guard let temp = telemetry?.motorTemperature else { return unavailableReading(kind: kind) }
            return availableReading(
                kind: kind,
                value: RideUnits.temperatureText(millicelsius: temp.value, fractionDigits: 0),
                unit: RideUnits.temperatureUnit
            )
        case .pitch:
            guard let pitch = telemetry?.pitch else { return unavailableReading(kind: kind) }
            return availableReading(
                kind: kind,
                value: RideUnits.angleText(millidegrees: pitch.value, fractionDigits: 1),
                unit: RideUnits.angleUnit
            )
        case .roll:
            guard let roll = telemetry?.roll else { return unavailableReading(kind: kind) }
            return availableReading(
                kind: kind,
                value: RideUnits.angleText(millidegrees: roll.value, fractionDigits: 1),
                unit: RideUnits.angleUnit
            )
        case .odometer:
            guard let distance = telemetry?.distance else { return unavailableReading(kind: kind) }
            return availableReading(
                kind: kind,
                value: RideUnits.distanceText(
                    millimeters: distance.value,
                    useMetricUnits: useMetricUnits
                ),
                unit: distanceUnit
            )
        case .tripDistance:
            guard let tripMm = telemetry?.tripDistance?.value ?? rideDistanceMillimetres else {
                return unavailableReading(kind: kind)
            }
            return availableReading(
                kind: kind,
                value: RideUnits.distanceText(
                    millimeters: tripMm,
                    useMetricUnits: useMetricUnits
                ),
                unit: distanceUnit
            )
        case .gpsSpeed:
            guard phoneLocation.freshness(at: now) == .fresh,
                let speed = phoneLocation.speed.millimetersPerSecond
            else {
                return unavailableReading(kind: kind)
            }
            return availableReading(
                kind: kind,
                value: RideUnits.speedText(
                    millimetersPerSecond: Int64(speed), useMetricUnits: useMetricUnits
                ),
                unit: RideUnits.speedUnit(useMetricUnits: useMetricUnits)
            )
        case .cellSpread:
            guard let delta = bmsSnapshot?.cellDelta else { return unavailableReading(kind: kind) }
            return availableReading(
                kind: kind,
                value: "\(delta.value)",
                unit: "mV"
            )
        }
    }

    private static func batteryCurrentReading(
        kind: MobileRideTelemetryTileKindDto,
        current: BatteryCurrent
    ) -> RideCockpitTileReading {
        let magnitude = RideUnits.currentText(milliamps: current.magnitudeMilliamps, fractionDigits: 1)
        let value: String
        switch current {
        case .currentIn:
            value = "-\(magnitude)"
        case .currentOut, .zero:
            value = magnitude
        case .unknown:
            if magnitude == RideUnits.currentText(milliamps: 0, fractionDigits: 1) {
                value = magnitude
            } else {
                value = "?\(magnitude)"
            }
        }
        return RideCockpitTileReading(
            kind: kind,
            label: shortTitle(for: kind),
            value: value,
            unit: RideUnits.currentUnit,
            accessibilityValue: current.displayText,
            isAvailable: true
        )
    }

    private static func availableReading(
        kind: MobileRideTelemetryTileKindDto,
        value: String,
        unit: String
    ) -> RideCockpitTileReading {
        RideCockpitTileReading(
            kind: kind,
            label: shortTitle(for: kind),
            value: value,
            unit: unit,
            accessibilityValue: rideAccessibilityValue([value, unit]),
            isAvailable: true
        )
    }

    private static func unavailableReading(kind: MobileRideTelemetryTileKindDto) -> RideCockpitTileReading {
        RideCockpitTileReading(
            kind: kind,
            label: shortTitle(for: kind),
            value: unavailablePlaceholder,
            unit: "",
            accessibilityValue: pevLocalizedText("metric.availability.unavailable"),
            isAvailable: false
        )
    }

    public static func singleSampleProjection(
        headroomPermille: Int?,
        isStale: Bool,
        alarmThresholdPermille: UInt16
    ) -> MobileHeadroomTraceProjectionDto {
        if isStale || headroomPermille == nil {
            return MobileHeadroomTraceProjectionDto(
                windowMs: 10_000,
                points: [],
                latestHeadroomPermille: nil,
                trailingGapMs: nil,
                isStale: isStale,
                trend: .unavailable,
                alarmThresholdPermille: alarmThresholdPermille
            )
        }
        let clamped = UInt16(max(0, min(1_000, headroomPermille ?? 0)))
        let trend: MobileHeadroomTrendDto = clamped <= alarmThresholdPermille ? .nearLimit : .steady
        return MobileHeadroomTraceProjectionDto(
            windowMs: 10_000,
            points: [
                MobileHeadroomTracePointDto(
                    offsetMs: 10_000,
                    headroomPermille: clamped,
                    connectedToPrevious: false
                )
            ],
            latestHeadroomPermille: clamped,
            trailingGapMs: nil,
            isStale: false,
            trend: trend,
            alarmThresholdPermille: alarmThresholdPermille
        )
    }

    /// Resolves the 3 Horizon bottom summary metrics (`Trip`, `Power`, `Temp`), preserving `Trip` on stale telemetry.
    public static func horizonSummaryMetrics(
        telemetry: TelemetrySnapshot?,
        vescSnapshot: VescRideSnapshot? = nil,
        legacyTiles: [PevDashboardTile] = [],
        rideDistanceMillimetres: UInt64? = nil,
        isStale: Bool,
        warning: VescRideWarning? = nil,
        useMetricUnits: Bool = false,
        now: MonotonicMilliseconds = MonotonicMilliseconds(0)
    ) -> (trip: RideHorizonSummaryMetric, power: RideHorizonSummaryMetric, temperature: RideHorizonSummaryMetric) {
        let distanceUnit = RideUnits.distanceUnit(useMetricUnits: useMetricUnits)
        let emptyLocation = PhoneLocationReadback(
            snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
        )

        let tripReading: RideCockpitTileReading = {
            if let preservedTripMm = rideDistanceMillimetres ?? vescSnapshot?.tripDistance?.value
                ?? telemetry?.tripDistance?.value
            {
                return availableReading(
                    kind: .tripDistance,
                    value: RideUnits.distanceText(
                        millimeters: preservedTripMm,
                        useMetricUnits: useMetricUnits
                    ),
                    unit: distanceUnit
                )
            }
            if let legacyTrip = legacyTiles.first(where: { $0.kind == .tripDistance }),
                case .available(let display, _) = legacyTrip.metricValue
            {
                return availableReading(kind: .tripDistance, value: display, unit: legacyTrip.unit)
            }
            return unavailableReading(kind: .tripDistance)
        }()

        let liveMetrics: [RideCockpitTileReading]
        if vescSnapshot != nil || telemetry != nil {
            let power = tileReadings(
                for: [.power], vescSnapshot: vescSnapshot, telemetry: telemetry,
                bmsSnapshot: nil, phoneLocation: emptyLocation, now: now, isStale: isStale,
                rideDistanceMillimetres: rideDistanceMillimetres
            )
            let temperature = summaryTemperatureReading(
                telemetry: telemetry,
                vescSnapshot: vescSnapshot,
                isStale: isStale,
                warning: warning,
                now: now
            )
            liveMetrics = power + [temperature]
        } else {
            liveMetrics = tileReadings(
                for: [.power, .temperature],
                legacyTiles: legacyTiles,
                gpsSpeed: PevDashboardTile(
                    kind: .gpsSpeed,
                    label: "",
                    metricValue: .unavailable,
                    unit: "",
                    detail: "",
                    accent: .cyan
                ),
                isStale: isStale
            )
        }

        let powerReading = liveMetrics.first { $0.kind == .power } ?? unavailableReading(kind: .power)
        let tempReading =
            liveMetrics.first {
                $0.kind == .temperature || $0.kind == .controllerTemperature || $0.kind == .motorTemperature
            } ?? unavailableReading(kind: .temperature)

        return (
            trip: RideHorizonSummaryMetric.from(reading: tripReading),
            power: RideHorizonSummaryMetric.from(reading: powerReading),
            temperature: RideHorizonSummaryMetric.from(reading: tempReading)
        )
    }

    private static func summaryTemperatureReading(
        telemetry: TelemetrySnapshot?,
        vescSnapshot: VescRideSnapshot?,
        isStale: Bool,
        warning: VescRideWarning?,
        now: MonotonicMilliseconds
    ) -> RideCockpitTileReading {
        guard !isStale else { return unavailableReading(kind: .temperature) }
        // Generic temperature pushback does not identify which sensor is
        // affected. Preserve the warning banner and withhold the summary
        // temperature until Rust provides a component-specific warning.
        guard warning != .temperaturePushback else { return unavailableReading(kind: .temperature) }

        func reportedKnownFresh(
            value: Temperature?,
            source: ReadbackSource?,
            quality: ReadbackQuality?,
            observedAt: MonotonicMilliseconds?
        ) -> Int32? {
            guard let value, source == .reported, quality == .known,
                RideDisplayPolicy.telemetryIsFresh(observedAt: observedAt, now: now)
            else { return nil }
            return value.value
        }

        func telemetryValue(for kind: MobileRideTelemetryTileKindDto) -> Int32? {
            guard let telemetry else { return nil }
            return switch kind {
            case .controllerTemperature:
                reportedKnownFresh(
                    value: telemetry.controllerTemperature,
                    source: telemetry.controllerTemperatureSource,
                    quality: telemetry.controllerTemperatureQuality,
                    observedAt: telemetry.controllerTemperatureObservedAt
                )
            case .motorTemperature:
                reportedKnownFresh(
                    value: telemetry.motorTemperature,
                    source: telemetry.motorTemperatureSource,
                    quality: telemetry.motorTemperatureQuality,
                    observedAt: telemetry.motorTemperatureObservedAt
                )
            default:
                nil
            }
        }

        func componentReading(kind: MobileRideTelemetryTileKindDto) -> RideCockpitTileReading {
            guard let value = telemetryValue(for: kind) else { return unavailableReading(kind: kind) }
            return availableReading(
                kind: kind,
                value: RideUnits.temperatureText(millicelsius: value, fractionDigits: 0),
                unit: RideUnits.temperatureUnit
            )
        }

        if warning == .motorTemperature {
            return componentReading(kind: .motorTemperature)
        }
        if warning == .mosfetTemperature {
            return componentReading(kind: .controllerTemperature)
        }

        var values: [Int32] = []
        if let telemetry {
            values += [
                reportedKnownFresh(
                    value: telemetry.controllerTemperature,
                    source: telemetry.controllerTemperatureSource,
                    quality: telemetry.controllerTemperatureQuality,
                    observedAt: telemetry.controllerTemperatureObservedAt
                ),
                reportedKnownFresh(
                    value: telemetry.motorTemperature,
                    source: telemetry.motorTemperatureSource,
                    quality: telemetry.motorTemperatureQuality,
                    observedAt: telemetry.motorTemperatureObservedAt
                ),
                reportedKnownFresh(
                    value: telemetry.batteryTemperature,
                    source: telemetry.batteryTemperatureSource,
                    quality: telemetry.batteryTemperatureQuality,
                    observedAt: telemetry.batteryTemperatureObservedAt
                ),
            ].compactMap { $0 }
        } else if warning != .temperaturePushback,
            let vescSnapshot,
            RideDisplayPolicy.telemetryIsFresh(observedAt: vescSnapshot.lastUpdate, now: now)
        {
            values += [vescSnapshot.controllerTemperature?.value, vescSnapshot.motorTemperature?.value]
                .compactMap { $0 }
        }

        guard let maxTemperature = values.max() else { return unavailableReading(kind: .temperature) }
        return availableReading(
            kind: .temperature,
            value: RideUnits.temperatureText(millicelsius: maxTemperature, fractionDigits: 0),
            unit: RideUnits.temperatureUnit
        )
    }
}

/// Solid, high-contrast status plate for stale telemetry or active controller warnings.
public struct RideCockpitStatusBanner: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    public enum Kind: Equatable, Sendable {
        case stale
        case warning(title: String)
    }

    let kind: Kind
    let palette: RideCockpitPaletteTokens
    var compact: Bool = false

    public init(kind: Kind, palette: RideCockpitPaletteTokens, compact: Bool = false) {
        self.kind = kind
        self.palette = palette
        self.compact = compact
    }

    private var iconName: String {
        switch kind {
        case .stale: "antenna.radiowaves.left.and.right.slash"
        case .warning: "exclamationmark.triangle.fill"
        }
    }

    private var text: String {
        switch kind {
        case .stale: pevLocalizedText("ride.cockpit.telemetry_lost")
        case .warning(let title): title
        }
    }

    private var fillColor: Color {
        switch kind {
        case .stale: palette.staleFill
        case .warning: palette.warningFill
        }
    }

    private var borderColor: Color {
        switch kind {
        case .stale: palette.staleBorder
        case .warning: palette.warningBorder
        }
    }

    private var inkColor: Color {
        switch kind {
        case .stale: palette.staleInk
        case .warning: palette.warningInk
        }
    }

    public var body: some View {
        HStack(spacing: 8) {
            Image(systemName: iconName)
                .font((compact ? Font.caption : Font.subheadline).weight(.bold))
                .foregroundStyle(inkColor)
                .accessibilityHidden(true)
            Text(text)
                .font((compact ? Font.caption : Font.subheadline).weight(.bold))
                .foregroundStyle(inkColor)
                .lineLimit(dynamicTypeSize.isAccessibilitySize ? 2 : 1)
                .minimumScaleFactor(0.75)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, compact ? 5 : 7)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(fillColor)
                .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .stroke(borderColor, lineWidth: max(1.5, palette.borderWidth))
                )
        )
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(text)
    }
}

/// Integrated speed readout rendered inside the Ride cockpit hero well.
public struct RideCockpitHeroSpeed: Equatable, Sendable {
    public let valueText: String
    public let unitText: String
    public let gpsText: String?
    public let captionText: String
    public let accessibilityValue: String
    public let isUnavailableOrStale: Bool

    public init(
        valueText: String,
        unitText: String,
        gpsText: String? = nil,
        captionText: String,
        accessibilityValue: String,
        isUnavailableOrStale: Bool = false
    ) {
        self.valueText = valueText
        self.unitText = unitText
        self.gpsText = gpsText
        self.captionText = captionText
        self.accessibilityValue = accessibilityValue
        self.isUnavailableOrStale = isUnavailableOrStale
    }
}

/// Renders the Horizon headroom instrument with truthful stale and threshold handling.
public struct RideCockpitSessionStrip: View {
    let rideDistanceMillimetres: UInt64?
    let sessionPeaks: MobileRideSessionPeaksDto
    let palette: RideCockpitPaletteTokens
    let compact: Bool
    let useMetricUnits: Bool

    public init(
        rideDistanceMillimetres: UInt64?,
        sessionPeaks: MobileRideSessionPeaksDto,
        palette: RideCockpitPaletteTokens,
        compact: Bool = false,
        useMetricUnits: Bool = false
    ) {
        self.rideDistanceMillimetres = rideDistanceMillimetres
        self.sessionPeaks = sessionPeaks
        self.palette = palette
        self.compact = compact
        self.useMetricUnits = useMetricUnits
    }

    public var body: some View {
        let distanceUnit = RideUnits.distanceUnit(useMetricUnits: useMetricUnits)
        let distanceText =
            rideDistanceMillimetres.map {
                RideUnits.distanceText(millimeters: $0, useMetricUnits: useMetricUnits) + " \(distanceUnit)"
            } ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let maxSpeedText =
            sessionPeaks.maxSpeedMmPerS.map {
                RideUnits.speedText(millimetersPerSecond: Int64($0), useMetricUnits: useMetricUnits)
                    + " \(RideUnits.speedUnit(useMetricUnits: useMetricUnits))"
            } ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let peakPwmText =
            sessionPeaks.peakPwmPermille.map {
                RideUnits.permillePercentText($0) + "%"
            } ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let batteryUsedText =
            sessionPeaks.batteryUsedPercent.map {
                "\(RideUnits.percentText($0))%"
            } ?? RideCockpitTelemetryFormatter.unavailablePlaceholder

        let peakAccentColor =
            palette.colorScheme == .dark
            ? Color(red: 1.0, green: 0.875, blue: 0.345)
            : palette.caution

        HStack(spacing: 6) {
            statCell(label: pevLocalizedText("ride.cockpit.session.ride"), value: distanceText)
            divider
            statCell(label: pevLocalizedText("ride.cockpit.session.max_speed"), value: maxSpeedText)
            divider
            statCell(
                label: pevLocalizedText("ride.cockpit.session.peak_pwm"),
                value: peakPwmText,
                accentColor: sessionPeaks.peakPwmPermille == nil ? nil : peakAccentColor
            )
            divider
            statCell(label: pevLocalizedText("ride.cockpit.session.used"), value: batteryUsedText)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, compact ? 5 : 6)
        .frame(maxWidth: .infinity)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(palette.card)
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .stroke(palette.border, lineWidth: palette.borderWidth)
                )
        )
    }

    private var divider: some View {
        Rectangle()
            .fill(palette.border)
            .frame(width: 1, height: compact ? 20 : 24)
            .accessibilityHidden(true)
    }

    private func statCell(label: String, value: String, accentColor: Color? = nil) -> some View {
        VStack(alignment: .center, spacing: 1) {
            Text(label.uppercased())
                .font(.system(size: 9.5, weight: .bold))
                .tracking(0.4)
                .foregroundStyle(palette.mutedInk)
                .lineLimit(1)
            Text(value)
                .font(.caption.weight(.bold))
                .monospacedDigit()
                .foregroundStyle(
                    value == RideCockpitTelemetryFormatter.unavailablePlaceholder
                        ? palette.mutedInk
                        : (accentColor ?? palette.ink)
                )
                .lineLimit(1)
                .minimumScaleFactor(0.65)
        }
        .frame(maxWidth: .infinity, alignment: .center)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(
            value == RideCockpitTelemetryFormatter.unavailablePlaceholder
                ? pevLocalizedText("metric.availability.unavailable") : value
        )
    }
}

/// 3-column sculpted card grid rendering the rider's ordered telemetry tiles.
public struct RideCockpitTileDeck: View {
    let readings: [RideCockpitTileReading]
    let palette: RideCockpitPaletteTokens
    let compact: Bool
    var tileMinHeight: CGFloat? = nil

    public init(
        readings: [RideCockpitTileReading],
        palette: RideCockpitPaletteTokens,
        compact: Bool = false,
        tileMinHeight: CGFloat? = nil
    ) {
        self.readings = readings
        self.palette = palette
        self.compact = compact
        self.tileMinHeight = tileMinHeight
    }

    public var body: some View {
        let spacing: CGFloat = compact ? 5 : 6
        let columns = Array(repeating: GridItem(.flexible(), spacing: spacing), count: 3)
        LazyVGrid(columns: columns, spacing: spacing) {
            ForEach(readings) { reading in
                VStack(alignment: .leading, spacing: compact ? 1 : 2) {
                    Text(reading.label)
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(palette.mutedInk)
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)

                    HStack(alignment: .firstTextBaseline, spacing: 2) {
                        Text(reading.value)
                            .font((compact ? Font.subheadline : Font.headline).weight(.bold))
                            .monospacedDigit()
                            .foregroundStyle(reading.isAvailable ? palette.ink : palette.mutedInk)
                            .lineLimit(1)
                            .minimumScaleFactor(0.6)
                        if reading.isAvailable && !reading.unit.isEmpty {
                            Text(reading.unit)
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(palette.mutedInk)
                                .lineLimit(1)
                                .minimumScaleFactor(0.65)
                        }
                    }
                }
                .padding(.horizontal, compact ? 7 : 9)
                .padding(.vertical, compact ? 5 : 6)
                .frame(maxWidth: .infinity, minHeight: tileMinHeight ?? (compact ? 36 : 44), alignment: .leading)
                .background(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(palette.card)
                        .overlay(
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .stroke(palette.border, lineWidth: palette.borderWidth)
                        )
                )
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(reading.label)
                .accessibilityValue(reading.accessibilityValue)
            }
        }
    }
}

/// Crisp L / R dual-block visual footpad sensor indicator for Refloat boards.
public struct RideCockpitFootpadBar: View {
    let footpad: FootpadTelemetry?
    let palette: RideCockpitPaletteTokens
    let compact: Bool

    public init(footpad: FootpadTelemetry?, palette: RideCockpitPaletteTokens, compact: Bool = false) {
        self.footpad = footpad
        self.palette = palette
        self.compact = compact
    }

    private var leftActive: Bool {
        switch footpad?.contactState {
        case .left?, .both?: true
        case .right?, .none?: false
        case nil:
            (footpad?.state ?? 0) & 0x01 != 0
        }
    }

    private var rightActive: Bool {
        switch footpad?.contactState {
        case .right?, .both?: true
        case .left?, .none?: false
        case nil:
            (footpad?.state ?? 0) & 0x02 != 0
        }
    }

    public var body: some View {
        HStack(spacing: 6) {
            sensorBlock(
                sideLabel: pevLocalizedText("footpad.left"),
                shortCode: "L",
                active: leftActive,
                adcMilliunits: footpad?.adc1Milliunits
            )
            sensorBlock(
                sideLabel: pevLocalizedText("footpad.right"),
                shortCode: "R",
                active: rightActive,
                adcMilliunits: footpad?.adc2Milliunits
            )
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(pevLocalizedText("footpad.title"))
        .accessibilityValue(footpad?.accessibilityValue ?? pevLocalizedText("metric.availability.unavailable"))
    }

    private func sensorBlock(
        sideLabel: String,
        shortCode: String,
        active: Bool,
        adcMilliunits: Int32?
    ) -> some View {
        let stateText =
            footpad == nil
            ? RideCockpitTelemetryFormatter.unavailablePlaceholder
            : (active
                ? pevLocalizedText("ride.cockpit.footpad.engaged")
                : pevLocalizedText("ride.cockpit.footpad.clear"))
        let fill = footpad == nil ? palette.card : (active ? palette.safe : palette.elevatedCard)
        let ink = footpad == nil ? palette.mutedInk : (active ? palette.accentInk : palette.ink)
        let border = footpad == nil ? palette.border : (active ? palette.safe : palette.border)

        return HStack(spacing: 6) {
            Text(shortCode)
                .font(.caption.weight(.black))
                .foregroundStyle(ink)
            Text(stateText)
                .font(.caption2.weight(.bold))
                .foregroundStyle(ink)
                .lineLimit(1)
            Spacer(minLength: 2)
            if let adcMilliunits {
                Text("\(RideUnits.decimalString(Double(adcMilliunits) / 1_000, fractionDigits: 2))V")
                    .font(.caption2.weight(.semibold))
                    .monospacedDigit()
                    .foregroundStyle(ink.opacity(0.9))
            } else {
                Text(sideLabel)
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(ink.opacity(0.75))
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, compact ? 4 : 6)
        .frame(maxWidth: .infinity)
        .background(
            RoundedRectangle(cornerRadius: 9, style: .continuous)
                .fill(fill)
                .overlay(
                    RoundedRectangle(cornerRadius: 9, style: .continuous)
                        .stroke(border, lineWidth: palette.borderWidth)
                )
        )
    }
}
