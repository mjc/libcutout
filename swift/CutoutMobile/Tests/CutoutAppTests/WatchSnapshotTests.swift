import CutoutMobileFFI
import SwiftUI
import XCTest

@testable import CutoutApp
@testable import CutoutMobile

#if canImport(AppKit)
    import AppKit
#endif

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
            XCTAssertEqual(preview.rideMode, .unavailable)
            XCTAssertFalse(preview.canShowHeadroomDetail)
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
        XCTAssertEqual(frame.wristPowerText, "600 W")
        XCTAssertEqual(frame.power, frame.wristPowerText)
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

    func testWatchExpiryUsesOldestAdditionalAppleFieldClock() {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let telemetry = TelemetrySnapshot(
            at: .init(4900),
            speed: Speed(value: 5000),
            speedObservedAt: .init(4900),
            motorTemperature: Temperature(value: 52_000),
            motorTemperatureObservedAt: .init(3100))

        frame.setTelemetry(.init(telemetry: telemetry), now: .init(5000), board: false)

        XCTAssertEqual(frame.motor, "52°C")
        XCTAssertTrue(frame.fresh(at: now.addingTimeInterval(0.09)))
        XCTAssertFalse(frame.fresh(at: now.addingTimeInterval(0.1)))
    }

    func testComplicationRevisionsSurviveTransmissionAndIncludeChangedReadings() throws {
        let delivery = MobileWatchDeliveryHandle()
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(2), state: .live)
        frame.prepareComplications(using: delivery)
        let baseline = try XCTUnwrap(frame.complication)
        XCTAssertFalse(baseline.publishReadings)
        frame.sent = now.addingTimeInterval(1)
        frame.prepareComplications(using: delivery)
        XCTAssertEqual(frame.complication, baseline)
        let changes: [(inout WatchSnapshot) -> Void] = [
            { $0.duration = "00:12" }, { $0.voltage = "94.8 V" }, { $0.current = "8 A" },
            { $0.power = "872 W" }, { $0.watts = 872 },
        ]
        for change in changes {
            let previous = frame.complication
            change(&frame)
            frame.prepareComplications(using: delivery)
            let plan = try XCTUnwrap(frame.complication)
            XCTAssertNotEqual(plan.observationID, previous?.observationID)
            XCTAssertEqual(plan.lifecycleID, baseline.lifecycleID)
            XCTAssertTrue(plan.publishReadings)
            let decoded = try JSONDecoder().decode(WatchSnapshot.self, from: JSONEncoder().encode(frame))
            XCTAssertEqual(decoded.complication, plan)
        }
        frame.operatingState = .parked
        frame.prepareComplications(using: delivery)
        XCTAssertTrue(frame.isParked)
        XCTAssertNotEqual(frame.complication?.lifecycleID, baseline.lifecycleID)
        frame.state = .disconnected
        frame.prepareComplications(using: delivery)
        XCTAssertNotEqual(frame.complication?.lifecycleID, baseline.lifecycleID)
        XCTAssertEqual(frame.complication?.publishReadings, false)
    }

    func testComplicationReloadDelayPreservesThePersistedBudget() throws {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(2), state: .live)
        frame.duration = "12:34"
        frame.prepareComplications(using: MobileWatchDeliveryHandle())
        let plan = try XCTUnwrap(frame.complication)
        XCTAssertTrue(plan.publishReadings)
        let lastReload = now.addingTimeInterval(-60)
        XCTAssertEqual(plan.reloadDelay(lastReload: lastReload, now: now), 840)
        XCTAssertEqual(plan.reloadDelay(lastReload: lastReload, now: lastReload.addingTimeInterval(901)), 0)
        XCTAssertEqual(plan.reloadDelay(lastReload: now, now: lastReload), 0)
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

        let summaryOnly = MobileRideMapSnapshotDto(
            rideID: "other", state: .active, summary: ride.summary, segmentCount: 1, associatedVehicle: "board")
        frame.setRide(summaryOnly)
        XCTAssertFalse(frame.recording)
        XCTAssertNil(frame.duration)
        XCTAssertNil(frame.distance)
    }

    func testHorizonRideModeSelectsBalanceForEucAndOnewheelAndDriveForBoards() {
        let telemetry = TelemetrySnapshot(at: .init(4900), speed: .init(value: 8000), speedObservedAt: .init(4900))
        for (kind, expected) in [
            (MobileVehicleKindDto.unknown, WatchSnapshot.RideMode.unavailable),
            (.electricUnicycle, .balance),
            (.onewheel, .balance),
            (.eskate, .drive),
            (.scooter, .drive),
            (.ebike, .drive),
            (.emoto, .drive),
        ] {
            var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
            frame.setTelemetry(
                .init(telemetry: telemetry), now: .init(5000), board: kind != .electricUnicycle, vehicleKind: kind)
            XCTAssertEqual(frame.rideMode, expected, "Unexpected ride mode for \(kind)")
        }
    }

    func testDriveKeepsPowerDetailAndOmitsBalanceHeadroomDetail() {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        frame.rideMode = .drive

        XCTAssertTrue(frame.canShowPowerDetail)
        XCTAssertFalse(frame.canShowHeadroomDetail)

        frame.rideMode = .balance
        XCTAssertTrue(frame.canShowHeadroomDetail)
    }

    func testUnavailableRideModeRoundTripsOmitsMarginAndPreservesExplicitFault() throws {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let telemetry = TelemetrySnapshot(
            at: .init(4900),
            speed: .init(value: 6_000),
            speedObservedAt: .init(4900),
            pwmObservedAt: .init(4900),
            pwm: .init(permille: 900),
            batteryLevelReported: .init(value: 74),
            batteryLevelReportedObservedAt: .init(4900)
        )
        frame.setTelemetry(.init(telemetry: telemetry), now: .init(5000), board: true, vehicleKind: .unknown)
        XCTAssertEqual(frame.rideMode, .unavailable)
        XCTAssertNil(frame.margin)
        XCTAssertNil(frame.marginText)
        XCTAssertNil(frame.resolvedHeadroomSeverity)
        XCTAssertFalse(frame.hasComplicationReading(for: .margin))
        XCTAssertTrue(frame.hasComplicationReading(for: .battery))
        XCTAssertTrue(frame.hasComplicationReading(for: .speed))
        XCTAssertNil(frame.activeWarning)

        var driveFrame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        driveFrame.setTelemetry(.init(telemetry: telemetry), now: .init(5000), board: true, vehicleKind: .scooter)
        XCTAssertEqual(driveFrame.rideMode, .drive)
        XCTAssertNil(driveFrame.margin)
        XCTAssertNil(driveFrame.marginText)
        XCTAssertNotNil(driveFrame.duty)
        XCTAssertFalse(driveFrame.hasComplicationReading(for: .margin))

        let decoded = try JSONDecoder().decode(WatchSnapshot.self, from: JSONEncoder().encode(frame))
        XCTAssertEqual(decoded.rideMode, .unavailable)
        XCTAssertEqual(decoded, frame)

        var changedDriveFrame = frame
        changedDriveFrame.rideMode = .drive
        let delivery = MobileWatchDeliveryHandle()
        frame.prepareComplications(using: delivery)
        changedDriveFrame.prepareComplications(using: delivery)
        XCTAssertNotEqual(changedDriveFrame.complication?.observationID, frame.complication?.observationID)

        // Unavailable mode never selects the Balance footpad sky preset.
        var unavailableWithPad = frame
        unavailableWithPad.footpad = .init(
            mode: .contactOnly, leftContact: true, rightContact: true, leftIntensity: nil, rightIntensity: nil)
        XCTAssertEqual(WatchHorizonSkyPreset.resolve(for: unavailableWithPad, dimmed: false), .sunset)

        // Explicit controller faults stay active even when vehicle classification is unavailable.
        var faultFrame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let faultTelemetry = TelemetrySnapshot(at: .init(4900), vescWarning: .mosfetTemperature)
        faultFrame.setTelemetry(.init(telemetry: faultTelemetry), now: .init(5000), board: true, vehicleKind: .unknown)
        XCTAssertEqual(faultFrame.rideMode, .unavailable)
        XCTAssertEqual(faultFrame.activeWarning?.title, "Controller hot")
        XCTAssertEqual(faultFrame.activeWarning?.critical, true)
    }

    func testMetricUnitsUpdateWatchSpeedDistanceAndAverage() {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let telemetry = TelemetrySnapshot(at: .init(4900), speed: .init(value: 10_729), speedObservedAt: .init(4900))
        frame.setTelemetry(
            .init(telemetry: telemetry),
            now: .init(5000),
            board: false,
            vehicleKind: .electricUnicycle,
            useMetricUnits: true)
        XCTAssertEqual(frame.unit, "km/h")
        XCTAssertEqual(frame.speed ?? 0, 38.6, accuracy: 0.2)

        let ride = MobileRideMapSnapshotDto(
            rideID: "metric-ride",
            state: .active,
            summary: .init(
                pointCount: 10,
                distanceMeters: 5000,
                durationMilliseconds: 600_000,
                averageSpeedMillimetresPerSecond: 10_000),
            liveActivityStatistics: .init(durationMilliseconds: 600_000, distanceMillimetres: 5_000_000),
            segmentCount: 1,
            associatedVehicle: "euc")
        frame.setRide(ride, useMetricUnits: true)
        XCTAssertTrue(frame.distance?.hasSuffix(" km") == true)
        XCTAssertTrue(frame.average?.hasSuffix(" km/h") == true)
    }

    func testRefloatFootpadKeepsContactIndependentOfAnalogIntensityAndAvailabilityExplicit() {
        // Analog voltages without contact state keep contacts nil.
        var analogOnly = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let analogTelemetry = TelemetrySnapshot(
            at: .init(4900),
            operatingState: .riding,
            footpad: FootpadTelemetry(
                state: 0, contactState: nil, adc1Milliunits: 2880, adc2Milliunits: nil,
                adc1ScaleMaxMilliunits: 4095),
            footpadAdc1ObservedAt: .init(4900))
        analogOnly.setTelemetry(
            .init(telemetry: analogTelemetry), now: .init(5000), board: true, vehicleKind: .onewheel)
        XCTAssertEqual(analogOnly.footpad?.mode, .analog)
        XCTAssertNil(analogOnly.footpad?.leftContact)
        XCTAssertNil(analogOnly.footpad?.rightContact)
        XCTAssertNotNil(analogOnly.footpad?.leftIntensity)
        XCTAssertNil(analogOnly.footpad?.rightIntensity)

        // Contact-only without ADC voltages keeps intensities nil.
        var contactOnly = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let contactTelemetry = TelemetrySnapshot(
            at: .init(4900),
            operatingState: .riding,
            footpad: FootpadTelemetry(state: 1, contactState: .left, adc1Milliunits: nil, adc2Milliunits: nil),
            footpadContactObservedAt: .init(4900))
        contactOnly.setTelemetry(
            .init(telemetry: contactTelemetry), now: .init(5000), board: true, vehicleKind: .onewheel)
        XCTAssertEqual(contactOnly.footpad?.mode, .contactOnly)
        XCTAssertEqual(contactOnly.footpad?.leftContact, true)
        XCTAssertEqual(contactOnly.footpad?.rightContact, false)
        XCTAssertNil(contactOnly.footpad?.leftIntensity)
        XCTAssertNil(contactOnly.footpad?.rightIntensity)

        // Each channel expires independently; a stale right ADC cannot erase fresh left glow.
        var independentlyStale = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let independentTelemetry = TelemetrySnapshot(
            at: .init(10_000),
            operatingState: .riding,
            footpad: FootpadTelemetry(
                state: 3, contactState: .both, adc1Milliunits: 2880, adc2Milliunits: 1680,
                adc1ScaleMaxMilliunits: 4095, adc2ScaleMaxMilliunits: 4095),
            footpadContactObservedAt: .init(9_900),
            footpadAdc1ObservedAt: .init(9_900),
            footpadAdc2ObservedAt: .init(0))
        independentlyStale.setTelemetry(
            .init(telemetry: independentTelemetry), now: .init(10_000), board: true, vehicleKind: .onewheel)
        XCTAssertEqual(independentlyStale.footpad?.mode, .analog)
        XCTAssertEqual(independentlyStale.footpad?.leftContact, true)
        XCTAssertEqual(independentlyStale.footpad?.rightContact, true)
        XCTAssertGreaterThan(independentlyStale.footpad?.leftIntensity ?? 0, 0)
        XCTAssertNil(independentlyStale.footpad?.rightIntensity)

        // Pad-capable board without footpad telemetry is explicitly unavailable.
        var missingPad = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        missingPad.setTelemetry(
            .init(telemetry: TelemetrySnapshot(at: .init(4900))),
            now: .init(5000),
            board: true,
            vehicleKind: .onewheel)
        XCTAssertEqual(missingPad.footpad?.mode, .unavailable)
        XCTAssertNil(missingPad.footpad?.leftContact)
        XCTAssertNil(missingPad.footpad?.rightContact)

        // Non-pad vehicles hide footpads.
        var euc = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        euc.setTelemetry(
            .init(telemetry: TelemetrySnapshot(at: .init(4900))),
            now: .init(5000),
            board: false,
            vehicleKind: .electricUnicycle)
        XCTAssertNil(euc.footpad)

        var dropout = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let livePad = TelemetrySnapshot(
            at: .init(4900),
            operatingState: .riding,
            footpad: FootpadTelemetry(state: 3, contactState: .both, adc1Milliunits: nil, adc2Milliunits: nil),
            footpadContactObservedAt: .init(4900))
        dropout.setTelemetry(
            .init(telemetry: livePad), now: .init(5000), board: true, vehicleKind: .onewheel)
        XCTAssertNotNil(dropout.footpad)

        dropout.setTelemetry(
            .init(telemetry: livePad),
            now: .init(5100),
            board: true,
            vehicleKind: .onewheel,
            isDemoTelemetryLost: true)
        XCTAssertEqual(dropout.state, .delayed)
        XCTAssertNil(dropout.footpad)
        XCTAssertFalse(dropout.isBalancing)
    }

    func testReusedSnapshotClearsTelemetryAndWarningsOnDropoutAndConnecting() {
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let telemetry = TelemetrySnapshot(
            at: .init(4900),
            speed: .init(value: 8_000),
            speedObservedAt: .init(4900),
            operatingState: .riding,
            vescWarning: .mosfetTemperature,
            voltage: .init(value: 84_000),
            batteryCurrent: .currentOut(milliamps: 10_000),
            batteryCurrentObservedAt: .init(4900),
            voltageObservedAt: .init(4900),
            pwmObservedAt: .init(4900),
            controllerTemperature: .init(value: 43_000),
            controllerTemperatureObservedAt: .init(4900),
            motorTemperature: .init(value: 54_000),
            motorTemperatureObservedAt: .init(4900),
            pwm: .init(permille: 920),
            batteryLevelReported: .init(value: 64),
            batteryLevelReportedObservedAt: .init(4900)
        )
        frame.setTelemetry(.init(telemetry: telemetry), now: .init(5000), board: true, vehicleKind: .onewheel)
        XCTAssertEqual(frame.state, .live)
        XCTAssertNotNil(frame.speed)
        XCTAssertNotNil(frame.warningTitle)
        XCTAssertTrue(frame.warningCritical)

        frame.setTelemetry(
            .init(telemetry: telemetry),
            now: .init(5100),
            board: true,
            vehicleKind: .onewheel,
            isDemoTelemetryLost: true
        )
        XCTAssertEqual(frame.state, .delayed)
        XCTAssertNil(frame.operatingState)
        XCTAssertFalse(frame.isParked)
        XCTAssertNil(frame.isMovingState)
        XCTAssertNil(frame.speed)
        XCTAssertNil(frame.speedText)
        XCTAssertEqual(frame.unit, "")
        XCTAssertNil(frame.battery)
        XCTAssertNil(frame.voltage)
        XCTAssertNil(frame.current)
        XCTAssertNil(frame.power)
        XCTAssertNil(frame.watts)
        XCTAssertNil(frame.motor)
        XCTAssertNil(frame.controller)
        XCTAssertNil(frame.margin)
        XCTAssertNil(frame.marginText)
        XCTAssertNil(frame.duty)
        XCTAssertNil(frame.footpad)
        XCTAssertFalse(frame.isBalancing)
        XCTAssertNil(frame.warningTitle)
        XCTAssertFalse(frame.warningCritical)
        XCTAssertNil(frame.resolvedHeadroomSeverity)
        XCTAssertNil(frame.showsWarningRing)

        frame.setTelemetry(.init(telemetry: telemetry), now: .init(5000), board: true, vehicleKind: .onewheel)
        XCTAssertEqual(frame.state, .live)
        XCTAssertNotNil(frame.speed)
        frame.setTelemetry(.init(), now: .init(5100), board: true, vehicleKind: .onewheel)
        XCTAssertEqual(frame.state, .connecting)
        XCTAssertNil(frame.speed)
        XCTAssertNil(frame.battery)
        XCTAssertNil(frame.warningTitle)
        XCTAssertNil(frame.operatingState)
    }

    func testRefloatFootpadKeepsValidZeroDistinctFromUntrustedADC() {
        var validZero = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let zeroTelemetry = TelemetrySnapshot(
            at: .init(4900),
            operatingState: .riding,
            footpad: FootpadTelemetry(
                state: 0,
                contactState: FootpadContactState.none,
                adc1Milliunits: 0,
                adc2Milliunits: nil,
                adc1ScaleMaxMilliunits: 4095),
            footpadContactObservedAt: .init(4900),
            footpadAdc1ObservedAt: .init(4900))
        validZero.setTelemetry(
            .init(telemetry: zeroTelemetry), now: .init(5000), board: true, vehicleKind: .onewheel)
        XCTAssertEqual(validZero.footpad?.mode, .analog)
        XCTAssertEqual(validZero.footpad?.leftIntensity, 0)
        XCTAssertNil(validZero.footpad?.rightIntensity)

        var untrusted = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let untrustedTelemetry = TelemetrySnapshot(
            at: .init(4900),
            operatingState: .riding,
            footpad: FootpadTelemetry(
                state: 3,
                contactState: .both,
                adc1Milliunits: 2048,
                adc2Milliunits: 0,
                adc1ScaleMaxMilliunits: 0,
                adc2ScaleMaxMilliunits: nil),
            footpadContactObservedAt: .init(4900),
            footpadAdc1ObservedAt: .init(4900),
            footpadAdc2ObservedAt: .init(4900))
        untrusted.setTelemetry(
            .init(telemetry: untrustedTelemetry), now: .init(5000), board: true, vehicleKind: .onewheel)
        XCTAssertEqual(untrusted.footpad?.mode, .contactOnly)
        XCTAssertEqual(untrusted.footpad?.leftContact, true)
        XCTAssertEqual(untrusted.footpad?.rightContact, true)
        XCTAssertNil(untrusted.footpad?.leftIntensity)
        XCTAssertNil(untrusted.footpad?.rightIntensity)
    }

    func testStandardSkateboardAfterRefloatClearsContactsSwitchStopAndFootpadExpiry() {
        let telemetry = TelemetrySnapshot(
            at: .init(10_000), speed: .init(value: 3000), speedObservedAt: .init(10_000),
            operatingState: .riding, vescStopReason: .switchFull,
            footpad: FootpadTelemetry(
                state: 3, contactState: .both, adc1Milliunits: 2880, adc2Milliunits: nil, adc1ScaleMaxMilliunits: 4095),
            footpadContactObservedAt: .init(9000), footpadAdc1ObservedAt: .init(8500))
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        frame.setTelemetry(
            .init(telemetry: telemetry), now: .init(10_000),
            board: true, vehicleKind: .onewheel, displayKind: .balanceVesc)
        XCTAssertNotNil(frame.footpad)
        XCTAssertEqual(frame.activeWarning?.title, "Footpad off")
        let earlierExpiry = frame.expires

        let skateboard = TelemetrySnapshot(
            at: .init(10_000), speed: .init(value: 3000), speedObservedAt: .init(10_000),
            operatingState: .riding)
        frame.setTelemetry(
            .init(telemetry: skateboard), now: .init(10_000),
            board: true, vehicleKind: .eskate, displayKind: .standardVesc)
        XCTAssertNil(frame.footpad)
        XCTAssertNil(frame.activeWarning)
        XCTAssertGreaterThan(frame.expires, earlierExpiry)
    }

    func testWatchExpiryIncludesFootpadFreshnessWithOperatingProjection() {
        let operatingProjection = mobileProjectHorizonOperatingState(
            input: MobileHorizonOperatingInputDto(
                condition: .live,
                vehicleKind: .onewheel,
                operatingState: .riding,
                chargeMode: nil,
                speedMmPerS: 0,
                powerMilliwatts: 0,
                batteryPercent: 72,
                isRefloatPackage: true,
                footpadActive: true
            )
        )
        let telemetry = TelemetrySnapshot(
            at: .init(10_000),
            operatingState: .riding,
            footpad: FootpadTelemetry(
                state: 3,
                contactState: .both,
                adc1Milliunits: 2880,
                adc2Milliunits: 1680,
                adc1ScaleMaxMilliunits: 4095,
                adc2ScaleMaxMilliunits: 4095),
            footpadContactObservedAt: .init(9000),
            footpadAdc1ObservedAt: .init(9500),
            footpadAdc2ObservedAt: .init(8500))

        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        frame.setTelemetry(
            .init(telemetry: telemetry),
            now: .init(10_000),
            board: true,
            vehicleKind: .onewheel,
            operatingProjection: operatingProjection,
            displayKind: .balanceVesc)

        let remainingMilliseconds = RideTelemetryFreshnessPolicy.staleAfter.rawValue - 1_500
        XCTAssertEqual(
            frame.expires.timeIntervalSince(frame.sent),
            Double(remainingMilliseconds) / 1000,
            accuracy: 0.001)
        XCTAssertEqual(frame.footpad?.leftContact, true)
        XCTAssertGreaterThan(frame.footpad?.leftIntensity ?? 0, 0)
        XCTAssertGreaterThan(frame.footpad?.rightIntensity ?? 0, 0)
    }

    func testFootpadAccessibilityReportsContactAndIndependentChannelAvailability() {
        XCTAssertTrue(RideHorizonFootpadAccessibility.isContactUnavailable(.unavailable))
        XCTAssertFalse(RideHorizonFootpadAccessibility.isContactUnavailable(.bothActive))
        XCTAssertEqual(
            RideHorizonFootpadAccessibility.value(
                contactSummary: .leftOnly,
                leftChannelAvailable: true,
                rightChannelAvailable: false),
            "left / adc1, available, right / adc2, unavailable, left pressed")
        XCTAssertEqual(
            RideHorizonFootpadAccessibility.value(
                contactSummary: .unavailable,
                leftChannelAvailable: false,
                rightChannelAvailable: true),
            "left / adc1, unavailable, right / adc2, available, unavailable")
    }

    func testEngagementAndParkedAreNeverSynthesizedFromZeroSpeedOrPressure() {
        // Zero speed + active pads without explicit Running/Parked must NOT mark balancing or parked.
        var standingWithPads = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let standingTelemetry = TelemetrySnapshot(
            at: .init(4900),
            speed: .init(value: 0),
            speedObservedAt: .init(4900),
            operatingState: .standing,
            footpad: FootpadTelemetry(state: 3, contactState: .both, adc1Milliunits: 3000, adc2Milliunits: 3000))
        standingWithPads.setTelemetry(
            .init(telemetry: standingTelemetry), now: .init(5000), board: true, vehicleKind: .onewheel)
        XCTAssertFalse(standingWithPads.isBalancing)
        XCTAssertFalse(standingWithPads.isParked)

        // Explicit Refloat Running at 0 speed is balancing without flowing road spark.
        var balancingZero = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let balancingTelemetry = TelemetrySnapshot(
            at: .init(4900),
            speed: .init(value: 0),
            speedObservedAt: .init(4900),
            operatingState: .riding,
            footpad: FootpadTelemetry(state: 3, contactState: .both, adc1Milliunits: 2880, adc2Milliunits: 1670))
        balancingZero.setTelemetry(
            .init(telemetry: balancingTelemetry), now: .init(5000), board: true, vehicleKind: .onewheel)
        XCTAssertTrue(balancingZero.isBalancing)
        XCTAssertFalse(balancingZero.isParked)
        XCTAssertFalse(balancingZero.isTrailFlowing)

        // Explicit Refloat Ready/Parked sets isParked without balancing.
        var parked = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let parkedTelemetry = TelemetrySnapshot(
            at: .init(4900),
            speed: .init(value: 0),
            speedObservedAt: .init(4900),
            operatingState: .parked,
            footpad: FootpadTelemetry(
                state: 0, contactState: FootpadContactState.none, adc1Milliunits: 0, adc2Milliunits: 0))
        parked.setTelemetry(.init(telemetry: parkedTelemetry), now: .init(5000), board: true, vehicleKind: .onewheel)
        XCTAssertTrue(parked.isParked)
        XCTAssertFalse(parked.isBalancing)
        XCTAssertFalse(parked.isTrailFlowing)
    }

    func testChargingAndWarningsAndLegacyDecodingDefaults() throws {
        var charging = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let chargeTelemetry = TelemetrySnapshot(
            at: .init(4900),
            operatingState: .charging,
            batteryLevelReported: .init(value: 68),
            batteryLevelReportedObservedAt: .init(4900))
        charging.setTelemetry(.init(telemetry: chargeTelemetry), now: .init(5000), board: true, vehicleKind: .onewheel)
        XCTAssertEqual(charging.state, .charging)
        XCTAssertNil(charging.footpad)
        XCTAssertTrue(charging.isTrailFlowing)

        var fullCharge = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let fullTelemetry = TelemetrySnapshot(
            at: .init(4900),
            operatingState: .charging,
            batteryLevelReported: .init(value: 100),
            batteryLevelReportedObservedAt: .init(4900))
        fullCharge.setTelemetry(
            .init(telemetry: fullTelemetry), now: .init(5000), board: false, vehicleKind: .electricUnicycle)
        XCTAssertFalse(fullCharge.isTrailFlowing)

        var warningFrame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let hotTelemetry = TelemetrySnapshot(at: .init(4900), vescWarning: .mosfetTemperature)
        warningFrame.setTelemetry(.init(telemetry: hotTelemetry), now: .init(5000), board: true, vehicleKind: .eskate)
        XCTAssertEqual(warningFrame.activeWarning?.title, "Controller hot")
        XCTAssertEqual(warningFrame.activeWarning?.critical, true)

        // Legacy payload missing newly added Horizon properties or carrying removed compatibility keys still decodes cleanly.
        let legacyJson =
            #"{"sent":100,"expires":102,"state":"live","speed":24,"unit":"mph","battery":76,"margin":38,"marginName":"PWM","recording":true,"alarmLimit":70,"alarmsEnabled":false,"authorized":false,"criticalHeadroomPercent":10,"warningEvaluated":true}"#
        let decoded = try JSONDecoder().decode(WatchSnapshot.self, from: Data(legacyJson.utf8))
        XCTAssertEqual(decoded.rideMode, .balance)
        XCTAssertNil(decoded.footpad)
        XCTAssertFalse(decoded.isBalancing)
        XCTAssertFalse(decoded.warningCritical)
        XCTAssertNil(decoded.resolvedHeadroomSeverity)
        XCTAssertEqual(decoded.headroomSeverity(), .healthy)
        XCTAssertNil(decoded.activeWarning)
    }

    @MainActor
    func testHorizonArtworkResolvesAllPresetsAndRendersBackdrops() throws {
        var rideFrame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .live)
        rideFrame.rideMode = .balance
        XCTAssertEqual(WatchHorizonSkyPreset.resolve(for: rideFrame, dimmed: false), .sunset)
        XCTAssertEqual(WatchHorizonSkyPreset.resolve(for: rideFrame, dimmed: true), .night)

        var balanceFrame = rideFrame
        balanceFrame.footpad = .init(
            mode: .analog, leftContact: true, rightContact: true, leftIntensity: 0.87, rightIntensity: 0.51)
        balanceFrame.isBalancing = true
        XCTAssertEqual(WatchHorizonSkyPreset.resolve(for: balanceFrame, dimmed: false), .dawn)

        var parkedFrame = balanceFrame
        parkedFrame.operatingState = .parked
        parkedFrame.isBalancing = false
        XCTAssertEqual(WatchHorizonSkyPreset.resolve(for: parkedFrame, dimmed: false), .amber)

        var driveFrame = rideFrame
        driveFrame.rideMode = .drive
        XCTAssertEqual(WatchHorizonSkyPreset.resolve(for: driveFrame, dimmed: false), .alpine)

        var chargeFrame = rideFrame
        chargeFrame.state = .charging
        chargeFrame.battery = 68
        XCTAssertEqual(WatchHorizonSkyPreset.resolve(for: chargeFrame, dimmed: false), .dusk)

        #if canImport(AppKit)
            let renderDir = ProcessInfo.processInfo.environment["CUTOUT_WATCH_RENDER_DIR"]
            func render<V: View>(_ view: V, size: CGSize, name: String) throws {
                let renderer = ImageRenderer(content: view.frame(width: size.width, height: size.height))
                renderer.scale = 2
                let cgImage = try XCTUnwrap(renderer.cgImage, "Failed to render \(name)")
                XCTAssertEqual(cgImage.width, Int(size.width * 2))
                XCTAssertEqual(cgImage.height, Int(size.height * 2))
                if let renderDir, !renderDir.isEmpty {
                    let url = URL(fileURLWithPath: renderDir).appendingPathComponent("\(name).png")
                    try FileManager.default.createDirectory(
                        at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                    let rep = NSBitmapImageRep(cgImage: cgImage)
                    let png = try XCTUnwrap(rep.representation(using: .png, properties: [:]))
                    try png.write(to: url)
                }
            }

            let watchSize = WatchHorizonGeometry.referenceSize
            try render(
                WatchHorizonMountainView(
                    preset: .sunset, sunRadius: 17, litAmount: 1, trailColorOverride: nil,
                    isFlowing: false, isNightMode: false, isOffline: false, footpad: nil, reduceMotion: true),
                size: watchSize, name: "native-ride-bg")
            try render(
                WatchHorizonMountainView(
                    preset: .dawn, sunRadius: 17, litAmount: 1, trailColorOverride: nil,
                    isFlowing: false, isNightMode: false, isOffline: false,
                    footpad: balanceFrame.footpad, reduceMotion: true),
                size: watchSize, name: "native-balance-bg")
            try render(
                WatchHorizonMountainView(
                    preset: .dusk, sunRadius: 17, litAmount: 0.68, trailColorOverride: WatchHorizonPalette.green,
                    isFlowing: false, isNightMode: false, isOffline: false, footpad: nil, reduceMotion: true),
                size: watchSize, name: "native-charge-bg")
            try render(
                WatchHorizonMountainView(
                    preset: .night, sunRadius: 17, litAmount: 1, trailColorOverride: nil,
                    isFlowing: false, isNightMode: true, isOffline: false, footpad: nil, reduceMotion: true),
                size: watchSize, name: "native-night-bg")
            try render(
                WatchHorizonMountainView(
                    preset: .alpine, sunRadius: 17, litAmount: 1, trailColorOverride: nil,
                    isFlowing: false, isNightMode: false, isOffline: false, footpad: nil, reduceMotion: true),
                size: watchSize, name: "native-drive-bg")
            try render(
                WatchHorizonMountainView(
                    preset: .amber, sunRadius: 26, litAmount: 1, trailColorOverride: nil,
                    isFlowing: false, isNightMode: false, isOffline: false,
                    footpad: .init(
                        mode: .analog, leftContact: false, rightContact: false, leftIntensity: 0, rightIntensity: 0),
                    reduceMotion: true),
                size: watchSize, name: "native-parked-bg")
            try render(
                WatchHorizonMountainView(
                    preset: .sunset, sunRadius: 17, litAmount: 0, trailColorOverride: nil,
                    isFlowing: false, isNightMode: false, isOffline: true, footpad: nil, reduceMotion: true),
                size: watchSize, name: "native-offline-bg")
            try render(
                WatchHorizonValleyCardBackdrop(quiet: false, night: false),
                size: CGSize(width: 188, height: 98), name: "native-rect-bg")
            try render(
                WatchHorizonValleyCardBackdrop(quiet: false, night: true),
                size: CGSize(width: 188, height: 98), name: "native-smartstack-bg")
            try render(
                WatchHorizonCircularBackdrop(showScenery: true, progress: 0.76, accent: WatchHorizonPalette.green),
                size: CGSize(width: 58, height: 58), name: "native-circular-bg")
            // Apple Watch SE 40mm proportions (162×197 pt screen, 41×41 circular, 148×68 rectangular)
            try render(
                WatchHorizonMountainView(
                    preset: .sunset, sunRadius: 17, litAmount: 1, trailColorOverride: nil,
                    isFlowing: true, isNightMode: false, isOffline: false,
                    footpad: balanceFrame.footpad, reduceMotion: true),
                size: CGSize(width: 162, height: 197), name: "native-se40-bg")
            try render(
                WatchHorizonValleyCardBackdrop(quiet: false, night: false),
                size: CGSize(width: 148, height: 68), name: "native-se40-rect-bg")
            try render(
                WatchHorizonCircularBackdrop(showScenery: true, progress: 0.76, accent: WatchHorizonPalette.green),
                size: CGSize(width: 41, height: 41), name: "native-se40-circular-bg")
        #endif
    }

    func testRefloatOperatingLifecycleHeadroomThresholdsAndComplications() throws {
        let tracker = MobileHorizonOperatingTrackerHandle()
        func project(
            operatingState: RideOperatingState,
            chargeMode: ChargeMode? = nil,
            speedMmPerS: UInt32? = nil,
            batteryPercent: UInt8? = 72,
            footpadActive: Bool = false
        ) -> MobileHorizonOperatingProjectionDto {
            tracker.update(
                input: MobileHorizonOperatingInputDto(
                    condition: .live,
                    vehicleKind: .onewheel,
                    operatingState: operatingState,
                    chargeMode: chargeMode,
                    speedMmPerS: speedMmPerS,
                    powerMilliwatts: 0,
                    batteryPercent: batteryPercent,
                    isRefloatPackage: true,
                    footpadActive: footpadActive
                )
            )
        }

        // Refloat initial .parked before first engagement projects as Ready, NOT Parked.
        let readyProj = project(operatingState: .parked)
        var readyFrame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        readyFrame.setTelemetry(
            .init(
                telemetry: TelemetrySnapshot(
                    at: .init(4900), speed: .init(value: 0), speedObservedAt: .init(4900),
                    operatingState: .parked,
                    footpad: FootpadTelemetry(
                        state: 0, contactState: FootpadContactState.none, adc1Milliunits: 0, adc2Milliunits: 0))
            ),
            now: .init(5000),
            board: true,
            vehicleKind: .onewheel,
            operatingProjection: readyProj,
            displayKind: .balanceVesc
        )
        XCTAssertEqual(readyFrame.state, .live)
        XCTAssertFalse(readyFrame.isParked)
        XCTAssertFalse(readyFrame.isBalancing)

        // Engaging stationary at 0 speed is Balancing without flowing trail.
        let balanceProj = project(operatingState: .riding, speedMmPerS: 0, footpadActive: true)
        var balanceFrame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        balanceFrame.setTelemetry(
            .init(
                telemetry: TelemetrySnapshot(
                    at: .init(4900), speed: .init(value: 0), speedObservedAt: .init(4900),
                    operatingState: .riding,
                    footpad: FootpadTelemetry(state: 3, contactState: .both, adc1Milliunits: 2800, adc2Milliunits: 2600)
                )
            ),
            now: .init(5000),
            board: true,
            vehicleKind: .onewheel,
            operatingProjection: balanceProj,
            displayKind: .balanceVesc
        )
        XCTAssertTrue(balanceFrame.isBalancing)
        XCTAssertFalse(balanceFrame.isParked)
        XCTAssertFalse(balanceFrame.isTrailFlowing)

        // Moving Refloat board clears Balancing and animates trail even in reverse.
        let movingProj = project(operatingState: .riding, speedMmPerS: 2000, footpadActive: true)
        var movingFrame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        movingFrame.setTelemetry(
            .init(
                telemetry: TelemetrySnapshot(
                    at: .init(4900), speed: .init(value: -2000), speedObservedAt: .init(4900),
                    operatingState: .riding,
                    footpad: FootpadTelemetry(state: 3, contactState: .both, adc1Milliunits: 2800, adc2Milliunits: 2600)
                )
            ),
            now: .init(5000),
            board: true,
            vehicleKind: .onewheel,
            operatingProjection: movingProj,
            displayKind: .balanceVesc
        )
        XCTAssertFalse(movingFrame.isBalancing)
        XCTAssertFalse(movingFrame.isParked)
        XCTAssertTrue(movingFrame.isTrailFlowing)

        // Disengaging after riding transitions Refloat .parked -> Parked.
        let parkedProj = project(operatingState: .parked, speedMmPerS: 0, footpadActive: false)
        var parkedFrame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        parkedFrame.setTelemetry(
            .init(
                telemetry: TelemetrySnapshot(
                    at: .init(4900), speed: .init(value: 0), speedObservedAt: .init(4900),
                    operatingState: .parked,
                    vescStopReason: .switchFull,
                    footpad: FootpadTelemetry(
                        state: 0, contactState: FootpadContactState.none, adc1Milliunits: 0, adc2Milliunits: 0))
            ),
            now: .init(5000),
            board: true,
            vehicleKind: .onewheel,
            operatingProjection: parkedProj,
            displayKind: .balanceVesc
        )
        XCTAssertTrue(parkedFrame.isParked)
        XCTAssertFalse(parkedFrame.isBalancing)
        XCTAssertNil(parkedFrame.activeWarning)

        // Parked + moving switchFull triggers Footpad off via Rust helper.
        var movingStopFrame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        movingStopFrame.setTelemetry(
            .init(
                telemetry: TelemetrySnapshot(
                    at: .init(4900), speed: .init(value: 3000), speedObservedAt: .init(4900),
                    operatingState: .parked,
                    vescStopReason: .switchFull)
            ),
            now: .init(5000),
            board: true,
            vehicleKind: .onewheel,
            displayKind: .balanceVesc
        )
        XCTAssertEqual(movingStopFrame.activeWarning?.title, "Footpad off")

        // ChargeMode.charging promotes to .charging even with non-.charging operatingState.
        var chargeModeFrame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        chargeModeFrame.setTelemetry(
            .init(
                telemetry: TelemetrySnapshot(
                    at: .init(4900), speed: .init(value: 0), speedObservedAt: .init(4900),
                    operatingState: .standing,
                    batteryLevelReported: .init(value: 68),
                    batteryLevelReportedObservedAt: .init(4900),
                    chargeMode: .charging)
            ),
            now: .init(5000),
            board: true,
            vehicleKind: .onewheel
        )
        XCTAssertEqual(chargeModeFrame.state, .charging)
        XCTAssertTrue(chargeModeFrame.hasComplicationReading(for: .battery))
        XCTAssertTrue(chargeModeFrame.hasComplicationReading(for: .speed))
        XCTAssertFalse(chargeModeFrame.hasComplicationReading(for: .margin))

        // Evaluated headroom thresholds and Rust display strings drive Watch severity, ring, and labels.
        var evaluatedHealthy = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        evaluatedHealthy.setTelemetry(
            .init(
                telemetry: TelemetrySnapshot(
                    at: .init(4900),
                    speed: .init(value: 5_000),
                    speedObservedAt: .init(4900),
                    pwmObservedAt: .init(4900), pwm: .init(permille: 750))  // 25% headroom
            ),
            now: .init(5000),
            board: true,
            vehicleKind: .onewheel,
            alarmThresholdPermille: 100,  // 10% critical visual preference
            legacyAlarmLimitPercent: 70
        )
        XCTAssertNil(evaluatedHealthy.activeWarning)
        XCTAssertEqual(evaluatedHealthy.resolvedHeadroomSeverity, .healthy)
        XCTAssertEqual(evaluatedHealthy.headroomSeverity(), .healthy)
        XCTAssertEqual(evaluatedHealthy.showsWarningRing, false)
        XCTAssertEqual(
            evaluatedHealthy.speedText,
            rideSpeedDisplayForUnits(millimetresPerSecond: 5_000, useMetricUnits: false).text)
        XCTAssertEqual(evaluatedHealthy.marginText, ridePermillePercentLabel(permille: 250).text + "%")

        var evaluatedCaution = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        evaluatedCaution.setTelemetry(
            .init(
                telemetry: TelemetrySnapshot(
                    at: .init(4900),
                    pwmObservedAt: .init(4900), pwm: .init(permille: 750))  // 25% headroom
            ),
            now: .init(5000),
            board: true,
            vehicleKind: .onewheel,
            alarmThresholdPermille: 200  // 20% crit / 32% caution
        )
        XCTAssertEqual(evaluatedCaution.activeWarning?.title, "Duty caution")
        XCTAssertEqual(evaluatedCaution.activeWarning?.critical, false)
        XCTAssertEqual(evaluatedCaution.resolvedHeadroomSeverity, .caution)
        XCTAssertEqual(evaluatedCaution.headroomSeverity(), .caution)
        XCTAssertEqual(evaluatedCaution.showsWarningRing, false)

        var legacyLimitCaution = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        legacyLimitCaution.setTelemetry(
            .init(
                telemetry: TelemetrySnapshot(
                    at: .init(4900),
                    pwmObservedAt: .init(4900), pwm: .init(permille: 750))  // 25% headroom
            ),
            now: .init(5000),
            board: true,
            vehicleKind: .onewheel,
            legacyAlarmLimitPercent: 70  // 30% duty headroom limit -> 25% is alarm in legacy policy
        )
        XCTAssertEqual(legacyLimitCaution.activeWarning?.title, "Duty low")
        XCTAssertEqual(legacyLimitCaution.activeWarning?.critical, true)
        XCTAssertEqual(legacyLimitCaution.resolvedHeadroomSeverity, .critical)
        XCTAssertEqual(legacyLimitCaution.headroomSeverity(), .critical)
        XCTAssertEqual(legacyLimitCaution.showsWarningRing, true)

        // Canonical snapshot preserves explicit typed severity, display strings, and ring state across Codable.
        let canonical = WatchSnapshot(
            sent: now,
            expires: now.addingTimeInterval(30),
            state: .live,
            speed: 18.0,
            speedText: "18.0",
            margin: 22.0,
            marginText: "22%",
            alarmLimitText: "80%",
            warningTitle: "Duty caution",
            warningCritical: false,
            resolvedHeadroomSeverity: .caution,
            showsWarningRing: true
        )
        let roundTripped = try JSONDecoder().decode(WatchSnapshot.self, from: JSONEncoder().encode(canonical))
        XCTAssertEqual(roundTripped, canonical)
        XCTAssertEqual(roundTripped.activeWarning?.title, "Duty caution")
        XCTAssertEqual(roundTripped.activeWarning?.critical, false)
        XCTAssertEqual(roundTripped.headroomSeverity(), .caution)
        XCTAssertEqual(roundTripped.showsWarningRing, true)
        XCTAssertEqual(roundTripped.speedText, "18.0")
        XCTAssertEqual(roundTripped.marginText, "22%")
        XCTAssertEqual(roundTripped.alarmLimitText, "80%")
    }
}
