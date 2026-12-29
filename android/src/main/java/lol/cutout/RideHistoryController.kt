package lol.cutout

import android.util.Log
import java.util.Locale
import uniffi.cutout_mobile_ffi.MobileHistoryDateRangeDto
import uniffi.cutout_mobile_ffi.MobileHistoryDetailTicketDto
import uniffi.cutout_mobile_ffi.MobileHistoryListItemDto
import uniffi.cutout_mobile_ffi.MobileHistoryWeekWindowDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryStateDto
import uniffi.cutout_mobile_ffi.MobileRideCursorDto
import uniffi.cutout_mobile_ffi.MobileRideDatabaseException
import uniffi.cutout_mobile_ffi.MobileRideDetailBundleDto
import uniffi.cutout_mobile_ffi.MobileRideDetailPointDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTelemetryAggregatesDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineDto
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryOwner
import uniffi.cutout_mobile_ffi.MobileRideHistoryPeriodDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryPersonalRecordsDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryRollupDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryRollupInputDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryVehicleOptionDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryWeeklyBucketDto
import uniffi.cutout_mobile_ffi.MobileRideIdDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionDto
import uniffi.cutout_mobile_ffi.MobileRideMeasurementsDto
import uniffi.cutout_mobile_ffi.MobileRideRecordDto
import uniffi.cutout_mobile_ffi.MobileRouteThumbnailInputPointDto
import uniffi.cutout_mobile_ffi.MobileRouteThumbnailPointDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.mobileHistoryRouteMatchesRide
import uniffi.cutout_mobile_ffi.mobileRestoreRideSelectionIndex
import uniffi.cutout_mobile_ffi.mobileShouldFitHistoryRoute

data class RideHistoryState(
    val rides: List<MobileRideRecordDto> = emptyList(),
    val rollups: Map<MobileRideHistoryPeriodDto, MobileRideHistoryRollupDto> = emptyMap(),
    val rollupItems: List<MobileRideHistoryRollupInputDto> = emptyList(),
    val weeklyBuckets: List<MobileRideHistoryWeeklyBucketDto> = emptyList(),
    val personalRecords: MobileRideHistoryPersonalRecordsDto? = null,
    val selectedWeek: MobileRideHistoryWeeklyBucketDto? = null,
    val vehicles: List<MobileRideHistoryVehicleOptionDto> = emptyList(),
    val vehicleKindsByPlatformId: Map<String, MobileVehicleKindDto> = emptyMap(),
    val contextThumbnailPoints: Map<String, List<MobileRouteThumbnailInputPointDto>> = emptyMap(),
    val projectedThumbnails: Map<String, List<MobileRouteThumbnailPointDto>> = emptyMap(),
    val knownRideAggregates: Map<String, MobileRideDetailTelemetryAggregatesDto> = emptyMap(),
    val nextCursor: MobileRideCursorDto? = null,
    val selected: MobileRideRecordDto? = null,
    val listPreviewRide: MobileRideRecordDto? = null,
    val listPreviewRoute: MobileRideMapRouteProjectionDto? = null,
    val route: MobileRideMapRouteProjectionDto? = null,
    val routeRideId: MobileRideIdDto? = null,
    val detailTimeline: MobileRideDetailTimelineDto? = null,
    val detailAggregates: MobileRideDetailTelemetryAggregatesDto? = null,
    val detailMeasurements: MobileRideMeasurementsDto? = null,
    val detailAnchorWallClockMs: ULong? = null,
    val mapLayerMode: RideMapLayerMode = RideMapLayerMode.STANDARD,
    val musicHistory: MobileMusicHistoryDto? = null,
    val musicHistoryState: MobileMusicHistoryStateDto? = null,
    val musicError: String? = null,
    val loading: Boolean = false,
    val loadingMore: Boolean = false,
    val error: String? = null,
)

internal fun rideIdKey(id: MobileRideIdDto): String =
    id.bytes.joinToString("") { "%02x".format(Locale.ROOT, it) }

