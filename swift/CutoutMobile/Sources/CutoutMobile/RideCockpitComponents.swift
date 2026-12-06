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
        speedUnit: String = RideUnits.speedUnit
    ) -> [RideCockpitTileReading] {
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: speedUnit)
        return kinds.map { kind in
            tileReading(
                kind: kind,
                telemetry: isStale ? nil : telemetry,
                bmsSnapshot: isStale ? nil : bmsSnapshot,
                phoneLocation: phoneLocation,
                now: now,
                distanceUnit: distanceUnit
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
        isStale: Bool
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
                    if let angle = telemetry?.roll {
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
                    if let trip = vescSnapshot.tripDistance ?? telemetry?.tripDistance {
                        return availableReading(
                            kind: kind,
                            value: RideUnits.distanceText(
                                millimetres: trip.value,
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
                distanceUnit: distanceUnit
            )
        }
    }

    private static func tileReading(
        kind: MobileRideTelemetryTileKindDto,
        telemetry: TelemetrySnapshot?,
        bmsSnapshot: BmsSnapshot?,
        phoneLocation: PhoneLocationReadback,
        now: MonotonicMilliseconds,
        distanceUnit: String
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
            guard let trip = telemetry?.tripDistance else { return unavailableReading(kind: kind) }
            return availableReading(
                kind: kind,
                value: RideUnits.distanceText(
                    millimetres: trip.value,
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

/// Renders all five configurable headroom instrument faces with truthful stale handling.
public struct RideCockpitHeadroomInstrument: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    let faceStyle: MobileRideFaceStyleDto
    let palette: RideCockpitPaletteTokens
    let projection: MobileHeadroomTraceProjectionDto
    let showEnvelopeRibbon: Bool
    let isStale: Bool
    let warningTitle: String?
    let compact: Bool
    let accessibilityLabelText: String
    let accessibilityValueOverride: String?

    public init(
        faceStyle: MobileRideFaceStyleDto,
        palette: RideCockpitPaletteTokens,
        projection: MobileHeadroomTraceProjectionDto,
        showEnvelopeRibbon: Bool = true,
        isStale: Bool = false,
        warningTitle: String? = nil,
        compact: Bool = false,
        accessibilityLabelText: String = pevLocalizedText("ride.cockpit.headroom.label"),
        accessibilityValueOverride: String? = nil
    ) {
        self.faceStyle = faceStyle
        self.palette = palette
        self.projection = projection
        self.showEnvelopeRibbon = showEnvelopeRibbon
        self.isStale = isStale
        self.warningTitle = warningTitle
        self.compact = compact
        self.accessibilityLabelText = accessibilityLabelText
        self.accessibilityValueOverride = accessibilityValueOverride
    }

    private var effectivelyStale: Bool {
        isStale || projection.isStale
    }

    private var activeHeadroomPermille: Int? {
        guard !effectivelyStale else { return nil }
        return projection.latestHeadroomPermille.map(Int.init)
    }

    private var activeColor: Color {
        palette.headroomColor(
            permille: activeHeadroomPermille,
            alarmThresholdPermille: projection.alarmThresholdPermille
        )
    }

    private var headroomPercentText: String {
        guard let permille = activeHeadroomPermille else {
            return RideCockpitTelemetryFormatter.unavailablePlaceholder
        }
        return RideUnits.permillePercentText(permille) + "%"
    }

    private var loadPercentText: String {
        guard let permille = activeHeadroomPermille else {
            return RideCockpitTelemetryFormatter.unavailablePlaceholder
        }
        let load = max(0, min(1_000, 1_000 - permille))
        return RideUnits.permillePercentText(load) + "%"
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
        VStack(alignment: .leading, spacing: compact ? 5 : 7) {
            if effectivelyStale {
                stalePlate
            } else {
                if let warningTitle {
                    RideCockpitStatusBanner(
                        kind: .warning(title: warningTitle),
                        palette: palette,
                        compact: compact
                    )
                    .accessibilityIdentifier("ride.cockpit.warning")
                }

                faceContent
            }
        }
        .padding(.horizontal, compact ? 10 : 12)
        .padding(.vertical, compact ? 7 : 9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(effectivelyStale ? palette.staleFill : palette.card)
                .overlay(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .stroke(effectivelyStale ? palette.staleBorder : palette.border, lineWidth: palette.borderWidth)
                )
        )
        .animation(reduceMotion ? nil : .easeOut(duration: 0.15), value: activeHeadroomPermille)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilityLabelText)
        .accessibilityValue(computedAccessibilityValue)
    }

    private var stalePlate: some View {
        HStack(spacing: 10) {
            Image(systemName: "antenna.radiowaves.left.and.right.slash")
                .font(.title3.weight(.bold))
                .foregroundStyle(palette.staleInk)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(pevLocalizedText("ride.cockpit.telemetry_lost"))
                    .font(.subheadline.weight(.bold))
                    .foregroundStyle(palette.staleInk)
                Text(accessibilityLabelText)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(palette.mutedInk)
            }
            Spacer(minLength: 0)
            Text(RideCockpitTelemetryFormatter.unavailablePlaceholder)
                .font(.title3.weight(.bold).monospacedDigit())
                .foregroundStyle(palette.mutedInk)
        }
        .frame(minHeight: compact ? 48 : 66)
        .accessibilityIdentifier("ride.cockpit.stale")
    }

    @ViewBuilder
    private var faceContent: some View {
        switch faceStyle {
        case .fused:
            fusedFace
        case .trailMap:
            trailMapFace
        case .envelopeRibbon:
            envelopeRibbonFace
        case .roadSign:
            roadSignFace
        case .mechanicalCounter:
            mechanicalCounterFace
        }
    }

    private var headerRow: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(accessibilityLabelText)
                .font(.caption.weight(.semibold))
                .foregroundStyle(palette.mutedInk)
                .lineLimit(1)
            Spacer(minLength: 4)
            trendBadge
            Text(headroomPercentText)
                .font((compact ? Font.headline : Font.title3).weight(.bold))
                .monospacedDigit()
                .foregroundStyle(activeHeadroomPermille == nil ? palette.mutedInk : activeColor)
        }
    }

    private var trendBadge: some View {
        let info = trendInfo(for: projection.trend)
        return HStack(spacing: 4) {
            Image(systemName: info.symbol)
                .font(.caption2.weight(.bold))
            Text(info.title)
                .font(.caption2.weight(.bold))
                .lineLimit(1)
        }
        .foregroundStyle(info.color)
        .padding(.horizontal, 6)
        .padding(.vertical, 2)
        .background(
            Capsule()
                .fill(palette.elevatedCard)
                .overlay(Capsule().stroke(palette.border, lineWidth: 0.75))
        )
    }

    private var fusedFace: some View {
        VStack(alignment: .leading, spacing: compact ? 5 : 7) {
            headerRow
            RideCockpitTraceCanvas(
                projection: projection,
                palette: palette,
                lineColor: activeColor
            )
            .frame(height: compact ? 38 : 52)
            if showEnvelopeRibbon {
                RideCockpitEnvelopeRibbon(
                    headroomPermille: activeHeadroomPermille,
                    alarmThresholdPermille: projection.alarmThresholdPermille,
                    palette: palette
                )
                .frame(height: compact ? 12 : 15)
            }
        }
    }

    private var trailMapFace: some View {
        VStack(alignment: .leading, spacing: compact ? 5 : 8) {
            headerRow
            RideCockpitTraceCanvas(
                projection: projection,
                palette: palette,
                lineColor: activeColor,
                showsGridLines: true
            )
            .frame(height: compact ? 54 : 74)
        }
    }

    private var envelopeRibbonFace: some View {
        VStack(alignment: .leading, spacing: compact ? 6 : 8) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(accessibilityLabelText)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(palette.mutedInk)
                    Text(pevLocalizedText("ride.cockpit.load_readout", loadPercentText))
                        .font(.caption2.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(palette.mutedInk)
                }
                Spacer(minLength: 4)
                trendBadge
                Text(headroomPercentText)
                    .font((compact ? Font.title3 : Font.title2).weight(.bold))
                    .monospacedDigit()
                    .foregroundStyle(activeHeadroomPermille == nil ? palette.mutedInk : activeColor)
            }
            RideCockpitEnvelopeRibbon(
                headroomPermille: activeHeadroomPermille,
                alarmThresholdPermille: projection.alarmThresholdPermille,
                palette: palette
            )
            .frame(height: compact ? 22 : 28)
        }
    }

    private var roadSignFace: some View {
        let fraction = activeHeadroomPermille.map { max(0.0, min(1.0, Double($0) / 1_000.0)) } ?? 0
        let alarmFraction = max(0.05, min(0.5, Double(projection.alarmThresholdPermille) / 1_000.0))

        return ZStack {
            Canvas { context, size in
                let rect = CGRect(origin: .zero, size: size)
                context.fill(Path(rect), with: .color(palette.elevatedCard))

                if activeHeadroomPermille != nil {
                    let topX = max(12, size.width * fraction)
                    let bottomX = max(4, size.width * max(0, fraction - 0.14))
                    var openField = Path()
                    openField.move(to: .zero)
                    openField.addLine(to: CGPoint(x: topX, y: 0))
                    openField.addLine(to: CGPoint(x: bottomX, y: size.height))
                    openField.addLine(to: CGPoint(x: 0, y: size.height))
                    openField.closeSubpath()
                    context.fill(openField, with: .color(activeColor.opacity(0.28)))

                    var edge = Path()
                    edge.move(to: CGPoint(x: topX, y: 0))
                    edge.addLine(to: CGPoint(x: bottomX, y: size.height))
                    context.stroke(edge, with: .color(activeColor), lineWidth: 3)
                }

                let gateX = size.width * alarmFraction
                var gate = Path()
                gate.move(to: CGPoint(x: gateX, y: size.height - 10))
                gate.addLine(to: CGPoint(x: gateX, y: size.height))
                context.stroke(gate, with: .color(palette.alert), lineWidth: 2)
            }
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .stroke(palette.border, lineWidth: 1)
            )

            HStack(alignment: .center, spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(accessibilityLabelText)
                        .font(.caption.weight(.bold))
                        .foregroundStyle(palette.ink)
                    trendBadge
                }
                Spacer(minLength: 4)
                Text(headroomPercentText)
                    .font((compact ? Font.title2 : Font.title).weight(.black))
                    .monospacedDigit()
                    .foregroundStyle(palette.ink)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .fill(palette.card.opacity(0.92))
                    )
            }
            .padding(.horizontal, 10)
        }
        .frame(height: compact ? 54 : 74)
    }

    private var mechanicalCounterFace: some View {
        let isNearLimit =
            activeHeadroomPermille.map { $0 <= Int(projection.alarmThresholdPermille) } ?? false
        let glyph: String =
            if activeHeadroomPermille == nil {
                "circle.slash"
            } else if isNearLimit {
                "exclamationmark.triangle.fill"
            } else {
                "checkmark.square.fill"
            }
        let stateLabel: String =
            if activeHeadroomPermille == nil {
                pevLocalizedText("ride.cockpit.state.unavailable")
            } else if isNearLimit {
                pevLocalizedText("ride.cockpit.trend.near_limit")
            } else {
                pevLocalizedText("ride.cockpit.state.nominal")
            }

        return HStack(spacing: 12) {
            HStack(spacing: 8) {
                Image(systemName: glyph)
                    .font(.title3.weight(.bold))
                    .foregroundStyle(activeHeadroomPermille == nil ? palette.mutedInk : activeColor)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(accessibilityLabelText)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(palette.mutedInk)
                    Text(stateLabel)
                        .font(.subheadline.weight(.bold))
                        .foregroundStyle(palette.ink)
                }
            }
            Spacer(minLength: 8)
            Text(headroomPercentText)
                .font(.system(size: compact ? 26 : 32, weight: .black))
                .monospacedDigit()
                .foregroundStyle(activeHeadroomPermille == nil ? palette.mutedInk : palette.ink)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(palette.elevatedCard)
                        .overlay(
                            RoundedRectangle(cornerRadius: 8, style: .continuous)
                                .stroke(
                                    isNearLimit ? palette.alert : palette.border,
                                    lineWidth: max(1.5, palette.borderWidth)
                                )
                        )
                )
        }
        .frame(minHeight: compact ? 48 : 64)
    }

    private func trendInfo(for trend: MobileHeadroomTrendDto) -> (title: String, symbol: String, color: Color) {
        switch trend {
        case .unavailable:
            (pevLocalizedText("ride.cockpit.trend.unavailable"), "minus", palette.mutedInk)
        case .nearLimit:
            (pevLocalizedText("ride.cockpit.trend.near_limit"), "exclamationmark.triangle.fill", palette.alert)
        case .dipping:
            (pevLocalizedText("ride.cockpit.trend.dipping"), "arrow.down.right", palette.caution)
        case .recovering:
            (pevLocalizedText("ride.cockpit.trend.recovering"), "arrow.up.right", palette.safe)
        case .steady:
            (pevLocalizedText("ride.cockpit.trend.steady"), "minus", palette.safe)
        }
    }
}

