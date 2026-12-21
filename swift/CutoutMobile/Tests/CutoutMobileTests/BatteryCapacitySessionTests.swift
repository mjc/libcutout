import CutoutMobileFFI
import Foundation
import XCTest

@testable import CutoutMobile

final class BatteryCapacitySessionTests: XCTestCase {
    func testVerifiedAeroCapacityCrossesRustSessionIntoSwiftTelemetryAndEfficiency() throws {
        let (state, token, telemetry) = try liveTelemetry(modelID: 43)

        XCTAssertEqual(telemetry.packCapacityWh, 1_110)
        XCTAssertEqual(telemetry.speed?.value, 0)
        // `live_aero_frame()` is a smart-BMS cell-voltage page; pack current and power
        // arrive on metadata pages (selectors 0/4) rather than offset-16 phase current.
        XCTAssertNil(telemetry.power)

        // Exercise the same Rust-owned efficiency projection consumed by the ride app.
        // Feed its actual zero-speed, zero-power measurements and attempt-resolved capacity.
        let tracker = MobileRideEfficiencyTrackerHandle()
        for timestampMs: UInt64 in [100, 5_100] {
            observeSample(
                on: tracker,
                timestampMs: timestampMs,
                powerMw: Int64(telemetry.power?.value ?? 0),
                speedMmPerS: UInt32(telemetry.speed?.value ?? 0),
                batteryPercent: telemetry.batteryLevelEstimated?.value,
                packCapacityWh: telemetry.packCapacityWh,
                batteryObservedAtMs: telemetry.batteryLevelEstimatedObservedAt?.rawValue
            )
        }
        XCTAssertEqual(tracker.projection(nowMs: 5_100, isStale: false).status, .unavailable)
        XCTAssertNotNil(state.connectionTelemetrySnapshot(token: token))
    }

    func testShermanModelIDsRemainCapacityUnknownWhileGenerationIsAmbiguous() throws {
        for modelID in [0, 1] {
            let (_, _, telemetry) = try liveTelemetry(modelID: UInt16(modelID))
            XCTAssertNil(telemetry.packCapacityWh, "Sherman ID \(modelID) is not generation-resolved")
        }
    }

    func testUnknownModelDoesNotReceiveAStockPackCapacity() throws {
        let (_, _, telemetry) = try liveTelemetry(modelID: 41)
        XCTAssertNil(telemetry.packCapacityWh)
    }

    func testReplacingConnectionAttemptRetiresPriorBatteryCapacity() throws {
        let (state, token, telemetry) = try liveTelemetry(modelID: 43)
        XCTAssertEqual(telemetry.packCapacityWh, 1_110)

        _ = state.beginConnectionAttempt(platformIdentifier: "replacement", nowMs: 200)
        XCTAssertNil(state.connectionTelemetrySnapshot(token: token))
    }

    func testReverseSignedVescSpeedFeedsPositiveDistanceAndRange() {
        XCTAssertEqual(RideCockpitTelemetryFormatter.unsignedSpeedMagnitude(from: -10_000), 10_000)
        XCTAssertEqual(
            RideCockpitTelemetryFormatter.unsignedSpeedMagnitude(from: .min),
            2_147_483_648,
            "The signed minimum must convert without overflow"
        )

        let tracker = MobileRideEfficiencyTrackerHandle()
        let speed = RideCockpitTelemetryFormatter.unsignedSpeedMagnitude(from: -10_000)
        for second in 0...30 {
            observeSample(
                on: tracker,
                timestampMs: UInt64(second * 1_000), powerMw: 720_000,
                speedMmPerS: speed, batteryPercent: 50, packCapacityWh: 900,
                batteryObservedAtMs: UInt64(second * 1_000)
            )
        }
        let projection = tracker.projection(nowMs: 30_000, isStale: false)
        XCTAssertEqual(projection.status, .ready)
        XCTAssertNotNil(projection.whPerKmTenths)
        XCTAssertGreaterThan(projection.estimatedRangeMeters ?? 0, 0)
    }

    func testRangeNeedsCapacityWhileEfficiencyRemainsAvailable() {
        let tracker = MobileRideEfficiencyTrackerHandle()
        recordSteadyRide(on: tracker, capacityWh: nil)

        let projection = tracker.projection(nowMs: 30_000, isStale: false)
        XCTAssertEqual(projection.status, .ready)
        XCTAssertNotNil(projection.whPerKmTenths)
        XCTAssertNil(projection.estimatedRangeMeters)
    }

