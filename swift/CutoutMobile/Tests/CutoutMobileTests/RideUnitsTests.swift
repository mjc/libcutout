import XCTest

@testable import CutoutMobile

final class RideUnitsTests: XCTestCase {
    func testSpeedReadoutKeepsValueAndUnitSeparate() {
        let readout = SpeedReadout(millimetersPerSecond: 12_070)

        XCTAssertEqual(readout.displayValue, "27.0")
        XCTAssertEqual(readout.displayUnit, "mph")
    }

    func testMetricRideDisplaysUseTypedRustQuantities() {
        XCTAssertEqual(RideUnits.speedText(millimetresPerSecond: 10_000, useMetricUnits: true), "36.0")
        XCTAssertEqual(RideUnits.speedUnit(useMetricUnits: true), "km/h")
        XCTAssertEqual(RideUnits.distanceText(millimetres: 1_000_000, useMetricUnits: true), "1.0")
        XCTAssertEqual(RideUnits.distanceUnit(useMetricUnits: true), "km")

        XCTAssertEqual(RideUnits.speedText(millimetresPerSecond: 10_000, useMetricUnits: false), "22.4")
        XCTAssertEqual(RideUnits.distanceText(millimetres: 1_000_000, useMetricUnits: false), "0.6")
    }

    func testDistanceUnitIsMilesForEverySpeedSpelling() {
        XCTAssertEqual(RideUnits.distanceUnit(forSpeedUnit: "km/h"), "mi")
        XCTAssertEqual(RideUnits.distanceUnit(forSpeedUnit: "kmh"), "mi")
        XCTAssertEqual(RideUnits.distanceUnit(forSpeedUnit: "kph"), "mi")
        XCTAssertEqual(RideUnits.distanceUnit(forSpeedUnit: "mph"), "mi")
    }

    func testDistanceTextUsesMiles() {
        XCTAssertEqual(RideUnits.distanceText(millimeters: 1_000_000, unit: "km"), "0.6")
        XCTAssertEqual(RideUnits.distanceText(millimeters: 1_609_344, unit: "mi"), "1.0")
        XCTAssertEqual(RideUnits.distanceText(millimetres: 1_000_000, unit: "km"), "0.6")
    }

    func testStandardMetricUnitsUseCanonicalSymbols() {
        XCTAssertEqual(RideUnits.voltageUnit, "V")
        XCTAssertEqual(RideUnits.currentUnit, "A")
        XCTAssertEqual(RideUnits.powerUnit, "kW")
        XCTAssertEqual(RideUnits.angleUnit, "°")
        XCTAssertEqual(RideUnits.temperatureText(millicelsius: 34_000), "34")
        XCTAssertEqual(RideUnits.temperatureUnit, "°C")
        XCTAssertEqual(RideUnits.percentUnit, "%")
    }

    func testDecimalStringUsesRequestedLocale() {
        XCTAssertEqual(
            RideUnits.decimalString(
                12.3,
                fractionDigits: 1,
                locale: Locale(identifier: "fr_FR")
            ),
            "12,3"
        )
    }
}
