import CutoutMobileFFI
import XCTest

@testable import CutoutMobile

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

        let zeroSamples = [UInt64(0), 1_000].map { elapsed in
            MobileRideMeasurementDto(
                elapsedMs: elapsed, segmentId: 0, packId: 1,
                voltage: VoltageReading(
                    value: Voltage(value: 50_000), source: .reported, quality: .known,
                    verification: .hardwareVerified),
                batteryCurrent: BatteryCurrentReading(
                    value: .zero, source: .reported, quality: .known, verification: .hardwareVerified),
                operatingState: .standing, chargerConnected: false,
                phaseCurrentMa: 0, pwmPermille: 0, wheelSpeedMmPerS: 0, gpsSpeedMmPerS: 0)
        }
        let measuredZero = mobileAnalyzeRideMeasurements(samples: zeroSamples)
        XCTAssertEqual(measuredZero.qualifiedIntervals, 1)
        let zeroEnergy = try XCTUnwrap(measuredZero.energy)
        XCTAssertEqual(zeroEnergy.usedUwh, 0)
        XCTAssertEqual(zeroEnergy.regeneratedUwh, 0)
        XCTAssertEqual(zeroEnergy.rechargedUwh, 0)
        XCTAssertEqual(zeroEnergy.netChangeUwh, 0)
        XCTAssertEqual(measuredZero.instantaneousPwmPermille?.value, 0)
        XCTAssertEqual(measuredZero.rawSpeedMmPerS?.value, 0)
    }

    func testSavedGpsOnlyRideProjectsUnavailableMeasurementsWithoutFakeZeros() throws {
        _ = MobileRideMapState()
        let database = try openRideDatabase(path: MobileRideMapState.debugDatabasePath)
        let core = MobileRideMapCore.withDatabase(database: database)
        if try core.restore(atMs: 0) != nil {
            _ = try? core.discard()
        }
        _ = try core.startGpsOnly(atMs: 1_000)
        _ = try core.stop(atMs: 2_000)
        let saved = try core.save()
        let selection = database.createHistorySelection()
        let token = try selection.beginSelectionByIdString(rideId: saved.rideId)
        let bundle = try XCTUnwrap(
            try selection.loadSelectedDetail(token: token, routeBudget: 64, timelineMaxPoints: 8)
        )
        let direct = try database.projectRideMeasurements(rideId: bundle.ride.id)
        XCTAssertEqual(bundle.measurements, direct)
        XCTAssertEqual(direct.qualifiedIntervals, 0)
        XCTAssertNil(direct.energy)
        XCTAssertNil(direct.instantaneousPwmPermille)
        XCTAssertNil(direct.rawSpeedMmPerS)
    }

    func testMeasurementsFormatterSeparatesEnergyRegenRechargeZeroAndSpikes() throws {
        func sample(
            _ elapsed: UInt64,
            current: BatteryCurrent?,
            plugged: Bool = false,
            pack: UInt32 = 1,
            phaseMa: Int32? = nil,
            pwm: UInt16? = nil,
            wheelSpeed: Int32? = nil,
            gpsSpeed: Int32? = nil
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
                phaseCurrentMa: phaseMa, pwmPermille: pwm, wheelSpeedMmPerS: wheelSpeed, gpsSpeedMmPerS: gpsSpeed)
        }
        let discharge = BatteryCurrent.currentOut(milliamps: 72_000)
        let incoming = BatteryCurrent.currentIn(milliamps: 36_000)
        let full = mobileAnalyzeRideMeasurements(samples: [
            sample(0, current: discharge, phaseMa: -45_300, pwm: 550, wheelSpeed: 4_000, gpsSpeed: 4_000),
            sample(250, current: discharge, phaseMa: -20_000, pwm: 550, wheelSpeed: 4_000, gpsSpeed: 4_000),
            sample(500, current: discharge, phaseMa: -20_000, pwm: 550, wheelSpeed: 4_000, gpsSpeed: 4_000),
            sample(750, current: discharge, phaseMa: -20_000, pwm: 780, wheelSpeed: 18_000, gpsSpeed: 0),
            sample(1_000, current: discharge, phaseMa: -20_000, pwm: 550, wheelSpeed: 4_000, gpsSpeed: 4_000),
            sample(2_000, current: incoming, plugged: true),
            sample(3_000, current: incoming, plugged: true),
            sample(4_000, current: nil),
            sample(5_000, current: incoming),
            sample(6_000, current: incoming),
            sample(7_000, current: incoming, plugged: true),
            sample(8_000, current: incoming, plugged: true),
            sample(9_000, current: incoming, plugged: true, pack: 2),
        ])

        let posix = Locale(identifier: "en_US_POSIX")
        let imperial = RideDetailMeasurementsFormatter.present(
            measurements: full,
            speedUnit: "mph",
            locale: posix
        )
        XCTAssertEqual(imperial.energyCells.first { $0.id == "used" }?.value, "1.0 Wh")
        XCTAssertEqual(imperial.energyCells.first { $0.id == "regenerated" }?.value, "0.5 Wh")
        XCTAssertEqual(imperial.energyCells.first { $0.id == "recharged" }?.value, "1.0 Wh")
        XCTAssertEqual(imperial.energyCells.first { $0.id == "net_change" }?.value, "+0.5 Wh")
        XCTAssertEqual(imperial.rechargeStops.map(\.energyText), ["+0.5 Wh", "+0.5 Wh", "—"])
        XCTAssertEqual(imperial.peakCells.first { $0.id == "phase_peak" }?.value, "45.3 A")
        XCTAssertEqual(imperial.peakCells.first { $0.id == "pwm_peak" }?.value, "78%")
        XCTAssertNotNil(imperial.peakCells.first { $0.id == "sustained_duty" }?.detail)
        let verified = try XCTUnwrap(imperial.peakCells.first { $0.id == "verified_speed" })
        XCTAssertEqual(verified.value, "8.9 mph")
        let raw = imperial.peakCells.first { $0.id == "raw_speed" }
        XCTAssertEqual(raw?.value, "40.3 mph")
        XCTAssertEqual(raw?.isSpikeWarning, true)

        let metric = RideDetailMeasurementsFormatter.present(
            measurements: full,
            speedUnit: "km/h",
            locale: posix
        )
        XCTAssertEqual(metric.peakCells.first { $0.id == "verified_speed" }?.value, "14.4 km/h")

        let zeroSamples = [UInt64(0), 1_000].map { elapsed in
            MobileRideMeasurementDto(
                elapsedMs: elapsed, segmentId: 0, packId: 1,
                voltage: VoltageReading(
                    value: Voltage(value: 50_000), source: .reported, quality: .known,
                    verification: .hardwareVerified),
                batteryCurrent: BatteryCurrentReading(
                    value: .zero, source: .reported, quality: .known, verification: .hardwareVerified),
                operatingState: .standing, chargerConnected: false,
                phaseCurrentMa: 0, pwmPermille: 0, wheelSpeedMmPerS: 0, gpsSpeedMmPerS: 0)
        }
        let measuredZero = RideDetailMeasurementsFormatter.present(
            measurements: mobileAnalyzeRideMeasurements(samples: zeroSamples),
            locale: posix
        )
        XCTAssertEqual(measuredZero.energyCells.first { $0.id == "used" }?.value, "0.0 Wh")
        XCTAssertEqual(measuredZero.energyCells.first { $0.id == "used" }?.isAvailable, true)
        XCTAssertEqual(measuredZero.energyCells.first { $0.id == "net_change" }?.value, "0.0 Wh")

        let unavailable = RideDetailMeasurementsFormatter.present(measurements: nil, locale: posix)
        XCTAssertEqual(unavailable.energyCells.first { $0.id == "used" }?.value, "—")
        XCTAssertEqual(unavailable.energyCells.first { $0.id == "used" }?.isAvailable, false)
        XCTAssertEqual(unavailable.peakCells.first { $0.id == "phase_peak" }?.isAvailable, false)
    }
}