internal fun toRollupInput(ride: MobileRideRecordDto): MobileRideHistoryRollupInputDto {
    val durationMs = ride.durationMilliseconds.takeIf { it > 0uL } ?: when (val elapsed = ride.summary.elapsedTime) {
        is MobileRideElapsedTimeDto.Complete -> elapsed.durationMilliseconds
        is MobileRideElapsedTimeDto.Partial -> elapsed.durationMilliseconds
        MobileRideElapsedTimeDto.Unavailable -> 0uL
    }
    return MobileRideHistoryRollupInputDto(
        startedAtMs = ride.createdAtMilliseconds,
        distanceMm = ride.summary.distanceMillimetres,
        durationMs = durationMs,
        maxSpeedMmPerS = null,
    )
}

internal fun <T> restoreRideSelection(
    previousIdentity: ByteArray?,
    rows: List<T>,
    identity: (T) -> ByteArray,
): T? {
    val index = mobileRestoreRideSelectionIndex(
        previousIdentity = previousIdentity,
        rowIdentities = rows.map(identity),
    ) ?: return null
    return rows.getOrNull(index.toInt())
}

internal fun historyRouteMatchesRide(projectedIdentity: ByteArray?, selectedIdentity: ByteArray): Boolean =
    mobileHistoryRouteMatchesRide(projectedIdentity, selectedIdentity)

internal fun shouldFitHistoryRoute(previousIdentity: ByteArray?, currentIdentity: ByteArray, explicitFit: Boolean): Boolean =
    mobileShouldFitHistoryRoute(previousIdentity, currentIdentity, explicitFit)

/** Split detail timeline points into thumbnail segments on explicit discontinuities as well as segment ID changes. */
internal fun buildThumbnailInputPointsFromTimeline(
    points: List<MobileRideDetailPointDto>,
): List<MobileRouteThumbnailInputPointDto> {
    if (points.isEmpty()) return emptyList()
    var syntheticSegmentId = 0u
    var lastOriginalSegmentId: UInt? = null
    val result = ArrayList<MobileRouteThumbnailInputPointDto>(points.size)
    for ((index, pt) in points.withIndex()) {
        if (index > 0 && (!pt.connectedToPrevious || pt.segmentId != lastOriginalSegmentId)) {
            syntheticSegmentId += 1u
        }
        lastOriginalSegmentId = pt.segmentId
        result.add(
            MobileRouteThumbnailInputPointDto(
                latitudeE7 = pt.latitudeE7,
                longitudeE7 = pt.longitudeE7,
                speedMmPerS = pt.speedMmPerS,
                segmentId = syntheticSegmentId,
            ),
        )
    }
    return result
}

private fun toHistoryListItem(ride: MobileRideRecordDto): MobileHistoryListItemDto =
    MobileHistoryListItemDto(
        rideId = rideIdKey(ride.id),
        createdAtMs = ride.createdAtMilliseconds,
        pointCount = ride.summary.pointCount,
    )

private fun orderRides(rides: List<MobileRideRecordDto>, orderedKeys: List<String>): List<MobileRideRecordDto> {
    val byKey = LinkedHashMap<String, MobileRideRecordDto>(rides.size)
    for (ride in rides) {
        byKey.putIfAbsent(rideIdKey(ride.id), ride)
    }
    return orderedKeys.mapNotNull { byKey[it] }
}

/**
 * Thin Android client over the shared Rust [MobileRideHistoryOwner].
 * Rust owns query generations, paging cursors, stale callback rejection,
 * selection/detail admission, filter state, and thumbnail admission.
 */
class RideHistoryController(private val runtime: RideMapRuntime, private val now: () -> Long = System::currentTimeMillis) {
    internal fun photoDatabase() = runtime.databaseForNativeOwner()

    internal val owner = MobileRideHistoryOwner()

    var state = RideHistoryState()
        private set
    val searchText: String
        get() = owner.snapshot().searchText
    val vehicleIdentity: String?
        get() = owner.snapshot().vehicleFilter
    val includeShortRides: Boolean
        get() = owner.snapshot().includeShortRides
    val last30Days: Boolean
        get() = owner.snapshot().dateRange == MobileHistoryDateRangeDto.LAST30_DAYS
    val hasActiveFilters: Boolean
        get() = owner.snapshot().hasActiveFilters

