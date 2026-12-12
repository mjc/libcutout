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

/// Pill-framed top cockpit bar matching the WheelLife-overhaul mockups.
public struct RideCockpitHeaderBar: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let title: String
    let statusText: String
    let isWarning: Bool
    let isRecordingOrLive: Bool
    let palette: RideCockpitPaletteTokens
    var onOpenDisplaySettings: (() -> Void)? = nil
    var onDisconnect: (() -> Void)? = nil

    public init(
        title: String,
        statusText: String,
        isWarning: Bool = false,
        isRecordingOrLive: Bool = true,
        palette: RideCockpitPaletteTokens,
        onOpenDisplaySettings: (() -> Void)? = nil,
        onDisconnect: (() -> Void)? = nil
    ) {
        self.title = title
        self.statusText = statusText
        self.isWarning = isWarning
        self.isRecordingOrLive = isRecordingOrLive
        self.palette = palette
        self.onOpenDisplaySettings = onOpenDisplaySettings
        self.onDisconnect = onDisconnect
    }

    private var statusColor: Color {
        if isWarning { return palette.alert }
        return isRecordingOrLive ? palette.safe : palette.caution
    }

    public var body: some View {
        HStack(spacing: 6) {
            HStack(spacing: 6) {
                Circle()
                    .fill(statusColor)
                    .frame(width: 7, height: 7)
                    .accessibilityHidden(true)
                Text(title)
                    .font(.caption.weight(.bold))
                    .foregroundStyle(palette.ink)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .background(
                Capsule()
                    .fill(palette.card)
                    .overlay(Capsule().stroke(palette.border, lineWidth: palette.borderWidth))
            )
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("dashboard.status.header")

            Spacer(minLength: 4)

            if !statusText.isEmpty {
                HStack(spacing: 5) {
                    Circle()
                        .fill(statusColor)
                        .frame(width: 6, height: 6)
                        .accessibilityHidden(true)
                    Text(statusText)
                        .font(.caption2.weight(.bold))
                        .monospacedDigit()
                        .foregroundStyle(statusColor)
                        .lineLimit(1)
                }
                .padding(.horizontal, 9)
                .padding(.vertical, 5)
                .background(
                    Capsule()
                        .fill(statusColor.opacity(palette.colorScheme == .dark ? 0.14 : 0.12))
                        .overlay(
                            Capsule().stroke(
                                statusColor.opacity(palette.colorScheme == .dark ? 0.34 : 0.30),
                                lineWidth: 0.75
                            )
                        )
                )
            }

            if let onOpenDisplaySettings {
                Button(action: onOpenDisplaySettings) {
                    Image(systemName: "slider.horizontal.3")
                        .font(.caption.weight(.bold))
                        .foregroundStyle(palette.ink)
                        .frame(width: 30, height: 30)
                        .background(
                            Circle()
                                .fill(palette.card)
                                .overlay(Circle().stroke(palette.border, lineWidth: palette.borderWidth))
                        )
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(pevLocalizedText("ride.display.customize"))
                .accessibilityIdentifier("ride.display.customize")
            }

            if let onDisconnect {
                Button(action: onDisconnect) {
                    Image(systemName: "xmark")
                        .font(.caption.weight(.bold))
                        .foregroundStyle(palette.ink)
                        .frame(width: 30, height: 30)
                        .background(
                            Circle()
                                .fill(palette.card)
                                .overlay(Circle().stroke(palette.border, lineWidth: palette.borderWidth))
                        )
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(pevLocalizedText("ride.action.disconnect"))
                .accessibilityIdentifier("dashboard.disconnect")
            }
        }
        .frame(minHeight: dynamicTypeSize.isAccessibilitySize ? 48 : 36)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("dashboard.top.navigation")
    }
}

/// Renders all five configurable headroom instrument faces with truthful stale handling.
public struct RideCockpitHeadroomInstrument: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let faceStyle: MobileRideFaceStyleDto
    let palette: RideCockpitPaletteTokens
    let projection: MobileHeadroomTraceProjectionDto
    let showEnvelopeRibbon: Bool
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
        showEnvelopeRibbon: Bool = true,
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
        self.showEnvelopeRibbon = showEnvelopeRibbon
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

    private var hasAlarmWarning: Bool {
        guard !effectivelyStale else { return false }
        if warningTitle != nil { return true }
        return activeHeadroomPermille.map { $0 <= Int(projection.alarmThresholdPermille) } ?? false
    }

    public var body: some View {
        if faceStyle == .mechanicalCounter {
            VStack(alignment: .leading, spacing: compact ? 6 : 8) {
                if let heroSpeed {
                    mechanicalSpeedPlate(speed: heroSpeed)
                }
                if effectivelyStale {
                    stalePlate
                        .padding(.horizontal, compact ? 10 : 12)
                        .padding(.vertical, compact ? 7 : 9)
                        .background(
                            RoundedRectangle(cornerRadius: 16, style: .continuous)
                                .fill(palette.staleFill)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                                        .stroke(palette.staleBorder, lineWidth: max(1.5, palette.borderWidth))
                                )
                        )
                } else {
                    if let warningTitle {
                        RideCockpitStatusBanner(
                            kind: .warning(title: warningTitle),
                            palette: palette,
                            compact: compact
                        )
                        .accessibilityIdentifier("ride.cockpit.warning")
                    }
                    mechanicalCounterFace
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(accessibilityLabelText)
                        .accessibilityValue(computedAccessibilityValue)
                }
                if showsFootpads {
                    RideCockpitFootpadBar(
                        footpad: footpad,
                        palette: palette,
                        compact: compact
                    )
                }
            }
        } else {
            let root = VStack(alignment: .leading, spacing: compact ? 6 : 8) {
                if let heroSpeed {
                    if faceStyle == .trailMap {
                        trailMapHeroHeader(speed: heroSpeed)
                    } else {
                        integratedSpeedRow(speed: heroSpeed)
                    }
                }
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
                        .animation(reduceMotion ? nil : .easeOut(duration: 0.15), value: activeHeadroomPermille)
                }
                if showsFootpads {
                    RideCockpitFootpadBar(
                        footpad: footpad,
                        palette: palette,
                        compact: compact
                    )
                }
            }
            .padding(.horizontal, compact ? 11 : 13)
            .padding(.vertical, compact ? 9 : 11)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 20, style: .continuous)
                    .fill(effectivelyStale ? palette.staleFill : palette.card)
                    .overlay(
                        RoundedRectangle(cornerRadius: 20, style: .continuous)
                            .stroke(
                                effectivelyStale
                                    ? palette.staleBorder
                                    : (hasAlarmWarning ? palette.alert : palette.border),
                                lineWidth: max(hasAlarmWarning ? 1.5 : 1, palette.borderWidth)
                            )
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

    private func speedValueReadout(speed: RideCockpitHeroSpeed) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 4) {
            Text(speed.valueText)
                .font(
                    dynamicTypeSize.isAccessibilitySize
                        ? .title2.weight(.black)
                        : .system(size: compact ? 44 : 56, weight: .black)
                )
                .monospacedDigit()
                .tracking(compact ? -1.8 : -2.6)
                .foregroundStyle(speed.isUnavailableOrStale ? palette.mutedInk : palette.ink)
                .lineLimit(1)
                .minimumScaleFactor(0.45)
                .contentTransition(.identity)
            Text(speed.unitText)
                .font(.subheadline.weight(.bold))
                .foregroundStyle(palette.mutedInk)
                .lineLimit(1)
        }
        .transaction { $0.animation = nil }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(speed.captionText)
        .accessibilityValue(speed.accessibilityValue)
        .accessibilityIdentifier("ride.hero.speed")
    }

    private var singlePercentHeroBody: Bool {
        faceStyle == .roadSign || faceStyle == .sweptArc
    }

    private func trailMapHeroHeader(speed: RideCockpitHeroSpeed) -> some View {
        HStack(alignment: .top, spacing: 8) {
            if !effectivelyStale {
                VStack(alignment: .leading, spacing: 2) {
                    Text(pevLocalizedText("ride.cockpit.headroom_last_10s"))
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(palette.mutedInk)
                        .lineLimit(1)
                    Text(
                        activeHeadroomPermille == nil
                            ? RideCockpitTelemetryFormatter.unavailablePlaceholder
                            : pevLocalizedText("ride.cockpit.headroom_remaining_format", headroomPercentText)
                    )
                    .font(
                        dynamicTypeSize.isAccessibilitySize
                            ? .title3.weight(.black)
                            : .system(size: compact ? 18 : 21, weight: .black)
                    )
                    .monospacedDigit()
                    .foregroundStyle(activeHeadroomPermille == nil ? palette.mutedInk : activeColor)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
                    .contentTransition(.identity)
                }
                .transaction { $0.animation = nil }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(accessibilityLabelText)
                .accessibilityValue(computedAccessibilityValue)
            }

            Spacer(minLength: 4)

            speedValueReadout(speed: speed)
        }
    }

    private func integratedSpeedRow(speed: RideCockpitHeroSpeed) -> some View {
        HStack(alignment: .lastTextBaseline, spacing: 8) {
            speedValueReadout(speed: speed)

            Spacer(minLength: 4)

            if !effectivelyStale {
                VStack(alignment: .trailing, spacing: 1) {
                    Text(accessibilityLabelText)
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(palette.mutedInk)
                        .lineLimit(1)
                    if singlePercentHeroBody {
                        Text(trendInfo(for: projection.trend).title)
                            .font(.subheadline.weight(.bold))
                            .foregroundStyle(activeHeadroomPermille == nil ? palette.mutedInk : activeColor)
                            .lineLimit(1)
                    } else {
                        Text(headroomPercentText)
                            .font(
                                dynamicTypeSize.isAccessibilitySize
                                    ? .title3.weight(.black)
                                    : .system(size: compact ? 22 : 27, weight: .black)
                            )
                            .monospacedDigit()
                            .foregroundStyle(activeHeadroomPermille == nil ? palette.mutedInk : activeColor)
                            .lineLimit(1)
                            .contentTransition(.identity)
                    }
                }
                .transaction { $0.animation = nil }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(accessibilityLabelText)
                .accessibilityValue(computedAccessibilityValue)
            }
        }
    }

    private func mechanicalSpeedPlate(speed: RideCockpitHeroSpeed) -> some View {
        HStack(alignment: .bottom, spacing: 8) {
            speedValueReadout(speed: speed)

            Spacer(minLength: 4)

            VStack(alignment: .trailing, spacing: 2) {
                Text(speed.captionText.uppercased())
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(palette.mutedInk)
                    .lineLimit(1)
                if let gpsText = speed.gpsText {
                    Text("GPS \(gpsText)")
                        .font(.caption2.weight(.semibold).monospacedDigit())
                        .foregroundStyle(palette.mutedInk)
                        .lineLimit(1)
                }
            }
        }
        .padding(.horizontal, compact ? 11 : 13)
        .padding(.vertical, compact ? 9 : 11)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(palette.elevatedCard)
                .overlay(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .stroke(palette.border, lineWidth: max(1.5, palette.borderWidth))
                )
        )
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
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilityLabelText)
        .accessibilityValue(computedAccessibilityValue)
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
        case .sweptArc:
            sweptArcFace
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
            if heroSpeed == nil {
                headerRow
            }
            RideCockpitTraceCanvas(
                projection: projection,
                palette: palette,
                lineColor: activeColor,
                showsCaption: !compact
            )
            .frame(height: compact ? 40 : 54)
            if showEnvelopeRibbon {
                RideCockpitEnvelopeRibbon(
                    headroomPermille: activeHeadroomPermille,
                    alarmThresholdPermille: projection.alarmThresholdPermille,
                    palette: palette
                )
                .frame(height: compact ? 12 : 15)
            }
            faceFooterRow(leading: trendInfo(for: projection.trend).title)
        }
    }

    private var trailMapFace: some View {
        VStack(alignment: .leading, spacing: compact ? 5 : 8) {
            if heroSpeed == nil {
                headerRow
            }
            RideCockpitTraceCanvas(
                projection: projection,
                palette: palette,
                lineColor: activeColor,
                showsGridLines: true,
                showsCaption: !compact
            )
            .frame(height: compact ? 54 : 74)
            faceFooterRow(leading: trendInfo(for: projection.trend).title)
        }
    }

    private var envelopeRibbonFace: some View {
        VStack(alignment: .leading, spacing: compact ? 6 : 8) {
            if heroSpeed == nil {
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
            }
            RideCockpitEnvelopeRibbon(
                headroomPermille: activeHeadroomPermille,
                alarmThresholdPermille: projection.alarmThresholdPermille,
                palette: palette
            )
            .frame(height: compact ? 20 : 24)
            let alarmHeadroomPercent = max(0, min(100, Int(projection.alarmThresholdPermille / 10)))
            let alarmLoadPercent = max(0, min(100, 100 - alarmHeadroomPercent))
            let alarmFraction = max(0.18, min(0.84, Double(alarmLoadPercent) / 100.0))
            GeometryReader { axisGeometry in
                ZStack(alignment: .leading) {
                    HStack(spacing: 4) {
                        Text(pevLocalizedText("ride.cockpit.ribbon.idle"))
                            .foregroundStyle(palette.mutedInk)
                        Spacer(minLength: 4)
                        Text(pevLocalizedText("ride.cockpit.ribbon.cutout"))
                            .foregroundStyle(palette.mutedInk)
                    }
                    Text(pevLocalizedText("ride.cockpit.ribbon.alarm"))
                        .fontWeight(.bold)
                        .foregroundStyle(palette.alert)
                        .position(x: axisGeometry.size.width * alarmFraction, y: axisGeometry.size.height / 2)
                }
            }
            .frame(height: 12)
            .font(.system(size: 9, weight: .bold))
            HStack(spacing: 4) {
                Text(pevLocalizedText("ride.cockpit.load_readout", loadPercentText))
                    .foregroundStyle(palette.mutedInk)
                Spacer(minLength: 4)
                Text(
                    pevLocalizedText(
                        "ride.cockpit.ribbon.alarm_load_detail",
                        Int64(alarmHeadroomPercent),
                        Int64(alarmLoadPercent)
                    )
                )
                .foregroundStyle(palette.mutedInk)
            }
            .font(.caption2.weight(.semibold).monospacedDigit())
        }
    }

    private func faceFooterRow(leading: String) -> some View {
        let alarmHeadroomPercent = max(0, min(100, Int(projection.alarmThresholdPermille / 10)))
        return HStack(spacing: 6) {
            Text(leading)
                .foregroundStyle(palette.mutedInk)
            Spacer(minLength: 4)
            Text(pevLocalizedText("ride.cockpit.headroom_alarm_format", Int64(alarmHeadroomPercent)))
                .foregroundStyle(palette.mutedInk)
        }
        .font(.caption2.weight(.semibold).monospacedDigit())
    }

    private var roadSignFace: some View {
        let roomPercent = activeHeadroomPermille.map { max(0.0, min(100.0, Double($0) / 10.0)) } ?? 0.0
        let splitFraction = max(0.12, min(0.88, (100.0 - roomPercent) / 100.0))
        let usedFieldColor =
            palette.colorScheme == .dark
            ? Color(red: 0.137, green: 0.169, blue: 0.149)
            : Color(red: 0.094, green: 0.110, blue: 0.102)
        let signalYellow = Color(red: 1.0, green: 0.875, blue: 0.345)
        let isNearLimit =
            hasAlarmWarning
            || (activeHeadroomPermille.map { $0 <= Int(projection.alarmThresholdPermille) } ?? false)
        let isCaution =
            projection.trend == .dipping
            || (activeHeadroomPermille.map { $0 <= Int(projection.alarmThresholdPermille) + 120 } ?? false)
        let rightFieldColor: Color =
            if activeHeadroomPermille == nil {
                usedFieldColor
            } else if isNearLimit {
                palette.alert
            } else if isCaution {
                palette.caution
            } else {
                signalYellow
            }
        let darkInk = Color(red: 0.067, green: 0.075, blue: 0.071)
        let lightInk = Color(red: 0.969, green: 0.961, blue: 0.933)
        // Use light ink on deep daylight alert red / unavailable fill, and dark ink on brighter fills.
        let rightFieldInk: Color =
            if activeHeadroomPermille == nil
                || (isNearLimit && palette.colorScheme == .light && palette.palette != .systemAdaptive)
            {
                lightInk
            } else {
                darkInk
            }

        let roadShape = DiagonalSplitFieldShape(splitFraction: splitFraction)

        return ZStack {
            usedFieldColor

            if activeHeadroomPermille != nil {
                roadShape
                    .fill(rightFieldColor)
            }

            roadSignOverlayContent(ink: lightInk)

            if activeHeadroomPermille != nil {
                roadSignOverlayContent(ink: rightFieldInk)
                    .clipShape(roadShape)
                    .accessibilityHidden(true)
            }
        }
        .frame(height: compact ? 72 : 86)
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .stroke(palette.border, lineWidth: max(1.5, palette.borderWidth))
        )
    }

    private func roadSignOverlayContent(ink: Color) -> some View {
        HStack(alignment: .bottom, spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text(pevLocalizedText("ride.cockpit.headroom_remaining_title"))
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(ink)
                Text(headroomPercentText)
                    .font(.system(size: compact ? 28 : 34, weight: .black))
                    .monospacedDigit()
                    .foregroundStyle(ink)
                    .contentTransition(.identity)
            }
            .transaction { $0.animation = nil }
            Spacer(minLength: 4)
            VStack(alignment: .trailing, spacing: 2) {
                Text(
                    activeHeadroomPermille == nil
                        ? pevLocalizedText("ride.cockpit.road_sign.no_signal")
                        : pevLocalizedText("ride.cockpit.road_sign.room")
                )
                .font(.caption2.weight(.black))
                .foregroundStyle(ink)
                Text("PWM")
                    .font(.caption2.weight(.black))
                    .foregroundStyle(ink)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
    }

    private var sweptArcFace: some View {
        let fraction = activeHeadroomPermille.map { max(0.0, min(1.0, Double($0) / 1_000.0)) } ?? 0.0
        let alarmFraction = max(0.05, min(0.5, Double(projection.alarmThresholdPermille) / 1_000.0))
        let wellColor =
            palette.colorScheme == .dark
            ? Color(red: 0.031, green: 0.051, blue: 0.039)
            : Color(red: 0.894, green: 0.906, blue: 0.863)
        let strokeWidth: CGFloat = compact ? 11 : 13
        let arcHeight: CGFloat = compact ? 106 : 126

        return VStack(alignment: .leading, spacing: compact ? 4 : 6) {
            if heroSpeed == nil {
                headerRow
            }
            GeometryReader { geometry in
                let radius = min(geometry.size.width * 0.38, geometry.size.height * 0.64)
                let center = CGPoint(x: geometry.size.width / 2, y: radius + strokeWidth * 0.65)
                let alarmAngle = (170.0 + 200.0 * alarmFraction) * .pi / 180.0
                let tickInner = CGPoint(
                    x: center.x + (radius - strokeWidth * 0.65) * cos(alarmAngle),
                    y: center.y + (radius - strokeWidth * 0.65) * sin(alarmAngle)
                )
                let tickOuter = CGPoint(
                    x: center.x + (radius + strokeWidth * 0.65) * cos(alarmAngle),
                    y: center.y + (radius + strokeWidth * 0.65) * sin(alarmAngle)
                )
                let zeroPoint = CGPoint(
                    x: center.x + radius * cos(170.0 * .pi / 180.0),
                    y: center.y + radius * sin(170.0 * .pi / 180.0) + strokeWidth + 2
                )
                let fullPoint = CGPoint(
                    x: center.x + radius * cos(370.0 * .pi / 180.0),
                    y: center.y + radius * sin(370.0 * .pi / 180.0) + strokeWidth + 2
                )

                ZStack {
                    RideCockpitSweptArcPath(center: center, radius: radius)
                        .stroke(wellColor, style: StrokeStyle(lineWidth: strokeWidth, lineCap: .round))

                    if fraction > 0.005 {
                        RideCockpitSweptArcPath(center: center, radius: radius)
                            .trim(from: 0, to: fraction)
                            .stroke(activeColor, style: StrokeStyle(lineWidth: strokeWidth, lineCap: .round))
                    }

                    Path { path in
                        path.move(to: tickInner)
                        path.addLine(to: tickOuter)
                    }
                    .stroke(palette.alert, style: StrokeStyle(lineWidth: 2.5, lineCap: .round))

                    VStack(spacing: 1) {
                        Text(headroomPercentText)
                            .font(.system(size: compact ? 30 : 38, weight: .black))
                            .monospacedDigit()
                            .foregroundStyle(activeHeadroomPermille == nil ? palette.mutedInk : activeColor)
                            .contentTransition(.identity)
                        Text(trendInfo(for: projection.trend).title.uppercased())
                            .font(.system(size: 9.5, weight: .heavy))
                            .tracking(0.6)
                            .foregroundStyle(palette.mutedInk)
                    }
                    .transaction { $0.animation = nil }
                    .position(x: center.x, y: center.y - radius * 0.10)

                    Text("0")
                        .font(.system(size: 9, weight: .bold).monospacedDigit())
                        .foregroundStyle(palette.mutedInk)
                        .position(zeroPoint)

                    Text("100")
                        .font(.system(size: 9, weight: .bold).monospacedDigit())
                        .foregroundStyle(palette.mutedInk)
                        .position(fullPoint)
                }
            }
            .frame(height: arcHeight)
            faceFooterRow(leading: pevLocalizedText("ride.cockpit.swept_dial"))
        }
    }

    private var mechanicalCounterFace: some View {
        let alarmThreshold = Int(projection.alarmThresholdPermille)
        let isNearLimit =
            activeHeadroomPermille.map { hasAlarmWarning || $0 <= alarmThreshold } ?? false
        let isDipping =
            !isNearLimit
            && (projection.trend == .dipping
                || (activeHeadroomPermille.map { $0 <= alarmThreshold + 120 } ?? false))
        let isDark = palette.colorScheme == .dark
        let plateBackground: Color =
            if activeHeadroomPermille == nil {
                palette.staleFill
            } else if isNearLimit {
                palette.warningFill
            } else if isDipping {
                isDark
                    ? Color(red: 0.271, green: 0.102, blue: 0.012)
                    : Color(red: 1.0, green: 0.929, blue: 0.835)
            } else {
                isDark
                    ? Color(red: 0.125, green: 0.192, blue: 0.153)
                    : Color(red: 0.863, green: 0.988, blue: 0.906)
            }
        let plateInk: Color =
            if activeHeadroomPermille == nil {
                palette.staleInk
            } else if isNearLimit {
                palette.warningInk
            } else if isDipping {
                isDark
                    ? Color(red: 0.992, green: 0.729, blue: 0.455)
                    : Color(red: 0.604, green: 0.204, blue: 0.071)
            } else {
                isDark
                    ? Color(red: 0.525, green: 0.937, blue: 0.675)
                    : Color(red: 0.078, green: 0.325, blue: 0.176)
            }
        let glyph: String =
            if activeHeadroomPermille == nil {
                "square.fill"
            } else if isNearLimit {
                "exclamationmark.triangle.fill"
            } else {
                "circle.fill"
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
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    Image(systemName: glyph)
                        .font(.caption2.weight(.black))
                        .foregroundStyle(plateInk)
                        .accessibilityHidden(true)
                    Text(stateLabel.uppercased())
                        .font(.caption2.weight(.black))
                        .tracking(0.6)
                        .foregroundStyle(plateInk)
                        .lineLimit(1)
                }
                Text("\(accessibilityLabelText) · \(trendInfo(for: projection.trend).title)")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(plateInk.opacity(0.86))
                    .lineLimit(1)
            }
            Spacer(minLength: 8)
            Text(headroomPercentText)
                .font(.system(size: compact ? 28 : 34, weight: .black))
                .monospacedDigit()
                .foregroundStyle(plateInk)
        }
        .padding(.horizontal, compact ? 11 : 13)
        .padding(.vertical, compact ? 10 : 12)
        .frame(maxWidth: .infinity, minHeight: compact ? 54 : 68, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(plateBackground)
                .overlay(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .stroke(palette.border, lineWidth: max(1.5, palette.borderWidth))
                )
        )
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

