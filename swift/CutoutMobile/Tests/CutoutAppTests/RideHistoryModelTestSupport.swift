import CutoutMobileFFI
import Foundation
import XCTest

@testable import CutoutApp
@testable import CutoutMobile

@MainActor
final class RideHistoryAvailability {
    var isAvailable = true
}

final class StubRideHistoryQuery: FixtureRideHistoryQuerying, @unchecked Sendable {
    final class PageGate: @unchecked Sendable {
        let started = XCTestExpectation(description: "history page started")
        let finished = XCTestExpectation(description: "history page finished")
        private let releaseSignal = DispatchSemaphore(value: 0)

        func waitForRelease() {
            started.fulfill()
            releaseSignal.wait()
            finished.fulfill()
        }

        func release() { releaseSignal.signal() }
    }

    let summaries: [MobileRideMapHistorySummaryDto]
    var timelineError: MobileRideMapError?
    var measurementsError: MobileRideMapError?
    var musicError: MobileRideMapError?
    var projectionGate: PageGate?

    private let base: MobileRideMapState?
    private let failAfterRelease: Bool
    private let musicStatus: MobileMusicHistoryStatusDto
    private let filterMatchesInMemory: Bool
    private let lock = NSLock()
    private var shouldGateNextProjection = false
    private let projectionStarted = DispatchSemaphore(value: 0)
    private let projectionRelease = DispatchSemaphore(value: 0)
    private let projectionFinished = DispatchSemaphore(value: 0)
    private var shouldGateNextHistoryPage = false
    private var nextPageGate: PageGate?
    private var gatedHistoryPageRideIDs = [String]()
    private var historyPageCursorPresence = [Bool]()
    private let historyPageStarted = DispatchSemaphore(value: 0)
    private let historyPageRelease = DispatchSemaphore(value: 0)
    private let historyPageFinished = DispatchSemaphore(value: 0)
    private var historyPageFilters = [MobileRideHistoryFilterDto?]()
    private var supplementaryContextQueryCount = 0

    init(base: MobileRideMapState, failAfterRelease: Bool = false) {
        self.base = base
        self.summaries = []
        self.failAfterRelease = failAfterRelease
        self.musicStatus = .unavailable
        self.filterMatchesInMemory = true
    }

    init(
        summaries: [MobileRideMapHistorySummaryDto],
        musicStatus: MobileMusicHistoryStatusDto = .unavailable,
        filterMatchesInMemory: Bool = true
    ) {
        self.base = nil
        self.summaries = summaries
        self.failAfterRelease = false
        self.musicStatus = musicStatus
        self.filterMatchesInMemory = filterMatchesInMemory
    }

    convenience init(count: Int) {
        self.init(
            summaries: (0..<count).map { makeRideHistorySummary("ride-\($0)", pointCount: 1) },
            musicStatus: .unavailable,
            filterMatchesInMemory: true
        )
    }

    convenience init(rideID: String, pointCount: UInt64 = 0, musicStatus: MobileMusicHistoryStatusDto = .missing) {
        self.init(
            summaries: [makeRideHistorySummary(rideID, pointCount: pointCount)],
            musicStatus: musicStatus,
            filterMatchesInMemory: false
        )
    }

    var supplementaryContextQueryCountSnapshot: Int {
        lock.withLock { supplementaryContextQueryCount }
    }

    var gatedHistoryPageRideIDsSnapshot: [String] {
        lock.withLock { gatedHistoryPageRideIDs }
    }

    var historyPageFiltersSnapshot: [MobileRideHistoryFilterDto?] {
        lock.withLock { historyPageFilters }
    }

    var historyFilterSnapshots: [MobileRideHistoryFilterDto] {
        lock.withLock { historyPageFilters.compactMap { $0 } }
    }

    var historyPageCursorPresenceSnapshot: [Bool] {
        lock.withLock { historyPageCursorPresence }
    }

    func gateNextPage() -> PageGate {
        let gate = PageGate()
        lock.withLock { nextPageGate = gate }
        return gate
    }

