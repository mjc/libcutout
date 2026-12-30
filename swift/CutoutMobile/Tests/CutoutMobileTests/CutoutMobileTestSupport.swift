import CutoutMobileFFI
import Foundation
import Synchronization
import XCTest

@testable import CutoutMobile

let testVescReplyBytes: [UInt8] = [
    2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104,
    0, 38, 208, 3,
]

let testVescReplyData = Data(testVescReplyBytes)

let testAeroIdentityFrame: Data = {
    var frame = Data(repeating: 0, count: 42)
    frame.replaceSubrange(0..<4, with: [0xdc, 0x5a, 0x5c, 38])
    frame.replaceSubrange(28..<30, with: [0xa7, 0xf8])
    return frame
}()

func crc16Xmodem(_ bytes: [UInt8]) -> UInt16 {
    var crc: UInt16 = 0
    for byte in bytes {
        crc ^= UInt16(byte) << 8
        for _ in 0..<8 {
            crc = crc & 0x8000 == 0 ? crc << 1 : (crc << 1) ^ 0x1021
        }
    }
    return crc
}

func vescFrame(_ payload: [UInt8]) -> Data {
    let crc = crc16Xmodem(payload)
    let header: [UInt8]
    if let shortLength = UInt8(exactly: payload.count) {
        header = [2, shortLength]
    } else {
        guard let longLength = UInt16(exactly: payload.count) else {
            fatalError("VESC test fixture exceeds the 16-bit long-frame size limit")
        }
        header = [3, UInt8(longLength >> 8), UInt8(truncatingIfNeeded: longLength)]
    }
    return Data(header + payload + [UInt8(crc >> 8), UInt8(truncatingIfNeeded: crc), 3])
}

enum TestStubDatabaseError: Error {
    case closed
}

final class TestMonotonicClock: Sendable {
    private let storage: Mutex<MonotonicMilliseconds>

    var now: MonotonicMilliseconds {
        get { storage.withLock { $0 } }
        set { storage.withLock { $0 = newValue } }
    }

    init(_ now: MonotonicMilliseconds) {
        storage = Mutex(now)
    }

    init(value: UInt64) {
        storage = Mutex(MonotonicMilliseconds(value))
    }

    func nowMs() -> UInt64 {
        storage.withLock(\.rawValue)
    }

    func advance(milliseconds: UInt64) {
        storage.withLock { $0 = MonotonicMilliseconds($0.rawValue &+ milliseconds) }
    }
}

actor TestCounter {
    private var current = 0

    func next() -> Int {
        current += 1
        return current
    }

    var value: Int { current }

    func count() -> Int { current }
}

actor TestValueCapture<Value: Sendable> {
    private var recorded: Value?

    func record(_ value: Value) {
        recorded = value
    }

    func value() -> Value? {
        recorded
    }
}

actor TestValuesCapture<Value: Sendable> {
    private var recorded: [Value] = []

    func record(_ value: Value) {
        recorded.append(value)
    }

    func values() -> [Value] {
        recorded
    }
}

actor TestAsyncGate<Value: Sendable> {
    private var didStart = false
    private var continuation: CheckedContinuation<Value, Never>?
    private var bufferedValue: Value?

    func wait() async -> Value {
        didStart = true
        if let bufferedValue {
            self.bufferedValue = nil
            return bufferedValue
        }
        return await withCheckedContinuation { continuation = $0 }
    }

    func started() -> Bool {
        didStart
    }

    func isOperationStarted() -> Bool {
        continuation != nil
    }

    func release(_ value: Value) {
        resume(returning: value)
    }

    func resume(returning value: Value) {
        if let continuation {
            self.continuation = nil
            continuation.resume(returning: value)
        } else {
            bufferedValue = value
        }
    }

    func waitUntilOperationStarted(timeout: Duration = .seconds(1)) async -> Bool {
        await withTaskGroup(of: Bool.self) { group in
            group.addTask {
                while !Task.isCancelled {
                    if await self.isOperationStarted() { return true }
                    await Task.yield()
                }
                return false
            }
            group.addTask {
                do {
                    try await Task.sleep(for: timeout)
                    return false
                } catch {
                    return true
                }
            }
            let result = await group.next() ?? false
            group.cancelAll()
            return result
        }
    }
}