private struct RideCockpitSweptArcPath: Shape {
    let center: CGPoint
    let radius: CGFloat

    func path(in rect: CGRect) -> Path {
        var path = Path()
        path.addArc(
            center: center,
            radius: radius,
            startAngle: .degrees(170),
            endAngle: .degrees(370),
            clockwise: false
        )
        return path
    }
}

private struct DiagonalSplitFieldShape: Shape {
    let splitFraction: Double

    func path(in rect: CGRect) -> Path {
        let clamped = max(0.08, min(0.92, splitFraction))
        let topX = rect.width * clamped
        let bottomX = rect.width * max(0.02, clamped - 0.09)
        var path = Path()
        path.move(to: CGPoint(x: topX, y: 0))
        path.addLine(to: CGPoint(x: rect.width, y: 0))
        path.addLine(to: CGPoint(x: rect.width, y: rect.height))
        path.addLine(to: CGPoint(x: bottomX, y: rect.height))
        path.closeSubpath()
        return path
    }
}

private struct RideCockpitTraceCanvas: View {
    let projection: MobileHeadroomTraceProjectionDto
    let palette: RideCockpitPaletteTokens
    let lineColor: Color
    var showsGridLines: Bool = false
    var showsCaption: Bool = true

    var body: some View {
        Canvas { context, size in
            let width = size.width
            let height = size.height
            guard width > 0, height > 0 else { return }

            let insetX: CGFloat = 5
            let insetY: CGFloat = 7
            let plotWidth = max(1, width - insetX * 2)
            let plotHeight = max(1, height - insetY * 2)
            let baselineY = height - insetY
            let windowMs = max(1, Double(projection.windowMs))

            func yPosition(forPermille permille: Double) -> CGFloat {
                let normalized = max(0, min(1, permille / 1_000.0))
                return insetY + plotHeight * (1.0 - normalized)
            }

            func xPosition(forOffsetMs offsetMs: UInt32) -> CGFloat {
                let normalized = max(0, min(1, Double(offsetMs) / windowMs))
                return insetX + plotWidth * normalized
            }

            if showsGridLines {
                for permille in [250.0, 500.0, 750.0] {
                    let y = yPosition(forPermille: permille)
                    var guide = Path()
                    guide.move(to: CGPoint(x: insetX, y: y))
                    guide.addLine(to: CGPoint(x: insetX + plotWidth, y: y))
                    context.stroke(guide, with: .color(palette.border.opacity(0.65)), lineWidth: 0.75)
                }
            }

            // Alarm threshold gate line.
            let alarmY = yPosition(forPermille: Double(projection.alarmThresholdPermille))
            var alarmLine = Path()
            alarmLine.move(to: CGPoint(x: insetX, y: alarmY))
            alarmLine.addLine(to: CGPoint(x: insetX + plotWidth, y: alarmY))
            context.stroke(
                alarmLine,
                with: .color(palette.alert.opacity(0.75)),
                style: StrokeStyle(lineWidth: 1.2, dash: [4, 4])
            )

            let rawPoints = projection.points
            if !rawPoints.isEmpty {
                var runs: [[CGPoint]] = []
                for point in rawPoints {
                    let cgPoint = CGPoint(
                        x: xPosition(forOffsetMs: point.offsetMs),
                        y: yPosition(forPermille: Double(point.headroomPermille))
                    )
                    if point.connectedToPrevious, !runs.isEmpty {
                        runs[runs.count - 1].append(cgPoint)
                    } else {
                        runs.append([cgPoint])
                    }
                }

                let liveRightEdgeFresh =
                    !projection.isStale
                    && projection.trailingGapMs == nil
                    && projection.latestHeadroomPermille != nil
                if liveRightEdgeFresh, let lastPoint = rawPoints.last, !runs.isEmpty {
                    let livePermille = projection.latestHeadroomPermille ?? lastPoint.headroomPermille
                    let rightEdgePoint = CGPoint(
                        x: insetX + plotWidth,
                        y: yPosition(forPermille: Double(livePermille))
                    )
                    if lastPoint.offsetMs < projection.windowMs {
                        runs[runs.count - 1].append(rightEdgePoint)
                    }
                }

                // Keep a compact baseline stub for an isolated single live point without jumping from x=0.
                if runs.count == 1, runs[0].count == 1 {
                    let p = runs[0][0]
                    let stubStartX = max(insetX, p.x - 6)
                    if p.x - stubStartX > 0.5 {
                        runs[0] = [CGPoint(x: stubStartX, y: p.y), p]
                    }
                }

                let areaShading = GraphicsContext.Shading.linearGradient(
                    Gradient(colors: [lineColor.opacity(0.28), lineColor.opacity(0.04)]),
                    startPoint: CGPoint(x: 0, y: insetY),
                    endPoint: CGPoint(x: 0, y: baselineY)
                )

                for run in runs where run.count >= 2 {
                    var areaPath = Path()
                    areaPath.move(to: CGPoint(x: run[0].x, y: baselineY))
                    for pt in run {
                        areaPath.addLine(to: pt)
                    }
                    areaPath.addLine(to: CGPoint(x: run[run.count - 1].x, y: baselineY))
                    areaPath.closeSubpath()
                    context.fill(areaPath, with: areaShading)

                    var strokePath = Path()
                    strokePath.move(to: run[0])
                    for pt in run.dropFirst() {
                        strokePath.addLine(to: pt)
                    }
                    context.stroke(
                        strokePath,
                        with: .color(lineColor),
                        style: StrokeStyle(lineWidth: 2.4, lineCap: .round, lineJoin: .round)
                    )
                }

                // Trailing dropout gap indicator when telemetry has been silent beyond the gap threshold.
                if let trailingGapMs = projection.trailingGapMs, let lastPoint = rawPoints.last {
                    let lastX = xPosition(forOffsetMs: lastPoint.offsetMs)
                    let lastY = yPosition(forPermille: Double(lastPoint.headroomPermille))
                    let gapWidth = max(0, (insetX + plotWidth) - lastX)
                    if gapWidth > 1 {
                        let gapRect = CGRect(x: lastX, y: 0, width: gapWidth, height: height)
                        context.fill(Path(gapRect), with: .color(palette.alert.opacity(0.08)))
                        var gapPath = Path()
                        gapPath.move(to: CGPoint(x: lastX, y: lastY))
                        gapPath.addLine(to: CGPoint(x: insetX + plotWidth, y: lastY))
                        context.stroke(
                            gapPath,
                            with: .color(palette.alert.opacity(0.8)),
                            style: StrokeStyle(lineWidth: 1.5, dash: [3, 4])
                        )
                    }
                    _ = trailingGapMs
                }

                if let lastPoint = rawPoints.last {
                    let livePermille = projection.latestHeadroomPermille ?? lastPoint.headroomPermille
                    let dotX =
                        liveRightEdgeFresh
                        ? (insetX + plotWidth)
                        : xPosition(forOffsetMs: lastPoint.offsetMs)
                    let dotPoint = CGPoint(
                        x: dotX,
                        y: yPosition(forPermille: Double(livePermille))
                    )
                    let dotRect = CGRect(x: dotPoint.x - 4, y: dotPoint.y - 4, width: 8, height: 8)
                    context.fill(Path(ellipseIn: dotRect), with: .color(lineColor))
                    context.stroke(Path(ellipseIn: dotRect), with: .color(palette.card), lineWidth: 1.5)
                }
            }

            if showsCaption {
                let alarmPercent = max(0, min(100, Int(projection.alarmThresholdPermille / 10)))
                let caption = Text(pevLocalizedText("ride.cockpit.trace_caption", Int64(alarmPercent)))
                    .font(.system(size: 8, weight: .bold, design: .monospaced))
                    .foregroundColor(palette.mutedInk.opacity(0.85))
                context.draw(caption, at: CGPoint(x: insetX, y: height - 5), anchor: .bottomLeading)
            }
        }
        .transaction { $0.animation = nil }
    }
}

