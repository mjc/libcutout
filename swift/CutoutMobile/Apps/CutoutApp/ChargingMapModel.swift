import CutoutMobile
import CutoutMobileFFI
import Foundation
import MapKit
import Observation

typealias ChargingMapPageQuery =
    @Sendable (
        MobileGeoBoundsDto, MobileChargingFilterDto, MobileMapPointCursorDto?, UInt32
    ) async throws -> MobileChargingPageDto
typealias ChargingMapSpotQuery = @Sendable (String) async throws -> MobileChargingSpotDto?
typealias ChargingMapNearbyQuery =
    @Sendable (
        MobileGeoBoundsDto, MobileMapCoordinateDto, MobileChargingFilterDto, UInt32
    ) async throws -> [MobileChargingSpotDto]
typealias ChargingMapVoteWrite =
    @Sendable (
        String, UInt64, MobileChargingVoteDto?
    ) async throws -> Void

typealias ChargingMapWithdrawal = @Sendable (String, UInt64) async throws -> Void
typealias ChargingBlockedOperationsQuery = @Sendable () async throws -> [MobileChargingSyncConflictDto]
typealias ChargingOperationResolution =
    @Sendable (
        String, UInt64, MobileChargingResolutionDto
    ) async throws -> Void

func withChargingDatabase<Result: Sendable>(
    open: @Sendable () async throws -> RideDatabaseHandle = { try await RustPersistenceStore.open() },
    _ operation: @Sendable (RideDatabaseHandle) async throws -> Result
) async throws -> Result {
    do {
        let database = try await open()
        return try await operation(database)
    } catch let error as MobileChargingError {
        throw error
    } catch let error as CancellationError {
        throw error
    } catch {
        throw mobileChargingFallbackError(stage: .open)
    }
}

@MainActor
@Observable
final class ChargingMapModel {
    private let queryPage: ChargingMapPageQuery
    private let readSpot: ChargingMapSpotQuery
    private let nearbySpots: ChargingMapNearbyQuery
    private let writeVote: ChargingMapVoteWrite
    private let writeWithdrawal: ChargingMapWithdrawal
    private let queryBlockedOperations: ChargingBlockedOperationsQuery
    private let resolveOperation: ChargingOperationResolution
    private let communitySync: ChargingCommunitySync?
    private let owner: MobileChargingMapOwner
    private var loadingTask: Task<Void, Never>?
    private var discoveryTask: Task<Void, Never>?
    private var communitySyncTask: Task<Void, Never>?
    private var snapshot: MobileChargingMapSnapshotDto

    var spots: [MobileChargingSpotDto] { snapshot.spots }
    var selectedSpot: MobileChargingSpotDto? { snapshot.selected }
    var filter: MobileChargingFilterDto { snapshot.filter }
    var queryID: Int { Int(truncatingIfNeeded: snapshot.queryId) }
    var isLoading: Bool { snapshot.isLoading }
    var hasMore: Bool { snapshot.hasMore }
    var limitReached: Bool { snapshot.limitReached }
    var error: MobileChargingError? { snapshot.error.map(Self.chargingError) }
    var pendingVoteIDs: Set<String> { Set(snapshot.pendingVoteIds) }
    var pendingWithdrawalIDs: Set<String> { Set(snapshot.pendingWithdrawalIds) }
    var voteError: MobileChargingError? { snapshot.voteError.map(Self.chargingError) }
    var userLocation: MobileMapCoordinateDto? { snapshot.userLocation }
    var discoveryTarget: MobileMapCoordinateDto? { snapshot.discoveryTarget }
    var blockedChargingOperations: [MobileChargingSyncConflictDto] { snapshot.blockedOperations }
    var blockedOperationsError: MobileChargingError? {
        snapshot.blockedOperationsError.map(Self.chargingError)
    }

