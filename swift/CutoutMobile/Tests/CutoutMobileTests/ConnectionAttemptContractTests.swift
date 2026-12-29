import CutoutMobileFFI
import Foundation
import XCTest

@testable import CutoutMobile

final class ConnectionAttemptContractTests: XCTestCase {
    private let vescReply = Data([
        2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0, 38, 208, 3,
    ])

    func testSameDeviceRetryRejectsOldProtocolCallbacks() throws {
        let state = CutoutSessionStateHandle()
        let old = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "A", nowMs: 0).token)
        let current = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "A", nowMs: 1).token)
        XCTAssertNil(state.observeConnectionNotification(token: old, bytes: vescReply))
        XCTAssertFalse(state.verifiedConnectionAttemptIsCurrent(token: old))
        XCTAssertEqual(state.connectionAttemptSnapshot().token, current)
        XCTAssertNil(state.deviceSessionSnapshot().identity)
    }

    func testMissingGattCallbackExpiresWithoutGrantingRideToLateSuccess() throws {
        let state = CutoutSessionStateHandle()
        let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "A", nowMs: 0).token)
        _ = state.connectionLinkEstablished(token: token)
        _ = state.expireConnectionAttempt(token: token, nowMs: 15_000)
        _ = state.observeConnectionNotification(token: token, bytes: vescReply)
        let snapshot = state.resolveDeviceSession(token: token, identificationComplete: true, nowMs: 15_001)
        XCTAssertEqual(snapshot.connection.readiness, .recordOnly)
        XCTAssertEqual(snapshot.connection.transport, .connected)
        XCTAssertNil(snapshot.identity)
        XCTAssertFalse(state.verifiedConnectionAttemptIsCurrent(token: token))
    }

    func testValidatedProtocolKeepsUnknownVehicleKindAndLosesAdmissionOnDisconnect() throws {
        let state = CutoutSessionStateHandle()
        let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "A", nowMs: 0).token)
        _ = state.connectionLinkEstablished(token: token)
        _ = state.observeConnectionNotification(token: token, bytes: vescReply)
        let snapshot = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
        XCTAssertEqual(snapshot.connection.readiness, .verified)
        XCTAssertEqual(snapshot.identity?.vehicleKind, .unknown)
        XCTAssertNil(snapshot.identity?.model)
        XCTAssertTrue(state.verifiedConnectionAttemptIsCurrent(token: token))
        _ = state.connectionLinkDown(token: token)
        XCTAssertFalse(state.verifiedConnectionAttemptIsCurrent(token: token))
        XCTAssertEqual(state.connectionAttemptSnapshot().transport, .disconnected)
    }

    func testImmutableSnapshotsCanBeReadFromBackgroundExecutor() async throws {
        let state = CutoutSessionStateHandle()
        let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "A", nowMs: 0).token)
        let before = await Task.detached { state.connectionAttemptSnapshot() }.value
        _ = state.beginConnectionAttempt(platformIdentifier: "B", nowMs: 1)
        let after = await Task.detached { state.connectionAttemptSnapshot() }.value
        XCTAssertEqual(before.token, token)
        XCTAssertEqual(before.token?.generation, before.generation)
        XCTAssertEqual(after.token?.generation, after.generation)
        XCTAssertGreaterThan(after.generation, before.generation)
        XCTAssertFalse(state.connectionAttemptIsCurrent(token: token))
    }

    func testSilentVescProbeReprobesUntilDeadlineAndIgnoresLateCallbacks() throws {
        let state = CutoutSessionStateHandle()
        let initial = state.beginConnectionAttempt(platformIdentifier: "vesc-1", nowMs: 100)
        let token = try XCTUnwrap(initial.token)
        _ = state.connectionLinkEstablished(token: token)

        XCTAssertEqual(
            state.nextProtocolProbeAction(
                token: token,
                event: .windowStarted,
                vescNotifyActive: false,
                hasDiscoverySubscriptions: true,
                nowMs: 100,
                maxWriteLen: MobileTransportWriteLimitDto(bytes: 20)
            ),
            .wait(recheckAfterMs: 2_000)
        )

        guard
            case .sendVescIdentification(let requests, let recheckAfterMs) = state.nextProtocolProbeAction(
                token: token,
                event: .silenceTimeout,
                vescNotifyActive: true,
                hasDiscoverySubscriptions: true,
                nowMs: 2_100,
                maxWriteLen: MobileTransportWriteLimitDto(bytes: 20)
            )
        else {
            return XCTFail("expected VESC reprobe on continued silence")
        }
        XCTAssertEqual(requests.count, 8)
        XCTAssertEqual(recheckAfterMs, 2_000)

        guard
            case .sendVescIdentification(_, let clampedDelay) = state.nextProtocolProbeAction(
                token: token,
                event: .silenceTimeout,
                vescNotifyActive: true,
                hasDiscoverySubscriptions: true,
                nowMs: 14_500,
                maxWriteLen: MobileTransportWriteLimitDto(bytes: 20)
            )
        else {
            return XCTFail("expected clamped reprobe before whole-attempt deadline")
        }
        XCTAssertEqual(clampedDelay, 600)

        XCTAssertEqual(
            state.nextProtocolProbeAction(
                token: token,
                event: .silenceTimeout,
                vescNotifyActive: true,
                hasDiscoverySubscriptions: true,
                nowMs: 15_100,
                maxWriteLen: MobileTransportWriteLimitDto(bytes: 20)
            ),
            .advanceDetection(event: .deadline)
        )

        let outcome = state.advanceConnectionDetection(token: token, event: .deadline, nowMs: 15_100)
        XCTAssertEqual(outcome.action, .recordOnly)
        XCTAssertEqual(
            state.nextProtocolProbeAction(
                token: token,
                event: .silenceTimeout,
                vescNotifyActive: true,
                hasDiscoverySubscriptions: true,
                nowMs: 16_000,
                maxWriteLen: nil
            ),
            .ignored
        )
    }

    func testServiceDisambiguationRoutesThroughRustAndRejectsStaleTokens() throws {
        let state = CutoutSessionStateHandle()
        let old = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "old", nowMs: 0).token)
        let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "vesc", nowMs: 10).token)
        _ = state.connectionLinkEstablished(token: token)

        let decoy = Data([
            0xaa, 0xbb, 0xcc, 0x01, 0x00, 0x00, 0x10, 0x00,
            0x80, 0x00, 0x00, 0x80, 0x5f, 0x9b, 0x34, 0xfb,
        ])
        let nus = BluetoothUuid.vescNordicUartService.bytes
        let vescNotify = BluetoothUuid.vescNordicUartNotify.bytes
        let f1f0 = BluetoothUuid.bluetooth16(0xf1f0).bytes
        let f1f2 = BluetoothUuid.bluetooth16(0xf1f2).bytes
        let fff0 = BluetoothUuid.bluetooth16(0xfff0).bytes

        XCTAssertNil(
            state.selectCharacteristicService(token: old, channel: vescNotify, candidateServices: [nus])
        )
        XCTAssertEqual(
            state.selectCharacteristicService(token: token, channel: f1f2, candidateServices: [fff0, f1f0]),
            1
        )
        XCTAssertNil(
            state.selectCharacteristicService(token: token, channel: f1f2, candidateServices: [fff0])
        )

        _ = state.observeConnectionNotification(token: token, bytes: vescReply)
        XCTAssertEqual(state.preferredSubscriptionService(channel: vescNotify), nus)
        XCTAssertEqual(
            state.selectCharacteristicService(token: token, channel: vescNotify, candidateServices: [decoy, nus]),
            1
        )
        XCTAssertEqual(
            state.selectCharacteristicService(token: token, channel: vescNotify, candidateServices: [nus, decoy]),
            0
        )
    }

    func testUnresolvedDisconnectRoutingAndDetectionResolutionUseRustOwner() throws {
        let captureState = CutoutSessionStateHandle()
        captureState.setDeviceConnectionIntent(intent: .use)
        let firstUse = try XCTUnwrap(captureState.beginConnectionAttempt(platformIdentifier: "u1", nowMs: 1).token)
        _ = captureState.connectionLinkEstablished(token: firstUse)
        let captureRouting = captureState.connectionLinkDownWithRouting(token: firstUse)
        XCTAssertEqual(captureRouting.action, .enterCaptureOnly)
        XCTAssertEqual(captureRouting.snapshot.readiness, .recordOnly)

        let retryState = CutoutSessionStateHandle()
        retryState.setDeviceConnectionIntent(intent: .reconnect)
        let retryToken = try XCTUnwrap(retryState.beginConnectionAttempt(platformIdentifier: "r1", nowMs: 1).token)
        _ = retryState.connectionLinkEstablished(token: retryToken)
        let retryRouting = retryState.connectionLinkDownWithRouting(token: retryToken)
        XCTAssertEqual(retryRouting.action, .terminateAndRecover)
        XCTAssertEqual(retryState.resolveUnresolvedDetection(token: retryToken, nowMs: 2).action, .retry)

        let replaced = try XCTUnwrap(retryState.beginConnectionAttempt(platformIdentifier: "r2", nowMs: 3).token)
        XCTAssertEqual(retryState.connectionLinkDownWithRouting(token: retryToken).action, .ignored)
        XCTAssertEqual(retryState.resolveUnresolvedDetection(token: retryToken, nowMs: 4).action, .ignored)
        XCTAssertEqual(retryState.connectionAttemptSnapshot().token, replaced)
    }
}