private struct RideCockpitEnvelopeRibbon: View {
    let headroomPermille: Int?
    let alarmThresholdPermille: UInt16
    let palette: RideCockpitPaletteTokens

    private let segmentCount = 20

    private func segmentColor(forIndex index: Int, alarmLoadPermille: Int, loadPermille: Int?) -> Color {
        let segMidLoad = (Double(index) + 0.5) / Double(segmentCount) * 1_000.0
        let segUpperLoad = Double(index + 1) / Double(segmentCount) * 1_000.0
        if segMidLoad >= Double(alarmLoadPermille)
            || (loadPermille.map { $0 >= alarmLoadPermille } == true && segUpperLoad >= Double(alarmLoadPermille))
        {
            return palette.alert
        } else if segMidLoad >= Double(alarmLoadPermille - 150) {
            return palette.caution
        } else if segMidLoad >= Double(alarmLoadPermille - 300) {
            return Color(red: 1.0, green: 0.875, blue: 0.345)
        } else {
            return palette.safe
        }
    }

    var body: some View {
        let loadPermille = headroomPermille.map { max(0, min(1_000, 1_000 - $0)) }
        let alarmLoadPermille = max(0, min(1_000, 1_000 - Int(alarmThresholdPermille)))
        let filledCount = loadPermille.map { Int((Double($0) / 1_000.0 * Double(segmentCount)).rounded(.up)) } ?? 0

        let unlitWellColor =
            palette.colorScheme == .dark
            ? Color(red: 0.031, green: 0.051, blue: 0.039)
            : Color(red: 0.894, green: 0.906, blue: 0.863)

        GeometryReader { geometry in
            let spacing: CGFloat = 2.5
            let totalSpacing = spacing * CGFloat(segmentCount - 1)
            let segWidth = max(1, (geometry.size.width - totalSpacing) / CGFloat(segmentCount))
            let gateX = geometry.size.width * (Double(alarmLoadPermille) / 1_000.0)

            ZStack(alignment: .leading) {
                HStack(spacing: spacing) {
                    ForEach(0..<segmentCount, id: \.self) { index in
                        let isLit = index < filledCount
                        let fillColor =
                            isLit
                            ? segmentColor(
                                forIndex: index, alarmLoadPermille: alarmLoadPermille, loadPermille: loadPermille)
                            : unlitWellColor
                        RoundedRectangle(cornerRadius: 3, style: .continuous)
                            .fill(fillColor)
                            .frame(width: segWidth, height: geometry.size.height)
                    }
                }

                // Clear red alarm gate along the load strip.
                RoundedRectangle(cornerRadius: 1, style: .continuous)
                    .fill(palette.alert)
                    .frame(width: 2.5, height: geometry.size.height + 4)
                    .offset(x: max(0, min(geometry.size.width - 2.5, gateX - 1.25)))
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
