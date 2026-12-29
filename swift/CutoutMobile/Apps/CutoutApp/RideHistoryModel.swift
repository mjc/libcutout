import CutoutMobile
import CutoutMobileFFI
import Foundation
import Observation

private struct RideHistoryDetailLoadRequest: Sendable {
    let rideID: String
    let generation: UInt64
}

private struct RideHistoryDetailViewportRequest: Sendable {
    let rideID: String
    let projectionRideID: String
    let generation: UInt64
    let viewportGeneration: UInt64
}

struct RideHistoryRefreshSnapshot: Sendable {
    let page: MobileRideMapHistoryPageDto
    let vehicles: [MobileRideMapHistoryVehicleOptionDto]
    let rollups: [MobileRideHistoryPeriodDto: MobileRideHistoryRollupDto]
    let analytics: MobileRideHistoryAnalyticsDto
}

protocol RideHistoryQuerying: Sendable {
    func projectStoredPoints(
        rideID: String,
        budget: UInt32,
        viewport: MobileGeoBoundsDto?,
        privacy: MobileRideMapRoutePrivacyPolicy,
        cancellation: MobileRideMapProjectionCancellation?
    ) throws -> MobileRideMapRouteProjection
    func storedMusicHistoryAsync(rideID: String) async throws -> MobileMusicHistoryDto
    func storedHistoryVehicleOptions() throws -> [MobileRideMapHistoryVehicleOptionDto]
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
    func storedPointsAfter(
        rideId: String,
        afterCursor: UInt64?,
        limit: UInt32
    ) throws -> MobileRideMapPointBatchDto
    func projectRideDetailTimeline(
        rideID: String,
        maxPoints: UInt32
    ) throws -> MobileProjectedRideDetailTimelineDto
    func projectRideDetailMeasurements(
        rideID: String
    ) throws -> MobileRideMeasurementsDto?
    func rideHistoryRollup(
        period: MobileRideHistoryPeriodDto,
        nowWallClockMs: UInt64,
        filter: MobileRideHistoryFilterDto
    ) throws -> MobileRideHistoryRollupDto
    func rideHistoryAnalytics(
        nowWallClockMs: UInt64,
        filter: MobileRideHistoryFilterDto
    ) throws -> MobileRideHistoryAnalyticsDto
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

extension RideHistoryQuerying {
    func storedHistorySnapshot(
        cursor: MobileRideCursorDto?,
        limit: UInt32,
        nowWallClockMs: UInt64,
        filter: MobileRideHistoryFilterDto
    ) throws -> RideHistoryRefreshSnapshot {
        let page = try storedHistoryPage(cursor: cursor, limit: limit, filter: filter)
        let rollups: [MobileRideHistoryPeriodDto: MobileRideHistoryRollupDto] = [
            .last7Days: try rideHistoryRollup(period: .last7Days, nowWallClockMs: nowWallClockMs, filter: filter),
            .last30Days: try rideHistoryRollup(period: .last30Days, nowWallClockMs: nowWallClockMs, filter: filter),
            .allTime: try rideHistoryRollup(period: .allTime, nowWallClockMs: nowWallClockMs, filter: filter),
        ]
        return RideHistoryRefreshSnapshot(
            page: page,
            vehicles: try storedHistoryVehicleOptions(),
            rollups: rollups,
            analytics: try rideHistoryAnalytics(nowWallClockMs: nowWallClockMs, filter: filter)
        )
    }

    func storedPointsAfter(
        rideId: String,
        afterCursor: UInt64?,
        limit: UInt32
    ) throws -> MobileRideMapPointBatchDto {
        MobileRideMapPointBatchDto(points: [], nextCursor: nil, hasMore: false)
    }

    func projectRideDetailTimeline(
        rideID: String,
        maxPoints: UInt32
    ) throws -> MobileProjectedRideDetailTimelineDto {
        MobileProjectedRideDetailTimelineDto(
            timeline: MobileRideDetailTimelineDto(
                points: [],
                totalDurationMs: 0,
                gapCount: 0,
                gapThresholdMs: 5_000
            ),
            originWallClockMs: 0,
            aggregates: MobileRideDetailTelemetryAggregatesDto(
                maxSpeedMmPerS: nil,
                averageSpeedMmPerS: nil,
                maxPwmPermille: nil,
                peakPwmHeldMs: nil,
                elevationGainMm: nil,
                elevationLossMm: nil,
                maxTemperatureMc: nil,
                batteryStartPercent: nil,
                batteryEndPercent: nil,
                batteryUsedPercent: nil,
                maxPitchMillidegrees: nil,
                maxAccelMilliG: nil,
                cruiseSharePermille: 0,
                fastSharePermille: 0,
                sendSharePermille: 0,
                unknownSharePermille: 0
            )
        )
    }

    func rideHistoryRollup(
        period: MobileRideHistoryPeriodDto,
        nowWallClockMs: UInt64,
        filter: MobileRideHistoryFilterDto
    ) throws -> MobileRideHistoryRollupDto {
        MobileRideHistoryRollupDto(
            rideCount: 0,
            totalDistanceMm: 0,
            totalDurationMs: 0,
            longestRideMm: nil,
            peakSpeedMmPerS: nil,
            averageSpeedMmPerS: nil
        )
    }

