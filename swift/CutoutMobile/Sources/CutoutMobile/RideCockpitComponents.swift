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
        speedUnit: String = RideUnits.speedUnit,
        rideDistanceMillimetres: UInt64? = nil
    ) -> [RideCockpitTileReading] {
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: speedUnit)
        return kinds.map { kind in
            tileReading(
                kind: kind,
                telemetry: isStale ? nil : telemetry,
                bmsSnapshot: isStale ? nil : bmsSnapshot,
                phoneLocation: phoneLocation,
                now: now,
                distanceUnit: distanceUnit,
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
        rideDistanceMillimetres: UInt64? = nil
    ) -> [RideCockpitTileReading] {
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: RideUnits.speedUnit)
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
                    if let power = telemetry?.powerPresentation.power ?? telemetry?.power {
                        return availableReading(
                            kind: kind,
                            value: RideUnits.powerText(
                                milliwatts: power.value,
                                fractionDigits: power.value.magnitude < 1_000_000 ? 2 : 1
                            ),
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
                                millimetres: odometer.value,
                                unit: distanceUnit,
                                fractionDigits: 1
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
                                millimetres: tripMm,
                                unit: distanceUnit,
                                fractionDigits: 1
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
            guard let power = telemetry?.powerPresentation.power ?? telemetry?.power else {
                return unavailableReading(kind: kind)
            }
            return availableReading(
                kind: kind,
                value: RideUnits.powerText(
                    milliwatts: power.value,
                    fractionDigits: power.value.magnitude < 1_000_000 ? 2 : 1
                ),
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
                    millimetres: distance.value,
                    unit: distanceUnit,
                    fractionDigits: 1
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
                    millimetres: tripMm,
                    unit: distanceUnit,
                    fractionDigits: 1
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
                value: RideUnits.speedText(millimetersPerSecond: speed),
                unit: RideUnits.speedUnit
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
            accessibilityValue: pevDashboardAccessibilityValue([value, unit]),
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
        speedUnit: String = RideUnits.speedUnit
    ) -> (trip: RideHorizonSummaryMetric, power: RideHorizonSummaryMetric, temperature: RideHorizonSummaryMetric) {
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: speedUnit)
        let emptyLocation = PhoneLocationReadback(
            snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
        )
        let now = MonotonicMilliseconds(0)

        let tripReading: RideCockpitTileReading = {
            if let preservedTripMm = rideDistanceMillimetres ?? vescSnapshot?.tripDistance?.value
                ?? telemetry?.tripDistance?.value
            {
                return availableReading(
                    kind: .tripDistance,
                    value: RideUnits.distanceText(
                        millimetres: preservedTripMm,
                        unit: distanceUnit,
                        fractionDigits: 1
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
            liveMetrics = tileReadings(
                for: [.power, .temperature],
                vescSnapshot: vescSnapshot,
                telemetry: telemetry,
                bmsSnapshot: nil,
                phoneLocation: emptyLocation,
                now: now,
                isStale: isStale,
                rideDistanceMillimetres: rideDistanceMillimetres
            )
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
        let tempReading = liveMetrics.first { $0.kind == .temperature } ?? unavailableReading(kind: .temperature)

        return (
            trip: RideHorizonSummaryMetric.from(reading: tripReading),
            power: RideHorizonSummaryMetric.from(reading: powerReading),
            temperature: RideHorizonSummaryMetric.from(reading: tempReading)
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
public struct RideCockpitHeadroomInstrument: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let faceStyle: MobileRideFaceStyleDto
    let palette: RideCockpitPaletteTokens
    let projection: MobileHeadroomTraceProjectionDto
    let isStale: Bool
    let warningTitle: String?
    let compact: Bool
    let accessibilityLabelText: String
    let accessibilityValueOverride: String?
    let heroSpeed: RideCockpitHeroSpeed?
    let footpad: FootpadTelemetry?
    let showsFootpads: Bool

    public init(
        faceStyle: MobileRideFaceStyleDto,
        palette: RideCockpitPaletteTokens,
        projection: MobileHeadroomTraceProjectionDto,
        isStale: Bool = false,
        warningTitle: String? = nil,
        compact: Bool = false,
        accessibilityLabelText: String = pevLocalizedText("ride.cockpit.headroom.label"),
        accessibilityValueOverride: String? = nil,
        heroSpeed: RideCockpitHeroSpeed? = nil,
        footpad: FootpadTelemetry? = nil,
        showsFootpads: Bool = false
    ) {
        self.faceStyle = faceStyle
        self.palette = palette
        self.projection = projection
        self.isStale = isStale
        self.warningTitle = warningTitle
        self.compact = compact
        self.accessibilityLabelText = accessibilityLabelText
        self.accessibilityValueOverride = accessibilityValueOverride
        self.heroSpeed = heroSpeed
        self.footpad = footpad
        self.showsFootpads = showsFootpads
    }

    private var effectivelyStale: Bool {
        isStale || projection.isStale
    }

    private var activeHeadroomPermille: Int? {
        guard !effectivelyStale else { return nil }
        return projection.latestHeadroomPermille.map(Int.init)
    }

    private var statusState: RideHorizonStatusState {
        RideHorizonStatusState.resolve(
            isStale: effectivelyStale,
            warningTitle: warningTitle,
            headroomPermille: activeHeadroomPermille,
            trend: projection.trend,
            alarmThresholdPermille: projection.alarmThresholdPermille
        )
    }

    private var headroomPercentText: String {
        guard let permille = activeHeadroomPermille else {
            return RideCockpitTelemetryFormatter.unavailablePlaceholder
        }
        return RideUnits.permillePercentText(permille) + "%"
    }

    private var computedAccessibilityValue: String {
        if effectivelyStale {
            return
                "\(pevLocalizedText("ride.cockpit.telemetry_lost")), \(pevLocalizedText("metric.availability.unavailable"))"
        }
        let baseValue: String
        if let accessibilityValueOverride {
            baseValue = accessibilityValueOverride
        } else if let permille = activeHeadroomPermille {
            baseValue = RideUnits.permillePercentText(permille) + "%"
        } else {
            baseValue = pevLocalizedText("metric.availability.unavailable")
        }
        if let warningTitle {
            return "\(warningTitle), \(baseValue)"
        }
        return baseValue
    }

    public var body: some View {
        switch faceStyle {
        case .horizon:
            let scenicHeight: CGFloat =
                heroSpeed != nil
                ? (compact ? 156 : 196)
                : (compact ? 96 : 120)

            let root = VStack(alignment: .leading, spacing: 0) {
                ZStack(alignment: .bottom) {
                    RideHorizonBackdrop()
                        .frame(height: scenicHeight)

                    VStack(spacing: 4) {
                        if let heroSpeed {
                            VStack(spacing: 0) {
                                Text(heroSpeed.valueText)
                                    .font(
                                        dynamicTypeSize.isAccessibilitySize
                                            ? .title2.weight(.semibold)
                                            : .system(size: compact ? 48 : 64, weight: .semibold)
                                    )
                                    .monospacedDigit()
                                    .tracking(compact ? -2.0 : -3.0)
                                    .foregroundStyle(RideHorizonTheme.ink)
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.45)
                                    .contentTransition(.identity)
                                Text(heroSpeed.unitText)
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(RideHorizonTheme.ink)
                                    .lineLimit(1)
                            }
                            .transaction { $0.animation = nil }
                            .padding(.top, compact ? 8 : 12)
                            .accessibilityElement(children: .ignore)
                            .accessibilityLabel(heroSpeed.captionText)
                            .accessibilityValue(heroSpeed.accessibilityValue)
                            .accessibilityIdentifier("ride.hero.speed")
                        }

                        Spacer(minLength: 4)

                        if let banner = statusState.bannerSpec {
                            RideHorizonStatusBanner(
                                text: banner.text,
                                fill: banner.fill,
                                compact: compact
                            )
                            .accessibilityIdentifier(banner.identifier)
                            .padding(.bottom, compact ? 12 : 18)
                        }
                    }
                    .frame(height: scenicHeight)
                }
                .frame(height: scenicHeight)
                .clipped()

                VStack(alignment: .leading, spacing: compact ? 5 : 7) {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(accessibilityLabelText)
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                            .lineLimit(1)
                        Spacer(minLength: 4)
                        Text(headroomPercentText)
                            .font(
                                dynamicTypeSize.isAccessibilitySize
                                    ? .title3.weight(.semibold)
                                    : .system(size: compact ? 28 : 34, weight: .semibold)
                            )
                            .monospacedDigit()
                            .tracking(-1.5)
                            .foregroundStyle(statusState.headroomColor)
                            .contentTransition(.identity)
                    }
                    .transaction { $0.animation = nil }
                    .animation(reduceMotion ? nil : .easeOut(duration: 0.15), value: activeHeadroomPermille)

                    RideHorizonHeadroomTrack(
                        headroomPermille: activeHeadroomPermille,
                        alarmThresholdPermille: projection.alarmThresholdPermille,
                        fillColor: statusState.headroomColor
                    )

                    if showsFootpads {
                        RideCockpitFootpadBar(
                            footpad: footpad,
                            palette: RideHorizonTheme.cockpitPalette,
                            compact: compact
                        )
                    }
                }
                .padding(.horizontal, compact ? 12 : 14)
                .padding(.vertical, compact ? 9 : 11)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RideHorizonTheme.canvas)
            .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 20, style: .continuous)
                    .stroke(
                        statusState == .stale
                            ? RideHorizonTheme.stalePlate
                            : (statusState == .healthy ? RideHorizonTheme.divider : statusState.headroomColor),
                        lineWidth: max(statusState == .healthy ? 1 : 1.5, palette.borderWidth)
                    )
            )

            if heroSpeed != nil {
                root.accessibilityElement(children: .contain)
            } else {
                root
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(accessibilityLabelText)
                    .accessibilityValue(computedAccessibilityValue)
            }
        }
    }
}

/// Sculpted horizontal battery bar module without any empty Range slot.
public struct RideCockpitBatteryBar: View {
    let batteryPercent: Int?
    let isEstimated: Bool
    let packVoltageText: String?
    let cellSpreadMillivolts: Int32?
    let isStale: Bool
    let palette: RideCockpitPaletteTokens
    let compact: Bool
    var onTap: (() -> Void)? = nil

    public init(
        batteryPercent: Int?,
        isEstimated: Bool = false,
        packVoltageText: String? = nil,
        cellSpreadMillivolts: Int32? = nil,
        isStale: Bool = false,
        palette: RideCockpitPaletteTokens,
        compact: Bool = false,
        onTap: (() -> Void)? = nil
    ) {
        self.batteryPercent = batteryPercent
        self.isEstimated = isEstimated
        self.packVoltageText = packVoltageText
        self.cellSpreadMillivolts = cellSpreadMillivolts
        self.isStale = isStale
        self.palette = palette
        self.compact = compact
        self.onTap = onTap
    }

    private var activeBatteryPercent: Int? {
        guard !isStale else { return nil }
        return batteryPercent.map { max(0, min(100, $0)) }
    }

    private var percentDisplay: String {
        guard let activeBatteryPercent else {
            return RideCockpitTelemetryFormatter.unavailablePlaceholder
        }
        let formatted = "\(RideUnits.percentText(activeBatteryPercent))%"
        return isEstimated ? "≈\(formatted)" : formatted
    }

    private var barFillColor: Color {
        guard let activeBatteryPercent else { return palette.mutedInk }
        if activeBatteryPercent <= 15 { return palette.alert }
        if activeBatteryPercent <= 30 { return palette.caution }
        return palette.safe
    }

    private var accessibilityValueText: String {
        var parts: [String] = []
        if let activeBatteryPercent {
            parts.append("\(activeBatteryPercent)%")
            if isEstimated {
                parts.append(pevLocalizedText("ride.cockpit.estimated"))
            }
        }
        if let packVoltageText, !isStale {
            parts.append("\(packVoltageText) V")
        }
        if let cellSpreadMillivolts, !isStale {
            parts.append("\(cellSpreadMillivolts) mV")
        }
        guard !parts.isEmpty else {
            return pevLocalizedText("metric.availability.unavailable")
        }
        return pevDashboardAccessibilityValue(parts)
    }

    public var body: some View {
        Group {
            if let onTap {
                Button(action: onTap) {
                    content(showsChevron: true)
                }
                .buttonStyle(.plain)
                .accessibilityElement(children: .ignore)
                .accessibilityAddTraits(.isButton)
                .accessibilityLabel(pevLocalizedText("ride.cockpit.battery.label"))
                .accessibilityValue(accessibilityValueText)
                .accessibilityHint(pevLocalizedText("ride.readings.open"))
                .accessibilityIdentifier("ride.readings.open")
            } else {
                content(showsChevron: false)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(pevLocalizedText("ride.cockpit.battery.label"))
                    .accessibilityValue(accessibilityValueText)
            }
        }
    }

    private func content(showsChevron: Bool) -> some View {
        VStack(alignment: .leading, spacing: compact ? 5 : 7) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(percentDisplay)
                    .font((compact ? Font.headline : Font.title3).weight(.black))
                    .monospacedDigit()
                    .foregroundStyle(activeBatteryPercent == nil ? palette.mutedInk : palette.ink)
                Text(pevLocalizedText("ride.cockpit.battery.label"))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(palette.mutedInk)
                Spacer(minLength: 4)
                if !isStale, let packVoltageText {
                    Text("\(packVoltageText) \(RideUnits.voltageUnit)")
                        .font((compact ? Font.caption : Font.subheadline).weight(.bold))
                        .monospacedDigit()
                        .foregroundStyle(palette.ink)
                }
                if !isStale, let cellSpreadMillivolts {
                    Text("\(cellSpreadMillivolts) mV")
                        .font(.caption2.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(palette.mutedInk)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Capsule().fill(palette.elevatedCard))
                }
                if showsChevron {
                    Image(systemName: "chevron.forward")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(palette.mutedInk)
                        .accessibilityHidden(true)
                }
            }

            GeometryReader { proxy in
                ZStack(alignment: .leading) {
                    Capsule()
                        .fill(palette.barTrack)
                    if let activeBatteryPercent {
                        Capsule()
                            .fill(barFillColor)
                            .frame(width: proxy.size.width * (Double(activeBatteryPercent) / 100.0))
                    }
                }
            }
            .frame(height: compact ? 6 : 7)
        }
        .padding(.horizontal, compact ? 10 : 12)
        .padding(.vertical, compact ? 8 : 10)
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 15, style: .continuous)
                .fill(palette.card)
                .overlay(
                    RoundedRectangle(cornerRadius: 15, style: .continuous)
                        .stroke(palette.border, lineWidth: palette.borderWidth)
                )
        )
        .contentShape(Rectangle())
    }
}

/// Optional 4-stat live session strip: Ride distance, Max speed, Peak PWM, Battery used.
public struct RideCockpitSessionStrip: View {
    let rideDistanceMillimetres: UInt64?
    let sessionPeaks: MobileRideSessionPeaksDto
    let palette: RideCockpitPaletteTokens
    let compact: Bool
    let speedUnit: String

    public init(
        rideDistanceMillimetres: UInt64?,
        sessionPeaks: MobileRideSessionPeaksDto,
        palette: RideCockpitPaletteTokens,
        compact: Bool = false,
        speedUnit: String = RideUnits.speedUnit
    ) {
        self.rideDistanceMillimetres = rideDistanceMillimetres
        self.sessionPeaks = sessionPeaks
        self.palette = palette
        self.compact = compact
        self.speedUnit = speedUnit
    }

    public var body: some View {
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: speedUnit)
        let distanceText =
            rideDistanceMillimetres.map {
                RideUnits.distanceText(millimetres: $0, unit: distanceUnit, fractionDigits: 1) + " \(distanceUnit)"
            } ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let maxSpeedText =
            sessionPeaks.maxSpeedMmPerS.map {
                RideUnits.speedText(millimetersPerSecond: $0) + " \(speedUnit)"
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