    var communitySyncStatus: ChargingCommunitySyncStatus {
        let reported = communitySync?.status ?? .notStarted
        return Self.communitySyncStatus(
            from: mobileChargingEffectiveSyncStatus(
                reported: Self.displaySyncStatus(reported),
                blockedOperationsError: snapshot.blockedOperationsError,
                blockedReasons: snapshot.blockedOperations.map(\.reason)
            )
        )
    }
    var communitySyncPendingCount: UInt32 { communitySync?.pendingCount ?? 0 }
    var communitySyncDownloaded: UInt32 { communitySync?.downloaded ?? 0 }
    var communitySyncUploaded: UInt32 { communitySync?.uploaded ?? 0 }

    init(
        filter: MobileChargingFilterDto = MobileChargingFilterDto(
            cost: nil, connector: nil, voltageVolts: nil, venue: nil
        ),
        queryPage: @escaping ChargingMapPageQuery,
        readSpot: @escaping ChargingMapSpotQuery,
        nearbySpots: @escaping ChargingMapNearbyQuery = { _, _, _, _ in [] },
        writeVote: @escaping ChargingMapVoteWrite,
        writeWithdrawal: @escaping ChargingMapWithdrawal = { _, _ in
            throw mobileChargingFallbackError(stage: .open)
        },
        queryBlockedOperations: @escaping ChargingBlockedOperationsQuery = { [] },
        resolveOperation: @escaping ChargingOperationResolution = { _, _, _ in
            throw mobileChargingFallbackError(stage: .open)
        },
        communitySync: ChargingCommunitySync? = nil
    ) {
        let owner = MobileChargingMapOwner(filter: filter)
        self.owner = owner
        self.snapshot = owner.snapshot()
        self.queryPage = queryPage
        self.readSpot = readSpot
        self.nearbySpots = nearbySpots
        self.writeVote = writeVote
        self.writeWithdrawal = writeWithdrawal
        self.queryBlockedOperations = queryBlockedOperations
        self.resolveOperation = resolveOperation
        self.communitySync = communitySync
    }

    convenience init(
        database: RideDatabaseHandle? = nil,
        filter: MobileChargingFilterDto = MobileChargingFilterDto(
            cost: nil, connector: nil, voltageVolts: nil, venue: nil)
    ) {
        let openDatabase: @Sendable () async throws -> RideDatabaseHandle = {
            if let database { return database }
            return try await RustPersistenceStore.open()
        }
        self.init(
            filter: filter,
            queryPage: { bounds, filter, cursor, limit in
                try await withChargingDatabase(open: openDatabase) { database in
                    try await database.chargingSpotsInBounds(
                        bounds: bounds, selection: filter, cursor: cursor, limit: limit
                    )
                }
            },
            readSpot: { id in
                try await withChargingDatabase(open: openDatabase) { try await $0.chargingSpot(id: id) }
            },
            nearbySpots: { bounds, origin, filter, limit in
                try await withChargingDatabase(open: openDatabase) { database in
                    try await database.nearbyChargingSpots(
                        bounds: bounds, origin: origin, selection: filter, limit: limit
                    )
                }
            },
            writeVote: { id, revision, vote in
                try await withChargingDatabase(open: openDatabase) { database in
                    _ = try await database.voteChargingSpot(id: id, expectedRevision: revision, vote: vote)
                }
            },
            writeWithdrawal: { id, revision in
                try await withChargingDatabase(open: openDatabase) { database in
                    _ = try await database.withdrawChargingSpot(id: id, expectedRevision: revision)
                }
            },
            queryBlockedOperations: {
                try await withChargingDatabase(open: openDatabase) { try await $0.listBlockedChargingOperations() }
            },
            resolveOperation: { operationID, revision, resolution in
                try await withChargingDatabase(open: openDatabase) { database in
                    try await database.resolveChargingOperation(
                        operationId: operationID, expectedLocalRevision: revision,
                        resolution: resolution
                    )
                }
            },
            communitySync: database == nil ? .shared : nil
        )
    }

    func communitySyncRequested() {
        requestCommunitySync(explicitRetry: false)
    }

    func communityAccountDeletionCompleted() {
        owner.cancelCommunitySync(clearQueued: true)
        communitySync?.cancel()
        communitySyncTask?.cancel()
        communitySyncTask = nil
        Task { [weak self] in
            guard let self else { return }
            await refreshLocalCacheAfterSync()
            await loadBlockedOperations()
        }
    }