    var onChanged: (() -> Unit)? = null

    internal fun currentWallClockMs(): ULong = now().coerceAtLeast(0L).toULong()

    private data class RefreshPayload(
        val rides: List<MobileRideRecordDto>,
        val retainedRide: MobileRideRecordDto?,
        val nextCursor: MobileRideCursorDto?,
        val vehicles: List<MobileRideHistoryVehicleOptionDto>,
        val rollups: Map<MobileRideHistoryPeriodDto, MobileRideHistoryRollupDto>,
        val weeklyBuckets: List<MobileRideHistoryWeeklyBucketDto>,
        val personalRecords: MobileRideHistoryPersonalRecordsDto?,
        val vehicleKindsByPlatformId: Map<String, MobileVehicleKindDto>,
        val projectedThumbnails: Map<String, List<MobileRouteThumbnailPointDto>>,
    )

    private data class SelectionLoadPayload(
        val token: ULong,
        val bundle: MobileRideDetailBundleDto?,
    )

    fun refresh(preserveSelection: Boolean = false) {
        if (!preserveSelection) {
            runtime.clearHistorySelection()
        }
        val selected = state.selected.takeIf { preserveSelection }
        val preview = state.listPreviewRide.takeIf { preserveSelection }
        val retainedRide = selected ?: preview
        val retainedCount = if (preserveSelection) state.rides.size.toUInt() else 0u
        val ticket = owner.beginReload(
            nowWallClockMs = currentWallClockMs(),
            requestedRideId = null,
            clearSelection = !preserveSelection,
            retainCount = retainedCount,
        )
        val snap = owner.snapshot()
        state = state.copy(
            loading = snap.loading || snap.detailRouteLoading,
            loadingMore = snap.loadingMore,
            error = null,
            selected = selected,
            mapLayerMode = if (selected != null) state.mapLayerMode else RideMapLayerMode.STANDARD,
            listPreviewRide = preview,
            listPreviewRoute = if (preserveSelection) state.listPreviewRoute else null,
            route = if (preserveSelection) state.route else null,
            routeRideId = if (preserveSelection) state.routeRideId else null,
            detailTimeline = if (preserveSelection) state.detailTimeline else null,
            detailAggregates = if (preserveSelection) state.detailAggregates else null,
            detailMeasurements = if (preserveSelection) state.detailMeasurements else null,
            detailAnchorWallClockMs = if (preserveSelection) state.detailAnchorWallClockMs else null,
            musicHistory = if (preserveSelection) state.musicHistory else null,
            musicHistoryState = if (preserveSelection) state.musicHistoryState else null,
            musicError = if (preserveSelection) state.musicError else null,
        )
        notifyChanged()

        runtime.withDatabase({ db ->
            val rides = mutableListOf<MobileRideRecordDto>()
            var cursor: MobileRideCursorDto? = null
            val snapshot = db.rideHistorySnapshot(cursor, ticket.limit, ticket.nowWallClockMs, ticket.filter)
            var page = snapshot.page
            rides.addAll(page.rides)
            while (page.nextCursor != null && rides.size.toUInt() < ticket.retainCount) {
                cursor = page.nextCursor
                page = db.listRidesFiltered(cursor, ticket.filter, ticket.limit)
                rides.addAll(page.rides)
            }
            val vehicles = snapshot.vehicles
            val rollups = mapOf(
                MobileRideHistoryPeriodDto.LAST7_DAYS to snapshot.last7Days,
                MobileRideHistoryPeriodDto.LAST30_DAYS to snapshot.last30Days,
                MobileRideHistoryPeriodDto.ALL_TIME to snapshot.allTime,
            )
            val vehicleKinds = try {
                db.listGarageVehicles().associate { it.platformIdentifier to it.vehicleKind }
            } catch (error: MobileRideDatabaseException) {
                Log.w(TAG, "Failed to load garage vehicle kinds for history rollup", error)
                emptyMap()
            }
            val candidateKeys = owner.staleThumbnailCandidates(rides.map(::toHistoryListItem)).toSet()
            val ridesNeedingThumbnails = rides.filter { rideIdKey(it.id) in candidateKeys }
            val projectedThumbnails = try {
                if (ridesNeedingThumbnails.isEmpty()) {
                    emptyMap()
                } else {
                    db.projectRouteThumbnails(ridesNeedingThumbnails.map { it.id }, 28u)
                        .associate { rideIdKey(it.rideId) to it.points }
                }
            } catch (error: MobileRideDatabaseException) {
                Log.w(TAG, "Failed to project route thumbnails", error)
                emptyMap()
            }
            RefreshPayload(
                rides = rides,
                retainedRide = retainedRide?.let { db.findRideFiltered(it.id, ticket.filter) },
                nextCursor = page.nextCursor,
                vehicles = vehicles,
                rollups = rollups,
                weeklyBuckets = snapshot.analytics.weeklyBuckets,
                personalRecords = snapshot.analytics.personalRecords,
                vehicleKindsByPlatformId = vehicleKinds,
                projectedThumbnails = projectedThumbnails,
            )
        }) { result ->
            if (runtime.isClosed) return@withDatabase
            var delegatedToSelect = false
            result.fold(
                onSuccess = { payload ->
                    val outcome = owner.commitReload(
                        ticket = ticket,
                        items = payload.rides.map(::toHistoryListItem),
                        nextCursor = payload.nextCursor,
                        thumbnailRideIds = payload.projectedThumbnails.keys.toList(),
                        autoSelectFirst = false,
                        isCancelled = false,
                    )
                    if (!outcome.admitted) return@withDatabase
                    val orderedRides = orderRides(payload.rides, outcome.uniqueRideIds)
                    val afterSnap = owner.snapshot()
                    state = state.copy(
                        rides = orderedRides,
                        rollups = payload.rollups,
                        rollupItems = orderedRides.map(::toRollupInput),
                        weeklyBuckets = payload.weeklyBuckets,
                        personalRecords = payload.personalRecords,
                        nextCursor = outcome.nextCursor,
                        vehicles = payload.vehicles,
                        vehicleKindsByPlatformId = payload.vehicleKindsByPlatformId,
                        projectedThumbnails = state.projectedThumbnails + payload.projectedThumbnails,
                        loading = afterSnap.loading || afterSnap.detailRouteLoading,
                        loadingMore = afterSnap.loadingMore,
                        error = state.error.takeIf { outcome.selectionChanged },
                    )
                    if (outcome.selectionChanged) return@fold
                    val retained = payload.retainedRide
                    when {
                        selected != null && retained != null -> {
                            delegatedToSelect = true
                            select(retained)
                        }
                        selected != null -> {
                            runtime.clearHistorySelection()
                            owner.clearSelection()
                            val closedSnap = owner.snapshot()
                            state = state.copy(
                                selected = null,
                                listPreviewRide = null,
                                listPreviewRoute = null,
                                mapLayerMode = RideMapLayerMode.STANDARD,
                                route = null,
                                routeRideId = null,
                                detailTimeline = null,
                                detailAggregates = null,
                                detailMeasurements = null,
                                detailAnchorWallClockMs = null,
                                musicHistory = null,
                                musicHistoryState = null,
                                musicError = null,
                                loading = closedSnap.loading || closedSnap.detailRouteLoading,
                            )
                        }
                        preview != null -> state = state.copy(
                            listPreviewRide = retained,
                            listPreviewRoute = state.listPreviewRoute.takeIf { retained != null },
                        )
                    }
                },
                onFailure = { error ->
                    val message = error.message ?: ""
                    val outcome = owner.failReload(ticket, message, isCancelled = false)
                    if (!outcome.admitted) return@withDatabase
                    if (!outcome.selectionChanged) {
                        val afterSnap = owner.snapshot()
                        state = state.copy(
                            loading = afterSnap.loading || afterSnap.detailRouteLoading,
                            loadingMore = afterSnap.loadingMore,
                            error = message,
                        )
                    }
                },
            )
            if (!delegatedToSelect) notifyChanged()
        }
    }