    func testPackCapacityChangeChangesRangeWithoutChangingMeasuredEfficiency() {
        let baselineTracker = MobileRideEfficiencyTrackerHandle()
        recordSteadyRide(on: baselineTracker, capacityWh: 900)
        let baseline = baselineTracker.projection(nowMs: 30_000, isStale: false)

        let replacementTracker = MobileRideEfficiencyTrackerHandle()
        recordSteadyRide(on: replacementTracker, capacityWh: 1_800)
        let replacement = replacementTracker.projection(nowMs: 30_000, isStale: false)

        XCTAssertEqual(baseline.status, .ready)
        XCTAssertEqual(replacement.status, .ready)
        XCTAssertEqual(replacement.whPerKmTenths, baseline.whPerKmTenths)
        XCTAssertEqual(
            replacement.estimatedRangeMeters,
            (baseline.estimatedRangeMeters ?? 0) * 2
        )
    }

    func testRangeLearningRequiresLivePackAndFreshBatteryEvidence() {
        let now = MonotonicMilliseconds(60_000)
        func eligible(_ telemetry: TelemetrySnapshot, live: Bool = true, stale: Bool = false) -> Bool {
            RideCockpitTelemetryFormatter.rangeLearningEligible(
                telemetry: telemetry, isLive: live, isStale: stale, now: now
            )
        }

        let zero = BatteryLevel(value: 0)
        let fresh = TelemetrySnapshot(
            packCapacityWh: 900, batteryLevelReported: zero, batteryLevelReportedObservedAt: now
        )
        XCTAssertTrue(eligible(fresh))
        XCTAssertFalse(eligible(fresh, live: false))
        XCTAssertFalse(eligible(fresh, stale: true))
        XCTAssertFalse(eligible(.init(batteryLevelReported: zero, batteryLevelReportedObservedAt: now)))
        XCTAssertFalse(eligible(.init(packCapacityWh: 900)))
        XCTAssertTrue(
            eligible(.init(packCapacityWh: 900, batteryLevelEstimated: zero, batteryLevelEstimatedObservedAt: now))
        )
        let old = TelemetrySnapshot(
            packCapacityWh: 900, batteryLevelReported: zero, batteryLevelReportedObservedAt: .init(1)
        )
        XCTAssertFalse(eligible(old))
        let charging = TelemetrySnapshot(
            packCapacityWh: 900, batteryLevelReported: zero, batteryLevelReportedObservedAt: now,
            chargeMode: .charging
        )
        XCTAssertFalse(eligible(charging))
    }

    func testPauseAndNetRecoveryDoNotInventRangeAcrossSessions() {
        let tracker = MobileRideEfficiencyTrackerHandle()
        recordSteadyRide(on: tracker, capacityWh: 900)
        let ride = tracker.projection(nowMs: 30_000, isStale: false)
        XCTAssertEqual(ride.estimatedRangeMeters, 22_500)

        tracker.pause()
        XCTAssertEqual(tracker.projection(nowMs: 31_000, isStale: false).status, .unavailable)

        func recordRegen(at time: UInt64) {
            observeSample(
                on: tracker,
                timestampMs: time, powerMw: -720_000, speedMmPerS: 10_000,
                batteryPercent: 50, packCapacityWh: 900, batteryObservedAtMs: time
            )
        }

        // The first point after the pause starts a new interval even for a short gap.
        recordRegen(at: 32_000)
        XCTAssertEqual(tracker.projection(nowMs: 32_000, isStale: false).whPerKmTenths, 200)
        for second in 33...62 { recordRegen(at: UInt64(second * 1_000)) }
        let balanced = tracker.projection(nowMs: 62_000, isStale: false)
        XCTAssertEqual(balanced.status, .ready)
        XCTAssertEqual(balanced.whPerMileTenths, 0)
        XCTAssertNil(balanced.estimatedRangeMeters)

        recordRegen(at: 63_000)
        let recovering = tracker.projection(nowMs: 63_000, isStale: false)
        XCTAssertEqual(recovering.status, .recovering)
        XCTAssertNil(recovering.estimatedRangeMeters)

        // A second vehicle can have the same rating and a different session clock.
        tracker.reset()
        XCTAssertEqual(tracker.projection(nowMs: 0, isStale: false).status, .unavailable)
        recordSteadyRide(on: tracker, capacityWh: 900)
        XCTAssertEqual(tracker.projection(nowMs: 30_000, isStale: false).estimatedRangeMeters, 22_500)
    }

