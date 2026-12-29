import CutoutMobile
import CutoutMobileFFI
import Foundation
import Observation

protocol RideHistoryQuerying: Sendable {
    func projectStoredPoints(
        rideID: String,
        budget: UInt32,
        viewport: MobileGeoBoundsDto?,
        privacy: MobileRideMapRoutePrivacyPolicy,
        cancellation: MobileRideMapProjectionCancellation?
    ) throws -> MobileRideMapRouteProjection
    func storedHistoryRide(rideID: String) throws -> MobileRideMapHistorySummaryDto?
    func storedHistoryRide(
        rideID: String,
        filter: MobileRideHistoryFilterDto
    ) throws -> MobileRideMapHistorySummaryDto?
    func storedHistoryPage(
        cursor: MobileRideCursorDto?,
        limit: UInt32,
        filter: MobileRideHistoryFilterDto?
    ) throws -> MobileRideMapHistoryPageDto
    func storedHistorySnapshot(
        cursor: MobileRideCursorDto?,
        limit: UInt32,
        nowWallClockMs: UInt64,
        filter: MobileRideHistoryFilterDto
    ) throws -> RideHistoryRefreshSnapshot
    func projectRouteThumbnails(
        rideIDs: [String],
        maxPointsPerRide: UInt32
    ) throws -> [String: [MobileRouteThumbnailPointDto]]
    func loadSelectedDetailBundle(
        rideID: String,
        routeBudget: UInt32,
        timelineMaxPoints: UInt32,
        cancellation: MobileRideMapProjectionCancellation?
    ) async throws -> MobileRideMapSelectedDetailBundle
}

extension MobileRideMapState: RideHistoryQuerying {
    func loadSelectedDetailBundle(
        rideID: String,
        routeBudget: UInt32,
        timelineMaxPoints: UInt32,
        cancellation: MobileRideMapProjectionCancellation?
    ) async throws -> MobileRideMapSelectedDetailBundle {
        try loadSelectedRideDetailBundle(
            rideID: rideID,
            routeBudget: routeBudget,
            timelineMaxPoints: timelineMaxPoints,
            cancellation: cancellation
        )
    }
}

@MainActor
@Observable
final class RideHistoryModel {
    enum DateFilter: String {
        case last30Days
        case allTime

        fileprivate var rustRange: MobileHistoryDateRangeDto {
            switch self {
            case .last30Days: .last30Days
            case .allTime: .allTime
            }
        }

        fileprivate init(_ rustRange: MobileHistoryDateRangeDto) {
            switch rustRange {
            case .last30Days: self = .last30Days
            case .allTime: self = .allTime
            }
        }
    }

    let owner = MobileRideHistoryOwner()
    private let stateProvider: @MainActor () -> (any RideHistoryQuerying)?
    private let dateProvider: @MainActor () -> Date
    private let storageErrorProvider: @MainActor () -> String?

    // OS/framework task and cancellation handles only; Rust owns all generations and validity.
    private var searchTask: Task<Void, Never>?
    private var loadTask: Task<Void, Never>?
    private var pageTask: Task<Void, Never>?
    private var selectionTask: Task<Void, Never>?
    private var selectionCancellation: MobileRideMapProjectionCancellation?
    private var viewportTask: Task<Void, Never>?
    private var viewportCancellation: MobileRideMapProjectionCancellation?
    private var thumbnailTask: Task<Void, Never>?

    private(set) var error: MobileRideMapError?
    private(set) var rides = [MobileRideMapHistorySummaryDto]()
    private(set) var weeklyBuckets = [MobileRideHistoryWeeklyBucketDto]()
    private(set) var selectedWeekBucket: MobileRideHistoryWeeklyBucketDto?
    private(set) var personalRecords: MobileRideHistoryPersonalRecordsDto?
    private(set) var periodRollups = [MobileRideHistoryPeriodDto: MobileRideHistoryRollupDto]()
    private(set) var canLoadMore = false
    var searchText = "" {
        didSet {
            guard owner.setSearchText(value: searchText) else { return }
            selectedWeekBucket = nil
            scheduleSearchReload()
        }
    }
    private(set) var dateFilter = DateFilter.last30Days
    private(set) var vehicleFilter: String?
    private(set) var includeShortRides = false
    private(set) var vehicleIdentities = [String]()
    private(set) var vehicleNames = [String: String]()
    private(set) var isLoading = false