    fun loadMore() {
        val ticket = owner.beginLoadMore() ?: return
        val cursor = ticket.cursor ?: return
        val snap = owner.snapshot()
        state = state.copy(loadingMore = snap.loadingMore, error = null)
        notifyChanged()
        runtime.withDatabase({ db ->
            val page = db.listRidesFiltered(cursor, ticket.filter, ticket.limit)
            val candidateKeys = owner.staleThumbnailCandidates(page.rides.map(::toHistoryListItem)).toSet()
            val missingRides = page.rides.filter { rideIdKey(it.id) in candidateKeys }
            val thumbs = try {
                if (missingRides.isEmpty()) emptyMap()
                else db.projectRouteThumbnails(missingRides.map { it.id }, 28u)
                    .associate { rideIdKey(it.rideId) to it.points }
            } catch (error: MobileRideDatabaseException) {
                Log.w(TAG, "Failed to project thumbnails for loaded history page", error)
                emptyMap()
            }
            page to thumbs
        }) { result ->
            result.fold(
                onSuccess = { (page, thumbs) ->
                    val outcome = owner.commitLoadMore(
                        ticket = ticket,
                        items = page.rides.map(::toHistoryListItem),
                        nextCursor = page.nextCursor,
                        thumbnailRideIds = thumbs.keys.toList(),
                        isCancelled = false,
                    )
                    if (!outcome.admitted) return@withDatabase
                    val updated = orderRides(state.rides + page.rides, outcome.uniqueRideIds)
                    val afterSnap = owner.snapshot()
                    state = state.copy(
                        rides = updated,
                        rollupItems = updated.map(::toRollupInput),
                        nextCursor = outcome.nextCursor,
                        projectedThumbnails = state.projectedThumbnails + thumbs,
                        loadingMore = afterSnap.loadingMore,
                    )
                },
                onFailure = { error ->
                    val message = error.message ?: ""
                    if (!owner.failLoadMore(ticket, message, isCancelled = false)) return@withDatabase
                    val afterSnap = owner.snapshot()
                    state = state.copy(loadingMore = afterSnap.loadingMore, error = message)
                },
            )
            notifyChanged()
        }
    }

