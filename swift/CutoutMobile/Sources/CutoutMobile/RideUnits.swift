import CutoutMobileFFI
import Foundation

public enum RideDisplayPolicy {
    public static func telemetryIsFresh(
        observedAt: MonotonicMilliseconds?,
        now: MonotonicMilliseconds
    ) -> Bool {
        telemetrySampleIsFresh(observedAtMs: observedAt?.rawValue, nowMs: now.rawValue)
    }
}

public enum ScreenshotEvidencePolicy {
    public static var maxEdgePixels: Int {
        Int(screenshotEvidenceMaxEdgePixels())
    }

    public static var jpegQuality: Double {
        Double(screenshotEvidenceJpegQuality()) / 100
    }
}

public enum RideUnits {
    public static var speedUnit: String {
        speedUnit(useMetricUnits: false)
    }
    public static let distanceUnitImperial = "mi"
    public static let distanceUnitMetric = "km"
    public static let voltageUnit = "V"
    public static let currentUnit = "A"
    public static let powerUnit = "kW"
    public static let angleUnit = "°"
    public static let temperatureUnit = "°C"
    public static let percentUnit = "%"

    public static func speedUnit(useMetricUnits: Bool) -> String {
        localizedUnit(rideSpeedDisplayForUnits(millimetresPerSecond: 0, useMetricUnits: useMetricUnits).unit)
    }

    public static func distanceUnit(useMetricUnits: Bool) -> String {
        localizedUnit(rideDistanceDisplayForUnits(millimetres: 0, useMetricUnits: useMetricUnits).unit)
    }

    public static func isMetricSpeedUnit(_ speedUnit: String) -> Bool {
        switch speedUnit.trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .replacingOccurrences(of: " ", with: "")
        {
        case "km/h", "kmh", "kph":
            true
        default:
            false
        }
    }

    public static func speedValue(millimetersPerSecond: Int32) -> Double {
        scaledValue(rideSpeedDisplay(millimetresPerSecond: Int64(millimetersPerSecond)))
    }

    public static func speedText(millimetersPerSecond: Int32, fractionDigits: Int = 1) -> String {
        speedText(millimetresPerSecond: Int64(millimetersPerSecond), fractionDigits: fractionDigits)
    }

    public static func speedText(millimetresPerSecond: Int64, fractionDigits: Int = 1) -> String {
        let display = rideSpeedDisplay(millimetresPerSecond: millimetresPerSecond)
        return formattedQuantityValue(display, fractionDigits: fractionDigits)
    }

    public static func speedText(millimetersPerSecond: Int64, useMetricUnits: Bool) -> String {
        rideSpeedDisplayForUnits(millimetresPerSecond: millimetersPerSecond, useMetricUnits: useMetricUnits).text
    }

    public static func voltageDisplay<T: BinaryInteger>(millivolts: T) -> MobileRideTelemetryDisplayDto {
        rideVoltageDisplay(millivolts: Int32(clamping: millivolts))
    }

    public static func voltageText<T: BinaryInteger>(millivolts: T, fractionDigits: Int = 1) -> String {
        if fractionDigits == 1, let clamped = Int32(exactly: millivolts) {
            return rideVoltageDisplay(millivolts: clamped).text
        }
        return decimalString(Double(Int64(clamping: millivolts)) / 1_000.0, fractionDigits: fractionDigits)
    }

    public static func currentDisplay<T: BinaryInteger>(milliamps: T) -> MobileRideTelemetryDisplayDto {
        rideCurrentDisplay(milliamps: Int32(clamping: milliamps))
    }

    public static func currentText<T: BinaryInteger>(milliamps: T, fractionDigits: Int = 1) -> String {
        if fractionDigits == 1, let clamped = Int32(exactly: milliamps) {
            return rideCurrentDisplay(milliamps: clamped).text
        }
        return decimalString(Double(Int64(clamping: milliamps)) / 1_000.0, fractionDigits: fractionDigits)
    }

    public static func angleDisplay<T: BinaryInteger>(millidegrees: T) -> MobileRideTelemetryDisplayDto {
        rideAngleDisplay(millidegrees: Int32(clamping: millidegrees))
    }

    public static func angleText<T: BinaryInteger>(millidegrees: T, fractionDigits: Int = 1) -> String {
        if fractionDigits == 1, let clamped = Int32(exactly: millidegrees) {
            return rideAngleDisplay(millidegrees: clamped).text
        }
        return decimalString(Double(Int64(clamping: millidegrees)) / 1_000.0, fractionDigits: fractionDigits)
    }

    public static func temperatureDisplay<T: BinaryInteger>(millicelsius: T) -> MobileRideTelemetryDisplayDto {
        rideTemperatureDisplay(millicelsius: Int32(clamping: millicelsius))
    }

    public static func temperatureText<T: BinaryInteger>(millicelsius: T, fractionDigits: Int = 0) -> String {
        if fractionDigits == 0, let clamped = Int32(exactly: millicelsius) {
            return rideTemperatureDisplay(millicelsius: clamped).text
        }
        return decimalString(Double(Int64(clamping: millicelsius)) / 1_000.0, fractionDigits: fractionDigits)
    }

    public static func accelGDisplay<T: BinaryInteger>(milliG: T) -> MobileRideTelemetryDisplayDto {
        rideAccelGDisplay(milliG: Int32(clamping: milliG))
    }