    func rideHistoryAnalytics(
        nowWallClockMs: UInt64,
        filter: MobileRideHistoryFilterDto
    ) throws -> MobileRideHistoryAnalyticsDto {
        _ = (nowWallClockMs, filter)
        return MobileRideHistoryAnalyticsDto(
            weeklyBuckets: [],
            personalRecords: MobileRideHistoryPersonalRecordsDto(
                longestRideId: nil,
                longestRideMm: nil,
                fastestRideId: nil,
                fastestSpeedMmPerS: nil,
                mostClimbRideId: nil,
                mostClimbMm: nil
            )
        )
    }

    func projectRouteThumbnails(
        rideIDs: [String],
        maxPointsPerRide: UInt32
    ) throws -> [String: [MobileRouteThumbnailPointDto]] {
        _ = (rideIDs, maxPointsPerRide)
        return [:]
    }

    func projectRideDetailMeasurements(
        rideID: String
    ) throws -> MobileRideMeasurementsDto? {
        _ = rideID
        return nil
    }

    func loadSelectedDetailBundle(
        rideID: String,
        routeBudget: UInt32,
        timelineMaxPoints: UInt32,
        cancellation: MobileRideMapProjectionCancellation?
    ) async throws -> MobileRideMapSelectedDetailBundle {
        if Task.isCancelled || cancellation?.isCancelled == true {
            throw MobileRideMapError.cancelled
        }
        let projection = try projectStoredPoints(
            rideID: rideID,
            budget: routeBudget,
            viewport: nil,
            privacy: .precise,
            cancellation: cancellation
        )
        let musicEvents: [MobileMusicRideEventDto]
        let musicState: MobileMusicHistoryStateDto?
        let musicError: MobileRideMapError?
        do {
            let storedHistory = try await storedMusicHistoryAsync(rideID: rideID)
            musicEvents = storedHistory.events
            musicState = storedHistory.historyState
            musicError = nil
        } catch {
            if Task.isCancelled
                || cancellation?.isCancelled == true
                || error is CancellationError
                || (error as? MobileRideMapError) == .cancelled
            {
                throw MobileRideMapError.cancelled
            }
            musicEvents = []
            musicState = nil
            musicError = (error as? MobileRideMapError) ?? .storageError(String(describing: error))
        }
        if Task.isCancelled || cancellation?.isCancelled == true {
            throw MobileRideMapError.cancelled
        }
        let projectedTimeline = try projectRideDetailTimeline(
            rideID: rideID,
            maxPoints: timelineMaxPoints
        )
        if Task.isCancelled || cancellation?.isCancelled == true {
            throw MobileRideMapError.cancelled
        }
        let projectedMeasurements = try projectRideDetailMeasurements(rideID: rideID)
        return MobileRideMapSelectedDetailBundle(
            ride: nil,
            route: projection,
            projectedTimeline: projectedTimeline,
            measurements: projectedMeasurements,
            musicEvents: musicEvents,
            musicState: musicState,
            musicError: musicError
        )
    }
}

extension MobileRideMapState: RideHistoryQuerying {
    func storedHistorySnapshot(
        cursor: MobileRideCursorDto?,
        limit: UInt32,
        nowWallClockMs: UInt64,
        filter: MobileRideHistoryFilterDto
    ) throws -> RideHistoryRefreshSnapshot {
        let snapshot = try rideHistorySnapshot(
            cursor: cursor,
            limit: limit,
            nowWallClockMs: nowWallClockMs,
            filter: filter
        )
        return RideHistoryRefreshSnapshot(
            page: MobileRideMapHistoryPageDto(
                summaries: snapshot.page.rides.map { ride in
                    MobileRideMapHistorySummaryDto(
                        rideID: rideIDString(ride.id),
                        state: mapState(ride.state),
                        summary: MobileRideMapSummaryDto(
                            pointCount: ride.summary.pointCount,
                            distanceMeters: Double(ride.summary.distanceMillimetres) / 1_000,
                            durationMilliseconds: ride.durationMilliseconds,
                            averageSpeedMillimetresPerSecond: ride.summary.averageSpeedMillimetresPerSecond,
                            movingTime: MobileRideMapMovingTimeDto(ride.summary.movingTime),
                            elapsedTime: ride.summary.elapsedTime
                        ),
                        segmentCount: ride.segmentCount,
                        createdAtMilliseconds: ride.createdAtMilliseconds,
                        candidateVehicle: ride.candidateVehicle,
                        associatedVehicle: ride.associatedVehicle,
                        candidateVehicleName: ride.candidateVehicleName,
                        associatedVehicleName: ride.associatedVehicleName,
                        telemetryState: ride.associatedVehicle == nil
                            ? .gpsOnly
                            : (ride.lastTelemetryAtMilliseconds == nil ? .associatedNoTelemetry : .associatedStale)
                    )
                },
                nextCursor: snapshot.page.nextCursor
            ),
            vehicles: snapshot.vehicles.map {
                MobileRideMapHistoryVehicleOptionDto(
                    platformIdentifier: $0.platformIdentifier,
                    displayName: $0.displayName
                )
            },
            rollups: [.last7Days: snapshot.last7Days, .last30Days: snapshot.last30Days, .allTime: snapshot.allTime],
            analytics: snapshot.analytics
        )
    }

    func projectRideDetailMeasurements(
        rideID: String
    ) throws -> MobileRideMeasurementsDto? {
        try projectRideMeasurements(rideID: rideID)
    }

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
    }

    enum SelectionAction: Equatable {
        case none
        case load(String?)
        case select(String)
    }

    nonisolated private static var limits: MobileRideMapLimits { .rustOwned }