    func retryCommunitySync() {
        requestCommunitySync(explicitRetry: true)
    }

    func applicationDidBecomeActive() {
        requestCommunitySync(explicitRetry: false)
    }

    func applicationDidEnterBackground() {
        owner.cancelCommunitySync(clearQueued: false)
        communitySync?.cancel()
        communitySyncTask?.cancel()
        communitySyncTask = nil
    }

    func loadBlockedOperations() async {
        guard let generation = owner.beginBlockedOperationsLoad() else { return }
        syncSnapshot()
        do {
            let operations = try await queryBlockedOperations()
            _ = owner.completeBlockedOperationsLoad(generation: generation, operations: operations)
        } catch let error as MobileChargingError {
            _ = owner.failBlockedOperationsLoad(
                generation: generation, error: mobileChargingErrorKind(error: error)
            )
        } catch {
            _ = owner.failBlockedOperationsLoad(
                generation: generation,
                error: mobileChargingErrorKind(error: mobileChargingFallbackError(stage: .operation))
            )
        }
        syncSnapshot()
    }

    func resolveChargingOperation(
        _ operation: MobileChargingSyncConflictDto,
        resolution: MobileChargingResolutionDto
    ) async throws {
        try await resolveOperation(operation.operationId, operation.localRevision, resolution)
        await loadBlockedOperations()
        await refreshAfterResolution(id: operation.id)
        communitySyncRequested()
    }

    private func refreshAfterResolution(id: String) async {
        if snapshot.bounds != nil {
            await fetchPage(append: false)
        } else {
            loadingTask?.cancel()
            loadingTask = nil
            owner.advanceQuery()
            syncSnapshot()
        }
        guard let request = owner.beginSpotRead(id: id) else { return }
        do {
            let updated = try await readSpot(request.id)
            if owner.completeResolutionRead(
                queryGeneration: request.queryGeneration,
                selectionGeneration: request.selectionGeneration,
                requestTicket: request.requestTicket,
                id: request.id,
                spot: updated
            ) {
                syncSnapshot()
            }
        } catch {
            // Keep the durable decision even when its local presentation read fails.
        }
    }

    private func requestCommunitySync(explicitRetry: Bool) {
        guard let communitySync else { return }
        let plan = owner.requestCommunitySync(explicitRetry: explicitRetry)
        guard plan.runNow else { return }
        let requestGeneration = plan.generation
        var retry = plan.explicitRetry
        communitySyncTask = Task { [weak self] in
            guard let self else { return }
            while true {
                let result = await communitySync.run(explicitRetry: retry)
                guard !Task.isCancelled else { return }
                let step = owner.finishCommunitySyncRound(
                    generation: requestGeneration,
                    result: Self.displaySyncStatus(result),
                    downloadedCount: communitySyncDownloaded
                )
                guard step.shouldLoadBlocked || step.shouldRefreshCache else { return }
                if step.shouldRefreshCache {
                    await refreshLocalCacheAfterSync()
                    guard !Task.isCancelled else { return }
                }
                if step.shouldLoadBlocked {
                    await loadBlockedOperations()
                    guard !Task.isCancelled else { return }
                }
                guard let nextRetry = owner.nextCommunitySyncRound(generation: requestGeneration) else {
                    break
                }
                retry = nextRetry
            }
            communitySyncTask = nil
        }
    }

    private func refreshLocalCacheAfterSync() async {
        if snapshot.bounds != nil { await fetchPage(append: false) }
        await refreshSelectedSpotAfterSync()
        rearmEmptyInitialDiscoveryAfterCacheUpdate()
    }

    private func refreshSelectedSpotAfterSync() async {
        guard let request = owner.beginSyncSelectedRead() else { return }
        do {
            let updated = try await readSpot(request.id)
            guard !Task.isCancelled else { return }
            if owner.completeSyncSelectedRead(
                queryGeneration: request.queryGeneration,
                selectionGeneration: request.selectionGeneration,
                requestTicket: request.requestTicket,
                id: request.id,
                spot: updated
            ) {
                syncSnapshot()
            }
        } catch {
            // Keep the current detail visible when the local read cannot complete.
        }
    }