    private(set) var routeError: MobileRideMapError?
    private(set) var detailRouteError: MobileRideMapError?
    private(set) var displayPoints = [MobileRideMapRouteDisplayPoint]()
    private(set) var cameraRegion: MobileRideMapCameraRegion?
    private(set) var endpointMetadata = MobileRideMapRouteEndpointMetadata.empty
    private(set) var segments = [MobileRideMapSegmentDisplayMetadata]()
    private(set) var backgroundGapCount: UInt64 = 0
    private(set) var pointsTruncated = false
    private(set) var segmentsOmittedByBudget = false
    private(set) var detailDisplayPoints = [MobileRideMapRouteDisplayPoint]()
    private(set) var detailSpeedColoredSegments = [MobileSpeedColoredRouteSegmentDto]()
    private(set) var detailRoutePresence = MobileRideMapRoutePresence.emptyRide
    private(set) var detailMusicTimeline = [MobileMusicRideEventDto]()
    private(set) var detailMusicTimelineUnavailable = false
    private(set) var detailMusicState: MobileMusicHistoryStateDto?
    private(set) var detailMusicError: MobileRideMapError?
    private(set) var detailTimeline: MobileRideDetailTimelineDto?
    private(set) var detailTimelineOriginWallClockMs: UInt64 = 0
    private(set) var detailAggregates: MobileRideDetailTelemetryAggregatesDto?
    private(set) var detailMeasurements: MobileRideMeasurementsDto?
    private(set) var detailAggregatesByRideID = [String: MobileRideDetailTelemetryAggregatesDto]()
    private(set) var routeThumbnailsByRideID = [String: [MobileRouteThumbnailPointDto]]()
    private(set) var detailProjectionRideID: String?
    private(set) var detailCameraRegion: MobileRideMapCameraRegion?
    private(set) var detailEndpointMetadata = MobileRideMapRouteEndpointMetadata.empty
    private(set) var detailSegments = [MobileRideMapSegmentDisplayMetadata]()
    private(set) var detailBackgroundGapCount: UInt64 = 0
    private(set) var detailCameraFitVersion: UInt64 = 0
    private(set) var cameraFitVersion: UInt64 = 0
    private(set) var detailPointsTruncated = false
    private(set) var detailSegmentsOmittedByBudget = false
    private(set) var projectionVersion: UInt64 = 0
    private(set) var detailProjectionVersion: UInt64 = 0
    private(set) var routeLoading = false
    private(set) var detailRouteLoading = false
    private(set) var selectedRideID: String?

    #if DEBUG
        /// Read-only fixture evidence formatted inside Rust.
        var uiTestHistoryReadback: String {
            owner.snapshot().uiTestReadback
        }
    #endif

    init(
        stateProvider: @escaping @MainActor () -> (any RideHistoryQuerying)?,
        dateProvider: @escaping @MainActor () -> Date = { Date() },
        storageErrorProvider: @escaping @MainActor () -> String? = { nil }
    ) {
        self.stateProvider = stateProvider
        self.dateProvider = dateProvider
        self.storageErrorProvider = storageErrorProvider
        syncFromOwner()
    }

    var knownRides: [MobileRideMapHistorySummaryDto] {
        rides
    }

