import CutoutMobileFFI
import XCTest

final class RideMeasurementTests: XCTestCase {
    func testTwoPluggedStopsRemainSeparateFromRegenAcrossMissingCurrentAndPackChange() throws {
        func measurement(
            _ elapsed: UInt64, _ current: BatteryCurrent?, plugged: Bool = false, pack: UInt32 = 1
        ) -> MobileRideMeasurementDto {
            MobileRideMeasurementDto(
                elapsedMs: elapsed, segmentId: 0, packId: pack,
                voltage: VoltageReading(
                    value: Voltage(value: 50_000), source: .reported, quality: .known,
                    verification: .hardwareVerified),
                batteryCurrent: current.map {
                    BatteryCurrentReading(
                        value: $0, source: .reported, quality: .known, verification: .hardwareVerified)
                },
                operatingState: plugged ? .parked : .riding, chargerConnected: plugged,
                phaseCurrentMa: nil, pwmPermille: nil, wheelSpeedMmPerS: nil, gpsSpeedMmPerS: nil)
        }
        let discharge = BatteryCurrent.currentOut(milliamps: 7_200)
        let incoming = BatteryCurrent.currentIn(milliamps: 3_600)
        let result = mobileAnalyzeRideMeasurements(samples: [
            measurement(0, discharge), measurement(1_000, discharge),
            measurement(2_000, incoming, plugged: true), measurement(3_000, incoming, plugged: true),
            measurement(4_000, nil), measurement(5_000, incoming), measurement(6_000, incoming),
            measurement(7_000, incoming, plugged: true), measurement(8_000, incoming, plugged: true),
            measurement(9_000, incoming, plugged: true, pack: 2),
            measurement(10_000, discharge, pack: 2),
        ])
        let totals = try XCTUnwrap(result.energy)
        XCTAssertEqual(totals.usedUwh, 100_000)
        XCTAssertEqual(totals.regeneratedUwh, 50_000)
        XCTAssertEqual(totals.rechargedUwh, 100_000)
        XCTAssertEqual(totals.netChangeUwh, 50_000)
        XCTAssertEqual(result.excludedIntervals.packChangedOrUnknown, 1)
        XCTAssertEqual(result.excludedIntervals.missingOrUntrusted, 2)
        XCTAssertEqual(result.rechargeStops.map(\.startMs), [2_000, 7_000, 9_000])
        XCTAssertEqual(result.rechargeStops.map(\.rechargedUwh), [50_000, 50_000, nil])
        XCTAssertNil(result.sustainedDuty)
        XCTAssertNil(result.rawSpeedMmPerS)
    }
}