    private func rearmEmptyInitialDiscoveryAfterCacheUpdate() {
        guard let ticket = owner.rearmEmptyInitialDiscovery(downloadedCount: communitySyncDownloaded)
        else { return }
        beginInitialDiscovery(ticket)
    }

    func setViewport(_ bounds: MobileGeoBoundsDto) {
        guard owner.setViewport(bounds: bounds) else { return }
        loadingTask?.cancel()
        loadingTask = nil
        syncSnapshot()
    }

    func setFilter(_ filter: MobileChargingFilterDto) {
        guard owner.setFilter(filter: filter) else { return }
        loadingTask?.cancel()
        loadingTask = nil
        discoveryTask?.cancel()
        discoveryTask = nil
        syncSnapshot()
    }

    func setUserLocation(_ coordinate: MobileMapCoordinateDto) {
        let ticket = owner.setUserLocation(location: coordinate)
        syncSnapshot()
        if let ticket { beginInitialDiscovery(ticket) }
    }

    func cancelAutomaticDiscovery() {
        owner.cancelAutomaticDiscovery()
        discoveryTask?.cancel()
        discoveryTask = nil
        syncSnapshot()
    }

    func load() async {
        await fetchPage(append: false)
    }

    func loadMore() async {
        await fetchPage(append: true)
    }

    /// Refreshes a spot after its durable save receipt has already been received.
    /// This method performs reads only; it never retries the save operation.
    func refreshSavedSpot(id: String) async {
        if snapshot.bounds != nil {
            while true {
                let viewportQueryID = queryID
                await load()
                guard !Task.isCancelled else { return }
                guard error == nil else { return }
                if queryID == viewportQueryID { break }
            }
        }

        guard let request = owner.beginSpotRead(id: id) else { return }
        do {
            let updated = try await readSpot(request.id)
            guard !Task.isCancelled else { return }
            _ = owner.completeSavedSpotRead(
                queryGeneration: request.queryGeneration,
                requestTicket: request.requestTicket,
                id: request.id,
                spot: updated
            )
            syncSnapshot()
        } catch let error as MobileChargingError {
            guard !Task.isCancelled else { return }
            _ = owner.failSavedSpotRead(
                queryGeneration: request.queryGeneration,
                error: mobileChargingErrorKind(error: error)
            )
            syncSnapshot()
        } catch is CancellationError {
            return
        } catch {
            guard !Task.isCancelled else { return }
            _ = owner.failSavedSpotRead(
                queryGeneration: request.queryGeneration,
                error: mobileChargingErrorKind(error: mobileChargingFallbackError(stage: .operation))
            )
            syncSnapshot()
        }
    }

    func consumeDiscoveryTarget() -> MobileMapCoordinateDto? {
        let target = owner.consumeDiscoveryTarget()
        syncSnapshot()
        return target
    }

    func withdraw(_ spot: MobileChargingSpotDto) async -> Bool {
        guard case .start(let request) = owner.beginWithdrawal(spot: spot) else {
            syncSnapshot()
            return false
        }
        syncSnapshot()
        do {
            try await writeWithdrawal(request.id, request.expectedRevision)
            let accepted = owner.completeWithdrawal(
                id: request.id, revision: request.expectedRevision, error: nil
            )
            syncSnapshot()
            if accepted { communitySyncRequested() }
            return accepted
        } catch let error as MobileChargingError {
            _ = owner.completeWithdrawal(
                id: request.id,
                revision: request.expectedRevision,
                error: mobileChargingErrorKind(error: error)
            )
            syncSnapshot()
        } catch {
            _ = owner.completeWithdrawal(
                id: request.id,
                revision: request.expectedRevision,
                error: mobileChargingErrorKind(error: mobileChargingFallbackError(stage: .operation))
            )
            syncSnapshot()
        }
        return false
    }

    func select(_ spot: MobileChargingSpotDto) {
        _ = owner.selectSpot(spot: spot)
        syncSnapshot()
    }