private struct RideCockpitTraceCanvas: View {
    let projection: MobileHeadroomTraceProjectionDto
    let palette: RideCockpitPaletteTokens
    let lineColor: Color
    var showsGridLines: Bool = false

    var body: some View {
        Canvas { context, size in
            let width = size.width
            let height = size.height
            guard width > 0, height > 0 else { return }

            let insetY: CGFloat = 4
            let plotHeight = max(1, height - insetY * 2)
            let windowMs = max(1, Double(projection.windowMs))

            func yPosition(forPermille permille: Double) -> CGFloat {
                let normalized = max(0, min(1, permille / 1_000.0))
                return insetY + plotHeight * (1.0 - normalized)
            }

            func xPosition(forOffsetMs offsetMs: UInt32) -> CGFloat {
                let normalized = max(0, min(1, Double(offsetMs) / windowMs))
                return width * normalized
            }

            if showsGridLines {
                for permille in [250.0, 500.0, 750.0] {
                    let y = yPosition(forPermille: permille)
                    var guide = Path()
                    guide.move(to: CGPoint(x: 0, y: y))
                    guide.addLine(to: CGPoint(x: width, y: y))
                    context.stroke(guide, with: .color(palette.border.opacity(0.65)), lineWidth: 0.75)
                }
            }

            // Alarm threshold gate line.
            let alarmY = yPosition(forPermille: Double(projection.alarmThresholdPermille))
            var alarmLine = Path()
            alarmLine.move(to: CGPoint(x: 0, y: alarmY))
            alarmLine.addLine(to: CGPoint(x: width, y: alarmY))
            context.stroke(
                alarmLine,
                with: .color(palette.alert.opacity(0.85)),
                style: StrokeStyle(lineWidth: 1.25, dash: [4, 4])
            )

            let points = projection.points
            if !points.isEmpty {
                var tracePath = Path()
                var previousCGPoint: CGPoint?

                for point in points {
                    let cgPoint = CGPoint(
                        x: xPosition(forOffsetMs: point.offsetMs),
                        y: yPosition(forPermille: Double(point.headroomPermille))
                    )
                    if point.connectedToPrevious, previousCGPoint != nil {
                        tracePath.addLine(to: cgPoint)
                    } else {
                        tracePath.move(to: cgPoint)
                    }
                    previousCGPoint = cgPoint
                }

                context.stroke(
                    tracePath,
                    with: .color(lineColor),
                    style: StrokeStyle(lineWidth: 2.4, lineCap: .round, lineJoin: .round)
                )

                // Trailing dropout gap indicator when telemetry has been silent beyond the gap threshold.
                if let trailingGapMs = projection.trailingGapMs, let lastPoint = points.last {
                    let lastX = xPosition(forOffsetMs: lastPoint.offsetMs)
                    let lastY = yPosition(forPermille: Double(lastPoint.headroomPermille))
                    let gapWidth = max(0, width - lastX)
                    if gapWidth > 1 {
                        let gapRect = CGRect(x: lastX, y: 0, width: gapWidth, height: height)
                        context.fill(Path(gapRect), with: .color(palette.mutedInk.opacity(0.10)))
                        var gapPath = Path()
                        gapPath.move(to: CGPoint(x: lastX, y: lastY))
                        gapPath.addLine(to: CGPoint(x: width, y: lastY))
                        context.stroke(
                            gapPath,
                            with: .color(palette.mutedInk.opacity(0.75)),
                            style: StrokeStyle(lineWidth: 1.5, dash: [3, 4])
                        )
                    }
                    _ = trailingGapMs
                }

                if let lastPoint = points.last {
                    let dotPoint = CGPoint(
                        x: xPosition(forOffsetMs: lastPoint.offsetMs),
                        y: yPosition(forPermille: Double(lastPoint.headroomPermille))
                    )
                    let dotRect = CGRect(x: dotPoint.x - 4, y: dotPoint.y - 4, width: 8, height: 8)
                    context.fill(Path(ellipseIn: dotRect), with: .color(lineColor))
                    context.stroke(Path(ellipseIn: dotRect), with: .color(palette.card), lineWidth: 1.5)
                }
            }
        }
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(palette.elevatedCard)
        )
    }
}