    private let stateProvider: @MainActor () -> (any RideHistoryQuerying)?
    private let dateProvider: @MainActor () -> Date
    private let storageErrorProvider: @MainActor () -> String?
    private var cursor: MobileRideCursorDto?
    private var queryDateAfterMilliseconds: UInt64?
    private var searchTask: Task<Void, Never>?
    private var loadTask: Task<Void, Never>?
    private var pageTask: Task<Void, Never>?
    private var queryGeneration: UInt64 = 0
    private var selectionTask: Task<Void, Never>?
    private var detailLoadGeneration: UInt64 = 0
    private var viewportLoadGeneration: UInt64 = 0
    private var selectionCancellation: MobileRideMapProjectionCancellation?
    private var viewportTask: Task<Void, Never>?
    private var viewportCancellation: MobileRideMapProjectionCancellation?
    private var thumbnailTask: Task<Void, Never>?
    private var thumbnailGeneration: UInt64 = 0

    private(set) var error: MobileRideMapError?
    private(set) var rides = [MobileRideMapHistorySummaryDto]()
    private(set) var weeklyBuckets = [MobileRideHistoryWeeklyBucketDto]()
    private(set) var selectedWeekBucket: MobileRideHistoryWeeklyBucketDto?
    private(set) var personalRecords: MobileRideHistoryPersonalRecordsDto?
    private(set) var weeklyNowWallClockMs: UInt64 = 0
    private(set) var periodRollups = [MobileRideHistoryPeriodDto: MobileRideHistoryRollupDto]()
    private(set) var canLoadMore = false
    var searchText = "" {
        didSet {
            guard searchText != oldValue else { return }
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
    private var routeThumbnailPointCountsByRideID = [String: UInt64]()
    private(set) var detailProjectionRideID: String?
    private(set) var detailCameraRegion: MobileRideMapCameraRegion?
    private(set) var detailEndpointMetadata = MobileRideMapRouteEndpointMetadata.empty
    private(set) var detailSegments = [MobileRideMapSegmentDisplayMetadata]()
    private(set) var detailBackgroundGapCount: UInt64 = 0
    private(set) var detailCameraFitVersion: UInt64 = 0
    private(set) var cameraFitVersion: UInt64 = 0
    private(set) var detailPointsTruncated = false
    private(set) var detailSourcePointsOmittedByBudget = false
    private(set) var detailSourceSegmentsOmittedByBudget = false
    private(set) var detailSegmentsOmittedByBudget = false
    private(set) var projectionVersion: UInt64 = 0
    private(set) var detailProjectionVersion: UInt64 = 0
    private(set) var routeLoading = false
    private(set) var detailRouteLoading = false
    private(set) var selectedRideID: String?

    #if DEBUG
        /// Read-only fixture evidence from the same model state rendered by History.
        var uiTestHistoryReadback: String {
            "query=\(queryGeneration);selected=\(selectedRideID ?? "none");"
                + "loading=\(isLoading || routeLoading || detailRouteLoading);"
                + "projection=\(detailProjectionRideID ?? "none");"
                + "listed=\(rides.map(\.rideID).joined(separator: ","))"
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
    }

    func prepareForReload() {
        searchTask?.cancel()
        searchTask = nil
        loadTask?.cancel()
        loadTask = nil
        pageTask?.cancel()
        pageTask = nil
        thumbnailTask?.cancel()
        thumbnailTask = nil
        thumbnailGeneration &+= 1
        queryGeneration &+= 1
        invalidateProjectionWork()
        error = nil
        routeError = nil
        detailRouteError = nil
        isLoading = true
        routeLoading = false
        detailRouteLoading = false
        clearMusicMetadata()
    }

    func reload(selecting requestedRideID: String? = nil) {
        prepareForReload()
        if let storageError = storageErrorProvider() {
            applyLoadFailure(.storageError(storageError))
            return
        }
        load(selecting: requestedRideID)
    }

    func reloadPreservingSelection() {
        // Normal refresh preserves selection only within the filtered result.
        // Explicit saved-ride entry uses reload(selecting:) to bypass filters.
        reload()
    }

    func applyLoadFailure(_ error: MobileRideMapError) {
        invalidateProjectionWork()
        isLoading = false
        self.error = error
        if rides.isEmpty {
            periodRollups = [:]
            weeklyBuckets = []
            personalRecords = nil
        }
        routeLoading = false
        routeError = error
        detailRouteLoading = false
        detailRouteError = error
    }

    func applyQueryResult(
        requestedRideID: String?,
        selectionError: MobileRideMapError?
    ) {
        if let selectionError, requestedRideID == nil {
            applyLoadFailure(selectionError)
            return
        }
        guard
            let selectedRideID = Self.preferredHistorySelection(
                requestedID: requestedRideID,
                currentID: self.selectedRideID,
                summaries: knownRides
            )
        else {
            self.selectedRideID = nil
            clearRouteProjection()
            routeLoading = false
            routeError = selectionError
            detailRouteError = selectionError
            detailRouteLoading = false
            return
        }
        select(
            rideID: selectedRideID,
            requestedPointLimit: Int(Self.limits.historyContextPerRouteBudget)
        )
    }

    var knownRides: [MobileRideMapHistorySummaryDto] {
        rides
    }

    private func containsKnownRide(id rideID: String) -> Bool {
        rides.contains(where: { $0.rideID == rideID })
    }

    func ensureSelection(requestedRideID: String?) {
        switch Self.selectionAction(
            requestedID: requestedRideID,
            currentID: selectedRideID,
            summaries: knownRides
        ) {
        case .none:
            return
        case .load(let rideID):
            reload(selecting: rideID)
        case .select(let rideID):
            selectFromHistoryList(rideID)
        }
    }

    func projectDetailViewport(_ viewport: MobileGeoBoundsDto?) {
        guard let selectedRideID,
            containsKnownRide(id: selectedRideID),
            let projectionRideID = detailProjectionRideID,
            projectionRideID == selectedRideID
        else {
            return
        }
        viewportLoadGeneration &+= 1
        let request = RideHistoryDetailViewportRequest(
            rideID: selectedRideID,
            projectionRideID: projectionRideID,
            generation: detailLoadGeneration,
            viewportGeneration: viewportLoadGeneration
        )
        viewportCancellation?.cancel()
        viewportTask?.cancel()
        detailRouteError = nil
        let cancellation = MobileRideMapProjectionCancellation()
        viewportCancellation = cancellation
        guard let viewport else {
            detailRouteLoading = false
            detailRouteError = .invalidRouteProjection
            detailRoutePresence = .emptyRide
            replaceDetailDisplayPoints([], truncated: false)
            return
        }
        guard let state = stateProvider() else {
            detailRouteLoading = false
            detailRouteError = .storageError("Rust ride database is unavailable")
            detailRoutePresence = .emptyRide
            replaceDetailDisplayPoints([], truncated: false)
            return
        }
        let budget = Self.limits.historyPreviewPointLimit
        viewportTask = Task { [weak self] in
            do {
                let result = try await withTaskCancellationHandler(
                    operation: {
                        try await Self.runCancellableDetached(priority: .userInitiated) {
                            try state.projectStoredPoints(
                                rideID: request.rideID,
                                budget: budget,
                                viewport: viewport,
                                privacy: .precise,
                                cancellation: cancellation
                            )
                        }
                    },
                    onCancel: {
                        cancellation.cancel()
                    })
                guard let self,
                    self.admits(request, isCancelled: Task.isCancelled)
                else { return }
                self.replaceDetailDisplayPoints(
                    result.points,
                    speedColoredSegments: result.speedColoredSegments,
                    cameraRegion: result.canonicalCameraRegion ?? result.cameraRegion,
                    endpointMetadata: result.endpointMetadata,
                    segments: result.segments,
                    backgroundGapCount: result.backgroundGapCount,
                    truncated: Self.detailPointsAreTruncated(
                        sourcePointsOmittedByBudget: self.detailSourcePointsOmittedByBudget,
                        viewportPointsOmittedByBudget: result.pointsOmittedByBudget
                    ),
                    segmentsOmittedByBudget: Self.detailSegmentsAreOmitted(
                        sourceSegmentsOmittedByBudget: self.detailSourceSegmentsOmittedByBudget,
                        viewportSegmentsOmittedByBudget: result.segmentsOmittedByBudget
                    )
                )
                self.detailRoutePresence = result.presence
                self.detailRouteError = nil
                self.detailRouteLoading = false
            } catch {
                guard let self,
                    self.admits(request, isCancelled: Task.isCancelled)
                else { return }
                let mappedError = Self.mapError(error)
                if mappedError == .cancelled { return }
                self.detailRouteError = mappedError
                self.detailRouteLoading = false
                self.detailRoutePresence = .emptyRide
                self.replaceDetailDisplayPoints([], truncated: false)
            }
        }
    }

    func loadRoutePreview() {
        guard let selectedRideID else { return }
        select(rideID: selectedRideID, requestedPointLimit: nil)
    }

    func select(rideID: String, requestedPointLimit: Int? = nil) {
        guard containsKnownRide(id: rideID) else {
            routeLoading = false
            routeError = nil
            detailRouteLoading = false
            detailRouteError = nil
            clearMusicMetadata()
            return
        }
        invalidateProjectionWork()
        let request = RideHistoryDetailLoadRequest(
            rideID: rideID,
            generation: detailLoadGeneration
        )
        let selectingDifferentRide = selectedRideID != rideID
        if selectingDifferentRide {
            clearRouteProjection()
        }
        selectedRideID = rideID
        routeError = nil
        detailRouteError = nil
        clearMusicMetadata()
        routeLoading = true
        detailRouteLoading = true
        guard let state = stateProvider() else {
            replaceDisplayPoints([], truncated: false)
            replaceDetailDisplayPoints([], truncated: false)
            detailRoutePresence = .emptyRide
            routeLoading = false
            detailRouteLoading = false
            routeError = .storageError("Rust ride database is unavailable")
            detailRouteError = routeError
            detailMusicError = routeError
            return
        }
        let cancellation = MobileRideMapProjectionCancellation()
        selectionCancellation = cancellation
        let budget = UInt32(
            min(
                requestedPointLimit ?? Int(Self.limits.historyPreviewPointLimit),
                Int(Self.limits.historyPreviewPointLimit)
            )
        )
        selectionTask = Task { [weak self] in
            do {
                let bundle = try await withTaskCancellationHandler(
                    operation: {
                        try await Self.runCancellableDetached(priority: .userInitiated) {
                            try await state.loadSelectedDetailBundle(
                                rideID: request.rideID,
                                routeBudget: budget,
                                timelineMaxPoints: 600,
                                cancellation: cancellation
                            )
                        }
                    },
                    onCancel: {
                        cancellation.cancel()
                    })
                guard let self,
                    self.admits(request, isCancelled: Task.isCancelled)
                else { return }
                let projection = bundle.route
                self.detailMeasurements = bundle.measurements
                self.cameraFitVersion &+= 1
                self.detailCameraFitVersion &+= 1
                self.routeError = nil
                self.detailRouteError = nil
                self.replaceDisplayPoints(
                    projection.points,
                    cameraRegion: projection.canonicalCameraRegion ?? projection.cameraRegion,
                    endpointMetadata: projection.endpointMetadata,
                    segments: projection.segments,
                    backgroundGapCount: projection.backgroundGapCount,
                    truncated: projection.pointsOmittedByBudget,
                    segmentsOmittedByBudget: projection.segmentsOmittedByBudget
                )
                self.detailSourcePointsOmittedByBudget = projection.pointsOmittedByBudget
                self.detailSourceSegmentsOmittedByBudget = projection.segmentsOmittedByBudget
                self.detailMusicTimeline = bundle.musicEvents
                self.detailMusicTimelineUnavailable = bundle.musicError != nil
                self.detailMusicState = bundle.musicState
                self.detailMusicError = bundle.musicError
                let selectedPointCount =
                    bundle.ride?.summary.pointCount
                    ?? self.rides.first(where: { $0.rideID == request.rideID })?.summary.pointCount
                    ?? 0
                let projectedTimeline = bundle.projectedTimeline
                if !projectedTimeline.timeline.points.isEmpty {
                    let rideCreatedAt =
                        bundle.ride?.createdAtMilliseconds
                        ?? self.knownRides.first(where: { $0.rideID == request.rideID })?.createdAtMilliseconds
                        ?? 0
                    self.detailTimeline = projectedTimeline.timeline
                    self.detailTimelineOriginWallClockMs =
                        projectedTimeline.originWallClockMs > 0
                        ? projectedTimeline.originWallClockMs
                        : rideCreatedAt
                    let aggregates = projectedTimeline.aggregates
                    self.detailAggregates = aggregates
                    self.detailAggregatesByRideID[request.rideID] = aggregates
                    if self.routeThumbnailsByRideID[request.rideID] == nil
                        || self.routeThumbnailPointCountsByRideID[request.rideID] != selectedPointCount
                    {
                        let thumbnail = RideRouteThumbnailView.buildPolyline(
                            from: RideDetailTimelineBuilder.thumbnailInputPoints(
                                from: projectedTimeline.timeline.points
                            )
                        )
                        if !thumbnail.isEmpty {
                            self.routeThumbnailsByRideID[request.rideID] = thumbnail
                            self.routeThumbnailPointCountsByRideID[request.rideID] = selectedPointCount
                        }
                    }
                } else {
                    self.detailTimeline = nil
                    self.detailTimelineOriginWallClockMs = 0
                    self.detailAggregates = nil
                    if self.routeThumbnailsByRideID[request.rideID] == nil
                        || self.routeThumbnailPointCountsByRideID[request.rideID] != selectedPointCount,
                        !projection.points.isEmpty
                    {
                        let thumbnail = RideRouteThumbnailView.buildPolyline(
                            from: RideDetailTimelineBuilder.thumbnailInputPoints(from: projection.points)
                        )
                        if !thumbnail.isEmpty {
                            self.routeThumbnailsByRideID[request.rideID] = thumbnail
                            self.routeThumbnailPointCountsByRideID[request.rideID] = selectedPointCount
                        }
                    }
                }
                self.detailProjectionRideID = request.rideID
                self.detailRoutePresence = projection.presence
                self.replaceDetailDisplayPoints(
                    projection.points,
                    speedColoredSegments: projection.speedColoredSegments,
                    cameraRegion: projection.canonicalCameraRegion ?? projection.cameraRegion,
                    endpointMetadata: projection.endpointMetadata,
                    segments: projection.segments,
                    backgroundGapCount: projection.backgroundGapCount,
                    truncated: projection.pointsOmittedByBudget,
                    segmentsOmittedByBudget: Self.detailSegmentsAreOmitted(
                        sourceSegmentsOmittedByBudget: self.detailSourceSegmentsOmittedByBudget,
                        viewportSegmentsOmittedByBudget: projection.segmentsOmittedByBudget
                    )
                )
                self.routeLoading = false
                self.detailRouteLoading = false
            } catch {
                guard let self,
                    self.admits(request, isCancelled: Task.isCancelled)
                else { return }
                let mappedError = Self.mapError(error)
                if mappedError == .cancelled { return }
                self.routeError = mappedError
                self.routeLoading = false
                self.detailRouteError = mappedError
                self.detailRouteLoading = false
                self.detailMusicTimeline.removeAll(keepingCapacity: true)
                self.detailMusicTimelineUnavailable = true
                self.detailMusicState = nil
                self.detailMusicError = mappedError
                self.detailTimeline = nil
                self.detailTimelineOriginWallClockMs = 0
                self.detailAggregates = nil
                self.detailMeasurements = nil
                self.detailProjectionRideID = nil
                self.detailRoutePresence = .emptyRide
                self.replaceDisplayPoints([], truncated: false)
                self.replaceDetailDisplayPoints([], truncated: false)
            }
        }
    }

    private func admits(
        _ request: RideHistoryDetailLoadRequest,
        isCancelled: Bool
    ) -> Bool {
        Self.shouldApplyHistoryDetailLoad(
            rideID: request.rideID,
            selectedRideID: selectedRideID,
            loadGeneration: request.generation,
            currentGeneration: detailLoadGeneration,
            isCancelled: isCancelled
        )
    }

    private func admits(
        _ request: RideHistoryDetailViewportRequest,
        isCancelled: Bool
    ) -> Bool {
        Self.shouldApplyHistoryDetailViewport(
            rideID: request.rideID,
            selectedRideID: selectedRideID,
            expectedProjectionRideID: request.projectionRideID,
            currentProjectionRideID: detailProjectionRideID,
            loadGeneration: request.generation,
            currentGeneration: detailLoadGeneration,
            viewportLoadGeneration: request.viewportGeneration,
            currentViewportLoadGeneration: viewportLoadGeneration,
            isCancelled: isCancelled
        )
    }

    private func replaceDisplayPoints(
        _ points: [MobileRideMapRouteDisplayPoint],
        cameraRegion: MobileRideMapCameraRegion? = nil,
        endpointMetadata: MobileRideMapRouteEndpointMetadata = .empty,
        segments: [MobileRideMapSegmentDisplayMetadata] = [],
        backgroundGapCount: UInt64 = 0,
        truncated: Bool,
        segmentsOmittedByBudget: Bool = false
    ) {
        displayPoints = points
        self.cameraRegion = cameraRegion
        self.endpointMetadata = endpointMetadata
        self.segments = segments
        self.backgroundGapCount = backgroundGapCount
        pointsTruncated = truncated
        self.segmentsOmittedByBudget = segmentsOmittedByBudget
        projectionVersion &+= 1
    }

    private func replaceDetailDisplayPoints(
        _ points: [MobileRideMapRouteDisplayPoint],
        speedColoredSegments: [MobileSpeedColoredRouteSegmentDto] = [],
        cameraRegion: MobileRideMapCameraRegion? = nil,
        endpointMetadata: MobileRideMapRouteEndpointMetadata = .empty,
        segments: [MobileRideMapSegmentDisplayMetadata] = [],
        backgroundGapCount: UInt64 = 0,
        truncated: Bool,
        segmentsOmittedByBudget: Bool = false
    ) {
        detailDisplayPoints = points
        detailSpeedColoredSegments = speedColoredSegments
        detailCameraRegion = cameraRegion
        detailEndpointMetadata = endpointMetadata
        detailSegments = segments
        detailBackgroundGapCount = backgroundGapCount
        detailPointsTruncated = truncated
        detailSegmentsOmittedByBudget = segmentsOmittedByBudget
        detailProjectionVersion &+= 1
    }

    func clearRouteProjection() {
        replaceDisplayPoints([], truncated: false)
        detailRoutePresence = .emptyRide
        clearMusicMetadata()
        detailTimeline = nil
        detailTimelineOriginWallClockMs = 0
        detailAggregates = nil
        detailMeasurements = nil
        detailProjectionRideID = nil
        detailSourcePointsOmittedByBudget = false
        detailSourceSegmentsOmittedByBudget = false
        routeLoading = false
        detailRouteLoading = false
        routeError = nil
        detailRouteError = nil
        replaceDetailDisplayPoints([], truncated: false)
    }

    func invalidateProjectionWork() {
        selectionTask?.cancel()
        selectionCancellation?.cancel()
        viewportCancellation?.cancel()
        viewportTask?.cancel()
        detailLoadGeneration &+= 1
        viewportLoadGeneration &+= 1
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
        invalidateProjectionWork()
        routeLoading = false
        detailRouteLoading = false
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

    func loadRouteThumbnailsIfNeeded() {
        let candidateRides = knownRides
        guard !candidateRides.isEmpty, let state = stateProvider() else { return }
        let staleCandidates =
            candidateRides
            .filter {
                $0.summary.pointCount > 0
                    && (routeThumbnailsByRideID[$0.rideID] == nil
                        || routeThumbnailPointCountsByRideID[$0.rideID] != $0.summary.pointCount)
            }
        guard !staleCandidates.isEmpty else { return }

        thumbnailTask?.cancel()
        thumbnailGeneration &+= 1
        let generation = thumbnailGeneration
        let batch = Array(staleCandidates.prefix(64))
        let batchIDs = batch.map(\.rideID)
        let batchPointCounts = Dictionary(
            uniqueKeysWithValues: batch.map { ($0.rideID, $0.summary.pointCount) }
        )

        thumbnailTask = Task { [weak self] in
            do {
                let thumbnails = try await Self.runCancellableDetached(priority: .utility) {
                    try state.projectRouteThumbnails(
                        rideIDs: batchIDs,
                        maxPointsPerRide: 32
                    )
                }
                guard let self, !Task.isCancelled, self.thumbnailGeneration == generation else { return }
                self.thumbnailTask = nil
                for (rideID, polyline) in thumbnails {
                    self.routeThumbnailsByRideID[rideID] = polyline
                    if let pointCount = batchPointCounts[rideID] {
                        self.routeThumbnailPointCountsByRideID[rideID] = pointCount
                    }
                }
            } catch {
                guard let self, self.thumbnailGeneration == generation else { return }
                self.thumbnailTask = nil
            }
        }
    }

    private func load(selecting requestedRideID: String? = nil) {
        let generation = queryGeneration
        queryDateAfterMilliseconds = historyDateAfterMilliseconds
        error = nil
        isLoading = true

        guard let state = stateProvider() else {
            finishLoad(
                generation: generation,
                error: .storageError("Rust ride database is unavailable")
            )
            return
        }

        let filter = historyFilter
        let nowWallClockMs =
            selectedWeekBucket != nil && weeklyNowWallClockMs > 0
            ? weeklyNowWallClockMs
            : currentWallClockMilliseconds
        let selectionToPreserve = requestedRideID == nil ? selectedRideID : nil
        loadTask = Task { [weak self] in
            do {
                let result = try await Self.runCancellableDetached(priority: .userInitiated) {
                    let snapshot = try state.storedHistorySnapshot(
                        cursor: nil,
                        limit: Self.limits.historyPageLimit,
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
                guard let self,
                    self.accepts(generation: generation, isCancelled: Task.isCancelled)
                else { return }
                self.loadTask = nil
                self.isLoading = false
                self.rides = result.0
                self.periodRollups = result.3
                self.weeklyBuckets = result.4.weeklyBuckets
                self.personalRecords = result.4.personalRecords
                self.weeklyNowWallClockMs = nowWallClockMs
                self.vehicleIdentities = Self.mergeVehicleIdentities(
                    existing: result.2.map(\.platformIdentifier),
                    incoming: result.0.flatMap { [$0.associatedVehicle, $0.candidateVehicle].compactMap { $0 } }
                )
                self.vehicleNames = Self.vehicleNames(result.2, summaries: result.0)
                self.cursor = result.1
                self.canLoadMore = result.1 != nil
                self.error = nil
                self.applyQueryResult(
                    requestedRideID: requestedRideID,
                    selectionError: Self.selectionError(
                        requestedID: requestedRideID,
                        summaries: result.0
                    )
                )
            } catch {
                guard let self,
                    self.accepts(generation: generation, isCancelled: Task.isCancelled)
                else { return }
                self.finishLoad(
                    generation: generation,
                    error: Self.mapError(error)
                )
            }
        }
    }

    func loadMore() {
        guard canLoadMore,
            loadTask == nil,
            isLoading == false,
            let cursor,
            let state = stateProvider()
        else { return }
        pageTask?.cancel()
        queryGeneration &+= 1
        let generation = queryGeneration
        let filter = historyFilter
        pageTask = Task { [weak self] in
            do {
                let page = try await Self.runCancellableDetached(priority: .userInitiated) {
                    try state.storedHistoryPage(
                        cursor: cursor,
                        limit: Self.limits.historyPageLimit,
                        filter: filter
                    )
                }
                guard let self,
                    self.accepts(generation: generation, isCancelled: Task.isCancelled)
                else { return }
                self.pageTask = nil
                self.rides = Self.appendingUniqueHistory(
                    existing: self.rides,
                    incoming: page.summaries
                )
                self.vehicleIdentities = Self.mergeVehicleIdentities(
                    existing: self.vehicleIdentities,
                    incoming: page.summaries.flatMap { [$0.associatedVehicle, $0.candidateVehicle].compactMap { $0 } }
                )
                self.vehicleNames = Self.mergeVehicleNames(
                    existing: self.vehicleNames,
                    incoming: Self.vehicleNames([], summaries: page.summaries)
                )
                self.cursor = page.nextCursor
                self.canLoadMore = page.nextCursor != nil
                self.error = nil
            } catch {
                guard let self,
                    self.accepts(generation: generation, isCancelled: Task.isCancelled)
                else { return }
                self.pageTask = nil
                self.error = Self.mapError(error)
            }
        }
    }

    func setDateFilter(_ filter: DateFilter) {
        guard dateFilter != filter || selectedWeekBucket != nil else { return }
        dateFilter = filter
        selectedWeekBucket = nil
        reload()
    }

    func setVehicleFilter(_ identity: String?) {
        guard vehicleFilter != identity else { return }
        vehicleFilter = identity
        selectedWeekBucket = nil
        reload()
    }

    func setIncludeShortRides(_ include: Bool) {
        guard includeShortRides != include else { return }
        includeShortRides = include
        selectedWeekBucket = nil
        reload()
    }

    func setSelectedWeek(_ bucket: MobileRideHistoryWeeklyBucketDto?) {
        guard selectedWeekBucket != bucket else { return }
        selectedWeekBucket = bucket
        reload()
    }

    func clearFilters() {
        let searchChanged = !searchText.isEmpty
        let filtersChanged =
            dateFilter != .last30Days
            || vehicleFilter != nil
            || includeShortRides
            || selectedWeekBucket != nil
        guard searchChanged || filtersChanged else { return }
        searchText = ""
        dateFilter = .last30Days
        vehicleFilter = nil
        includeShortRides = false
        selectedWeekBucket = nil
        if !searchChanged {
            reload()
        }
    }

    func selectFromHistoryList(_ rideID: String) {
        if containsKnownRide(id: rideID) {
            select(rideID: rideID, requestedPointLimit: Int(Self.limits.historyContextPerRouteBudget))
        } else {
            reload(selecting: rideID)
        }
    }

    func setError(_ error: MobileRideMapError?) {
        self.error = error
    }

    private func scheduleSearchReload() {
        searchTask?.cancel()
        let delay = Self.searchDebounce(for: searchText)
        searchTask = Task { [weak self] in
            if delay != .zero {
                do {
                    try await Task.sleep(for: delay)
                } catch {
                    return
                }
            }
            guard !Task.isCancelled, let self else { return }
            self.searchTask = nil
            self.reload()
        }
    }

    private func finishLoad(
        generation: UInt64,
        error: MobileRideMapError
    ) {
        guard accepts(generation: generation, isCancelled: false) else { return }
        loadTask = nil
        isLoading = false
        self.error = error
        applyLoadFailure(error)
    }

    private func accepts(generation: UInt64, isCancelled: Bool) -> Bool {
        Self.shouldApplyHistoryQuery(
            generation: generation,
            currentGeneration: queryGeneration,
            isCancelled: isCancelled
        )
    }

    private var currentWallClockMilliseconds: UInt64 {
        let milliseconds = dateProvider().timeIntervalSince1970 * 1_000
        guard milliseconds.isFinite, milliseconds > 0 else { return 0 }
        return UInt64(milliseconds)
    }

    private var historyDateAfterMilliseconds: UInt64? {
        guard dateFilter == .last30Days else { return nil }
        let milliseconds = currentWallClockMilliseconds
        let window = Self.limits.historyRecentWindowMilliseconds
        return milliseconds > window ? milliseconds - window : 0
    }

    private var historyFilter: MobileRideHistoryFilterDto {
        let createdAfter: UInt64?
        let createdBeforeExclusive: UInt64?
        if let selectedWeekBucket {
            createdAfter = selectedWeekBucket.weekStartMs
            if selectedWeekBucket.weekIndex == 7 {
                createdBeforeExclusive =
                    selectedWeekBucket.weekEndMs < UInt64.max
                    ? selectedWeekBucket.weekEndMs + 1
                    : nil
            } else {
                createdBeforeExclusive = selectedWeekBucket.weekEndMs
            }
        } else {
            createdAfter = queryDateAfterMilliseconds ?? historyDateAfterMilliseconds
            createdBeforeExclusive = nil
        }
        return MobileRideHistoryFilterDto(
            createdAfterMilliseconds: createdAfter,
            vehicleIdentity: vehicleFilter,
            searchText: Self.normalizedSearchText(searchText),
            includeShortRides: includeShortRides,
            createdBeforeExclusiveMilliseconds: createdBeforeExclusive
        )
    }

    static func selectionError(
        requestedID: String?,
        summaries: [MobileRideMapHistorySummaryDto]
    ) -> MobileRideMapError? {
        guard let requestedID, summaries.contains(where: { $0.rideID == requestedID }) == false else {
            return nil
        }
        return .rideNotFound
    }

    static func appendingUniqueHistory(
        existing: [MobileRideMapHistorySummaryDto],
        incoming: [MobileRideMapHistorySummaryDto]
    ) -> [MobileRideMapHistorySummaryDto] {
        var seen = Set(existing.map(\.rideID))
        return existing + incoming.filter { seen.insert($0.rideID).inserted }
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

    private static func mergeVehicleNames(
        existing: [String: String],
        incoming: [String: String]
    ) -> [String: String] {
        existing.merging(incoming) { _, incoming in incoming }
    }

    static func preferredHistorySelection(
        requestedID: String?,
        currentID: String?,
        summaries: [MobileRideMapHistorySummaryDto]
    ) -> String? {
        if let requestedID {
            return summaries.first(where: { $0.rideID == requestedID })?.rideID
        }
        return summaries.first(where: { $0.rideID == currentID })?.rideID
            ?? summaries.first?.rideID
    }

    static func selectionAction(
        requestedID: String?,
        currentID: String?,
        summaries: [MobileRideMapHistorySummaryDto]
    ) -> SelectionAction {
        guard let requestedID else {
            return summaries.isEmpty ? .load(nil) : .none
        }
        guard summaries.contains(where: { $0.rideID == requestedID }) else {
            return .load(requestedID)
        }
        return currentID == requestedID ? .none : .select(requestedID)
    }

    static func detailPointsAreTruncated(
        sourcePointsOmittedByBudget: Bool,
        viewportPointsOmittedByBudget: Bool
    ) -> Bool {
        sourcePointsOmittedByBudget || viewportPointsOmittedByBudget
    }

    static func detailSegmentsAreOmitted(
        sourceSegmentsOmittedByBudget: Bool,
        viewportSegmentsOmittedByBudget: Bool
    ) -> Bool {
        sourceSegmentsOmittedByBudget || viewportSegmentsOmittedByBudget
    }

    static func shouldApplyHistoryDetailLoad(
        rideID: String,
        selectedRideID: String?,
        loadGeneration: UInt64,
        currentGeneration: UInt64,
        isCancelled: Bool
    ) -> Bool {
        !isCancelled && loadGeneration == currentGeneration && selectedRideID == rideID
    }

    static func shouldApplyHistoryDetailViewport(
        rideID: String,
        selectedRideID: String?,
        expectedProjectionRideID: String?,
        currentProjectionRideID: String?,
        loadGeneration: UInt64,
        currentGeneration: UInt64,
        viewportLoadGeneration: UInt64,
        currentViewportLoadGeneration: UInt64,
        isCancelled: Bool
    ) -> Bool {
        !isCancelled
            && loadGeneration == currentGeneration
            && selectedRideID == rideID
            && expectedProjectionRideID == rideID
            && currentProjectionRideID == expectedProjectionRideID
            && viewportLoadGeneration == currentViewportLoadGeneration
    }

    static func shouldApplyHistoryQuery(
        generation: UInt64,
        currentGeneration: UInt64,
        isCancelled: Bool
    ) -> Bool {
        !isCancelled && generation == currentGeneration
    }

    static func searchDebounce(for searchText: String) -> Duration {
        normalizedSearchText(searchText) == nil ? .zero : .milliseconds(250)
    }

    static func normalizedSearchText(_ text: String) -> String? {
        let normalized = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return normalized.isEmpty ? nil : normalized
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