    func select(id: String?) {
        _ = owner.selectCachedId(id: id)
        syncSnapshot()
    }

    func deselect() {
        owner.deselect()
        syncSnapshot()
    }

    func vote(_ selection: MobileChargingVoteDto, forSpotID: String? = nil) async {
        guard
            case .start(let request) = owner.beginSelectedVote(
                selection: selection, forSpotId: forSpotID
            )
        else { return }
        syncSnapshot()
        let task = Task { [readSpot, writeVote] in
            do {
                try await writeVote(request.id, request.expectedRevision, request.vote)
                self.communitySyncRequested()
                let requestTicket = self.owner.beginObservation()
                let updated = try await readSpot(request.id)
                _ = self.owner.completeVote(
                    id: request.id,
                    requestTicket: requestTicket,
                    updated: updated,
                    error: nil
                )
            } catch let error as MobileChargingError {
                _ = self.owner.completeVote(
                    id: request.id,
                    requestTicket: nil,
                    updated: nil,
                    error: mobileChargingErrorKind(error: error)
                )
            } catch is CancellationError {
                _ = self.owner.completeVote(
                    id: request.id,
                    requestTicket: nil,
                    updated: nil,
                    error: nil
                )
            } catch {
                _ = self.owner.completeVote(
                    id: request.id,
                    requestTicket: nil,
                    updated: nil,
                    error: mobileChargingErrorKind(error: mobileChargingFallbackError(stage: .operation))
                )
            }
            self.syncSnapshot()
        }
        await task.value
    }

    private func fetchPage(append: Bool) async {
        if !append { loadingTask?.cancel() }
        guard let request = owner.beginPageLoad(append: append) else { return }
        syncSnapshot()
        let task = Task { [queryPage] in
            do {
                let page = try await queryPage(
                    request.bounds, request.filter, request.cursor, request.limit
                )
                if Task.isCancelled {
                    self.cancelled(generation: request.generation)
                    return
                }
                let result = self.owner.completePageLoad(
                    generation: request.generation,
                    requestTicket: request.requestTicket,
                    append: request.append,
                    page: page
                )
                guard result.applied else { return }
                self.loadingTask = nil
                self.syncSnapshot()
                if let discovery = result.discovery {
                    self.beginInitialDiscovery(discovery)
                }
            } catch let error as MobileChargingError {
                self.fail(error, append: request.append, generation: request.generation)
            } catch is CancellationError {
                self.cancelled(generation: request.generation)
            } catch {
                self.fail(
                    mobileChargingFallbackError(stage: .operation),
                    append: request.append,
                    generation: request.generation
                )
            }
        }
        loadingTask = task
        await withTaskCancellationHandler {
            await task.value
        } onCancel: {
            task.cancel()
        }
    }

    private func beginInitialDiscovery(_ ticket: MobileChargingDiscoveryTicketDto) {
        let request = ticket.request
        let task = Task { [nearbySpots] in
            do {
                let matches = try await nearbySpots(
                    request.bounds, request.origin, request.filter, request.limit
                )
                if Task.isCancelled {
                    self.cancelInitialDiscovery(generation: ticket.generation)
                    return
                }
                if self.owner.completeDiscovery(
                    generation: ticket.generation, nearest: matches.first?.input?.coordinate
                ) {
                    self.discoveryTask = nil
                    self.syncSnapshot()
                }
            } catch let error as MobileChargingError {
                self.failInitialDiscovery(error, generation: ticket.generation)
            } catch is CancellationError {
                self.cancelInitialDiscovery(generation: ticket.generation)
            } catch {
                self.failInitialDiscovery(
                    mobileChargingFallbackError(stage: .operation), generation: ticket.generation
                )
            }
        }
        discoveryTask = task
    }

    private func failInitialDiscovery(_ error: MobileChargingError, generation: UInt64) {
        if Task.isCancelled {
            cancelInitialDiscovery(generation: generation)
            return
        }
        if owner.failDiscovery(
            generation: generation, error: mobileChargingErrorKind(error: error)
        ) {
            discoveryTask = nil
            syncSnapshot()
        }
    }