    func reload(selecting requestedRideID: String? = nil) {
        cancelQueryAndProjectionTasks()
        let ticket = owner.beginReload(
            nowWallClockMs: currentWallClockMilliseconds,
            requestedRideId: requestedRideID,
            clearSelection: false,
            retainCount: 0
        )
        clearMusicMetadata()
        error = nil
        routeError = nil
        detailRouteError = nil
        syncFromOwner()

        if let storageError = storageErrorProvider() {
            failReload(ticket: ticket, error: .storageError(storageError))
            return
        }
        guard let state = stateProvider() else {
            failReload(ticket: ticket, error: .storageError("Rust ride database is unavailable"))
            return
        }

        let filter = ticket.filter
        let nowWallClockMs = ticket.nowWallClockMs
        let limit = ticket.limit
        let selectionToPreserve = ticket.selectionToPreserve
        loadTask = Task { [weak self] in
            do {
                let result = try await Self.runCancellableDetached(priority: .userInitiated) {
                    let snapshot = try state.storedHistorySnapshot(
                        cursor: nil,
                        limit: limit,
                        nowWallClockMs: nowWallClockMs,
                        filter: filter
                    )
                    var summaries = snapshot.page.summaries
                    var retainedRide: MobileRideMapHistorySummaryDto?
                    if let requestedRideID,
                        summaries.contains(where: { $0.rideID == requestedRideID }) == false
                    {
                        retainedRide = try state.storedHistoryRide(rideID: requestedRideID)
                    } else if let selectionToPreserve,
                        summaries.contains(where: { $0.rideID == selectionToPreserve }) == false
                    {
                        retainedRide = try state.storedHistoryRide(
                            rideID: selectionToPreserve,
                            filter: filter
                        )
                    }
                    if let retainedRide {
                        let insertionIndex =
                            summaries.firstIndex {
                                $0.createdAtMilliseconds < retainedRide.createdAtMilliseconds
                            } ?? summaries.endIndex
                        summaries.insert(retainedRide, at: insertionIndex)
                    }
                    return (
                        summaries, snapshot.page.nextCursor, snapshot.vehicles, snapshot.rollups, snapshot.analytics
                    )
                }
                guard let self else { return }
                let outcome = self.owner.commitReload(
                    ticket: ticket,
                    items: result.0.map(Self.listItem),
                    nextCursor: result.1,
                    thumbnailRideIds: [],
                    autoSelectFirst: true,
                    isCancelled: Task.isCancelled
                )
                guard outcome.admitted else { return }
                self.loadTask = nil
                self.rides = Self.orderSummaries(result.0, by: outcome.uniqueRideIds)
                self.periodRollups = result.3
                self.weeklyBuckets = result.4.weeklyBuckets
                self.personalRecords = result.4.personalRecords
                self.vehicleIdentities = Self.mergeVehicleIdentities(
                    existing: result.2.map(\.platformIdentifier),
                    incoming: self.rides.flatMap { [$0.associatedVehicle, $0.candidateVehicle].compactMap { $0 } }
                )
                self.vehicleNames = Self.vehicleNames(result.2, summaries: self.rides)
                self.error = nil
                self.syncFromOwner()
                if outcome.selectedRideMissing {
                    self.clearRouteProjectionViews()
                    self.routeError = .rideNotFound
                    self.detailRouteError = .rideNotFound
                } else if case .select(let rideID) = outcome.selectionAction {
                    self.select(
                        rideID: rideID,
                        requestedPointLimit: Int(MobileRideMapLimits.rustOwned.historyContextPerRouteBudget)
                    )
                } else if outcome.clearSelected {
                    self.clearRouteProjectionViews()
                    self.routeError = nil
                    self.detailRouteError = nil
                }
            } catch {
                guard let self else { return }
                self.failReload(ticket: ticket, error: Self.mapError(error), isCancelled: Task.isCancelled)
            }
        }
    }

    func reloadPreservingSelection() {
        reload()
    }

    func ensureSelection(requestedRideID: String?) {
        switch owner.ensureSelectionAction(requestedRideId: requestedRideID) {
        case .none:
            return
        case .load(let rideId):
            reload(selecting: rideId)
        case .select(let rideId):
            selectFromHistoryList(rideId)
        }
    }

