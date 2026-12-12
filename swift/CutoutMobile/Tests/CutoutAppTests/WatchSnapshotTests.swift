import CutoutMobile
import XCTest

@testable import CutoutApp

final class WatchSnapshotTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 100)

    func testSpeedFaceClearsEveryReadingAtExpiryAndOutsideLiveRides() {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(2), state: .live)
        frame.speed = 25
        frame.battery = 72
        frame.margin = 31
        frame.duration = "04:12"
        XCTAssertEqual(frame.speedFace(at: now), frame)
        func assertEmpty(_ preview: WatchSnapshot) {
            XCTAssertNil(preview.speed)
            XCTAssertNil(preview.battery)
            XCTAssertNil(preview.margin)
            XCTAssertNil(preview.duration)
        }
        assertEmpty(frame.speedFace(at: frame.expires))
        for state in [WatchSnapshot.State.idle, .delayed, .disconnected, .charging, .connecting] {
            frame.state = state
            assertEmpty(frame.speedFace(at: now))
        }
    }

    func testRejectsDuplicateReorderedCorruptAndFutureMessages() throws {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(2), state: .live)
        frame.notice = .init(title: "Warning", body: "Test", critical: false)
        let data = try JSONEncoder().encode(frame)
        XCTAssertEqual(WatchSnapshot.receive(data, after: nil, at: now), frame)
        XCTAssertNil(WatchSnapshot.receive(data, after: frame, at: now))
        XCTAssertNil(WatchSnapshot.receive(Data(), after: nil, at: now))
        XCTAssertNil(WatchSnapshot.receive(data, after: nil, at: now.addingTimeInterval(-10)))
        frame.sent = now.addingTimeInterval(0.5)
        XCTAssertNil(WatchSnapshot.receive(data, after: frame, at: now))
    }

    func testOldFieldIsHiddenAndResendDoesNotRenewTelemetry() {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let t = TelemetrySnapshot(
            at: .init(4000), speed: .init(value: 5000), speedObservedAt: .init(1000),
            voltage: .init(value: 84000), voltageObservedAt: .init(3500))
        frame.setTelemetry(.init(telemetry: t), now: .init(5000), board: true)
        XCTAssertNil(frame.speed)
        XCTAssertNil(frame.battery)
        XCTAssertNotNil(frame.voltage)
        XCTAssertTrue(frame.fresh(at: now))
        XCTAssertFalse(frame.fresh(at: now.addingTimeInterval(0.51)))
    }

    func testOfflineAndAbsentSamplesDoNotProduceGauges() {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        frame.setTelemetry(.init(), now: .init(5000), board: false)
        XCTAssertEqual(frame.state, .connecting)
        frame.setTelemetry(.init(telemetry: .init(at: .init(1))), now: .init(5000), board: false)
        XCTAssertEqual(frame.state, .delayed)
        XCTAssertNil(frame.margin)
    }

    func testPowerUsesFreshRustCalculatedPackPowerWithoutRawPowerField() {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let telemetry = TelemetrySnapshot(
            at: .init(4500),
            voltage: Voltage(value: 60_000),
            batteryCurrent: BatteryCurrent.currentOut(milliamps: 10_000),
            batteryCurrentObservedAt: .init(4200),
            voltageObservedAt: .init(4000))

        frame.setTelemetry(.init(telemetry: telemetry), now: .init(5000), board: false)

        XCTAssertEqual(frame.watts, 600)
        XCTAssertEqual(
            frame.power, RideUnits.powerText(milliwatts: 600_000, fractionDigits: 2) + " " + RideUnits.powerUnit)
    }

    func testCalculatedPowerRequiresFreshVoltageAndBatteryCurrent() {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let telemetry = TelemetrySnapshot(
            at: .init(4500),
            voltage: Voltage(value: 60_000),
            batteryCurrent: BatteryCurrent.currentOut(milliamps: 10_000),
            batteryCurrentObservedAt: .init(4200),
            voltageObservedAt: .init(1000))

        frame.setTelemetry(.init(telemetry: telemetry), now: .init(5000), board: false)

        XCTAssertNil(frame.watts)
        XCTAssertNil(frame.power)
    }

    func testReportedPowerExpiresAtItsOwnObservationTimeAfterSpeedRefreshes() {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let telemetry = TelemetrySnapshot(
            at: .init(4900),
            speed: Speed(value: 5000),
            speedObservedAt: .init(4900),
            power: Power(value: 600_000),
            powerObservedAt: .init(1000))

        frame.setTelemetry(.init(telemetry: telemetry), now: .init(5000), board: false)

        XCTAssertNotNil(frame.speed)
        XCTAssertNil(frame.watts)
        XCTAssertNil(frame.power)
    }

    func testComplicationObservationComparisonIncludesDurationAndPendingMetrics() {
        let baseline = WatchSnapshot(sent: now, expires: now.addingTimeInterval(2), state: .live)
        var changed = baseline
        changed.duration = "00:12"
        XCTAssertTrue(changed.complicationObservationChanged(comparedTo: baseline))
        XCTAssertFalse(baseline.complicationObservationChanged(comparedTo: baseline))
        XCTAssertTrue(changed.complicationObservationChanged(comparedTo: nil))
    }

    func testRideTimeMakesAStaleComplicationObservationAvailable() {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(2), state: .live)
        frame.duration = "12:34"
        XCTAssertTrue(frame.hasObservedComplicationValue)
    }

    func testComplicationReloadDelayPreservesThePersistedBudget() {
        let lastReload = now.addingTimeInterval(-60)
        XCTAssertEqual(
            WatchSnapshot.complicationReloadDelay(
                lastReload: lastReload, now: now, minimumInterval: 900),
            840)
        XCTAssertEqual(
            WatchSnapshot.complicationReloadDelay(
                lastReload: lastReload, now: lastReload.addingTimeInterval(901), minimumInterval: 900),
            0)
    }

    func testLaterFramesCannotKeepAnOldWarningOnScreen() {
        let warning = WatchSnapshot.Notice(created: now, title: "PWM", body: "High duty", critical: true)
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(2), state: .live)
        XCTAssertTrue(warning.visible(on: frame, at: now))
        frame.state = .disconnected
        XCTAssertFalse(warning.visible(on: frame, at: now))
        frame.state = .live
        frame.sent = now.addingTimeInterval(6)
        frame.expires = now.addingTimeInterval(8)
        XCTAssertFalse(warning.visible(on: frame, at: frame.sent))
    }

    func testPausedRideUsesRustActiveTimeAndDistance() {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(2), state: .live)
        let ride = MobileRideMapSnapshotDto(
            rideID: "ride", state: .paused,
            summary: .init(pointCount: 2, distanceMeters: 1000, durationMilliseconds: 75000),
            liveActivityStatistics: .init(durationMilliseconds: 60000, distanceMillimetres: 1_000_000),
            segmentCount: 1, associatedVehicle: "board")
        frame.setRide(ride)
        XCTAssertFalse(frame.recording)
        XCTAssertEqual(frame.duration, RideUnits.durationText(milliseconds: 60000))
        XCTAssertNotNil(frame.distance)
        XCTAssertNil(frame.average)
    }
}