private struct RideCockpitEnvelopeRibbon: View {
    let headroomPermille: Int?
    let alarmThresholdPermille: UInt16
    let palette: RideCockpitPaletteTokens

    private let segmentCount = 20

    var body: some View {
        let loadPermille = headroomPermille.map { max(0, min(1_000, 1_000 - $0)) }
        let alarmLoadPermille = max(0, min(1_000, 1_000 - Int(alarmThresholdPermille)))
        let filledCount = loadPermille.map { Int((Double($0) / 1_000.0 * Double(segmentCount)).rounded(.up)) } ?? 0

        GeometryReader { geometry in
            let spacing: CGFloat = 2.5
            let totalSpacing = spacing * CGFloat(segmentCount - 1)
            let segWidth = max(1, (geometry.size.width - totalSpacing) / CGFloat(segmentCount))
            let gateX = geometry.size.width * (Double(alarmLoadPermille) / 1_000.0)

            ZStack(alignment: .leading) {
                HStack(spacing: spacing) {
                    ForEach(0..<segmentCount, id: \.self) { index in
                        let isLit = index < filledCount
                        let segHeadroom = 1_000 - ((index + 1) * (1_000 / segmentCount))
                        let fillColor =
                            isLit
                            ? palette.headroomColor(
                                permille: segHeadroom,
                                alarmThresholdPermille: alarmThresholdPermille
                            )
                            : palette.barTrack
                        RoundedRectangle(cornerRadius: 2.5, style: .continuous)
                            .fill(fillColor)
                            .frame(width: segWidth, height: geometry.size.height)
                    }
                }

                // Clear alarm gate notch along the load strip.
                Rectangle()
                    .fill(palette.ink)
                    .frame(width: 2, height: geometry.size.height + 2)
                    .offset(x: max(0, min(geometry.size.width - 2, gateX - 1)))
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
        VStack(alignment: .leading, spacing: compact ? 5 : 6) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(pevLocalizedText("ride.cockpit.battery.label"))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(palette.mutedInk)
                Text(percentDisplay)
                    .font((compact ? Font.subheadline : Font.headline).weight(.bold))
                    .monospacedDigit()
                    .foregroundStyle(activeBatteryPercent == nil ? palette.mutedInk : palette.ink)
                Spacer(minLength: 4)
                if !isStale, let cellSpreadMillivolts {
                    Text("\(cellSpreadMillivolts) mV")
                        .font(.caption2.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(palette.mutedInk)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Capsule().fill(palette.elevatedCard))
                }
                if !isStale, let packVoltageText {
                    Text("\(packVoltageText) \(RideUnits.voltageUnit)")
                        .font((compact ? Font.caption : Font.subheadline).weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(palette.ink)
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
            .frame(height: compact ? 6 : 8)
        }
        .padding(.horizontal, compact ? 10 : 12)
        .padding(.vertical, compact ? 7 : 9)
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(palette.card)
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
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

        HStack(spacing: 6) {
            statCell(label: pevLocalizedText("ride.cockpit.session.ride"), value: distanceText)
            divider
            statCell(label: pevLocalizedText("ride.cockpit.session.max_speed"), value: maxSpeedText)
            divider
            statCell(label: pevLocalizedText("ride.cockpit.session.peak_pwm"), value: peakPwmText)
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

    private func statCell(label: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(label)
                .font(.caption2.weight(.medium))
                .foregroundStyle(palette.mutedInk)
                .lineLimit(1)
            Text(value)
                .font(.caption.weight(.bold))
                .monospacedDigit()
                .foregroundStyle(
                    value == RideCockpitTelemetryFormatter.unavailablePlaceholder ? palette.mutedInk : palette.ink
                )
                .lineLimit(1)
                .minimumScaleFactor(0.65)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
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
