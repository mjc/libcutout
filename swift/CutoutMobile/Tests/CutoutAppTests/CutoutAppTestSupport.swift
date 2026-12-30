import CutoutMobileFFI
import Foundation
import Synchronization
import XCTest

@testable import CutoutApp
@testable import CutoutMobile

// Shared SwiftPM-only test support for `CutoutAppTests`.
// IMPORTANT: Files compiled into Xcode's `CutoutAppIOSUnitTests` target MUST NOT reference this file.

// MARK: - Async synchronization primitives

actor TestAsyncGate {
    private let entered: XCTestExpectation?
    private let stickyRelease: Bool
    private var hasEntered = false
    private var isReleased = false
    private var waiters = [CheckedContinuation<Void, Never>]()
    private var entryWaiters = [CheckedContinuation<Void, Never>]()

    init(entered: XCTestExpectation? = nil, stickyRelease: Bool = false) {
        self.entered = entered
        self.stickyRelease = stickyRelease
    }

    func suspend() async {
        hasEntered = true
        entered?.fulfill()
        entryWaiters.forEach { $0.resume() }
        entryWaiters.removeAll()
        if stickyRelease && isReleased { return }
        await withCheckedContinuation { waiters.append($0) }
    }

    func waitUntilStarted() async {
        if hasEntered { return }
        await withCheckedContinuation { entryWaiters.append($0) }
    }

    func release() {
        if stickyRelease {
            isReleased = true
            waiters.forEach { $0.resume() }
            waiters.removeAll()
            return
        }
        guard !waiters.isEmpty else { return }
        waiters.removeFirst().resume()
    }
}

actor TestValueGate<Value: Sendable> {
    private var waiters = [CheckedContinuation<Value, Never>]()
    private var startedWaiters = [CheckedContinuation<Void, Never>]()
    private var countWaiters = [(target: Int, continuation: CheckedContinuation<Void, Never>)]()

    func next() async -> Value {
        await withCheckedContinuation { continuation in
            waiters.append(continuation)
            startedWaiters.forEach { $0.resume() }
            startedWaiters.removeAll()
            countWaiters.filter { waiters.count >= $0.target }.forEach { $0.continuation.resume() }
            countWaiters.removeAll { waiters.count >= $0.target }
        }
    }

    func waitUntilStarted() async {
        if !waiters.isEmpty { return }
        await withCheckedContinuation { startedWaiters.append($0) }
    }

    func waitForWaiterCount(_ target: Int) async {
        if waiters.count >= target { return }
        await withCheckedContinuation { countWaiters.append((target: target, continuation: $0)) }
    }

    func resumeOldest(with value: Value) {
        guard !waiters.isEmpty else { return }
        waiters.removeFirst().resume(returning: value)
    }
}

actor TestIndexedResultGate<Value: Sendable> {
    private var count = 0
    private var waiters = [Int: CheckedContinuation<Value, Error>]()
    private var countWaiters = [(target: Int, continuation: CheckedContinuation<Void, Never>)]()
    private let fallback: (@Sendable (Int) -> Value)?

    init(fallback: (@Sendable (Int) -> Value)? = nil) {
        self.fallback = fallback
    }

    func run() async throws -> Value {
        count += 1
        let current = count
        let ready = countWaiters.filter { $0.target <= current }
        countWaiters.removeAll { $0.target <= current }
        for waiter in ready { waiter.continuation.resume() }
        if let fallback, current > 2 {
            return fallback(current)
        }
        return try await withCheckedThrowingContinuation { waiters[current] = $0 }
    }

    func waitForCallCount(_ target: Int) async {
        if count >= target { return }
        await withCheckedContinuation { countWaiters.append((target: target, continuation: $0)) }
    }

    func release(_ index: Int, returning value: Value) {
        waiters.removeValue(forKey: index)?.resume(returning: value)
    }

    func callCount() -> Int { count }
}

actor TestCounter {
    private var value = 0
    private var waiters = [(target: Int, continuation: CheckedContinuation<Void, Never>)]()

    @discardableResult
    func record() -> Int {
        value += 1
        let ready = waiters.filter { $0.target <= value }
        waiters.removeAll { $0.target <= value }
        for waiter in ready { waiter.continuation.resume() }
        return value
    }

    func count() -> Int { value }

    func waitForCallCount(_ target: Int) async {
        if value >= target { return }
        await withCheckedContinuation { waiters.append((target: target, continuation: $0)) }
    }
}

actor TestCallLog<Value: Sendable> {
    private var recorded = [Value]()
    private var waiters = [CheckedContinuation<Void, Never>]()

    func record(_ value: Value) -> Int {
        recorded.append(value)
        let pending = waiters
        waiters.removeAll()
        for waiter in pending { waiter.resume() }
        return recorded.count
    }

    func values() -> [Value] { recorded }

    func waitForCall() async {
        if !recorded.isEmpty { return }
        await withCheckedContinuation { waiters.append($0) }
    }
}