    private func observeSample(
        on tracker: MobileRideEfficiencyTrackerHandle,
        timestampMs: UInt64,
        powerMw: Int64,
        speedMmPerS: UInt32,
        batteryPercent: UInt8?,
        packCapacityWh: UInt32?,
        batteryObservedAtMs: UInt64?
    ) {
        let current: BatteryCurrent =
            powerMw == 0
            ? .zero
            : powerMw < 0
                ? .currentIn(milliamps: UInt32(-powerMw / 100))
                : .currentOut(milliamps: UInt32(powerMw / 100))
        _ = tracker.observeHorizon(
            input: MobileHorizonPowerFlowInputDto(
                powerMilliwatts: powerMw, powerSource: .reported,
                powerDomain: .batteryPack, powerObservedAtMs: timestampMs,
                batteryCurrent: current, batteryCurrentObservedAtMs: timestampMs,
                voltageObservedAtMs: timestampMs, operatingState: .riding,
                speedMmPerS: speedMmPerS, speedObservedAtMs: timestampMs,
                nowMs: timestampMs
            ),
            scope: MobileRideEfficiencyScopeDto(
                attempt: nil, vehicleKind: .electricUnicycle, packRevision: 1
            ),
            chargeMode: nil, batteryPercent: batteryPercent,
            packCapacityWh: packCapacityWh, batteryObservedAtMs: batteryObservedAtMs
        )
    }

    private func recordSteadyRide(
        on tracker: MobileRideEfficiencyTrackerHandle,
        capacityWh: UInt32?
    ) {
        for second in 0...30 {
            observeSample(
                on: tracker,
                timestampMs: UInt64(second * 1_000), powerMw: 720_000,
                speedMmPerS: 10_000, batteryPercent: 50, packCapacityWh: capacityWh,
                batteryObservedAtMs: UInt64(second * 1_000)
            )
        }
    }

    func testStandaloneJbdReportsSeriesTopologyWithoutVehiclePackCapacity() throws {
        let state = CutoutSessionStateHandle()
        let token = try XCTUnwrap(
            state.beginConnectionAttempt(platformIdentifier: "standalone-jbd", nowMs: 0).token)
        _ = state.connectionLinkEstablished(token: token)

        let service = BluetoothUuid.bluetooth16(0xff00).bytes
        let notify = BluetoothUuid.bluetooth16(0xff01).bytes
        let fingerprint = MobileGattFingerprintDto(
            service: service,
            characteristic: notify,
            roles: [.notify],
            verification: .sourceVerified
        )
        _ = state.observeConnectionGatt(token: token, fingerprints: [fingerprint])

        let frame = jbdSummaryFrame(seriesCount: 14)
        _ = state.observeConnectionNotificationOnChannel(
            token: token, channel: notify, service: service, bytes: frame
        )
        _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 10)
        _ = state.ingestDeviceSession(
            token: token,
            input: MobileSessionInputDto(
                kind: .linkUp, monotonicMs: .init(milliseconds: 10), maxWriteLen: nil,
                channel: Data(), bytes: Data(), service: Data()
            ))

        let step = try XCTUnwrap(
            state.ingestDeviceSession(
                token: token,
                input: MobileSessionInputDto(
                    kind: .notification, monotonicMs: .init(milliseconds: 120), maxWriteLen: nil,
                    channel: notify, bytes: frame, service: service
                )))
        let bmsDTO = try XCTUnwrap(step.result.outputs.compactMap(\.bmsSnapshot).last)
        let bms = BmsSnapshot(bmsDTO)

        XCTAssertEqual(bms.topology.seriesGroupCount, 14)
        XCTAssertNil(TelemetrySnapshot(step.telemetry).packCapacityWh)