    fun select(ride: MobileRideRecordDto) {
        val begin = owner.beginSelection(
            rideId = rideIdKey(ride.id),
            routeBudget = 0u,
            timelineMaxPoints = 600u,
            requireKnown = false,
        )
        val ticket = begin.ticket ?: return
        val syncToken = runtime.beginHistorySelection(ride.id)
        val retainMatchingRoute = begin.retainMatchingRoute
        val snap = owner.snapshot()
        state = state.copy(
            selected = ride,
            listPreviewRide = null,
            listPreviewRoute = null,
            route = state.route.takeIf { retainMatchingRoute },
            routeRideId = state.routeRideId.takeIf { retainMatchingRoute },
            detailTimeline = state.detailTimeline.takeIf { retainMatchingRoute },
            detailAggregates = state.detailAggregates.takeIf { retainMatchingRoute },
            detailMeasurements = state.detailMeasurements.takeIf { retainMatchingRoute },
            detailAnchorWallClockMs = state.detailAnchorWallClockMs.takeIf { retainMatchingRoute },
            musicHistory = state.musicHistory.takeIf { retainMatchingRoute },
            musicHistoryState = state.musicHistoryState.takeIf { retainMatchingRoute },
            musicError = state.musicError.takeIf { retainMatchingRoute },
            error = null,
            loading = snap.loading || snap.detailRouteLoading,
        )
        notifyChanged()
        runtime.withHistorySelection({ selection ->
            val token = syncToken ?: runtime.beginHistorySelection(ride.id) { owner.isDetailTicketCurrent(ticket) }
                ?: return@withHistorySelection SelectionLoadPayload(0uL, null)
            val bundle = selection.loadSelectedDetail(token, ticket.routeBudget, ticket.timelineMaxPoints)
            SelectionLoadPayload(token, bundle)
        }) { result ->
            applySelectionResult(result, ticket, syncToken)
        }
    }