    func projectDetailViewport(_ viewport: MobileGeoBoundsDto?) {
        guard let ticket = owner.beginViewport() else { return }
        viewportCancellation?.cancel()
        viewportTask?.cancel()
        detailRouteError = nil
        syncFromOwner()

        let cancellation = MobileRideMapProjectionCancellation()
        viewportCancellation = cancellation
        guard let viewport else {
            if owner.failViewport(ticket: ticket, error: "invalidRouteProjection", isCancelled: false) {
                detailRouteError = .invalidRouteProjection
                detailRoutePresence = .emptyRide
                detailDisplayPoints = []
                detailSpeedColoredSegments = []
                detailCameraRegion = nil
                detailEndpointMetadata = .empty
                detailSegments = []
                detailBackgroundGapCount = 0
                syncFromOwner()
            }
            return
        }
        guard let state = stateProvider() else {
            let message = "Rust ride database is unavailable"
            if owner.failViewport(ticket: ticket, error: message, isCancelled: false) {
                detailRouteError = .storageError(message)
                detailRoutePresence = .emptyRide
                detailDisplayPoints = []
                detailSpeedColoredSegments = []
                detailCameraRegion = nil
                detailEndpointMetadata = .empty
                detailSegments = []
                detailBackgroundGapCount = 0
                syncFromOwner()
            }
            return
        }

        viewportTask = Task { [weak self] in
            do {
                let result = try await Self.runCancellableDetached(priority: .userInitiated) {
                    try state.projectStoredPoints(
                        rideID: ticket.rideId,
                        budget: ticket.budget,
                        viewport: viewport,
                        privacy: .precise,
                        cancellation: cancellation
                    )
                }
                guard let self else { return }
                let outcome = self.owner.commitViewport(
                    ticket: ticket,
                    pointsOmittedByBudget: result.pointsOmittedByBudget,
                    segmentsOmittedByBudget: result.segmentsOmittedByBudget,
                    isCancelled: Task.isCancelled
                )
                guard outcome.admitted else { return }
                self.detailDisplayPoints = result.points
                self.detailSpeedColoredSegments = result.speedColoredSegments
                self.detailCameraRegion = result.canonicalCameraRegion ?? result.cameraRegion
                self.detailEndpointMetadata = result.endpointMetadata
                self.detailSegments = result.segments
                self.detailBackgroundGapCount = result.backgroundGapCount
                self.detailRoutePresence = result.presence
                self.detailRouteError = nil
                self.syncFromOwner()
            } catch {
                guard let self else { return }
                let mappedError = Self.mapError(error)
                if mappedError == .cancelled { return }
                guard
                    self.owner.failViewport(
                        ticket: ticket,
                        error: String(describing: mappedError),
                        isCancelled: Task.isCancelled
                    )
                else { return }
                self.detailRouteError = mappedError
                self.detailRoutePresence = .emptyRide
                self.detailDisplayPoints = []
                self.detailSpeedColoredSegments = []
                self.detailCameraRegion = nil
                self.detailEndpointMetadata = .empty
                self.detailSegments = []
                self.detailBackgroundGapCount = 0
                self.syncFromOwner()
            }
        }
    }

    func loadRoutePreview() {
        guard let selectedRideID else { return }
        select(rideID: selectedRideID, requestedPointLimit: nil)
    }

