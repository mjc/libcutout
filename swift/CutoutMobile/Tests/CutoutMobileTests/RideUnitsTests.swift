import CutoutMobileFFI
import XCTest

@testable import CutoutMobile

final class RideUnitsTests: XCTestCase {
    func testSpeedReadoutKeepsValueAndUnitSeparate() {
        let readout = SpeedReadout(millimetersPerSecond: 12_070)

        XCTAssertEqual(readout.displayValue, "27.0")
        XCTAssertEqual(readout.displayUnit, "mph")
    }

    func testMetricRideDisplaysUseTypedRustQuantities() {
        XCTAssertEqual(RideUnits.speedText(millimetersPerSecond: 10_000, useMetricUnits: true), "36.0")
        XCTAssertEqual(RideUnits.speedUnit(useMetricUnits: true), "km/h")
        XCTAssertEqual(RideUnits.distanceText(millimeters: 1_000_000, useMetricUnits: true), "1.0")
        XCTAssertEqual(RideUnits.distanceUnit(useMetricUnits: true), "km")

        XCTAssertEqual(RideUnits.speedText(millimetersPerSecond: 10_000, useMetricUnits: false), "22.4")
        XCTAssertEqual(RideUnits.distanceText(millimeters: 1_000_000, useMetricUnits: false), "0.6")
    }

    func testDistanceUnitFollowsSpeedUnitSpelling() {
        XCTAssertEqual(RideUnits.distanceUnit(forSpeedUnit: "km/h"), "km")
        XCTAssertEqual(RideUnits.distanceUnit(forSpeedUnit: "kmh"), "km")
        XCTAssertEqual(RideUnits.distanceUnit(forSpeedUnit: "kph"), "km")
        XCTAssertEqual(RideUnits.distanceUnit(forSpeedUnit: "KM/H"), "km")
        XCTAssertEqual(RideUnits.distanceUnit(forSpeedUnit: "mph"), "mi")
    }

    func testDistanceTextConvertsForTheDisplayedUnit() {
        XCTAssertEqual(RideUnits.distanceText(millimeters: 1_000_000, unit: "km"), "1.0")
        XCTAssertEqual(RideUnits.distanceText(millimeters: 1_609_344, unit: "mi"), "1.0")
        XCTAssertEqual(RideUnits.distanceText(millimetres: 1_000_000, unit: "km"), "1.0")
        XCTAssertEqual(RideUnits.distanceText(millimeters: 2_000_000, unit: "km", fractionDigits: 0), "2")
    }

    func testPowerTextRespectsRequestedFractionDigitsAndDelegatesDefaultsToRust() {
        XCTAssertEqual(RideUnits.powerText(milliwatts: 673_320), "0.67")
        XCTAssertEqual(RideUnits.powerText(milliwatts: 673_320, fractionDigits: 2), "0.67")
        XCTAssertEqual(RideUnits.powerText(milliwatts: 1_420_000), "1.4")
        XCTAssertEqual(RideUnits.powerText(milliwatts: 1_420_000, fractionDigits: 1), "1.4")
        XCTAssertEqual(RideUnits.powerText(milliwatts: 1_420_000, fractionDigits: 2), "1.42")
        XCTAssertEqual(RideUnits.powerText(milliwatts: 600_000, fractionDigits: 1), "0.6")
        XCTAssertEqual(RideUnits.powerText(milliwatts: 1_420_000, fractionDigits: 0), "1")
    }

    func testRustDelegatedTelemetryDisplaysFormatValuesAndUnits() {
        XCTAssertEqual(RideUnits.voltageText(millivolts: 83_950), "84.0")
        XCTAssertEqual(RideUnits.voltageText(millivolts: 3_842, fractionDigits: 3), "3.842")
        XCTAssertEqual(RideUnits.currentText(milliamps: -45_350), "-45.4")
        XCTAssertEqual(RideUnits.temperatureText(millicelsius: 41_500), "42")
        XCTAssertEqual(RideUnits.temperatureText(millicelsius: -499), "0")
        XCTAssertEqual(RideUnits.angleText(millidegrees: -12_350), "-12.4")

        let accel = RideUnits.accelGDisplay(milliG: 525)
        XCTAssertEqual(accel.text, "0.53")
        XCTAssertEqual(accel.unitSymbol, "g")
        XCTAssertEqual(accel.unit, .gravityG)

        let flowWatts = RideUnits.horizonPowerFlowDisplay(milliwatts: 680_400)
        XCTAssertEqual(flowWatts.text, "680")
        XCTAssertEqual(flowWatts.unitSymbol, "W")
        XCTAssertEqual(RideUnits.horizonPowerFlowDisplay(milliwatts: -499).text, "0")
        let flowRegen = RideUnits.horizonPowerFlowDisplay(milliwatts: -640_000)
        XCTAssertEqual(flowRegen.text, "−640")
        XCTAssertEqual(flowRegen.unitSymbol, "W")
        let flowKw = RideUnits.horizonPowerFlowDisplay(milliwatts: -1_255_000)
        XCTAssertEqual(flowKw.text, "−1.26")
        XCTAssertEqual(flowKw.unitSymbol, "kW")

        let energy = RideUnits.energyWhDisplay(microwattHours: 1_250_000)
        XCTAssertEqual(energy.text, "1.3")
        XCTAssertEqual(energy.unitSymbol, "Wh")
        XCTAssertEqual(RideUnits.signedEnergyWhDisplay(microwattHours: 500_000).text, "+0.5")
        XCTAssertEqual(RideUnits.signedEnergyWhDisplay(microwattHours: -49_999).text, "0.0")
        XCTAssertEqual(RideUnits.signedEnergyWhDisplay(microwattHours: -500_000).text, "-0.5")

        let imperialElev = RideUnits.elevationDisplay(millimetres: 180_000, useMetricUnits: false)
        XCTAssertEqual(imperialElev.text, "591")
        XCTAssertEqual(imperialElev.unitSymbol, "ft")
        let metricElev = RideUnits.elevationDisplay(millimetres: 180_500, useMetricUnits: true)
        XCTAssertEqual(metricElev.text, "181")
        XCTAssertEqual(metricElev.unitSymbol, "m")

        let imperialEff = RideUnits.efficiencyDisplay(
            whPerMileTenths: 296,
            whPerKmTenths: 184,
            useMetricUnits: false
        )
        XCTAssertEqual(imperialEff.text, "29.6")
        XCTAssertEqual(imperialEff.unitSymbol, "Wh/mi")
        let metricEff = RideUnits.efficiencyDisplay(
            whPerMileTenths: 296,
            whPerKmTenths: 184,
            useMetricUnits: true
        )
        XCTAssertEqual(metricEff.text, "18.4")
        XCTAssertEqual(metricEff.unitSymbol, "Wh/km")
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