actor TestSequence<Value: Sendable> {
    private var items: [Value]
    private let fallback: @Sendable () -> Value

    init(_ items: [Value], fallback: @escaping @Sendable () -> Value) {
        self.items = items
        self.fallback = fallback
    }

    func next() -> Value {
        items.isEmpty ? fallback() : items.removeFirst()
    }
}

// MARK: - Shared protocol fakes

actor StubChargingCredentialStore: ChargingCredentialStore {
    private var record: ChargingCredentialRecord?

    init(initial: ChargingCredentialRecord? = nil) {
        record = initial
    }

    func load() async throws -> ChargingCredentialRecord? { record }

    func beginRegistration() async throws -> Bool {
        guard record == nil else { return false }
        record = .registrationStarted
        return true
    }

    func save(_ credential: ChargingCommunityCredential) async throws {
        guard record == .registrationStarted else { throw ChargingCredentialStoreError.unavailable }
        record = .ready(credential)
    }

    func markDeletionPending(_ credential: ChargingCommunityCredential) async throws {
        guard record == .ready(credential) || record == .deletionPending(credential) else {
            throw ChargingCredentialStoreError.unavailable
        }
        record = .deletionPending(credential)
    }

    func finishDeletion(token: String) async throws {
        guard case .deletionPending(let credential) = record, credential.token == token else {
            throw ChargingCredentialStoreError.unavailable
        }
        record = .deleted
    }
}

final class StubLiveRideQuery: LiveRideQuerying {
    struct Stats: Sendable {
        var calls = 0
        var durationCalls = 0
        var active = 0
        var maxConcurrent = 0
        var budgets = [UInt32]()
        var liveTokenCancelled = false
        var durableTokenCancelled = false
    }

    enum ProjectionHoldMode: Sendable {
        case none
        case firstOnly
        case everyCallEmpty
    }

    let stats = Mutex(Stats())
    let release = DispatchSemaphore(value: 0)

    private let state: MobileRideMapState
    private let overrideSnapshot: Bool
    private let fixedSnapshot: MobileRideMapSnapshotDto?
    private let ignoreTimedSnapshots: Bool
    private let afterTimedSnapshot: (@Sendable () -> Void)?
    private let snapshotStarted: XCTestExpectation?
    private let snapshotFinished: XCTestExpectation?
    private let projectionMode: ProjectionHoldMode
    private let projectionStarted: XCTestExpectation?
    private let projectionFinished: XCTestExpectation?

    init(
        state: MobileRideMapState,
        heldSnapshot: MobileRideMapSnapshotDto? = nil,
        holdSnapshot: Bool = false,
        started: XCTestExpectation? = nil,
        finished: XCTestExpectation? = nil,
        projectionMode: ProjectionHoldMode = .none,
        ignoreTimedSnapshots: Bool = false,
        afterTimedSnapshot: (@Sendable () -> Void)? = nil
    ) {
        self.state = state
        self.overrideSnapshot = holdSnapshot || heldSnapshot != nil
        self.fixedSnapshot = heldSnapshot
        self.ignoreTimedSnapshots = ignoreTimedSnapshots
        self.afterTimedSnapshot = afterTimedSnapshot
        self.snapshotStarted = holdSnapshot ? started : nil
        self.snapshotFinished = holdSnapshot ? finished : nil
        self.projectionMode = projectionMode
        self.projectionStarted = holdSnapshot ? nil : started
        self.projectionFinished = holdSnapshot ? nil : finished
    }

    func currentSnapshot() -> MobileRideMapSnapshotDto? {
        if let snapshotStarted {
            snapshotStarted.fulfill()
            release.wait()
            snapshotFinished?.fulfill()
        }
        return overrideSnapshot ? fixedSnapshot : state.currentSnapshot()
    }

    func currentSnapshot(atMs: UInt64) -> MobileRideMapSnapshotDto? {
        stats.withLock { $0.durationCalls += 1 }
        guard !ignoreTimedSnapshots else { return nil }
        let snapshot = state.currentSnapshot(atMs: atMs)
        afterTimedSnapshot?()
        return snapshot
    }

    func projectCurrentRoutePoints(
        budget: UInt32,
        rideID: String?,
        viewport: MobileGeoBoundsDto?,
        privacy: MobileRideMapRoutePrivacyPolicy,
        durableCancellation: MobileRideMapProjectionCancellation?,
        liveCancellation: MobileLiveRideMapProjectionCancellation?
    ) throws -> MobileRideMapRouteProjection {
        let call = stats.withLock { stats in
            stats.calls += 1
            stats.active += 1
            stats.maxConcurrent = max(stats.maxConcurrent, stats.active)
            stats.budgets.append(budget)
            return stats.calls
        }
        defer { stats.withLock { $0.active -= 1 } }

        switch projectionMode {
        case .none:
            return try state.projectCurrentRoutePoints(
                budget: budget,
                rideID: rideID,
                viewport: viewport,
                privacy: privacy,
                durableCancellation: durableCancellation,
                liveCancellation: liveCancellation
            )
        case .firstOnly:
            if call == 1 {
                projectionStarted?.fulfill()
                release.wait()
                recordCancellations(rideID: rideID, durable: durableCancellation, live: liveCancellation)
            } else {
                projectionFinished?.fulfill()
            }
            let sequence = UInt64(call)
            return MobileRideMapRouteProjection(
                points: [
                    MobileRideMapRouteDisplayPoint(
                        sequence: sequence, segmentId: 1,
                        latitudeDegrees: 40, longitudeDegrees: -105, privacyClass: .precise
                    )
                ],
                segments: [], sourcePointCount: sequence, sourceSegmentCount: 1,
                candidatePointCount: 1, candidateSegmentCount: 0,
                displayedSegmentCount: 0, backgroundGapCount: 0, presence: .visible
            )
        case .everyCallEmpty:
            projectionStarted?.fulfill()
            release.wait()
            recordCancellations(rideID: rideID, durable: durableCancellation, live: liveCancellation)
            projectionFinished?.fulfill()
            return emptyRouteProjection(presence: .emptyRide)
        }
    }