    func select(rideID: String, requestedPointLimit: Int? = nil) {
        let budget = UInt32(max(0, requestedPointLimit ?? 0))
        let begin = owner.beginSelection(
            rideId: rideID,
            routeBudget: budget,
            timelineMaxPoints: 600,
            requireKnown: true
        )
        guard let ticket = begin.ticket else {
            routeError = nil
            detailRouteError = nil
            clearMusicMetadata()
            syncFromOwner()
            return
        }

        cancelProjectionTasks()
        if begin.selectingDifferentRide {
            clearRouteProjectionViews()
        }
        routeError = nil
        detailRouteError = nil
        clearMusicMetadata()
        syncFromOwner()

        guard let state = stateProvider() else {
            let unavailable = MobileRideMapError.storageError("Rust ride database is unavailable")
            if owner.failSelection(
                ticket: ticket,
                error: String(describing: unavailable),
                clearProjection: true,
                isCancelled: false
            ) {
                clearRouteProjectionViews()
                routeError = unavailable
                detailRouteError = unavailable
                detailMusicError = unavailable
                syncFromOwner()
            }
            return
        }

        let cancellation = MobileRideMapProjectionCancellation()
        selectionCancellation = cancellation
        selectionTask = Task { [weak self] in
            do {
                let bundle = try await Self.runCancellableDetached(priority: .userInitiated) {
                    try await state.loadSelectedDetailBundle(
                        rideID: ticket.rideId,
                        routeBudget: ticket.routeBudget,
                        timelineMaxPoints: ticket.timelineMaxPoints,
                        cancellation: cancellation
                    )
                }
                guard let self else { return }
                let projection = bundle.route
                let outcome = self.owner.commitSelection(
                    ticket: ticket,
                    resolvedRideId: ticket.rideId,
                    pointsOmittedByBudget: projection.pointsOmittedByBudget,
                    segmentsOmittedByBudget: projection.segmentsOmittedByBudget,
                    explicitFit: true,
                    isCancelled: Task.isCancelled
                )
                guard outcome.admitted else { return }

                self.detailMeasurements = bundle.measurements
                self.routeError = nil
                self.detailRouteError = nil
                self.displayPoints = projection.points
                self.cameraRegion = projection.canonicalCameraRegion ?? projection.cameraRegion
                self.endpointMetadata = projection.endpointMetadata
                self.segments = projection.segments
                self.backgroundGapCount = projection.backgroundGapCount
                self.detailMusicTimeline = bundle.musicEvents
                self.detailMusicTimelineUnavailable = bundle.musicError != nil
                self.detailMusicState = bundle.musicState
                self.detailMusicError = bundle.musicError

                let selectedPointCount =
                    bundle.ride?.summary.pointCount
                    ?? self.rides.first(where: { $0.rideID == ticket.rideId })?.summary.pointCount
                    ?? 0
                let projectedTimeline = bundle.projectedTimeline
                if !projectedTimeline.timeline.points.isEmpty {
                    let rideCreatedAt =
                        bundle.ride?.createdAtMilliseconds
                        ?? self.knownRides.first(where: { $0.rideID == ticket.rideId })?.createdAtMilliseconds
                        ?? 0
                    self.detailTimeline = projectedTimeline.timeline
                    self.detailTimelineOriginWallClockMs =
                        projectedTimeline.originWallClockMs > 0
                        ? projectedTimeline.originWallClockMs
                        : rideCreatedAt
                    let aggregates = projectedTimeline.aggregates
                    self.detailAggregates = aggregates
                    self.detailAggregatesByRideID[ticket.rideId] = aggregates
                    if self.routeThumbnailsByRideID[ticket.rideId] == nil
                        || self.owner.needsThumbnail(rideId: ticket.rideId, pointCount: selectedPointCount)
                    {
                        let thumbnail = RideRouteThumbnailView.buildPolyline(
                            from: RideDetailTimelineBuilder.thumbnailInputPoints(
                                from: projectedTimeline.timeline.points
                            )
                        )
                        if !thumbnail.isEmpty {
                            self.routeThumbnailsByRideID[ticket.rideId] = thumbnail
                            self.owner.recordThumbnail(rideId: ticket.rideId, pointCount: selectedPointCount)
                        }
                    }
                } else {
                    self.detailTimeline = nil
                    self.detailTimelineOriginWallClockMs = 0
                    self.detailAggregates = nil
                    if self.routeThumbnailsByRideID[ticket.rideId] == nil
                        || self.owner.needsThumbnail(rideId: ticket.rideId, pointCount: selectedPointCount),
                        !projection.points.isEmpty
                    {
                        let thumbnail = RideRouteThumbnailView.buildPolyline(
                            from: RideDetailTimelineBuilder.thumbnailInputPoints(from: projection.points)
                        )
                        if !thumbnail.isEmpty {
                            self.routeThumbnailsByRideID[ticket.rideId] = thumbnail
                            self.owner.recordThumbnail(rideId: ticket.rideId, pointCount: selectedPointCount)
                        }
                    }
                }

                self.detailRoutePresence = projection.presence
                self.detailDisplayPoints = projection.points
                self.detailSpeedColoredSegments = projection.speedColoredSegments
                self.detailCameraRegion = projection.canonicalCameraRegion ?? projection.cameraRegion
                self.detailEndpointMetadata = projection.endpointMetadata
                self.detailSegments = projection.segments
                self.detailBackgroundGapCount = projection.backgroundGapCount
                self.syncFromOwner()
            } catch {
                guard let self else { return }
                let mappedError = Self.mapError(error)
                if mappedError == .cancelled { return }
                guard
                    self.owner.failSelection(
                        ticket: ticket,
                        error: String(describing: mappedError),
                        clearProjection: true,
                        isCancelled: Task.isCancelled
                    )
                else { return }
                self.clearRouteProjectionViews()
                self.detailMusicTimelineUnavailable = true
                self.detailMusicError = mappedError
                self.routeError = mappedError
                self.detailRouteError = mappedError
                self.syncFromOwner()
            }
        }
    }