    public static func accelGText<T: BinaryInteger>(milliG: T, fractionDigits: Int = 2) -> String {
        if fractionDigits == 2, let clamped = Int32(exactly: milliG) {
            return rideAccelGDisplay(milliG: clamped).text
        }
        return decimalString(Double(Int64(clamping: milliG)) / 1_000.0, fractionDigits: fractionDigits)
    }

    public static func powerText<T: BinaryInteger>(milliwatts: T) -> String {
        ridePowerDisplay(milliwatts: Int64(clamping: milliwatts)).text
    }

    public static func powerText<T: BinaryInteger>(milliwatts: T, fractionDigits: Int) -> String {
        let clamped = Int64(clamping: milliwatts)
        let display = ridePowerDisplay(milliwatts: clamped)
        if fractionDigits == Int(display.fractionDigits) {
            return display.text
        }
        return decimalString(Double(clamped) / 1_000_000.0, fractionDigits: max(0, fractionDigits))
    }

    public static func horizonPowerFlowDisplay(milliwatts: Int64) -> MobileRideTelemetryDisplayDto {
        rideHorizonPowerFlowDisplay(milliwatts: milliwatts)
    }

    public static func energyWhDisplay(microwattHours: UInt64) -> MobileRideTelemetryDisplayDto {
        rideEnergyWhDisplay(microwattHours: microwattHours)
    }

    public static func signedEnergyWhDisplay(microwattHours: Int64) -> MobileRideTelemetryDisplayDto {
        rideSignedEnergyWhDisplay(microwattHours: microwattHours)
    }

    public static func elevationDisplay(millimetres: UInt64, useMetricUnits: Bool) -> MobileRideTelemetryDisplayDto {
        rideElevationDisplayForUnits(millimetres: millimetres, useMetricUnits: useMetricUnits)
    }

    public static func efficiencyDisplay(
        whPerMileTenths: UInt32,
        whPerKmTenths: UInt32,
        useMetricUnits: Bool
    ) -> MobileRideTelemetryDisplayDto {
        rideEfficiencyDisplayForUnits(
            whPerMileTenths: whPerMileTenths,
            whPerKmTenths: whPerKmTenths,
            useMetricUnits: useMetricUnits
        )
    }

    public static func formattedTelemetryValue(
        _ display: MobileRideTelemetryDisplayDto,
        locale: Locale = .current,
        includePlusSign: Bool = false
    ) -> String {
        let separator = locale.decimalSeparator ?? "."
        if separator == "." {
            return display.text
        }
        let scale = pow(10.0, Double(display.fractionDigits))
        let formatted = decimalString(
            scale > 0 ? Double(display.scaled) / scale : Double(display.scaled),
            fractionDigits: Int(display.fractionDigits),
            locale: locale
        )
        if includePlusSign && display.scaled > 0 && !formatted.hasPrefix("+") {
            return "+\(formatted)"
        }
        return formatted
    }

    public static func percentText<T: BinaryInteger>(_ percent: T) -> String {
        "\(percent)"
    }

    public static func permillePercentText<T: BinaryInteger>(_ permille: T) -> String {
        ridePermillePercentLabel(permille: Int64(clamping: permille)).text
    }

    public static func durationText(milliseconds: UInt64) -> String {
        rideDurationText(milliseconds: milliseconds)
    }

    public static func distanceUnit(forSpeedUnit speedUnit: String) -> String {
        distanceUnit(useMetricUnits: isMetricSpeedUnit(speedUnit))
    }

    public static func distanceText<T: BinaryInteger>(
        millimeters: T,
        unit: String,
        fractionDigits: Int = 1
    ) -> String {
        let useMetric = unit == distanceUnitMetric
        let display = rideDistanceDisplayForUnits(
            millimetres: Int64(clamping: millimeters),
            useMetricUnits: useMetric
        )
        return formattedQuantityValue(display, fractionDigits: fractionDigits)
    }

    public static func distanceText<T: BinaryInteger>(
        millimetres: T,
        unit: String,
        fractionDigits: Int = 1
    ) -> String {
        distanceText(millimeters: millimetres, unit: unit, fractionDigits: fractionDigits)
    }

    public static func distanceText<T: BinaryInteger>(millimeters: T, useMetricUnits: Bool) -> String {
        rideDistanceDisplayForUnits(millimetres: Int64(clamping: millimeters), useMetricUnits: useMetricUnits).text
    }

    private static func formattedQuantityValue(
        _ display: MobileRideQuantityDisplayDto,
        fractionDigits: Int
    ) -> String {
        if fractionDigits == Int(display.fractionDigits) {
            return display.text
        }
        return decimalString(scaledValue(display), fractionDigits: max(0, fractionDigits))
    }

    private static func scaledValue(_ display: MobileRideQuantityDisplayDto) -> Double {
        let scale = pow(10.0, Double(display.fractionDigits))
        guard scale > 0 else { return 0 }
        return Double(display.scaled) / scale
    }

    public static func textWithUnit(_ display: MobileRideQuantityDisplayDto) -> String {
        display.text + " " + localizedUnit(display.unit)
    }

    private static func localizedUnit(_ unit: MobileRideDisplayUnitDto) -> String {
        switch unit {
        case .milesPerHour:
            "mph"
        case .kilometresPerHour:
            "km/h"
        case .miles:
            distanceUnitImperial
        case .kilometres:
            distanceUnitMetric
        case .kilowatts:
            powerUnit
        case .percent:
            percentUnit
        }
    }

    public static func decimalString(
        _ value: Double,
        fractionDigits: Int,
        locale: Locale = .current
    ) -> String {
        value.formatted(
            .number
                .precision(.fractionLength(fractionDigits))
                .locale(locale)
        )
    }
}