    private func recordCancellations(
        rideID: String?,
        durable: MobileRideMapProjectionCancellation?,
        live: MobileLiveRideMapProjectionCancellation?
    ) {
        let liveCancelled = isCancelled { try state.projectPoints(budget: 1, cancellation: live) }
        let durableCancelled = isCancelled {
            try state.projectStoredPoints(rideID: rideID ?? "", budget: 1, cancellation: durable)
        }
        stats.withLock {
            $0.liveTokenCancelled = liveCancelled
            $0.durableTokenCancelled = durableCancelled
        }
    }

    private func isCancelled(_ operation: () throws -> MobileRideMapRouteProjection) -> Bool {
        do {
            _ = try operation()
            return false
        } catch {
            return error as? MobileRideMapError == .cancelled
        }
    }
}

// MARK: - Shared builders and waiters

func emptyRouteProjection(presence: MobileRideMapRoutePresence = .emptyRide) -> MobileRideMapRouteProjection {
    MobileRideMapRouteProjection(
        points: [], segments: [], sourcePointCount: 0, sourceSegmentCount: 0,
        candidatePointCount: 0, candidateSegmentCount: 0,
        displayedSegmentCount: 0, backgroundGapCount: 0, presence: presence
    )
}

func makeRideHistorySummary(
    _ rideID: String,
    pointCount: UInt64 = 0,
    durationMilliseconds: UInt64 = 0,
    segmentCount: UInt64 = 0
) -> MobileRideMapHistorySummaryDto {
    MobileRideMapHistorySummaryDto(
        rideID: rideID,
        state: .saved,
        summary: MobileRideMapSummaryDto(
            pointCount: pointCount,
            distanceMeters: 0,
            durationMilliseconds: durationMilliseconds
        ),
        segmentCount: segmentCount,
        createdAtMilliseconds: 0,
        candidateVehicle: nil,
        associatedVehicle: nil,
        associatedVehicleName: nil,
        telemetryState: .associatedNoTelemetry
    )
}

func openTempRideDatabase(
    label: String,
    fileName: String = "rides.sqlite"
) throws -> (directory: URL, database: RideDatabaseHandle) {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(
        "CutoutAppTests-\(label)-\(UUID().uuidString)",
        isDirectory: true
    )
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    let database = try openRideDatabase(path: directory.appendingPathComponent(fileName).path)
    return (directory, database)
}

func settleRideMapDecision(
    _ state: MobileRideMapState,
    _ decision: MobileRideMapDecisionDto,
    file: StaticString = #filePath,
    line: UInt = #line
) async -> MobileRideMapDecisionDto {
    guard case .pending = decision else { return decision }
    let deadline = ContinuousClock.now + .seconds(10)
    while ContinuousClock.now < deadline {
        if let terminal = state.pollLocationWrites().first {
            return terminal
        }
        if Task.isCancelled { break }
        try? await Task.sleep(for: .milliseconds(1))
    }
    XCTFail("timed out waiting for durable ride-map location outcome", file: file, line: line)
    return decision
}

func settleRideMapAdmission(
    _ state: MobileRideMapState,
    _ admission: MobileRideMapConnectionAdmission,
    file: StaticString = #filePath,
    line: UInt = #line
) async throws -> MobileRideMapSnapshotDto? {
    let deadline = ContinuousClock.now + .seconds(10)
    while ContinuousClock.now < deadline, !Task.isCancelled {
        switch try state.pollVerifiedConnectionAdmission(admission) {
        case .pending:
            try? await Task.sleep(for: .milliseconds(1))
        case .completed(let snapshot):
            return snapshot
        }
    }
    XCTFail("timed out waiting for verified ride-map admission", file: file, line: line)
    return nil
}

extension XCTestCase {
    func makeIsolatedDefaults(
        _ label: String = #function,
        clearBeforeUse: Bool = false
    ) throws -> UserDefaults {
        let suiteName = "\(type(of: self)).\(label).\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        if clearBeforeUse { defaults.removePersistentDomain(forName: suiteName) }
        addTeardownBlock { UserDefaults(suiteName: suiteName)?.removePersistentDomain(forName: suiteName) }
        return defaults
    }
}