    fun selectRideById(idString: String) {
        val begin = owner.beginSelection(
            rideId = idString,
            routeBudget = 0u,
            timelineMaxPoints = 600u,
            requireKnown = false,
        )
        val ticket = begin.ticket ?: return
        val syncToken = try {
            runtime.beginHistorySelectionByIdString(idString)
        } catch (error: MobileRideDatabaseException) {
            Log.w(TAG, "Failed to begin history selection for ride $idString", error)
            val message = error.message ?: ""
            owner.failSelection(ticket, message, clearProjection = false, isCancelled = false)
            val afterSnap = owner.snapshot()
            state = state.copy(loading = afterSnap.loading || afterSnap.detailRouteLoading, error = message)
            notifyChanged()
            return
        }
        val snap = owner.snapshot()
        state = state.copy(error = null, loading = snap.loading || snap.detailRouteLoading)
        notifyChanged()
        runtime.withHistorySelection({ selection ->
            val token = syncToken ?: runtime.beginHistorySelectionByIdString(idString) { owner.isDetailTicketCurrent(ticket) }
                ?: return@withHistorySelection SelectionLoadPayload(0uL, null)
            val bundle = selection.loadSelectedDetail(token, ticket.routeBudget, ticket.timelineMaxPoints)
            SelectionLoadPayload(token, bundle)
        }) { result ->
            applySelectionResult(result, ticket, syncToken)
        }
    }

    private fun applySelectionResult(
        result: Result<SelectionLoadPayload>,
        ticket: MobileHistoryDetailTicketDto,
        syncToken: ULong?,
    ) {
        if (runtime.isClosed || !owner.isDetailTicketCurrent(ticket)) return
        result.fold(
            onSuccess = { payload ->
                if (payload.token == 0uL) {
                    if (owner.finishSelectionEmpty(ticket, isCancelled = false)) {
                        val afterSnap = owner.snapshot()
                        state = state.copy(loading = afterSnap.loading || afterSnap.detailRouteLoading)
                        notifyChanged()
                    }
                    return
                }
                if (!runtime.isHistorySelectionTokenCurrent(payload.token)) return
                val bundle = payload.bundle
                if (bundle == null) {
                    if (!owner.finishSelectionEmpty(ticket, isCancelled = false)) return
                    val afterSnap = owner.snapshot()
                    state = state.copy(loading = afterSnap.loading || afterSnap.detailRouteLoading)
                } else {
                    val key = rideIdKey(bundle.ride.id)
                    val outcome = owner.commitSelection(
                        ticket = ticket,
                        resolvedRideId = key,
                        pointsOmittedByBudget = bundle.route.pointsOmittedByBudget,
                        segmentsOmittedByBudget = bundle.route.segmentsOmittedByBudget,
                        explicitFit = false,
                        isCancelled = false,
                    )
                    if (!outcome.admitted) return
                    val aggregates = bundle.projectedTimeline.aggregates
                    val enrichedThumb = buildThumbnailInputPointsFromTimeline(bundle.projectedTimeline.timeline.points)
                    val afterSnap = owner.snapshot()
                    state = state.copy(
                        selected = bundle.ride,
                        listPreviewRide = null,
                        listPreviewRoute = null,
                        route = bundle.route,
                        routeRideId = bundle.ride.id,
                        detailTimeline = bundle.projectedTimeline.timeline,
                        detailAggregates = aggregates,
                        detailMeasurements = bundle.measurements,
                        knownRideAggregates = state.knownRideAggregates + (key to aggregates),
                        contextThumbnailPoints = if (enrichedThumb.isNotEmpty()) {
                            state.contextThumbnailPoints + (key to enrichedThumb)
                        } else state.contextThumbnailPoints,
                        detailAnchorWallClockMs = bundle.projectedTimeline.originWallClockMs,
                        loading = afterSnap.loading || afterSnap.detailRouteLoading,
                        musicHistory = bundle.musicHistory,
                        musicHistoryState = bundle.musicHistoryState,
                        musicError = bundle.musicError,
                    )
                }
            },
            onFailure = { error ->
                if (syncToken != null && !runtime.isHistorySelectionTokenCurrent(syncToken)) return
                val message = error.message ?: ""
                if (!owner.failSelection(ticket, message, clearProjection = false, isCancelled = false)) return
                val afterSnap = owner.snapshot()
                state = state.copy(loading = afterSnap.loading || afterSnap.detailRouteLoading, error = message)
            },
        )
        notifyChanged()
    }