    func projectStoredPoints(
        rideID: String,
        budget: UInt32,
        viewport: MobileGeoBoundsDto?,
        privacy: MobileRideMapRoutePrivacyPolicy,
        cancellation: MobileRideMapProjectionCancellation?
    ) throws -> MobileRideMapRouteProjection {
        if let base {
            let shouldGate = lock.withLock {
                defer { shouldGateNextProjection = false }
                return shouldGateNextProjection
            }
            let result = Result {
                try base.projectStoredPoints(
                    rideID: rideID, budget: budget, viewport: viewport,
                    privacy: privacy, cancellation: cancellation
                )
            }
            if shouldGate {
                projectionStarted.signal()
                projectionRelease.wait()
                defer { projectionFinished.signal() }
                if failAfterRelease {
                    throw MobileRideMapError.storageError("late gated viewport failure")
                }
            }
            return try result.get()
        }

        projectionGate?.waitForRelease()
        if Task.isCancelled || cancellation?.isCancelled == true {
            throw MobileRideMapError.cancelled
        }
        guard let index = summaries.firstIndex(where: { $0.rideID == rideID }) else {
            throw MobileRideMapError.rideNotFound
        }
        guard summaries[index].summary.pointCount > 0 else {
            return emptyRouteProjection(presence: .emptyRide)
        }
        return MobileRideMapRouteProjection(
            points: [
                MobileRideMapRouteDisplayPoint(
                    sequence: UInt64(index), segmentId: 1,
                    latitudeDegrees: 39.7 + Double(index) * 0.001, longitudeDegrees: -104.9,
                    privacyClass: .precise
                )
            ],
            segments: [], sourcePointCount: 1, sourceSegmentCount: 1,
            candidatePointCount: 1, candidateSegmentCount: 0,
            displayedSegmentCount: 0, backgroundGapCount: 0, presence: .visible
        )
    }

    func storedMusicHistoryAsync(rideID: String) async throws -> MobileMusicHistoryDto {
        if let base {
            return try await base.storedMusicHistoryAsync(rideID: rideID)
        }
        if let musicError { throw musicError }
        return MobileMusicHistoryDto(status: musicStatus, events: [])
    }

    func storedHistoryVehicleOptions() throws -> [MobileRideMapHistoryVehicleOptionDto] {
        try base?.storedHistoryVehicleOptions() ?? []
    }

    func storedHistoryRide(rideID: String) throws -> MobileRideMapHistorySummaryDto? {
        if let base { return try base.storedHistoryRide(rideID: rideID) }
        return summaries.first { $0.rideID == rideID }
    }

    func storedHistoryRide(
        rideID: String,
        filter: MobileRideHistoryFilterDto
    ) throws -> MobileRideMapHistorySummaryDto? {
        if let base { return try base.storedHistoryRide(rideID: rideID, filter: filter) }
        guard let summary = summaries.first(where: { $0.rideID == rideID }) else { return nil }
        guard filterMatchesInMemory else { return summary }
        guard filter.createdAfterMilliseconds.map({ summary.createdAtMilliseconds >= $0 }) ?? true,
            filter.vehicleIdentity == nil,
            filter.searchText.map({ summary.rideID.localizedCaseInsensitiveContains($0) }) ?? true
        else { return nil }
        return summary
    }

    func storedHistoryPage(
        cursor: MobileRideCursorDto?,
        limit: UInt32,
        filter: MobileRideHistoryFilterDto?
    ) throws -> MobileRideMapHistoryPageDto {
        let page: MobileRideMapHistoryPageDto
        if let base {
            page = try base.storedHistoryPage(cursor: cursor, limit: limit, filter: filter)
        } else {
            let start = min(Int(cursor?.createdAtMilliseconds ?? 0), summaries.count)
            let end = min(start + Int(limit), summaries.count)
            page = MobileRideMapHistoryPageDto(
                summaries: Array(summaries[start..<end]),
                nextCursor: end < summaries.count
                    ? MobileRideCursorDto(
                        createdAtMilliseconds: UInt64(end),
                        rideId: MobileRideIdDto(bytes: Data(repeating: 0, count: 16))
                    ) : nil
            )
        }
        let (shouldGate, gate): (Bool, PageGate?) = lock.withLock {
            historyPageFilters.append(filter)
            historyPageCursorPresence.append(cursor != nil)
            let shouldGate = shouldGateNextHistoryPage
            shouldGateNextHistoryPage = false
            if shouldGate { gatedHistoryPageRideIDs = page.summaries.map(\.rideID) }
            let gate = nextPageGate
            nextPageGate = nil
            return (shouldGate, gate)
        }
        if shouldGate {
            historyPageStarted.signal()
            historyPageRelease.wait()
            historyPageFinished.signal()
        }
        gate?.waitForRelease()
        return page
    }

    func storedPointsAfter(
        rideId: String,
        afterCursor: UInt64?,
        limit: UInt32
    ) throws -> MobileRideMapPointBatchDto {
        guard let base else { return MobileRideMapPointBatchDto(points: [], nextCursor: nil, hasMore: false) }
        return try base.storedPointsAfter(rideId: rideId, afterCursor: afterCursor, limit: limit)
    }