        // A later valid JBD basic-info response replaces the prior topology evidence
        // within this same standalone BMS session. It still cannot imply vehicle pack Wh.
        let changedFrame = jbdSummaryFrame(seriesCount: 16)
        let changedStep = try XCTUnwrap(
            state.ingestDeviceSession(
                token: token,
                input: MobileSessionInputDto(
                    kind: .notification, monotonicMs: .init(milliseconds: 140), maxWriteLen: nil,
                    channel: notify, bytes: changedFrame, service: service
                )))
        let changedBmsDTO = try XCTUnwrap(
            changedStep.result.outputs.compactMap(\.bmsSnapshot).last)
        XCTAssertEqual(BmsSnapshot(changedBmsDTO).topology.seriesGroupCount, 16)
        XCTAssertNil(TelemetrySnapshot(changedStep.telemetry).packCapacityWh)
    }

    /// The Aero path uses the captured live frame from the protocol tests. Other IDs use
    /// the compact model-ID frame from the Rust FFI capacity regression.
    private func liveTelemetry(modelID: UInt16) throws -> (
        CutoutSessionStateHandle,
        ConnectionAttemptToken,
        TelemetrySnapshot
    ) {
        let state = CutoutSessionStateHandle()
        let token = try XCTUnwrap(
            state.beginConnectionAttempt(
                platformIdentifier: "battery-capacity-\(modelID)", nowMs: 0
            ).token)
        _ = state.connectionLinkEstablished(token: token)

        let frame: Data
        if modelID == 43 {
            // Exact captured frame used by `live_aero_frame()` in
            // `crates/cutout-protocols/src/session/tests.rs`.
            frame = Data(
                hex:
                    "dc5a5c532a7c000000000000ab41001700000cff000000000226021ca8f607801afa000080c80000808080808080022880803080800e310e310e2f0e2f0e300e2a0e320e2e0e300e310e300e2d0e2f0e310e2e9e05e3ad"
            )
        } else {
            // Same compact model-ID fixture used by the Rust FFI capacity regression.
            var modelFrame = Data(repeating: 0, count: 42)
            modelFrame.replaceSubrange(0..<4, with: [0xdc, 0x5a, 0x5c, 38])
            modelFrame.replaceSubrange(28..<30, with: (modelID * 1_000).bigEndianBytes)
            frame = modelFrame
        }
        _ = state.observeConnectionNotification(token: token, bytes: frame)
        _ = state.resolveDeviceSession(token: token, identificationComplete: true, nowMs: 1)

        let linked = state.ingestDeviceSession(
            token: token,
            input: MobileSessionInputDto(
                kind: .linkUp, monotonicMs: .init(milliseconds: 1), maxWriteLen: nil,
                channel: Data(), bytes: Data()
            ))
        XCTAssertNotNil(linked)

        let received = try XCTUnwrap(
            state.ingestDeviceSession(
                token: token,
                input: MobileSessionInputDto(
                    kind: .notification, monotonicMs: .init(milliseconds: 100), maxWriteLen: nil,
                    channel: BluetoothUuid.bluetooth16(0xffe1).bytes, bytes: frame
                )))
        return (state, token, TelemetrySnapshot(received.telemetry))
    }
}

private func jbdSummaryFrame(seriesCount: UInt8) -> Data {
    var frame = [UInt8](repeating: 0, count: 34)
    frame[0] = 0xdd
    frame[1] = 0x03
    frame[3] = 27
    frame[4] = UInt8(5_040 >> 8)
    frame[5] = UInt8(truncatingIfNeeded: 5_040)
    frame[23] = 85
    frame[25] = seriesCount
    let sum = frame[2..<31].reduce(0) { $0 + Int($1) }
    let checksum = UInt16(truncatingIfNeeded: (0x1_0000 - sum) & 0xffff)
    frame[31] = UInt8(checksum >> 8)
    frame[32] = UInt8(truncatingIfNeeded: checksum)
    frame[33] = 0x77
    return Data(frame)
}

extension Data {
    fileprivate init(hex: String) {
        self.init(
            stride(from: 0, to: hex.count, by: 2).compactMap { offset in
                let start = hex.index(hex.startIndex, offsetBy: offset)
                let end = hex.index(start, offsetBy: 2)
                return UInt8(hex[start..<end], radix: 16)
            })
    }
}

extension UInt16 {
    fileprivate var bigEndianBytes: [UInt8] {
        withUnsafeBytes(of: bigEndian) { Array($0) }
    }
}
