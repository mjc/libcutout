import CutoutMobileFFI
import Foundation
import Synchronization
import XCTest

@testable import CutoutMobile

final class DeviceSessionTransportTests: XCTestCase {
    private let queue = DispatchQueue(label: "cutout.generic-transport.test")
    private let vescReply = Data([
        2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0, 38, 208, 3,
    ])

    func testLegacyWritesUseOrdinaryPriorityAndReleaseKeepsItsPriority() {
        let sink = TransportSink()
        let operationSink: any CoreBluetoothOperationSink = sink
        let channel = BluetoothUuid.bluetooth16(0xffe1)
        var receipts: [CoreBluetoothWriteDisposition] = []
        _ = operationSink.writeWithoutResponse(
            channel: channel, bytes: Data([1]), isCurrent: { true }, onReceipt: { receipts.append($0) })
        _ = operationSink.writeWithoutResponse(
            channel: channel, bytes: Data([2]), priority: .release, isCurrent: { true },
            onReceipt: { receipts.append($0) })
        XCTAssertEqual(sink.priorities, [.ordinary, .release])
        XCTAssertEqual(receipts, [.submitted, .submitted])
    }

    func testPhoneDriveQueuedSetpointExpiresBeforeActualNativeSubmission() throws {
        try withReadyPhoneDriveTransport { state, transport, sink, now in
            let expectedGeneration = try XCTUnwrap(state.phoneDriveSnapshot().generation)
            let activated = try transport.activatePhoneDrive(expectedInputGeneration: expectedGeneration)
            let generation = try XCTUnwrap(activated.generation)
            _ = transport.observePhoneDriveContacts(generation: generation, contacts: .released, observedAtMs: 3_000)
            sink.dispositions = [.queued]
            sink.canSend = false
            _ = transport.observePhoneDriveContacts(
                generation: generation, contacts: .single(contactId: 1, region: .throttle), observedAtMs: 3_000
            )
            let current = Data([2, 5, 6, 0, 0, 0x0b, 0xb8, 0x37, 0xac, 3])
            XCTAssertTrue(sink.writes.contains(current), "The queued effect must be an actual encoded current request")
            XCTAssertFalse(sink.submittedWrites.contains(current))
            now.withLock { $0 = 3_051 }
            sink.canSend = true
            // Flush the retained native closure before a timer can authorize a newer
            // sample with the same bytes. This isolates the original write's deadline.
            sink.peripheralIsReadyToSendWithoutResponse()
            XCTAssertFalse(
                sink.submittedWrites.contains(current), "Final native submission must reject the expired setpoint")
            XCTAssertTrue(
                transport.records.contains { record in
                    if case .writeReceipt(_, _, .cancelled) = record { return true }
                    return false
                })
            now.withLock { $0 = 3_151 }
            transport.handleTimer()
            XCTAssertFalse(
                sink.submittedWrites.contains(current), "The sole transport timer cannot replay retired intent")
            _ = state
        }
    }

    func testPhoneDriveTimerExpiresInputWithoutRenewingContactAndSubmitsBoundedRelease() throws {
        try withReadyPhoneDriveTransport { state, transport, sink, now in
            let expectedGeneration = try XCTUnwrap(state.phoneDriveSnapshot().generation)
            let activated = try transport.activatePhoneDrive(expectedInputGeneration: expectedGeneration)
            let generation = try XCTUnwrap(activated.generation)
            _ = transport.observePhoneDriveContacts(generation: generation, contacts: .released, observedAtMs: 3_000)
            _ = transport.observePhoneDriveContacts(
                generation: generation, contacts: .single(contactId: 1, region: .throttle), observedAtMs: 3_000
            )
            let current = Data([2, 5, 6, 0, 0, 0x0b, 0xb8, 0x37, 0xac, 3])
            let zeroCurrent = Data([2, 5, 6, 0, 0, 0, 0, 0xcd, 0x85, 3])
            XCTAssertTrue(sink.submittedWrites.contains(current))
            var snapshots: [MobilePhoneDriveSnapshotDto] = []
            transport.onPhoneDriveSnapshotChange = { snapshots.append($0) }
            now.withLock { $0 = 3_151 }
            transport.handleTimer()
            XCTAssertEqual(state.phoneDriveSnapshot().availability, .ready)
            XCTAssertEqual(state.phoneDriveSnapshot().phase, .cancelled(reason: .inputExpired))
            XCTAssertTrue(
                sink.submittedWrites.contains(zeroCurrent), "Expiry must use the existing writer's zero-current effect")
            XCTAssertEqual(sink.priorities.filter { $0 != .ordinary }, [.drive, .release])
            XCTAssertEqual(snapshots.last?.availability, .ready)
            let nonzeroCount = sink.submittedWrites.filter { $0 == current }.count
            now.withLock { $0 = 3_300 }
            transport.handleTimer()
            XCTAssertEqual(sink.submittedWrites.filter { $0 == current }.count, nonzeroCount)
        }
    }