    func clearRouteProjection() {
        owner.clearRouteProjection()
        clearRouteProjectionViews()
        routeError = nil
        detailRouteError = nil
        syncFromOwner()
    }

    func invalidateProjectionWork() {
        cancelProjectionTasks()
        owner.invalidateProjectionWork()
        syncFromOwner()
    }

    func removeSpotifyMusicMetadata() {
        detailMusicTimeline.removeAll { $0.provider == .spotify }
    }

    func clearMusicMetadata() {
        detailMusicTimeline.removeAll(keepingCapacity: true)
        detailMusicTimelineUnavailable = false
        detailMusicState = nil
        detailMusicError = nil
    }

    func invalidateForMusicDeletion() {
        cancelProjectionTasks()
        owner.invalidateForMusicDeletion()
        syncFromOwner()
    }

    func loadRouteThumbnailsIfNeeded() {
        guard let state = stateProvider(),
            let ticket = owner.beginThumbnails(maxPointsPerRide: 32)
        else { return }
        thumbnailTask?.cancel()
        thumbnailTask = Task { [weak self] in
            do {
                let thumbnails = try await Self.runCancellableDetached(priority: .utility) {
                    try state.projectRouteThumbnails(
                        rideIDs: ticket.rideIds,
                        maxPointsPerRide: ticket.maxPointsPerRide
                    )
                }
                guard let self,
                    self.owner.commitThumbnails(
                        ticket: ticket,
                        updatedRideIds: Array(thumbnails.keys),
                        isCancelled: Task.isCancelled
                    )
                else { return }
                self.thumbnailTask = nil
                for (rideID, polyline) in thumbnails {
                    self.routeThumbnailsByRideID[rideID] = polyline
                }
            } catch {
                guard let self, self.owner.isThumbnailTicketCurrent(ticket: ticket) else { return }
                self.thumbnailTask = nil
            }
        }
    }

    func loadMore() {
        guard let state = stateProvider(),
            let ticket = owner.beginLoadMore(),
            let cursor = ticket.cursor
        else { return }
        pageTask?.cancel()
        syncFromOwner()
        let filter = ticket.filter
        let limit = ticket.limit
        pageTask = Task { [weak self] in
            do {
                let page = try await Self.runCancellableDetached(priority: .userInitiated) {
                    try state.storedHistoryPage(
                        cursor: cursor,
                        limit: limit,
                        filter: filter
                    )
                }
                guard let self else { return }
                let outcome = self.owner.commitLoadMore(
                    ticket: ticket,
                    items: page.summaries.map(Self.listItem),
                    nextCursor: page.nextCursor,
                    thumbnailRideIds: [],
                    isCancelled: Task.isCancelled
                )
                guard outcome.admitted else { return }
                self.pageTask = nil
                self.rides = Self.orderSummaries(self.rides + page.summaries, by: outcome.uniqueRideIds)
                self.vehicleIdentities = Self.mergeVehicleIdentities(
                    existing: self.vehicleIdentities,
                    incoming: page.summaries.flatMap { [$0.associatedVehicle, $0.candidateVehicle].compactMap { $0 } }
                )
                self.vehicleNames = Self.mergeVehicleNames(
                    existing: self.vehicleNames,
                    incoming: Self.vehicleNames([], summaries: page.summaries)
                )
                self.error = nil
                self.syncFromOwner()
            } catch {
                guard let self else { return }
                let mappedError = Self.mapError(error)
                guard
                    self.owner.failLoadMore(
                        ticket: ticket,
                        error: String(describing: mappedError),
                        isCancelled: Task.isCancelled
                    )
                else { return }
                self.pageTask = nil
                self.error = mappedError
                self.syncFromOwner()
            }
        }
    }