final class RecordingCoreBluetoothOperationSink: CoreBluetoothOperationSink {
    enum Event: Equatable {
        case subscribe
        case write
    }

    private let writesChanged = NSCondition()
    private var recordedWrites: [Data] = []
    private var recordedEvents: [Event] = []
    var subscriptions: [BluetoothUuid] = []
    var clears = 0
    var onSubscribe: ((BluetoothUuid) -> Void)?
    var dispositions: [CoreBluetoothWriteDisposition] = []
    var deliveredReceipts: [CoreBluetoothWriteDisposition] = []
    var receipts: [(CoreBluetoothWriteDisposition) -> Void] = []
    var submittedWrites: [Data] = []
    var priorities: [CoreBluetoothWritePriority] = []
    var canSend = true
    private var pending: [(Data, () -> Bool, (CoreBluetoothWriteDisposition) -> Void)] = []

    var writes: [Data] {
        get {
            writesChanged.lock()
            defer { writesChanged.unlock() }
            return recordedWrites
        }
        set {
            writesChanged.lock()
            recordedWrites = newValue
            writesChanged.broadcast()
            writesChanged.unlock()
        }
    }

    var events: [Event] {
        get {
            writesChanged.lock()
            defer { writesChanged.unlock() }
            return recordedEvents
        }
        set {
            writesChanged.lock()
            recordedEvents = newValue
            writesChanged.unlock()
        }
    }

    func canSubmitWithoutResponse() -> Bool { canSend }

    func subscribe(channel: BluetoothUuid) {
        writesChanged.lock()
        recordedEvents.append(.subscribe)
        subscriptions.append(channel)
        writesChanged.unlock()
        onSubscribe?(channel)
    }

    func writeWithoutResponse(
        channel _: BluetoothUuid,
        bytes: Data,
        priority: CoreBluetoothWritePriority,
        isCurrent: @escaping () -> Bool,
        onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition {
        let trackedReceipt: (CoreBluetoothWriteDisposition) -> Void = { [weak self] disposition in
            self?.deliveredReceipts.append(disposition)
            onReceipt(disposition)
        }
        guard isCurrent() else {
            trackedReceipt(.cancelled)
            return .cancelled
        }
        writesChanged.lock()
        recordedWrites.append(bytes)
        recordedEvents.append(.write)
        writesChanged.broadcast()
        writesChanged.unlock()
        priorities.append(priority)
        receipts.append(trackedReceipt)
        let disposition = dispositions.isEmpty ? .submitted : dispositions.removeFirst()
        if disposition == .queued { pending.append((bytes, isCurrent, trackedReceipt)) }
        if disposition == .submitted { submittedWrites.append(bytes) }
        trackedReceipt(disposition)
        return disposition
    }

    func disconnect() {}

    func waitForWrites(_ expectedCount: Int, timeout: TimeInterval) -> Bool {
        writesChanged.lock()
        defer { writesChanged.unlock() }
        let deadline = Date().addingTimeInterval(timeout)
        while recordedWrites.count < expectedCount {
            if !writesChanged.wait(until: deadline) {
                return recordedWrites.count >= expectedCount
            }
        }
        return true
    }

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
        let pendingReceipts = receipts
        pending.removeAll()
        receipts.removeAll()
        pendingReceipts.forEach { $0(.cancelled) }
    }
}

func makeTempDirectory(label: String = "CutoutMobileTests") throws -> URL {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(
        "\(label)-\(UUID().uuidString)",
        isDirectory: true
    )
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    return directory
}

func openTempRideDatabase(label: String) throws -> (URL, RideDatabaseHandle) {
    let directory = try makeTempDirectory(label: "CutoutMobile-\(label)")
    let database = try openRideDatabase(path: directory.appendingPathComponent("rides.sqlite").path)
    return (directory, database)
}

extension XCTestCase {
    func makeIsolatedDefaultsSuite(prefix: String = #function) throws -> (suiteName: String, defaults: UserDefaults) {
        let suiteName = "\(prefix)-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        addTeardownBlock {
            UserDefaults(suiteName: suiteName)?.removePersistentDomain(forName: suiteName)
        }
        return (suiteName, defaults)
    }

    func makeIsolatedDefaults(prefix: String = #function) throws -> UserDefaults {
        try makeIsolatedDefaultsSuite(prefix: prefix).defaults
    }
}