    private func withReadyPhoneDriveTransport(
        _ test: (CutoutSessionStateHandle, DeviceSessionTransport, TransportSink, borrowing Mutex<UInt64>) throws ->
            Void
    ) throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        try queue.sync {
            let state = CutoutSessionStateHandle.withDatabase(database: database)
            let identity = "phone-vesc-\(UUID().uuidString)"
            let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: identity, nowMs: 0).token)
            _ = state.connectionLinkEstablished(token: token)
            _ = state.observeConnectionNotification(token: token, bytes: vescReply)
            _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
            let now = Mutex<UInt64>(1)
            let sink = TransportSink()
            let transport = makeTransport(
                state, token: token, sink: sink, writeLimit: 64,
                clock: MonotonicClock { MonotonicMilliseconds(now.withLock { $0 }) })
            defer { transport.invalidate() }
            _ = try transport.handleLinkUp(at: MonotonicMilliseconds(1))
            transport.handleNotificationStateUpdate(channel: .vescNordicUartNotify, isNotifying: true, error: nil)
            now.withLock { $0 = 3_000 }
            transport.handleTimer()
            XCTAssertTrue(state.configureConnectionVehicleKind(token: token, kind: .eskate))
            XCTAssertEqual(state.phoneDriveSnapshot().availability, .ready)
            _ = try state.setPhoneDriveSettingsPresented(token: token, presented: true)
            _ = try state.loadPhoneDrivePreferences(token: token)
            _ = try state.savePhoneDrivePreferences(
                token: token, mode: .buttons, throttleAmpsText: "3", brakeAmpsText: "3")
            _ = try state.setPhoneDriveSettingsPresented(token: token, presented: false)
            let generation = try XCTUnwrap(state.phoneDriveSnapshot().generation)
            _ = transport.observePhoneDriveContacts(
                generation: generation, contacts: .released, observedAtMs: 3_000)
            XCTAssertEqual(state.phoneDriveSnapshot().phase, .idle)
            sink.writes.removeAll()
            sink.submittedWrites.removeAll()
            sink.priorities.removeAll()
            try test(state, transport, sink, now)
        }
    }

    func testTimerPublishesApplicationTimeoutWithoutTelemetryAndDoesNotRepeatUnchangedIdentity() throws {
        let state = CutoutSessionStateHandle()
        let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "VESC", nowMs: 0).token)
        _ = state.connectionLinkEstablished(token: token)
        _ = state.observeConnectionNotification(token: token, bytes: vescReply)
        _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
        let now = Mutex<UInt64>(1)
        let sink = TransportSink()
        let transport = makeTransport(
            state, token: token, sink: sink, writeLimit: 64,
            clock: MonotonicClock { MonotonicMilliseconds(now.withLock { $0 }) }
        )
        try queue.sync {
            defer { transport.invalidate() }
            var snapshots: [MobileDeviceSessionSnapshotDto] = []
            transport.onDeviceSessionSnapshotChange = { snapshots.append($0) }
            _ = try transport.handleLinkUp(at: MonotonicMilliseconds(1))
            transport.handleNotificationStateUpdate(channel: .vescNordicUartNotify, isNotifying: true, error: nil)
            XCTAssertEqual(snapshots.last?.identity?.classificationRequirement, .pending)
            now.withLock { $0 = 3_000 }
            transport.handleTimer()
            XCTAssertEqual(snapshots.count, 3)
            XCTAssertEqual(snapshots.last?.identity?.vescApplication, .absent)
            XCTAssertEqual(snapshots.last?.identity?.classificationRequirement, .userSelectionRequired)
            now.withLock { $0 = 3_100 }
            transport.handleTimer()
            XCTAssertEqual(snapshots.count, 3, "Unchanged timer polls must not create UI updates")
            _ = state.beginConnectionAttempt(platformIdentifier: "replacement", nowMs: 3_200)
            transport.handleTimer()
            XCTAssertEqual(snapshots.count, 3, "An old timer cannot publish for a replacement attempt")
        }
    }

    func testApplicationQueryQueuedBeyondTwoSecondsGetsFullResponseWindowAfterNativeFlush() throws {
        try queue.sync {
            let state = CutoutSessionStateHandle()
            let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "VESC", nowMs: 0).token)
            _ = state.connectionLinkEstablished(token: token)
            _ = state.observeConnectionNotification(token: token, bytes: vescReply)
            _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
            let now = Mutex<UInt64>(1)
            let sink = TransportSink()
            // Firmware request submits; the application query queues; values submit.
            sink.dispositions = [.submitted, .queued, .submitted]
            let transport = makeTransport(
                state, token: token, sink: sink, writeLimit: 64,
                clock: MonotonicClock { MonotonicMilliseconds(now.withLock { $0 }) }
            )
            defer { transport.invalidate() }
            let startup = try transport.handleLinkUp(at: MonotonicMilliseconds(1))
            let query = try XCTUnwrap(startup.actions.compactMap(\.applicationQuery).first)
            transport.handleNotificationStateUpdate(channel: .vescNordicUartNotify, isNotifying: true, error: nil)
            sink.canSend = false
            now.withLock { $0 = 3_001 }
            transport.handleTimer()
            XCTAssertEqual(state.deviceSessionSnapshot().identity?.vescApplication, .pending)
            XCTAssertEqual(
                state.deviceSessionSnapshot().identity?.vescApplicationQuery,
                .queued(queryId: query.queryId, submitBeforeMs: 5_001)
            )
            sink.canSend = true
            transport.handlePeripheralIsReadyToSendWithoutResponse()
            XCTAssertEqual(
                state.deviceSessionSnapshot().identity?.vescApplicationQuery,
                .awaitingResponse(queryId: query.queryId, submittedAtMs: 3_001, responseDeadlineMs: 5_001)
            )
            let submitted = sink.submittedWrites.count
            sink.canSend = false
            now.withLock { $0 = 5_000 }
            transport.handleTimer()
            XCTAssertEqual(state.deviceSessionSnapshot().identity?.vescApplication, .pending)
            now.withLock { $0 = 5_001 }
            transport.handleTimer()
            XCTAssertEqual(state.deviceSessionSnapshot().identity?.vescApplication, .absent)
            XCTAssertEqual(state.deviceSessionSnapshot().identity?.classificationRequirement, .userSelectionRequired)
            XCTAssertEqual(
                sink.submittedWrites.count, submitted, "Deadline advancement must not poll under backpressure")
        }
    }

    func testApplicationQueryPartialSubmissionExpiresUncertainAndCannotFlushRetiredFragment() throws {
        try queue.sync {
            let state = CutoutSessionStateHandle()
            let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "VESC", nowMs: 0).token)
            _ = state.connectionLinkEstablished(token: token)
            _ = state.observeConnectionNotification(token: token, bytes: vescReply)
            _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
            let now = Mutex<UInt64>(1)
            let sink = TransportSink()
            // At six bytes per native write, the ten-byte query has two fragments.
            sink.dispositions = [.submitted, .submitted, .queued, .submitted]
            let transport = makeTransport(
                state, token: token, sink: sink, writeLimit: 6,
                clock: MonotonicClock { MonotonicMilliseconds(now.withLock { $0 }) }
            )
            defer { transport.invalidate() }
            let startup = try transport.handleLinkUp(at: MonotonicMilliseconds(1))
            let query = try XCTUnwrap(startup.actions.compactMap(\.applicationQuery).first)
            transport.handleNotificationStateUpdate(channel: .vescNordicUartNotify, isNotifying: true, error: nil)
            let submitted = sink.submittedWrites.count
            sink.canSend = false
            now.withLock { $0 = 5_001 }
            transport.handleTimer()
            XCTAssertEqual(state.deviceSessionSnapshot().identity?.vescApplication, .pending)
            XCTAssertEqual(
                state.deviceSessionSnapshot().identity?.vescApplicationQuery,
                .partialUncertain(queryId: query.queryId)
            )
            sink.canSend = true
            transport.handlePeripheralIsReadyToSendWithoutResponse()
            XCTAssertEqual(sink.submittedWrites.count, submitted, "Expired partial query bytes must never submit")
            XCTAssertEqual(
                state.deviceSessionSnapshot().identity?.vescApplicationQuery,
                .partialUncertain(queryId: query.queryId)
            )
        }
    }

    func testApplicationQueryRejectedBeforeSubmissionRemainsKnownUnsent() throws {
        try queue.sync {
            let state = CutoutSessionStateHandle()
            let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "VESC", nowMs: 0).token)
            _ = state.connectionLinkEstablished(token: token)
            _ = state.observeConnectionNotification(token: token, bytes: vescReply)
            _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
            let now = Mutex<UInt64>(1)
            let sink = TransportSink()
            sink.dispositions = [.submitted, .rejected, .submitted]
            let transport = makeTransport(
                state, token: token, sink: sink, writeLimit: 64,
                clock: MonotonicClock { MonotonicMilliseconds(now.withLock { $0 }) }
            )
            defer { transport.invalidate() }
            let startup = try transport.handleLinkUp(at: MonotonicMilliseconds(1))
            let query = try XCTUnwrap(startup.actions.compactMap(\.applicationQuery).first)
            transport.handleNotificationStateUpdate(channel: .vescNordicUartNotify, isNotifying: true, error: nil)
            now.withLock { $0 = 20_000 }
            transport.handleTimer()
            XCTAssertEqual(state.deviceSessionSnapshot().identity?.vescApplication, .pending)
            XCTAssertEqual(
                state.deviceSessionSnapshot().identity?.vescApplicationQuery,
                .knownUnsent(queryId: query.queryId)
            )
            let lateNativeReceipt = try XCTUnwrap(sink.receipts.dropFirst().first)
            let receiptCount = transport.records.count
            lateNativeReceipt(.submitted)
            XCTAssertEqual(transport.records.count, receiptCount + 1)
            XCTAssertEqual(
                state.deviceSessionSnapshot().identity?.vescApplicationQuery,
                .partialUncertain(queryId: query.queryId),
                "Contrary late native evidence must replace a zero-submission claim without starting response time"
            )
            XCTAssertEqual(state.deviceSessionSnapshot().identity?.vescApplication, .pending)
            guard case .writeReceipt(_, _, .submitted)? = transport.records.last else {
                return XCTFail("The late actual submission receipt must remain in transport evidence")
            }
        }
    }

    private func vescFrame(_ payload: [UInt8]) -> Data {
        var crc: UInt16 = 0
        for byte in payload {
            crc ^= UInt16(byte) << 8
            for _ in 0..<8 { crc = crc & 0x8000 == 0 ? crc << 1 : (crc << 1) ^ 0x1021 }
        }
        let header: [UInt8]
        if let shortLength = UInt8(exactly: payload.count) {
            header = [2, shortLength]
        } else {
            guard let longLength = UInt16(exactly: payload.count) else {
                fatalError("VESC test fixture exceeds the 16-bit long-frame size limit")
            }
            header = [3, UInt8(longLength >> 8), UInt8(truncatingIfNeeded: longLength)]
        }
        return Data(header + payload + [UInt8(crc >> 8), UInt8(crc & 0xff), 3])
    }

    private func refloatInfoFrame() -> Data {
        var payload: [UInt8] = [36, 101, 0, 2, 0]
        payload += Array("Refloat".utf8) + Array(repeating: 0, count: 13)
        payload += [1, 3, 0] + Array(repeating: 0, count: 20)
        payload += Array(repeating: 0, count: 13)
        return vescFrame(payload)
    }

    private func controllerValuesFrame(_ controllerID: UInt8 = 7) -> Data {
        vescFrame([
            50, 0, 2, 161, 138, 0, 0, 0, 0, 0, 4, 0, 0, 3, 221, 1, 119, 255, 255, 170, 43, 0,
            controllerID,
        ])
    }

    private func vescFirmwareFrame(major: UInt8 = 7, minor: UInt8 = 0) -> Data {
        vescFrame([157, major, minor, 0] + Array("abc123".utf8) + [0] + Array("userhash".utf8) + [0])
    }

    private func vescMotorConfigFrame() throws -> Data {
        let repositoryRoot = (0..<5).reduce(URL(fileURLWithPath: #filePath)) { url, _ in
            url.deletingLastPathComponent()
        }
        let imageURL = repositoryRoot.appendingPathComponent(
            "crates/cutout-protocols/tests/fixtures/vesc-settings/vesc-7.00-motor-default.bin")
        let image = try Data(contentsOf: imageURL)
        return vescFrame([14] + Array(image))
    }

    private func vescAppConfigFrame() throws -> Data {
        let repositoryRoot = (0..<5).reduce(URL(fileURLWithPath: #filePath)) { url, _ in
            url.deletingLastPathComponent()
        }
        let imageURL = repositoryRoot.appendingPathComponent(
            "crates/cutout-protocols/tests/fixtures/vesc-settings/vesc-7.00-app-default.bin")
        let image = try Data(contentsOf: imageURL)
        return vescFrame([17] + Array(image))
    }

    private func makeTransport(
        _ state: CutoutSessionStateHandle, token: ConnectionAttemptToken, sink: TransportSink, writeLimit: UInt16 = 20,
        clock: MonotonicClock = MonotonicClock(now: { MonotonicMilliseconds(100) })
    ) -> DeviceSessionTransport {
        DeviceSessionTransport(
            state: state, token: token,
            advertisement: CoreBluetoothAdvertisement(
                peripheralIdentifier: CoreBluetoothPeripheralIdentifier(token.platformIdentifier), localName: nil,
                advertisedServiceUuids: []),
            writeLimit: TransportWriteLimitBytes(writeLimit), operationSink: sink,
            queue: queue,
            clock: clock
        )
    }

    private func makeReadyTransport(
        writeLimit: UInt16 = 20, clock: MonotonicClock = MonotonicClock(now: { MonotonicMilliseconds(100) }),
        falcon: Bool = false
    ) throws -> (CutoutSessionStateHandle, DeviceSessionTransport, TransportSink) {
        let state = CutoutSessionStateHandle()
        let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "NF2557", nowMs: 0).token)
        _ = state.connectionLinkEstablished(token: token)
        var frame = Data(repeating: 0, count: 42)
        frame.replaceSubrange(0..<4, with: [0xdc, 0x5a, 0x5c, 38])
        frame.replaceSubrange(28..<30, with: [0xa7, 0xf8])
        if falcon {
            frame = Data([
                0x55, 0xaa, 0x17, 0x75, 0, 0, 0, 0x76, 0x02, 0xee, 0xfb, 0x64, 0xf4, 0x94, 0x14, 0x81, 0, 9, 0, 0x18,
                0x5a, 0x5a, 0x5a, 0x5a,
            ])
        }
        _ = state.observeConnectionNotification(token: token, bytes: frame)
        if falcon {
            _ = state.observeBegodeNameProbeForAttempt(token: token)
            _ = state.observeConnectionNotification(token: token, bytes: Data("NAME=Falcon".utf8))
        }
        _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
        let sink = TransportSink()
        let transport = makeTransport(state, token: token, sink: sink, writeLimit: writeLimit, clock: clock)
        _ = try transport.handleLinkUp(at: MonotonicMilliseconds(1))
        transport.handleNotificationStateUpdate(channel: .bluetooth16(0xffe1), isNotifying: true, error: nil)
        _ = try transport.handleNotification(bytes: frame, channel: .bluetooth16(0xffe1), at: MonotonicMilliseconds(2))
        sink.receipts.removeAll()
        sink.writes.removeAll()
        sink.submittedWrites.removeAll()
        return (state, transport, sink)
    }

    private func makeReadyVescTransport() throws -> (CutoutSessionStateHandle, DeviceSessionTransport, TransportSink) {
        let state = CutoutSessionStateHandle()
        let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "VESC", nowMs: 0).token)
        _ = state.connectionLinkEstablished(token: token)
        _ = state.observeConnectionNotification(token: token, bytes: vescFirmwareFrame())
        _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
        let sink = TransportSink()
        let transport = makeTransport(state, token: token, sink: sink, writeLimit: 64)
        let startup = try transport.handleLinkUp(at: MonotonicMilliseconds(1))
        XCTAssertFalse(
            startup.operations.contains { operation in
                guard case .writeWithoutResponseWithOperationID(_, let bytes, _) = operation else { return false }
                return bytes.count >= 3 && bytes[2] == 14
            },
            "Unqualified VESC LinkUp must not issue a Motor Config read"
        )
        transport.handleNotificationStateUpdate(channel: .vescNordicUartNotify, isNotifying: true, error: nil)
        _ = try transport.handleNotification(
            bytes: vescFirmwareFrame(), channel: .vescNordicUartNotify, at: MonotonicMilliseconds(2))
        let qualified = try transport.handleNotification(
            bytes: controllerValuesFrame(), channel: .vescNordicUartNotify, at: MonotonicMilliseconds(2))
        XCTAssertTrue(
            qualified.operations.contains { operation in
                guard case .writeWithoutResponseWithOperationID(_, let bytes, _) = operation else { return false }
                return bytes.count >= 3 && bytes[2] == 14
            },
            "VESC 7.00 and controller identity admit the owned Motor Config read that this fixture answers"
        )
        let motorReadback = try transport.handleNotification(
            bytes: vescMotorConfigFrame(), channel: .vescNordicUartNotify, at: MonotonicMilliseconds(3))
        XCTAssertTrue(
            motorReadback.operations.contains { operation in
                guard case .writeWithoutResponseWithOperationID(_, let bytes, _) = operation else { return false }
                return bytes.count >= 3 && bytes[2] == 17
            },
            "The serialized firmware inventory proceeds from Motor Config to App Config"
        )
        _ = try transport.handleNotification(
            bytes: vescAppConfigFrame(), channel: .vescNordicUartNotify, at: MonotonicMilliseconds(3))
        sink.receipts.removeAll()
        sink.writes.removeAll()
        sink.submittedWrites.removeAll()
        return (state, transport, sink)
    }

    func testQueuedSettingReportsSubmittedWhenNativeQueueFlushes() throws {
        try queue.sync {
            let (state, transport, sink) = try makeReadyTransport()
            defer { transport.invalidate() }
            sink.dispositions = [.queued]
            let step = try transport.submitSetting(
                .highBeam, value: .boolean(value: true), at: MonotonicMilliseconds(3))
            let submittedSetting = try XCTUnwrap(state.settings().setting(for: .highBeam))
            let write = try XCTUnwrap(step.actions.first(where: { $0.kind == .write }))
            XCTAssertEqual(write.operationID, submittedSetting.requestId)
            let correlatedOperations = step.operations.filter { operation in
                if case .writeWithoutResponseWithOperationID = operation { return true }
                return false
            }
            XCTAssertEqual(correlatedOperations.count, sink.writes.count)
            for operation in correlatedOperations {
                guard case .writeWithoutResponseWithOperationID(_, _, let operationID) = operation else {
                    XCTFail("expected an operation-correlated write")
                    continue
                }
                XCTAssertEqual(operationID, submittedSetting.requestId)
            }
            XCTAssertEqual(submittedSetting.transport, .queued)
            transport.handlePeripheralIsReadyToSendWithoutResponse()
            let setting = try XCTUnwrap(state.settings().setting(for: .highBeam))
            XCTAssertEqual(setting.transport, .submitted)
            XCTAssertEqual(setting.status, .sentWithoutConfirmation)
            XCTAssertNil(setting.current)
            XCTAssertTrue(
                transport.records.contains { record in
                    if case .writeReceipt(_, _, .submitted) = record { return true }
                    return false
                })
        }
    }

    func testStandardEskateSettingsKeepReadbackAndPerControlRestrictionsThroughNativeTransport() throws {
        try queue.sync {
            let (state, transport, sink) = try makeReadyVescTransport()
            defer { transport.invalidate() }
            let noApp = vescFrame(
                [36, 101, 0, 2, 0] + Array("No app".utf8) + Array(repeating: 0, count: 14)
                    + [0, 0, 0] + Array(repeating: 0, count: 33))
            _ = try transport.handleNotification(
                bytes: noApp, channel: .vescNordicUartNotify, at: MonotonicMilliseconds(4))
            XCTAssertTrue(state.configureConnectionVehicleKind(token: transport.token, kind: .eskate))
            XCTAssertEqual(state.deviceSessionSnapshot().identity?.vehicleKind, .eskate)
            let snapshot = state.settings()
            XCTAssertEqual(snapshot.settingDescriptors.count, 75)
            XCTAssertEqual(snapshot.settings.count, 75)
            XCTAssertTrue(snapshot.settingDescriptors.allSatisfy { $0.access == .readOnly })
            XCTAssertTrue(snapshot.settingDescriptors.allSatisfy { $0.applyEffect == .immediate })
            XCTAssertTrue(snapshot.settingDescriptors.allSatisfy { $0.completion == .matchingReadback })
            XCTAssertTrue(snapshot.settings.allSatisfy { $0.current != nil && $0.requested == nil })
            XCTAssertNil(snapshot.descriptor(for: .pwmTiltback), "Standard firmware does not imply a Refloat catalog")
            XCTAssertEqual(snapshot.setting(for: .controllerId)?.current, .number(value: 0))
            let restrictions: [(DeviceSettingID, String)] = [
                (.controllerId, "controller_identity"),
                (.canBaudRate, "transport_selection"),
                (.applicationToUse, "hardware_endpoint"),
                (.imuType, "imu_hardware"),
                (.bmsLimitMode, "multiple_selection"),
                (.motorDriveCurrentLimit, "disengaged_evidence"),
            ]
            for (id, reason) in restrictions {
                XCTAssertEqual(snapshot.descriptor(for: id)?.helpKey, "vesc.settings.read_only.\(reason)")
            }
            sink.writes.removeAll()
            sink.submittedWrites.removeAll()
            XCTAssertThrowsError(
                try transport.submitSetting(.controllerId, value: .number(value: 1), at: MonotonicMilliseconds(5))
            ) { error in
                XCTAssertEqual(error as? DeviceSettingSubmissionError, .ReadOnly)
            }
            XCTAssertTrue(sink.writes.isEmpty, "A read-only refusal must not reach the native writer")
            XCTAssertTrue(sink.submittedWrites.isEmpty)
            XCTAssertNil(state.settings().setting(for: .controllerId)?.requested)
        }
    }

    func testRejectedCorrelatedInitialConfigReadSettlesRustReadSlot() throws {
        try queue.sync {
            let (state, transport, sink) = try makeReadyVescTransport()
            defer { transport.invalidate() }
            sink.dispositions = [.rejected]
            // Firmware inventory is complete. Positive application evidence now emits
            // the initial correlated Refloat config read in this very notification step.
            let step = try transport.handleNotification(
                bytes: refloatInfoFrame(), channel: .vescNordicUartNotify, at: MonotonicMilliseconds(4))
            let readOperationID = try XCTUnwrap(
                step.operations.compactMap { operation -> UInt64? in
                    guard case .writeWithoutResponseWithOperationID(_, let bytes, let operationID) = operation,
                        bytes.count >= 3, bytes[2] == 93
                    else { return nil }
                    return operationID
                }.first)
            XCTAssertTrue(
                transport.records.contains { record in
                    if case .writeReceipt(_, _, .rejected) = record { return true }
                    return false
                })
            XCTAssertFalse(
                state.settingReadTransportIsCurrent(
                    token: transport.token, operationId: readOperationID, monotonicMs: 100))
            sink.dispositions = [.rejected]
            let retry = try transport.handleNotification(
                bytes: controllerValuesFrame(), channel: .vescNordicUartNotify, at: MonotonicMilliseconds(5))
            let retryID = try XCTUnwrap(
                retry.operations.compactMap { operation -> UInt64? in
                    guard case .writeWithoutResponseWithOperationID(_, let bytes, let operationID) = operation,
                        bytes.count >= 3, bytes[2] == 93
                    else { return nil }
                    return operationID
                }.first)
            XCTAssertNotEqual(retryID, readOperationID)
            let noFurtherRetry = try transport.handleNotification(
                bytes: controllerValuesFrame(), channel: .vescNordicUartNotify, at: MonotonicMilliseconds(6))
            XCTAssertFalse(
                noFurtherRetry.operations.contains { operation in
                    if case .writeWithoutResponseWithOperationID(_, let bytes, _) = operation {
                        return bytes.count >= 3 && bytes[2] == 93
                    }
                    return false
                }, "a permanently rejected initial read gets at most one automatic retry")
        }
    }

    func testCancelledCorrelatedInitialConfigReadSettlesRustReadSlot() throws {
        try queue.sync {
            let (state, transport, sink) = try makeReadyVescTransport()
            sink.dispositions = [.queued]
            // Firmware inventory is complete. Positive application evidence now emits
            // the initial correlated Refloat config read in this very notification step.
            let step = try transport.handleNotification(
                bytes: refloatInfoFrame(), channel: .vescNordicUartNotify, at: MonotonicMilliseconds(4))
            let readOperationID = try XCTUnwrap(
                step.operations.compactMap { operation -> UInt64? in
                    guard case .writeWithoutResponseWithOperationID(_, let bytes, let operationID) = operation,
                        bytes.count >= 3, bytes[2] == 93
                    else { return nil }
                    return operationID
                }.first)
            sink.cancelQueuedWrites()
            XCTAssertTrue(
                transport.records.contains { record in
                    if case .writeReceipt(_, _, .cancelled) = record { return true }
                    return false
                })
            XCTAssertFalse(
                state.settingReadTransportIsCurrent(
                    token: transport.token, operationId: readOperationID, monotonicMs: 100))
            let retry = try transport.handleNotification(
                bytes: controllerValuesFrame(), channel: .vescNordicUartNotify, at: MonotonicMilliseconds(5))
            let retryID = try XCTUnwrap(
                retry.operations.compactMap { operation -> UInt64? in
                    guard case .writeWithoutResponseWithOperationID(_, let bytes, let operationID) = operation,
                        bytes.count >= 3, bytes[2] == 93
                    else { return nil }
                    return operationID
                }.first)
            XCTAssertNotEqual(retryID, readOperationID)
            transport.invalidate()
        }
    }

    func testQueuedSettingExpiresAtActualFlushWithoutWriting() throws {
        try queue.sync {
            let now = Mutex<UInt64>(100)
            let (state, transport, sink) = try makeReadyTransport(
                writeLimit: 64, clock: MonotonicClock(now: { MonotonicMilliseconds(now.withLock { $0 }) }))
            defer { transport.invalidate() }
            sink.dispositions = [.queued]
            _ = try transport.submitSetting(.voltageCorrection, value: .number(value: 10), at: MonotonicMilliseconds(3))
            now.withLock { $0 = 2_003 }
            transport.handlePeripheralIsReadyToSendWithoutResponse()
            XCTAssertTrue(sink.submittedWrites.isEmpty)
            XCTAssertEqual(state.settings().setting(for: .voltageCorrection)?.transport, .cancelled)
        }
    }

    func testReplacedQueuedSettingCannotWriteButCurrentSiblingCan() throws {
        try queue.sync {
            let (state, transport, sink) = try makeReadyTransport(writeLimit: 64)
            defer { transport.invalidate() }
            sink.dispositions = [.queued, .queued, .queued]
            _ = try transport.submitSetting(.displayBrightness, value: .number(value: 10), at: MonotonicMilliseconds(3))
            _ = try transport.submitSetting(.pedalAngle, value: .number(value: 10), at: MonotonicMilliseconds(4))
            _ = try transport.submitSetting(.displayBrightness, value: .number(value: 20), at: MonotonicMilliseconds(5))
            let expected = Array(sink.writes.suffix(2))
            transport.handlePeripheralIsReadyToSendWithoutResponse()
            XCTAssertEqual(sink.submittedWrites, expected)
            XCTAssertEqual(state.settings().setting(for: .displayBrightness)?.transport, .submitted)
            XCTAssertEqual(state.settings().setting(for: .pedalAngle)?.transport, .submitted)
        }
    }

    func testDeferredStageHasSameIdentityAndLateRejectionFailsSetting() throws {
        try queue.sync {
            let (state, transport, sink) = try makeReadyTransport(writeLimit: 64, falcon: true)
            defer { transport.invalidate() }
            let initial = try transport.submitSetting(
                .maximumSpeed, value: .number(value: 300), at: MonotonicMilliseconds(3))
            let request = try XCTUnwrap(state.settings().setting(for: .maximumSpeed)?.requestId)
            XCTAssertEqual(initial.actions.first(where: { $0.kind == .write })?.operationID, request)
            XCTAssertEqual(state.settings().setting(for: .maximumSpeed)?.transport, .queued)
            sink.dispositions = [.rejected]
            let later = try transport.handleTick(at: MonotonicMilliseconds(103))
            XCTAssertEqual(
                later.actions.first(where: { $0.kind == .write && $0.operationID == request })?.operationID, request)
            XCTAssertEqual(state.settings().setting(for: .maximumSpeed)?.transport, .rejected)
            XCTAssertEqual(state.settings().setting(for: .maximumSpeed)?.status, .failed)
        }
    }

    func testBackpressureDoesNotSuspendSubmittedSettingTimeout() throws {
        try queue.sync {
            let now = Mutex<UInt64>(100)
            let (state, transport, sink) = try makeReadyTransport(
                writeLimit: 64, clock: MonotonicClock(now: { MonotonicMilliseconds(now.withLock { $0 }) }))
            defer { transport.invalidate() }
            _ = try transport.submitSetting(.displayBrightness, value: .number(value: 10), at: MonotonicMilliseconds(3))
            XCTAssertEqual(state.settings().setting(for: .displayBrightness)?.transport, .submitted)
            let writes = sink.writes
            sink.canSend = false
            now.withLock { $0 = 2_100 }
            transport.handleTimer()
            XCTAssertEqual(state.settings().setting(for: .displayBrightness)?.status, .timedOut)
            XCTAssertEqual(sink.writes, writes)
        }
    }

    func testPassiveTelemetryTransportHasNoIdleClockUpdates() async throws {
        let clockReads = TransportClockReadCount()
        let (_, transport, sink) = try queue.sync {
            try makeReadyTransport(
                clock: MonotonicClock(now: {
                    clockReads.increment()
                    return MonotonicMilliseconds(100)
                }))
        }
        let before = clockReads.value
        try await Task.sleep(for: .milliseconds(250))
        queue.sync {
            let after = clockReads.value
            XCTAssertEqual(after, before, "passive transport must not fire an idle timer")
            XCTAssertTrue(sink.writes.isEmpty)
            transport.invalidate()
        }
    }

    func testInactiveSettingsPresentationPreservesTimeoutAndCatchesUpOnActivation() throws {
        try queue.sync {
            let now = Mutex<UInt64>(100)
            let (state, transport, sink) = try makeReadyTransport(
                clock: MonotonicClock(now: { MonotonicMilliseconds(now.withLock { $0 }) }))
            defer { transport.invalidate() }
            var published: [DeviceSettings] = []
            transport.onSettingsChange = { published.append($0) }
            transport.setPresentationActive(false)
            _ = try transport.submitSetting(.displayBrightness, value: .number(value: 10), at: MonotonicMilliseconds(3))
            XCTAssertEqual(state.settings().setting(for: .displayBrightness)?.transport, .submitted)
            XCTAssertTrue(published.isEmpty)

            sink.canSend = false
            now.withLock { $0 = 2_100 }
            transport.handleTimer()
            XCTAssertEqual(state.settings().setting(for: .displayBrightness)?.status, .timedOut)
            XCTAssertTrue(published.isEmpty, "settings deadlines must not require visible presentation")

            transport.setPresentationActive(true)
            XCTAssertEqual(published.count, 1)
            XCTAssertEqual(published.last?.setting(for: .displayBrightness)?.status, .timedOut)
            transport.setPresentationActive(true)
            XCTAssertEqual(published.count, 1, "repeated active observations must not republish unchanged settings")
        }
    }

    func testUncorrelatedActionUsesConnectionGuardAndRetiredAttemptCannotFlush() throws {
        try queue.sync {
            let (state, transport, sink) = try makeReadyTransport(writeLimit: 64)
            defer { transport.invalidate() }
            let action = try transport.submitAction(.horn, at: MonotonicMilliseconds(3))
            XCTAssertTrue(action.actions.filter { $0.kind == .write }.allSatisfy { $0.operationID == nil })
            XCTAssertFalse(sink.submittedWrites.isEmpty)
            sink.dispositions = [.queued]
            _ = try transport.submitSetting(.highBeam, value: .boolean(value: true), at: MonotonicMilliseconds(4))
            let submitted = sink.submittedWrites
            _ = state.beginConnectionAttempt(platformIdentifier: "B", nowMs: 5)
            sink.peripheralIsReadyToSendWithoutResponse()
            XCTAssertEqual(sink.submittedWrites, submitted)
        }
    }

    func testChunkReceiptsAggregateSettingTransportStatus() throws {
        try queue.sync {
            let cases: [([CoreBluetoothWriteDisposition], MobileSettingTransportStatusDto)] = [
                ([.submitted, .queued], .queued),
                ([.queued, .submitted], .queued),
                ([.submitted, .rejected], .rejected),
                ([.rejected, .submitted], .rejected),
            ]
            for (dispositions, expected) in cases {
                let (state, transport, sink) = try makeReadyTransport(writeLimit: 5)
                defer { transport.invalidate() }
                sink.dispositions = dispositions
                _ = try transport.submitSetting(.highBeam, value: .boolean(value: true), at: MonotonicMilliseconds(3))
                XCTAssertFalse(sink.writes.isEmpty)
                XCTAssertEqual(state.settings().setting(for: .highBeam)?.transport, expected)
                transport.handlePeripheralIsReadyToSendWithoutResponse()
                let setting = try XCTUnwrap(state.settings().setting(for: .highBeam))
                XCTAssertEqual(setting.transport, expected == .queued ? .submitted : .rejected)
                XCTAssertEqual(setting.status, expected == .queued ? .sentWithoutConfirmation : .failed)
            }
        }
    }

    func testOldReceiptCannotChangeRetryOfSameSettingAtSameTimestamp() throws {
        try queue.sync {
            let (state, transport, sink) = try makeReadyTransport()
            defer { transport.invalidate() }
            sink.dispositions = [.queued, .queued]
            _ = try transport.submitSetting(.highBeam, value: .boolean(value: true), at: MonotonicMilliseconds(3))
            let oldID = state.settings().setting(for: .highBeam)?.requestId
            _ = try transport.submitSetting(.highBeam, value: .boolean(value: false), at: MonotonicMilliseconds(3))
            XCTAssertNotEqual(oldID, state.settings().setting(for: .highBeam)?.requestId)
            sink.receipts[0](.rejected)
            XCTAssertEqual(state.settings().setting(for: .highBeam)?.transport, .queued)
            sink.receipts[1](.submitted)
            sink.receipts[0](.submitted)
            let setting = try XCTUnwrap(state.settings().setting(for: .highBeam))
            XCTAssertEqual(setting.transport, .submitted)
            XCTAssertEqual(setting.requested, .boolean(value: false))
        }
    }

    func testInvalidationCancelsQueuedWritesAndIgnoresLateReceipts() throws {
        try queue.sync {
            let (state, transport, sink) = try makeReadyTransport()
            sink.dispositions = [.queued]
            _ = try transport.submitSetting(.highBeam, value: .boolean(value: true), at: MonotonicMilliseconds(3))
            let lateReceipt = try XCTUnwrap(sink.receipts.first)
            transport.invalidate()
            XCTAssertEqual(sink.clears, 1)
            XCTAssertEqual(state.settings().setting(for: .highBeam)?.transport, .cancelled)
            lateReceipt(.submitted)
            XCTAssertEqual(state.settings().setting(for: .highBeam)?.transport, .cancelled)
            XCTAssertThrowsError(
                try transport.submitSetting(.highBeam, value: .boolean(value: false), at: MonotonicMilliseconds(4)))
        }
    }

    func testInvalidRetryLeavesExistingQueuedRequestIntact() throws {
        try queue.sync {
            let (state, transport, sink) = try makeReadyTransport()
            defer { transport.invalidate() }
            sink.dispositions = [.queued]
            _ = try transport.submitSetting(.highBeam, value: .boolean(value: true), at: MonotonicMilliseconds(3))
            var published: DeviceSettings?
            transport.onSettingsChange = { published = $0 }
            XCTAssertThrowsError(
                try transport.submitSetting(.highBeam, value: .number(value: 999), at: MonotonicMilliseconds(4)))
            let queued = try XCTUnwrap(state.settings().setting(for: .highBeam))
            XCTAssertEqual(queued.transport, .queued)
            XCTAssertNil(published, "An invalid retry changes neither the Rust snapshot nor its publication")
            sink.receipts[0](.submitted)
            XCTAssertEqual(state.settings().setting(for: .highBeam)?.transport, .submitted)
        }
    }

    func testReplacementConnectionIgnoresQueuedWriteReceipt() throws {
        try queue.sync {
            let (state, transport, sink) = try makeReadyTransport()
            defer { transport.invalidate() }
            sink.dispositions = [.queued]
            _ = try transport.submitSetting(.highBeam, value: .boolean(value: true), at: MonotonicMilliseconds(3))
            _ = state.beginConnectionAttempt(platformIdentifier: "B", nowMs: 4)
            let before = state.settings()
            sink.receipts[0](.submitted)
            XCTAssertEqual(state.settings(), before)
        }
    }

    func testSettingWithNoPlannedWriteIsRejected() throws {
        try queue.sync {
            let (state, transport, sink) = try makeReadyTransport(writeLimit: 0)
            defer { transport.invalidate() }
            _ = try transport.submitSetting(.highBeam, value: .boolean(value: true), at: MonotonicMilliseconds(3))
            XCTAssertTrue(sink.writes.isEmpty)
            XCTAssertEqual(state.settings().setting(for: .highBeam)?.transport, .rejected)
        }
    }

    func testNativeQueuePreservesOlderWritesOnOverflowAndReportsFlush() {
        let writes = CoreBluetoothWriteQueue(capacity: 2)
        var submitted: [Int] = []
        var receipts = [[CoreBluetoothWriteDisposition]](repeating: [], count: 3)
        for index in 0..<3 {
            let disposition = writes.submit(
                canSend: { false }, write: { submitted.append(index) }, onReceipt: { receipts[index].append($0) })
            XCTAssertEqual(disposition, index < 2 ? .queued : .rejected)
        }
        XCTAssertTrue(submitted.isEmpty)
        var allowance = 1
        writes.flush {
            defer { allowance -= 1 }
            return allowance > 0
        }
        XCTAssertEqual(submitted, [0])
        XCTAssertEqual(receipts, [[.queued, .submitted], [.queued], [.rejected]])
        writes.flush { true }
        XCTAssertEqual(submitted, [0, 1])
        XCTAssertEqual(receipts, [[.queued, .submitted], [.queued, .submitted], [.rejected]])
    }

    func testNativeQueueClearCancelsEveryPendingWriteExactlyOnce() {
        let writes = CoreBluetoothWriteQueue(capacity: 2)
        var receipts: [CoreBluetoothWriteDisposition] = []
        _ = writes.submit(
            canSend: { false }, write: { XCTFail("Cancelled write executed") }, onReceipt: { receipts.append($0) })
        writes.clear()
        writes.clear()
        writes.flush { true }
        XCTAssertEqual(receipts, [.queued, .cancelled])
    }

    func testGenericVescDefersRequestsUntilSubscriptionAndRejectsReplacementCallbacks() throws {
        try queue.sync {
            let state = CutoutSessionStateHandle()
            let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "A", nowMs: 0).token)
            _ = state.connectionLinkEstablished(token: token)
            _ = state.observeConnectionNotification(token: token, bytes: vescReply)
            _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
            let sink = TransportSink()
            let transport = makeTransport(state, token: token, sink: sink)
            let step = try transport.handleLinkUp(at: MonotonicMilliseconds(1))
            XCTAssertEqual(step.connectionAttempt, token)
            XCTAssertFalse(sink.subscriptions.isEmpty)
            XCTAssertTrue(sink.writes.isEmpty)
            _ = state.beginConnectionAttempt(platformIdentifier: "B", nowMs: 2)
            XCTAssertEqual(step.connectionAttempt, token)
            transport.handleNotificationStateUpdate(channel: .vescNordicUartNotify, isNotifying: true, error: nil)
            XCTAssertTrue(sink.writes.isEmpty)
            XCTAssertThrowsError(try transport.handleTick(at: MonotonicMilliseconds(3)))
            XCTAssertTrue(sink.writes.isEmpty)
            transport.invalidate()
            XCTAssertEqual(sink.clears, 0, "retiring A must not clear B's native write queue")

        }
    }

    func testGenericTransportUsesOneSettingsOwnerAndOrdinaryVerificationMode() throws {
        try queue.sync {
            let state = CutoutSessionStateHandle()
            let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "A", nowMs: 0).token)
            _ = state.connectionLinkEstablished(token: token)
            var frame = Data(repeating: 0, count: 42)
            frame.replaceSubrange(0..<4, with: [0xdc, 0x5a, 0x5c, 38])
            frame.replaceSubrange(28..<30, with: [0xa7, 0xf8])
            _ = state.observeConnectionNotification(token: token, bytes: frame)
            _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
            let sink = TransportSink()
            let transport = makeTransport(state, token: token, sink: sink)
            _ = try transport.handleLinkUp(at: MonotonicMilliseconds(1))
            transport.handleNotificationStateUpdate(channel: .bluetooth16(0xffe1), isNotifying: true, error: nil)
            _ = try transport.handleNotification(
                bytes: frame, channel: .bluetooth16(0xffe1), at: MonotonicMilliseconds(2))
            _ = try transport.submitSetting(.highBeam, value: .boolean(value: true), at: MonotonicMilliseconds(3))
            let controls = state.settings()
            let highBeam = try XCTUnwrap(controls.setting(for: .highBeam))
            XCTAssertEqual(controls.connection.token, token)
            XCTAssertEqual(controls.defaultChargeProfile?.profileId, 43)
            XCTAssertEqual(controls.defaultChargeProfile?.sessionId, token.generation)
            XCTAssertEqual(controls.defaultChargeProfile?.chargeFlowVerification, .unverified)
            XCTAssertEqual(highBeam.requested, .boolean(value: true))
            XCTAssertEqual(highBeam.status, .sentWithoutConfirmation)
            XCTAssertNil(highBeam.current)
            let count = sink.writes.count
            XCTAssertThrowsError(
                try transport.submitSetting(.tiltbackSpeed, value: .number(value: 99), at: MonotonicMilliseconds(4))
            ) { error in
                XCTAssertEqual(error as? DeviceSettingSubmissionError, .InvalidValue)
            }
            XCTAssertEqual(sink.writes.count, count)
            _ = try transport.submitSetting(.tiltbackSpeed, value: .number(value: 400), at: MonotonicMilliseconds(5))
            XCTAssertEqual(sink.writes.count, count + 1)
            XCTAssertFalse(state.settings().validationAuthorized)
            transport.invalidate()

        }
    }

    func testAdapterDoesNotRetainItsOperationSink() throws {
        try queue.sync {
            let state = CutoutSessionStateHandle()
            let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "A", nowMs: 0).token)
            var sink: TransportSink? = TransportSink()
            weak var reference: TransportSink?
            reference = sink
            let transport = makeTransport(state, token: token, sink: try XCTUnwrap(sink))
            sink = nil
            XCTAssertNil(reference)
            transport.invalidate()

        }
    }

    func testAlreadyEnabledNotificationsDoNotStrandSettingWrites() throws {
        try queue.sync {
            let state = CutoutSessionStateHandle()
            let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "NF2557", nowMs: 0).token)
            _ = state.connectionLinkEstablished(token: token)
            var frame = Data(repeating: 0, count: 42)
            frame.replaceSubrange(0..<4, with: [0xdc, 0x5a, 0x5c, 38])
            frame.replaceSubrange(28..<30, with: [0xa7, 0xf8])
            _ = state.observeConnectionNotification(token: token, bytes: frame)
            _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
            let sink = TransportSink()
            let transport = makeTransport(state, token: token, sink: sink)
            defer { transport.invalidate() }
            // Detection already enabled this characteristic. The native sink
            // acknowledges the existing subscription without a new BLE callback.
            sink.onSubscribe = { [weak transport] channel in
                transport?.handleNotificationStateUpdate(channel: channel, isNotifying: true, error: nil)
            }
            _ = try transport.handleLinkUp(at: MonotonicMilliseconds(1))
            _ = try transport.handleNotification(
                bytes: frame, channel: .bluetooth16(0xffe1), at: MonotonicMilliseconds(2))
            let before = sink.writes.count
            _ = try transport.submitSetting(.highBeam, value: .boolean(value: true), at: MonotonicMilliseconds(3))
            XCTAssertEqual(
                sink.writes.count, before + 1, "On must reach the transport, not remain queued behind subscription")
            _ = try transport.submitSetting(.highBeam, value: .boolean(value: false), at: MonotonicMilliseconds(4))
            XCTAssertEqual(sink.writes.count, before + 2)
            let highBeam = try XCTUnwrap(state.settings().setting(for: .highBeam))
            XCTAssertEqual(highBeam.requested, .boolean(value: false))
            XCTAssertNil(highBeam.current, "A write-only setting must not invent readback")
        }
    }

    func testUnreadySubscriptionRejectsControlsWithoutDeferringThem() throws {
        try queue.sync {
            let state = CutoutSessionStateHandle()
            let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "NF2557", nowMs: 0).token)
            _ = state.connectionLinkEstablished(token: token)
            var frame = Data(repeating: 0, count: 42)
            frame.replaceSubrange(0..<4, with: [0xdc, 0x5a, 0x5c, 38])
            frame.replaceSubrange(28..<30, with: [0xa7, 0xf8])
            _ = state.observeConnectionNotification(token: token, bytes: frame)
            _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
            let sink = TransportSink()
            let transport = makeTransport(state, token: token, sink: sink)
            defer { transport.invalidate() }
            _ = try transport.handleLinkUp(at: MonotonicMilliseconds(1))
            _ = try transport.handleNotification(
                bytes: frame, channel: .bluetooth16(0xffe1), at: MonotonicMilliseconds(2))
            let before = state.settings()
            XCTAssertThrowsError(
                try transport.submitSetting(.highBeam, value: .boolean(value: true), at: MonotonicMilliseconds(3))
            ) {
                XCTAssertEqual($0 as? DeviceSettingSubmissionError, .ConnectionUnavailable)
            }
            XCTAssertThrowsError(try transport.submitAction(.horn, at: MonotonicMilliseconds(4))) {
                XCTAssertEqual($0 as? DeviceActionSubmissionError, .ConnectionUnavailable)
            }
            XCTAssertEqual(state.settings().settings, before.settings)
            XCTAssertEqual(state.settings().actions, before.actions)
            XCTAssertTrue(sink.writes.isEmpty)
            transport.handleNotificationStateUpdate(channel: .bluetooth16(0xffe1), isNotifying: true, error: nil)
            XCTAssertTrue(sink.writes.isEmpty, "The rejected setting command must not execute after subscription")
            XCTAssertNil(state.settings().setting(for: .highBeam)?.requested)
        }
    }

    func testDisabledNotificationReportsSubscriptionFailure() throws {
        try queue.sync {
            let state = CutoutSessionStateHandle()
            let token = try XCTUnwrap(state.beginConnectionAttempt(platformIdentifier: "A", nowMs: 0).token)
            _ = state.connectionLinkEstablished(token: token)
            _ = state.observeConnectionNotification(token: token, bytes: vescReply)
            _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
            let sink = TransportSink()
            let transport = makeTransport(state, token: token, sink: sink)
            _ = try transport.handleLinkUp(at: MonotonicMilliseconds(1))
            var failedChannel: BluetoothUuid?
            transport.onSubscriptionFailure = { channel, error in
                XCTAssertNil(error)
                failedChannel = channel
            }
            transport.handleNotificationStateUpdate(
                channel: .vescNordicUartNotify,
                isNotifying: false,
                error: nil
            )
            XCTAssertEqual(failedChannel, .vescNordicUartNotify)
        }
    }

    func testPlannerDistinguishesWriteWithResponse() {
        let planner = CoreBluetoothTransportPlanner(writeLimit: TransportWriteLimitBytes(20))
        let dto = MobileSessionOutputDto(
            kind: .write,
            channel: BluetoothUuid.vescNordicUartWrite.bytes,
            bytes: Data([0x01, 0x02, 0x03]),
            writeMode: .withResponse,
            operationId: 9,
            applicationQuery: nil,
            phoneDrive: nil,
            ingest: nil,
            faultHistoryReadback: nil,
            bmsSnapshot: nil,
            rawTelemetry: nil,
            vescRealtimeTelemetry: false,
            veteranProtocolModelId: nil
        )
        let planned = planner.plan(action: SessionAction(dto))
        XCTAssertEqual(
            planned,
            [
                .writeWithResponseWithOperationID(
                    channel: .vescNordicUartWrite,
                    bytes: Data([0x01, 0x02, 0x03]),
                    operationID: 9
                )
            ]
        )
    }

    private func veteranAeroFrame(
        centivolts: UInt16,
        speedDeciKmh: Int16,
        temperatureCentiC: Int16,
        pwmDecipermille: Int16
    ) -> Data {
        var frame = Data(repeating: 0, count: 42)
        frame.replaceSubrange(0..<4, with: [0xdc, 0x5a, 0x5c, 38])
        frame.replaceSubrange(4..<6, with: [UInt8(centivolts >> 8), UInt8(truncatingIfNeeded: centivolts)])
        let speedBits = UInt16(bitPattern: speedDeciKmh)
        frame.replaceSubrange(6..<8, with: [UInt8(speedBits >> 8), UInt8(truncatingIfNeeded: speedBits)])
        let tempBits = UInt16(bitPattern: temperatureCentiC)
        frame.replaceSubrange(18..<20, with: [UInt8(tempBits >> 8), UInt8(truncatingIfNeeded: tempBits)])
        frame.replaceSubrange(28..<30, with: [0xa7, 0xf8])
        let pwmBits = UInt16(bitPattern: pwmDecipermille)
        frame.replaceSubrange(34..<36, with: [UInt8(pwmBits >> 8), UInt8(truncatingIfNeeded: pwmBits)])
        return frame
    }

    private func makeReadyVeteranAeroTransport(
        state: CutoutSessionStateHandle,
        platformIdentifier: String,
        initialFrame: Data,
        nowMs: UInt64,
        clock: MonotonicClock
    ) throws -> (ConnectionAttemptToken, DeviceSessionTransport, TransportSink) {
        let token = try XCTUnwrap(
            state.beginConnectionAttempt(platformIdentifier: platformIdentifier, nowMs: nowMs).token)
        _ = state.connectionLinkEstablished(token: token)
        _ = state.observeConnectionNotification(token: token, bytes: initialFrame)
        _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: nowMs + 1)
        let sink = TransportSink()
        let transport = makeTransport(state, token: token, sink: sink, writeLimit: 20, clock: clock)
        _ = try transport.handleLinkUp(at: MonotonicMilliseconds(nowMs + 1))
        transport.handleNotificationStateUpdate(channel: .bluetooth16(0xffe1), isNotifying: true, error: nil)
        sink.receipts.removeAll()
        sink.writes.removeAll()
        sink.submittedWrites.removeAll()
        return (token, transport, sink)
    }

    func testDeviceCockpitTrackingAndResetsThroughVerifiedTelemetryIngestion() throws {
        try queue.sync {
            let state = CutoutSessionStateHandle()
            let emptyPeaks = MobileRideSessionPeaksDto(
                maxSpeedMmPerS: nil,
                minHeadroomPermille: nil,
                peakPwmPermille: nil,
                startBatteryPercent: nil,
                latestBatteryPercent: nil,
                batteryUsedPercent: nil,
                maxPowerMilliwatts: nil,
                maxTemperatureMillicelsius: nil
            )
            XCTAssertEqual(state.deviceCockpitSessionPeaks(), emptyPeaks)
            XCTAssertTrue(
                state.deviceCockpitHeadroomTrace(
                    nowMs: 1_000, staleAfterMs: 3_000, alarmThresholdPermille: 200
                ).points.isEmpty)

            let frame1 = veteranAeroFrame(
                centivolts: 10_876, speedDeciKmh: 360, temperatureCentiC: 4_200, pwmDecipermille: 3_000)
            let (token1, transport1, sink1) = try makeReadyVeteranAeroTransport(
                state: state,
                platformIdentifier: "NF2557-A",
                initialFrame: frame1,
                nowMs: 0,
                clock: MonotonicClock(now: { MonotonicMilliseconds(1_000) })
            )
            defer {
                transport1.invalidate()
                _ = sink1
            }

            // Detection and link-up do not record cockpit samples before verified telemetry ingestion.
            XCTAssertEqual(state.deviceCockpitSessionPeaks(), emptyPeaks)

            _ = try transport1.handleNotification(
                bytes: frame1, channel: .bluetooth16(0xffe1), at: MonotonicMilliseconds(1_000))
            let firstTrace = state.deviceCockpitHeadroomTrace(
                nowMs: 1_100, staleAfterMs: 3_000, alarmThresholdPermille: 200)
            XCTAssertFalse(firstTrace.isStale)
            XCTAssertEqual(firstTrace.latestHeadroomPermille, 700)
            XCTAssertEqual(firstTrace.trend, .steady)
            XCTAssertEqual(firstTrace.points.count, 1)
            XCTAssertEqual(firstTrace.points[0].headroomPermille, 700)
            XCTAssertFalse(firstTrace.points[0].connectedToPrevious)

            let firstPeaks = state.deviceCockpitSessionPeaks()
            XCTAssertEqual(firstPeaks.maxSpeedMmPerS, 10_000)
            XCTAssertEqual(firstPeaks.minHeadroomPermille, 700)
            XCTAssertEqual(firstPeaks.peakPwmPermille, 300)
            XCTAssertEqual(firstPeaks.startBatteryPercent, 47)
            XCTAssertEqual(firstPeaks.latestBatteryPercent, 47)
            XCTAssertEqual(firstPeaks.batteryUsedPercent, 0)
            XCTAssertEqual(firstPeaks.maxTemperatureMillicelsius, 42_000)

            // 2.0s dropout gap breaks line continuity and updates peaks and alarm trend.
            let frame2 = veteranAeroFrame(
                centivolts: 10_795, speedDeciKmh: 540, temperatureCentiC: 4_750, pwmDecipermille: 8_200)
            _ = try transport1.handleNotification(
                bytes: frame2, channel: .bluetooth16(0xffe1), at: MonotonicMilliseconds(3_000))

            let gapTrace = state.deviceCockpitHeadroomTrace(
                nowMs: 3_100, staleAfterMs: 3_000, alarmThresholdPermille: 200)
            XCTAssertFalse(gapTrace.isStale)
            XCTAssertEqual(gapTrace.latestHeadroomPermille, 180)
            XCTAssertEqual(gapTrace.trend, .nearLimit)
            XCTAssertEqual(gapTrace.points.count, 2)
            XCTAssertEqual(gapTrace.points[1].headroomPermille, 180)
            XCTAssertFalse(gapTrace.points[1].connectedToPrevious)

            let staleTrace = state.deviceCockpitHeadroomTrace(
                nowMs: 7_000, staleAfterMs: 3_000, alarmThresholdPermille: 200)
            XCTAssertTrue(staleTrace.isStale)
            XCTAssertNil(staleTrace.latestHeadroomPermille)
            XCTAssertEqual(staleTrace.trend, .unavailable)
            XCTAssertEqual(staleTrace.trailingGapMs, 4_000)

            let secondPeaks = state.deviceCockpitSessionPeaks()
            XCTAssertEqual(secondPeaks.maxSpeedMmPerS, 15_000)
            XCTAssertEqual(secondPeaks.minHeadroomPermille, 180)
            XCTAssertEqual(secondPeaks.peakPwmPermille, 820)
            XCTAssertEqual(secondPeaks.startBatteryPercent, 47)
            XCTAssertEqual(secondPeaks.latestBatteryPercent, 44)
            XCTAssertEqual(secondPeaks.batteryUsedPercent, 3)
            XCTAssertEqual(secondPeaks.maxTemperatureMillicelsius, 47_500)

            // Explicit reset clears trace and peaks while keeping the current attempt active.
            state.resetDeviceCockpit()
            XCTAssertEqual(state.deviceCockpitSessionPeaks(), emptyPeaks)
            let resetTrace = state.deviceCockpitHeadroomTrace(
                nowMs: 3_100, staleAfterMs: 3_000, alarmThresholdPermille: 200)
            XCTAssertTrue(resetTrace.points.isEmpty)
            XCTAssertNil(resetTrace.latestHeadroomPermille)
            XCTAssertEqual(resetTrace.trend, .unavailable)

            _ = try transport1.handleNotification(
                bytes: frame1, channel: .bluetooth16(0xffe1), at: MonotonicMilliseconds(4_000))
            XCTAssertEqual(state.deviceCockpitSessionPeaks().maxSpeedMmPerS, 10_000)
            XCTAssertEqual(
                state.deviceCockpitHeadroomTrace(
                    nowMs: 4_050, staleAfterMs: 3_000, alarmThresholdPermille: 200
                ).latestHeadroomPermille,
                700)

            // Attempt replacement resets cockpit state and fences the retired transport.
            let frame3 = veteranAeroFrame(
                centivolts: 10_876, speedDeciKmh: 360, temperatureCentiC: 4_000, pwmDecipermille: 4_000)
            let (token2, transport2, sink2) = try makeReadyVeteranAeroTransport(
                state: state,
                platformIdentifier: "NF2557-B",
                initialFrame: frame3,
                nowMs: 4_100,
                clock: MonotonicClock(now: { MonotonicMilliseconds(4_200) })
            )
            defer {
                transport2.invalidate()
                _ = sink2
            }
            XCTAssertNotEqual(token1, token2)
            XCTAssertEqual(state.deviceCockpitSessionPeaks(), emptyPeaks)
            XCTAssertTrue(
                state.deviceCockpitHeadroomTrace(
                    nowMs: 4_100, staleAfterMs: 3_000, alarmThresholdPermille: 200
                ).points.isEmpty)

            XCTAssertThrowsError(
                try transport1.handleNotification(
                    bytes: frame2, channel: .bluetooth16(0xffe1), at: MonotonicMilliseconds(4_150))
            ) { error in
                XCTAssertEqual(error as? DeviceSettingSubmissionError, .ConnectionUnavailable)
            }
            XCTAssertEqual(state.deviceCockpitSessionPeaks(), emptyPeaks)

            _ = try transport2.handleNotification(
                bytes: frame3, channel: .bluetooth16(0xffe1), at: MonotonicMilliseconds(4_200))
            XCTAssertEqual(
                state.deviceCockpitHeadroomTrace(
                    nowMs: 4_250, staleAfterMs: 3_000, alarmThresholdPermille: 200
                ).latestHeadroomPermille,
                600)
            XCTAssertEqual(state.deviceCockpitSessionPeaks().peakPwmPermille, 400)

            // Disconnect resets cockpit history and rejects subsequent notifications.
            _ = state.disconnectConnectionAttempt()
            XCTAssertEqual(state.deviceCockpitSessionPeaks(), emptyPeaks)
            let disconnectedTrace = state.deviceCockpitHeadroomTrace(
                nowMs: 4_250, staleAfterMs: 3_000, alarmThresholdPermille: 200)
            XCTAssertTrue(disconnectedTrace.points.isEmpty)
            XCTAssertNil(disconnectedTrace.latestHeadroomPermille)
            XCTAssertEqual(disconnectedTrace.trend, .unavailable)

            XCTAssertThrowsError(
                try transport2.handleNotification(
                    bytes: frame3, channel: .bluetooth16(0xffe1), at: MonotonicMilliseconds(4_300))
            ) { error in
                XCTAssertEqual(error as? DeviceSettingSubmissionError, .ConnectionUnavailable)
            }
            XCTAssertEqual(state.deviceCockpitSessionPeaks(), emptyPeaks)
        }
    }
}