    func setDateFilter(_ filter: DateFilter) {
        guard owner.setDateRange(range: filter.rustRange) else { return }
        selectedWeekBucket = nil
        syncFromOwner()
        reload()
    }

    func setVehicleFilter(_ identity: String?) {
        guard owner.setVehicleFilter(identity: identity) else { return }
        selectedWeekBucket = nil
        syncFromOwner()
        reload()
    }

    func setIncludeShortRides(_ include: Bool) {
        guard owner.setIncludeShortRides(include: include) else { return }
        selectedWeekBucket = nil
        syncFromOwner()
        reload()
    }

    func setSelectedWeek(_ bucket: MobileRideHistoryWeeklyBucketDto?) {
        let week = bucket.map {
            MobileHistoryWeekWindowDto(
                weekIndex: $0.weekIndex,
                weekStartMs: $0.weekStartMs,
                weekEndMs: $0.weekEndMs
            )
        }
        guard owner.setSelectedWeek(week: week) else { return }
        selectedWeekBucket = bucket
        syncFromOwner()
        reload()
    }

    func clearFilters() {
        let outcome = owner.clearFilters()
        guard outcome.changed else { return }
        selectedWeekBucket = nil
        if outcome.searchChanged {
            searchText = ""
        }
        syncFromOwner()
        reload()
    }

    func selectFromHistoryList(_ rideID: String) {
        switch owner.selectFromListAction(rideId: rideID) {
        case .select(let target):
            select(rideID: target, requestedPointLimit: Int(MobileRideMapLimits.rustOwned.historyContextPerRouteBudget))
        case .load(let target):
            reload(selecting: target)
        case .none:
            break
        }
    }

    func setError(_ error: MobileRideMapError?) {
        owner.setError(error: error.map { String(describing: $0) })
        self.error = error
    }

    static func normalizedSearchText(_ text: String) -> String? {
        mobileNormalizeHistorySearchText(text: text)
    }

    static func mergeVehicleIdentities(existing: [String], incoming: [String]) -> [String] {
        Array(Set(existing + incoming)).sorted()
    }

    static func vehicleNames(
        _ options: [MobileRideMapHistoryVehicleOptionDto],
        summaries: [MobileRideMapHistorySummaryDto]
    ) -> [String: String] {
        var names = Dictionary(
            options.compactMap { option in
                option.displayName.map { (option.platformIdentifier, $0) }
            },
            uniquingKeysWith: { first, _ in first }
        )
        for summary in summaries {
            if let identity = summary.associatedVehicle,
                let name = summary.associatedVehicleName
            {
                names[identity] = name
            }
            if let identity = summary.candidateVehicle,
                let name = summary.candidateVehicleName
            {
                names[identity] = name
            }
        }
        return names
    }

    isolated deinit {
        searchTask?.cancel()
        loadTask?.cancel()
        pageTask?.cancel()
        thumbnailTask?.cancel()
        selectionTask?.cancel()
        selectionCancellation?.cancel()
        viewportTask?.cancel()
        viewportCancellation?.cancel()
    }

    private func failReload(
        ticket: MobileHistoryQueryTicketDto,
        error: MobileRideMapError,
        isCancelled: Bool = false
    ) {
        cancelProjectionTasks()
        let outcome = owner.failReload(
            ticket: ticket,
            error: String(describing: error),
            isCancelled: isCancelled
        )
        guard outcome.admitted else { return }
        loadTask = nil
        if outcome.clearAnalytics {
            periodRollups = [:]
            weeklyBuckets = []
            personalRecords = nil
        }
        self.error = error
        routeError = error
        detailRouteError = error
        syncFromOwner()
    }

    private func cancelQueryAndProjectionTasks() {
        searchTask?.cancel()
        searchTask = nil
        loadTask?.cancel()
        loadTask = nil
        pageTask?.cancel()
        pageTask = nil
        thumbnailTask?.cancel()
        thumbnailTask = nil
        cancelProjectionTasks()
    }

    private func cancelProjectionTasks() {
        selectionTask?.cancel()
        selectionCancellation?.cancel()
        viewportCancellation?.cancel()
        viewportTask?.cancel()
    }