    fun toggleWeekFilter(bucket: MobileRideHistoryWeeklyBucketDto?) {
        val week = bucket?.let { MobileHistoryWeekWindowDto(it.weekIndex, it.weekStartMs, it.weekEndMs) }
        if (!owner.toggleWeekFilter(week)) return
        state = state.copy(selectedWeek = if (owner.snapshot().selectedWeek == null) null else bucket)
        refresh()
    }

    fun clearWeekFilter() = toggleWeekFilter(null)

    fun setMapLayerMode(mode: RideMapLayerMode) {
        if (state.mapLayerMode == mode) return
        state = state.copy(mapLayerMode = mode)
        notifyChanged()
    }

    fun forgetMusicHistory(ride: MobileRideRecordDto, completed: (Result<Unit>) -> Unit) {
        val expectedKey = rideIdKey(ride.id)
        runtime.withDatabase({ db ->
            db.deleteMusicHistory(ride.id)
            val history = db.musicHistory(ride.id)
            val status = db.musicHistoryState(ride.id)
            history to status
        }) { result ->
            val matchesSelected = owner.snapshot().selectedRideId == expectedKey
            result.fold(
                onSuccess = { (history, status) ->
                    if (matchesSelected) {
                        state = state.copy(musicHistory = history, musicHistoryState = status, musicError = null)
                        notifyChanged()
                    }
                    completed(Result.success(Unit))
                },
                onFailure = { error ->
                    if (matchesSelected) {
                        state = state.copy(musicError = error.message ?: "")
                        notifyChanged()
                    }
                    completed(Result.failure(error))
                },
            )
        }
    }

    fun closeDetail() {
        runtime.clearHistorySelection()
        val previousSelected = state.selected
        val retainedRoute = state.route.takeIf {
            previousSelected != null && historyRouteMatchesRide(state.routeRideId?.bytes, previousSelected.id.bytes)
        }
        owner.closeDetail()
        val snap = owner.snapshot()
        state = state.copy(
            selected = null,
            mapLayerMode = RideMapLayerMode.STANDARD,
            listPreviewRide = previousSelected,
            listPreviewRoute = retainedRoute,
            route = null,
            routeRideId = null,
            detailTimeline = null,
            detailAggregates = null,
            detailMeasurements = null,
            detailAnchorWallClockMs = null,
            musicHistory = null,
            musicHistoryState = null,
            musicError = null,
            loading = snap.loading || snap.detailRouteLoading,
            error = null,
        )
        notifyChanged()
    }

    fun exportRide(id: MobileRideIdDto, path: String, completed: (Result<String>) -> Unit) {
        runtime.withDatabase({ database ->
            java.io.File(path).parentFile?.mkdirs()
            database.exportRideJson(id, path)
            path
        }, completed)
    }

    fun setSearch(value: String) {
        if (!owner.setSearchText(value)) return
        state = state.copy(selectedWeek = null)
        refresh()
    }

    fun setVehicle(identity: String?) {
        if (!owner.setVehicleFilter(identity)) return
        state = state.copy(selectedWeek = null)
        refresh()
    }

    fun setIncludeShortRides(value: Boolean) {
        if (!owner.setIncludeShortRides(value)) return
        state = state.copy(selectedWeek = null)
        refresh()
    }

    fun setLast30Days(value: Boolean) {
        val range = if (value) MobileHistoryDateRangeDto.LAST30_DAYS else MobileHistoryDateRangeDto.ALL_TIME
        if (!owner.setDateRange(range)) return
        state = state.copy(selectedWeek = null)
        refresh()
    }

    fun clearFilters() {
        if (!hasActiveFilters) return
        val outcome = owner.clearFilters()
        if (!outcome.changed) return
        state = state.copy(selectedWeek = null)
        refresh()
    }

    private fun notifyChanged() { onChanged?.invoke() }

    private companion object {
        const val TAG = "RideHistoryController"
    }
}