private final class TransportSink: CoreBluetoothOperationSink {
    var subscriptions: [BluetoothUuid] = []
    var writes: [Data] = []
    var clears = 0
    var onSubscribe: ((BluetoothUuid) -> Void)?
    var dispositions: [CoreBluetoothWriteDisposition] = []
    var receipts: [(CoreBluetoothWriteDisposition) -> Void] = []
    var submittedWrites: [Data] = []
    var priorities: [CoreBluetoothWritePriority] = []
    var canSend = true
    private var pending: [(Data, () -> Bool, (CoreBluetoothWriteDisposition) -> Void)] = []
    func canSubmitWithoutResponse() -> Bool { canSend }
    func subscribe(channel: BluetoothUuid) {
        subscriptions.append(channel)
        onSubscribe?(channel)
    }
    func writeWithoutResponse(
        channel: BluetoothUuid, bytes: Data, priority: CoreBluetoothWritePriority, isCurrent: @escaping () -> Bool,
        onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition {
        guard isCurrent() else {
            onReceipt(.cancelled)
            return .cancelled
        }
        writes.append(bytes)
        priorities.append(priority)
        receipts.append(onReceipt)
        let disposition = dispositions.isEmpty ? .submitted : dispositions.removeFirst()
        if disposition == .queued { pending.append((bytes, isCurrent, onReceipt)) }
        if disposition == .submitted { submittedWrites.append(bytes) }
        onReceipt(disposition)
        return disposition
    }
    func disconnect() {}
    func peripheralIsReadyToSendWithoutResponse() {
        let queued = pending
        pending.removeAll()
        receipts.removeAll()
        for (bytes, isCurrent, receipt) in queued {
            if isCurrent() {
                submittedWrites.append(bytes)
                receipt(.submitted)
            } else {
                receipt(.cancelled)
            }
        }
    }
    func cancelQueuedWrites() {
        let queued = pending
        pending.removeAll()
        receipts.removeAll()
        for (_, _, receipt) in queued { receipt(.cancelled) }
    }
    func clearPendingWithoutResponseWrites() {
        clears += 1
        let pending = receipts
        self.pending.removeAll()
        receipts.removeAll()
        pending.forEach { $0(.cancelled) }
    }
}

private final class TransportClockReadCount: Sendable {
    private let count = Mutex(0)

    var value: Int { count.withLock { $0 } }

    func increment() {
        count.withLock { $0 += 1 }
    }
}