    private func cancelInitialDiscovery(generation: UInt64) {
        if owner.cancelDiscovery(generation: generation) {
            discoveryTask = nil
            syncSnapshot()
        }
    }

    private func fail(_ error: MobileChargingError, append: Bool, generation: UInt64) {
        if Task.isCancelled {
            cancelled(generation: generation)
            return
        }
        if owner.failPageLoad(
            generation: generation, append: append, error: mobileChargingErrorKind(error: error)
        ) {
            loadingTask = nil
            syncSnapshot()
        }
    }

    private func cancelled(generation: UInt64) {
        if owner.cancelPageLoad(generation: generation) {
            loadingTask = nil
            syncSnapshot()
        }
    }

    private func syncSnapshot() {
        snapshot = owner.snapshot()
    }

    private static func chargingError(_ kind: MobileChargingErrorKindDto) -> MobileChargingError {
        switch kind {
        case .invalidPin: .InvalidPin
        case .accessNoteBlank: .AccessNoteBlank
        case .accessNoteTooLong: .AccessNoteTooLong
        case .accessNoteControlCharacter: .AccessNoteControlCharacter
        case .invalidMetadata: .InvalidMetadata
        case .invalidIdentifier: .InvalidIdentifier
        case .invalidLimit: .InvalidLimit
        case .conflict: .Conflict
        case .notOwned: .NotOwned
        case .notFound: .NotFound
        case .outboxFull: .OutboxFull
        case .unavailable: .Unavailable
        case .storageFailure: .StorageFailure
        case .unauthorized: .Unauthorized
        case .rejected: .Rejected
        case .throttled: .Throttled
        case .network: .Network
        }
    }

    private static func displaySyncStatus(
        _ status: ChargingCommunitySyncStatus
    ) -> MobileChargingCommunitySyncStatusDto {
        switch status {
        case .notStarted: .notStarted
        case .syncing: .syncing
        case .synced: .synced
        case .pending: .pending
        case .conflict: .conflict
        case .rejected: .rejected
        case .offline: .offline
        case .authenticationRequired: .authenticationRequired
        case .throttled: .throttled
        case .storageUnavailable: .storageUnavailable
        case .registrationUncertain: .registrationUncertain
        case .deletionPending: .deletionPending
        case .deleted: .deleted
        }
    }

    private static func communitySyncStatus(
        from status: MobileChargingCommunitySyncStatusDto
    ) -> ChargingCommunitySyncStatus {
        switch status {
        case .notStarted: .notStarted
        case .syncing: .syncing
        case .synced: .synced
        case .pending: .pending
        case .conflict: .conflict
        case .rejected: .rejected
        case .offline: .offline
        case .authenticationRequired: .authenticationRequired
        case .throttled: .throttled
        case .storageUnavailable: .storageUnavailable
        case .registrationUncertain: .registrationUncertain
        case .deletionPending: .deletionPending
        case .deleted: .deleted
        }
    }
}

enum ChargingSpotPresentation {
    static let unknownNameKey = "charging.spot.name.unknown"
    static let unknownPowerKey = "charging.spot.power.unknown"
    static let pendingStatusKey = "charging.spot.status.pending"
    static let communityCountsKey = "charging.spot.votes.community"

    static var unknownName: String { localizedAppText(unknownNameKey) }
    static var unknownPower: String { localizedAppText(unknownPowerKey) }
    static var pendingStatus: String { localizedAppText(pendingStatusKey) }
    static var communityCounts: String { localizedAppText(communityCountsKey) }

    static func voteAccessibilityValue(
        count: UInt64?, selected: Bool, locale: Locale = .current
    ) -> String {
        let selection = localizedAppText(
            selected ? "charging.vote.selected" : "charging.vote.not_selected",
            arguments: [],
            bundle: appLocalizationBundle,
            locale: locale
        )
        guard let count else { return selection }
        return localizedAppText(
            "charging.vote.accessibility_count.\(count == 1 ? "one" : "other")",
            arguments: [count.formatted(.number.locale(locale)), selection],
            bundle: appLocalizationBundle,
            locale: locale
        )
    }
}