    private func clearRouteProjectionViews() {
        displayPoints = []
        cameraRegion = nil
        endpointMetadata = .empty
        segments = []
        backgroundGapCount = 0
        detailDisplayPoints = []
        detailSpeedColoredSegments = []
        detailCameraRegion = nil
        detailEndpointMetadata = .empty
        detailSegments = []
        detailBackgroundGapCount = 0
        detailRoutePresence = .emptyRide
        clearMusicMetadata()
        detailTimeline = nil
        detailTimelineOriginWallClockMs = 0
        detailAggregates = nil
        detailMeasurements = nil
    }

    private func syncFromOwner() {
        let snapshot = owner.snapshot()
        selectedRideID = snapshot.selectedRideId
        detailProjectionRideID = snapshot.projectionRideId
        canLoadMore = snapshot.canLoadMore
        isLoading = snapshot.loading
        routeLoading = snapshot.routeLoading
        detailRouteLoading = snapshot.detailRouteLoading
        dateFilter = DateFilter(snapshot.dateRange)
        vehicleFilter = snapshot.vehicleFilter
        includeShortRides = snapshot.includeShortRides
        pointsTruncated = snapshot.pointsTruncated
        detailPointsTruncated = snapshot.pointsTruncated
        segmentsOmittedByBudget = snapshot.segmentsOmittedByBudget
        detailSegmentsOmittedByBudget = snapshot.segmentsOmittedByBudget
        cameraFitVersion = snapshot.cameraFitVersion
        detailCameraFitVersion = snapshot.detailCameraFitVersion
        projectionVersion = snapshot.projectionVersion
        detailProjectionVersion = snapshot.detailProjectionVersion
        if snapshot.selectedWeek == nil {
            selectedWeekBucket = nil
        }
        if snapshot.error == nil {
            error = nil
        }
        if snapshot.routeError == nil {
            routeError = nil
        }
        if snapshot.detailRouteError == nil {
            detailRouteError = nil
        }
    }

    private func scheduleSearchReload() {
        searchTask?.cancel()
        let debounceMs = owner.snapshot().searchDebounceMs
        searchTask = Task { [weak self] in
            if debounceMs > 0 {
                do {
                    try await Task.sleep(for: .milliseconds(Int64(debounceMs)))
                } catch {
                    return
                }
            }
            guard !Task.isCancelled, let self else { return }
            self.searchTask = nil
            self.reload()
        }
    }

    private var currentWallClockMilliseconds: UInt64 {
        let milliseconds = dateProvider().timeIntervalSince1970 * 1_000
        guard milliseconds.isFinite, milliseconds > 0 else { return 0 }
        return UInt64(milliseconds)
    }

    private static func listItem(_ summary: MobileRideMapHistorySummaryDto) -> MobileHistoryListItemDto {
        MobileHistoryListItemDto(
            rideId: summary.rideID,
            createdAtMs: summary.createdAtMilliseconds,
            pointCount: summary.summary.pointCount
        )
    }

    private static func orderSummaries(
        _ summaries: [MobileRideMapHistorySummaryDto],
        by orderedIDs: [String]
    ) -> [MobileRideMapHistorySummaryDto] {
        var byID = [String: MobileRideMapHistorySummaryDto]()
        byID.reserveCapacity(summaries.count)
        for summary in summaries where byID[summary.rideID] == nil {
            byID[summary.rideID] = summary
        }
        return orderedIDs.compactMap { byID[$0] }
    }

    private static func mergeVehicleNames(
        existing: [String: String],
        incoming: [String: String]
    ) -> [String: String] {
        existing.merging(incoming) { _, incoming in incoming }
    }

    private nonisolated static func runCancellableDetached<Success: Sendable>(
        priority: TaskPriority,
        operation: @escaping @Sendable () async throws -> Success
    ) async throws -> Success {
        let task = Task.detached(priority: priority) {
            try Task.checkCancellation()
            let result = try await operation()
            try Task.checkCancellation()
            return result
        }
        return try await withTaskCancellationHandler(
            operation: {
                try await task.value
            },
            onCancel: {
                task.cancel()
            })
    }

    nonisolated private static func mapError(_ error: Error) -> MobileRideMapError {
        if let error = error as? MobileRideMapError { return error }
        return .storageError(String(describing: error))
    }
}