    func projectRideDetailTimeline(
        rideID: String,
        maxPoints: UInt32
    ) throws -> MobileProjectedRideDetailTimelineDto {
        if let base { return try base.projectRideDetailTimeline(rideID: rideID, maxPoints: maxPoints) }
        if let timelineError { throw timelineError }
        return MobileProjectedRideDetailTimelineDto(
            timeline: MobileRideDetailTimelineDto(
                points: [], totalDurationMs: 0, gapCount: 0, gapThresholdMs: 5_000
            ),
            originWallClockMs: 0,
            aggregates: MobileRideDetailTelemetryAggregatesDto(
                maxSpeedMmPerS: nil, averageSpeedMmPerS: nil, maxPwmPermille: nil,
                peakPwmHeldMs: nil, elevationGainMm: nil, elevationLossMm: nil,
                maxTemperatureMc: nil, batteryStartPercent: nil, batteryEndPercent: nil,
                batteryUsedPercent: nil, maxPitchMillidegrees: nil, maxAccelMilliG: nil,
                cruiseSharePermille: 0, fastSharePermille: 0, sendSharePermille: 0, unknownSharePermille: 0
            )
        )
    }

    func projectRideDetailMeasurements(rideID: String) throws -> MobileRideMeasurementsDto? {
        _ = rideID
        if base != nil { return nil }
        if let measurementsError { throw measurementsError }
        return mobileAnalyzeRideMeasurements(samples: [])
    }

    func rideHistoryRollup(
        period: MobileRideHistoryPeriodDto,
        nowWallClockMs: UInt64,
        filter: MobileRideHistoryFilterDto
    ) throws -> MobileRideHistoryRollupDto {
        guard let base else {
            return MobileRideHistoryRollupDto(
                rideCount: 0, totalDistanceMm: 0, totalDurationMs: 0,
                longestRideMm: nil, peakSpeedMmPerS: nil, averageSpeedMmPerS: nil
            )
        }
        return try base.rideHistoryRollup(period: period, nowWallClockMs: nowWallClockMs, filter: filter)
    }

    func rideHistoryAnalytics(
        nowWallClockMs: UInt64,
        filter: MobileRideHistoryFilterDto
    ) throws -> MobileRideHistoryAnalyticsDto {
        guard let base else {
            return MobileRideHistoryAnalyticsDto(
                weeklyBuckets: [],
                personalRecords: MobileRideHistoryPersonalRecordsDto(
                    longestRideId: nil, longestRideMm: nil, fastestRideId: nil,
                    fastestSpeedMmPerS: nil, mostClimbRideId: nil, mostClimbMm: nil
                )
            )
        }
        return try base.rideHistoryAnalytics(nowWallClockMs: nowWallClockMs, filter: filter)
    }

    func projectRouteThumbnails(
        rideIDs: [String],
        maxPointsPerRide: UInt32
    ) throws -> [String: [MobileRouteThumbnailPointDto]] {
        guard let base else { return [:] }
        return try base.projectRouteThumbnails(rideIDs: rideIDs, maxPointsPerRide: maxPointsPerRide)
    }

    func projectStoredHistoryContext(
        filter: MobileRideHistoryFilterDto,
        selectedRideID: String?,
        budget: MobileRideMapHistoryContextBudget,
        viewport: MobileGeoBoundsDto?,
        privacy: MobileRideMapRoutePrivacyPolicy
    ) throws -> MobileRideMapHistoryContextProjection {
        guard let base else { throw MobileRideMapError.rideNotFound }
        lock.withLock { supplementaryContextQueryCount += 1 }
        return try base.projectStoredHistoryContext(
            filter: filter, selectedRideID: selectedRideID,
            budget: budget, viewport: viewport, privacy: privacy
        )
    }

    func armNextProjection() { lock.withLock { shouldGateNextProjection = true } }
    func releaseGatedProjection() { projectionRelease.signal() }
    func waitUntilGatedProjectionStarts() async -> Bool { await waitForSignal(projectionStarted) }
    func waitUntilGatedProjectionFinishes() async -> Bool { await waitForSignal(projectionFinished) }

    func armNextHistoryPage() { lock.withLock { shouldGateNextHistoryPage = true } }
    func releaseGatedHistoryPage() { historyPageRelease.signal() }
    func waitUntilGatedHistoryPageStarts() async -> Bool { await waitForSignal(historyPageStarted) }
    func waitUntilGatedHistoryPageFinishes() async -> Bool { await waitForSignal(historyPageFinished) }

    func resetHistoryPageSnapshots() {
        lock.withLock {
            historyPageFilters.removeAll(keepingCapacity: true)
            historyPageCursorPresence.removeAll(keepingCapacity: true)
        }
    }

    func waitUntilHistoryPageFilter(_ searchText: String) async -> Bool {
        let deadline = ContinuousClock.now + .seconds(5)
        while ContinuousClock.now < deadline {
            if historyPageFiltersSnapshot.contains(where: { $0?.searchText == searchText }) {
                return true
            }
            try? await Task.sleep(for: .milliseconds(1))
        }
        return false
    }

    @MainActor
    private func waitForSignal(_ semaphore: DispatchSemaphore) async -> Bool {
        await withCheckedContinuation { continuation in
            DispatchQueue.global().async {
                continuation.resume(returning: semaphore.wait(timeout: .now() + 5) == .success)
            }
        }
    }
}
