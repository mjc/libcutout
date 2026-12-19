package lol.cutout

import android.util.Log
import java.util.Locale
import java.util.concurrent.atomic.AtomicLong
import uniffi.cutout_mobile_ffi.MobileMusicHistoryDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryStateDto
import uniffi.cutout_mobile_ffi.MobileRideCursorDto
import uniffi.cutout_mobile_ffi.MobileRideDatabaseException
import uniffi.cutout_mobile_ffi.MobileRideDetailBundleDto
import uniffi.cutout_mobile_ffi.MobileRideDetailPointDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTelemetryAggregatesDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineDto
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryFilterDto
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
import uniffi.cutout_mobile_ffi.mobileRideMapLimits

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
    val thumbnailPointCounts: Map<String, ULong> = emptyMap(),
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
): T? = previousIdentity?.let { selected ->
    rows.firstOrNull { identity(it).contentEquals(selected) }
}

internal fun historyRouteMatchesRide(projectedIdentity: ByteArray?, selectedIdentity: ByteArray): Boolean =
    projectedIdentity?.contentEquals(selectedIdentity) == true

internal fun shouldFitHistoryRoute(previousIdentity: ByteArray?, currentIdentity: ByteArray, explicitFit: Boolean): Boolean =
    explicitFit || previousIdentity?.contentEquals(currentIdentity) != true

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

/** Rust-backed bounded ride-history queries. Stale asynchronous page and detail results are ignored. */
class RideHistoryController(private val runtime: RideMapRuntime, private val now: () -> Long = System::currentTimeMillis) {
    internal fun photoDatabase() = runtime.databaseForNativeOwner()

    var state = RideHistoryState()
        private set
    var searchText = ""
        private set
    var vehicleIdentity: String? = null
        private set
    var includeShortRides = false
        private set
    var last30Days = true
        private set
    val hasActiveFilters: Boolean
        get() = searchText.isNotBlank() || !last30Days || vehicleIdentity != null || includeShortRides || state.selectedWeek != null
    private var queryGeneration = 0L
    private var weeklyChartClockSnapshotMs: ULong? = null
    private val selectionRequestEpoch = AtomicLong(0L)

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
        val thumbnailPointCounts: Map<String, ULong>,
    )

    private data class SelectionLoadPayload(
        val token: ULong,
        val bundle: MobileRideDetailBundleDto?,
    )

    fun refresh(preserveSelection: Boolean = false) {
        val generation = ++queryGeneration
        if (!preserveSelection) {
            selectionRequestEpoch.incrementAndGet()
            runtime.clearHistorySelection()
        }
        val selected = state.selected.takeIf { preserveSelection }
        val preview = state.listPreviewRide.takeIf { preserveSelection }
        val selectionEpoch = selectionRequestEpoch.get()
        val retainedRide = selected ?: preview
        val retainedCount = if (preserveSelection) state.rides.size else 0
        val cachedPointCounts = state.thumbnailPointCounts
        val chartClockMs = weeklyChartClockSnapshotMs?.takeIf { state.selectedWeek != null } ?: currentWallClockMs()
        state = state.copy(loading = true, loadingMore = false, error = null, selected = selected,
            mapLayerMode = if (selected != null) state.mapLayerMode else RideMapLayerMode.STANDARD,
            listPreviewRide = preview, listPreviewRoute = if (preserveSelection) state.listPreviewRoute else null,
            route = if (preserveSelection) state.route else null,
            routeRideId = if (preserveSelection) state.routeRideId else null,
            detailTimeline = if (preserveSelection) state.detailTimeline else null,
            detailAggregates = if (preserveSelection) state.detailAggregates else null,
            detailMeasurements = if (preserveSelection) state.detailMeasurements else null,
            detailAnchorWallClockMs = if (preserveSelection) state.detailAnchorWallClockMs else null,
            musicHistory = if (preserveSelection) state.musicHistory else null,
            musicHistoryState = if (preserveSelection) state.musicHistoryState else null,
            musicError = if (preserveSelection) state.musicError else null)
        notifyChanged()
        val currentFilter = filter()
        runtime.withDatabase({ db ->
            val limits = mobileRideMapLimits()
            val pageLimit = limits.historyPageLimit
            val rides = mutableListOf<MobileRideRecordDto>()
            var cursor: MobileRideCursorDto? = null
            var page = db.listRidesFiltered(cursor, currentFilter, pageLimit)
            rides.addAll(page.rides)
            while (page.nextCursor != null && rides.size < retainedCount) {
                cursor = page.nextCursor
                page = db.listRidesFiltered(cursor, currentFilter, pageLimit)
                rides.addAll(page.rides)
            }
            val vehicles = db.listRideHistoryVehicleOptions()
            val rollups = MobileRideHistoryPeriodDto.entries.associateWith { period ->
                db.rideHistoryRollup(period, chartClockMs, currentFilter)
            }
            val analytics = try {
                db.rideHistoryAnalytics(chartClockMs, currentFilter)
            } catch (error: MobileRideDatabaseException) {
                Log.w(TAG, "Failed to compute SQLite ride history analytics", error)
                null
            }
            val vehicleKinds = try {
                db.listGarageVehicles().associate { it.platformIdentifier to it.vehicleKind }
            } catch (error: MobileRideDatabaseException) {
                Log.w(TAG, "Failed to load garage vehicle kinds for history rollup", error)
                emptyMap()
            }
            val ridesNeedingThumbnails = rides
                .filter { it.summary.pointCount > 0uL && cachedPointCounts[rideIdKey(it.id)] != it.summary.pointCount }
                .take(64)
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
            val updatedCounts = ridesNeedingThumbnails
                .filter { projectedThumbnails.containsKey(rideIdKey(it.id)) }
                .associate { rideIdKey(it.id) to it.summary.pointCount }
            RefreshPayload(
                rides = rides,
                retainedRide = retainedRide?.let { db.findRideFiltered(it.id, currentFilter) },
                nextCursor = page.nextCursor,
                vehicles = vehicles,
                rollups = rollups,
                weeklyBuckets = analytics?.weeklyBuckets.orEmpty(),
                personalRecords = analytics?.personalRecords,
                vehicleKindsByPlatformId = vehicleKinds,
                projectedThumbnails = projectedThumbnails,
                thumbnailPointCounts = updatedCounts,
            )
        }) { result ->
            if (generation != queryGeneration || runtime.isClosed) return@withDatabase
            val selectionChanged = selectionRequestEpoch.get() != selectionEpoch
            result.fold(
                onSuccess = { payload ->
                    weeklyChartClockSnapshotMs = chartClockMs
                    state = state.copy(
                        rides = payload.rides,
                        rollups = payload.rollups,
                        rollupItems = payload.rides.map(::toRollupInput),
                        weeklyBuckets = payload.weeklyBuckets,
                        personalRecords = payload.personalRecords,
                        nextCursor = payload.nextCursor,
                        vehicles = payload.vehicles,
                        vehicleKindsByPlatformId = payload.vehicleKindsByPlatformId,
                        projectedThumbnails = state.projectedThumbnails + payload.projectedThumbnails,
                        thumbnailPointCounts = state.thumbnailPointCounts + payload.thumbnailPointCounts,
                        loading = selectionChanged && state.loading,
                        error = state.error.takeIf { selectionChanged },
                    )
                    if (selectionChanged) return@fold
                    val retained = payload.retainedRide
                    when {
                        selected != null && retained != null -> select(retained)
                        selected != null -> {
                            selectionRequestEpoch.incrementAndGet()
                            runtime.clearHistorySelection()
                            state = state.copy(
                                selected = null,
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
                            )
                        }
                        preview != null -> state = state.copy(
                            listPreviewRide = retained,
                            listPreviewRoute = state.listPreviewRoute.takeIf { retained != null },
                        )
                    }
                },
                onFailure = { error ->
                    if (!selectionChanged) state = state.copy(loading = false, error = error.message ?: "")
                },
            )
            notifyChanged()
        }
    }

    fun loadMore() {
        val cursor = state.nextCursor ?: return
        if (state.loadingMore || state.loading) return
        val generation = queryGeneration
        val cachedPointCounts = state.thumbnailPointCounts
        val currentFilter = filter()
        state = state.copy(loadingMore = true, error = null)
        notifyChanged()
        runtime.withDatabase({ db ->
            val page = db.listRidesFiltered(cursor, currentFilter, mobileRideMapLimits().historyPageLimit)
            val missingRides = page.rides
                .filter { it.summary.pointCount > 0uL && cachedPointCounts[rideIdKey(it.id)] != it.summary.pointCount }
                .take(64)
            val thumbs = try {
                if (missingRides.isEmpty()) emptyMap()
                else db.projectRouteThumbnails(missingRides.map { it.id }, 28u)
                    .associate { rideIdKey(it.rideId) to it.points }
            } catch (error: MobileRideDatabaseException) {
                Log.w(TAG, "Failed to project thumbnails for loaded history page", error)
                emptyMap()
            }
            val updatedCounts = missingRides
                .filter { thumbs.containsKey(rideIdKey(it.id)) }
                .associate { rideIdKey(it.id) to it.summary.pointCount }
            Triple(page, thumbs, updatedCounts)
        }) { result ->
            if (generation != queryGeneration) return@withDatabase
            result.fold(
                onSuccess = { (page, thumbs, updatedCounts) ->
                    val existing = state.rides.mapTo(hashSetOf()) { it.id.bytes.toList() }
                    val updated = state.rides + page.rides.filter { existing.add(it.id.bytes.toList()) }
                    state = state.copy(
                        rides = updated,
                        rollupItems = updated.map(::toRollupInput),
                        nextCursor = page.nextCursor,
                        projectedThumbnails = state.projectedThumbnails + thumbs,
                        thumbnailPointCounts = state.thumbnailPointCounts + updatedCounts,
                        loadingMore = false,
                    )
                },
                onFailure = { error -> state = state.copy(loadingMore = false, error = error.message ?: "") },
            )
            notifyChanged()
        }
    }

    fun select(ride: MobileRideRecordDto) {
        val epoch = selectionRequestEpoch.incrementAndGet()
        val syncToken = runtime.beginHistorySelection(ride.id)
        val retainMatchingRoute = historyRouteMatchesRide(state.routeRideId?.bytes, ride.id.bytes)
        state = state.copy(selected = ride, listPreviewRide = null, listPreviewRoute = null,
            route = state.route.takeIf { retainMatchingRoute },
            routeRideId = state.routeRideId.takeIf { retainMatchingRoute },
            detailTimeline = state.detailTimeline.takeIf { retainMatchingRoute },
            detailAggregates = state.detailAggregates.takeIf { retainMatchingRoute },
            detailMeasurements = state.detailMeasurements.takeIf { retainMatchingRoute },
            detailAnchorWallClockMs = state.detailAnchorWallClockMs.takeIf { retainMatchingRoute },
            musicHistory = state.musicHistory.takeIf { retainMatchingRoute },
            musicHistoryState = state.musicHistoryState.takeIf { retainMatchingRoute },
            musicError = state.musicError.takeIf { retainMatchingRoute },
            error = null, loading = true)
        notifyChanged()
        runtime.withHistorySelection({ selection ->
            val token = syncToken ?: runtime.beginHistorySelection(ride.id) { selectionRequestEpoch.get() == epoch }
                ?: return@withHistorySelection SelectionLoadPayload(0uL, null)
            val budget = mobileRideMapLimits().historyPreviewPointLimit
            val bundle = selection.loadSelectedDetail(token, budget, 600u)
            SelectionLoadPayload(token, bundle)
        }) { result ->
            applySelectionResult(result, epoch, syncToken)
        }
    }

    fun selectRideById(idString: String) {
        val epoch = selectionRequestEpoch.incrementAndGet()
        val syncToken = try {
            runtime.beginHistorySelectionByIdString(idString)
        } catch (error: MobileRideDatabaseException) {
            Log.w(TAG, "Failed to begin history selection for ride $idString", error)
            state = state.copy(loading = false, error = error.message ?: "")
            notifyChanged()
            return
        }
        state = state.copy(error = null, loading = true)
        notifyChanged()
        runtime.withHistorySelection({ selection ->
            val token = syncToken ?: runtime.beginHistorySelectionByIdString(idString) { selectionRequestEpoch.get() == epoch }
                ?: return@withHistorySelection SelectionLoadPayload(0uL, null)
            val budget = mobileRideMapLimits().historyPreviewPointLimit
            val bundle = selection.loadSelectedDetail(token, budget, 600u)
            SelectionLoadPayload(token, bundle)
        }) { result ->
            applySelectionResult(result, epoch, syncToken)
        }
    }

    private fun applySelectionResult(
        result: Result<SelectionLoadPayload>,
        epoch: Long,
        syncToken: ULong?,
    ) {
        if (runtime.isClosed || selectionRequestEpoch.get() != epoch) return
        result.fold(
            onSuccess = { payload ->
                if (payload.token == 0uL) {
                    if (selectionRequestEpoch.get() == epoch) {
                        state = state.copy(loading = false)
                        notifyChanged()
                    }
                    return
                }
                if (!runtime.isHistorySelectionTokenCurrent(payload.token)) return
                val bundle = payload.bundle
                if (bundle == null) {
                    state = state.copy(loading = false)
                } else {
                    val key = rideIdKey(bundle.ride.id)
                    val aggregates = bundle.projectedTimeline.aggregates
                    val enrichedThumb = buildThumbnailInputPointsFromTimeline(bundle.projectedTimeline.timeline.points)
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
                        loading = false,
                        musicHistory = bundle.musicHistory,
                        musicHistoryState = bundle.musicHistoryState,
                        musicError = bundle.musicError,
                    )
                }
            },
            onFailure = { error ->
                if (syncToken != null && !runtime.isHistorySelectionTokenCurrent(syncToken)) return
                state = state.copy(loading = false, error = error.message ?: "")
            },
        )
        notifyChanged()
    }

    fun toggleWeekFilter(bucket: MobileRideHistoryWeeklyBucketDto?) {
        val nextWeek = if (bucket == null || state.selectedWeek?.weekIndex == bucket.weekIndex) null else bucket
        if (state.selectedWeek?.weekIndex == nextWeek?.weekIndex && (state.selectedWeek == null) == (nextWeek == null)) return
        state = state.copy(selectedWeek = nextWeek)
        refresh()
    }

    fun clearWeekFilter() = toggleWeekFilter(null)

    fun setMapLayerMode(mode: RideMapLayerMode) {
        if (state.mapLayerMode == mode) return
        state = state.copy(mapLayerMode = mode)
        notifyChanged()
    }

    fun forgetMusicHistory(ride: MobileRideRecordDto, completed: (Result<Unit>) -> Unit) {
        val expectedRideBytes = ride.id.bytes.copyOf()
        runtime.withDatabase({ db ->
            db.deleteMusicHistory(ride.id)
            val history = db.musicHistory(ride.id)
            val status = db.musicHistoryState(ride.id)
            history to status
        }) { result ->
            val matchesSelected = state.selected?.id?.bytes?.contentEquals(expectedRideBytes) == true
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
        selectionRequestEpoch.incrementAndGet()
        runtime.clearHistorySelection()
        state = state.copy(selected = null, mapLayerMode = RideMapLayerMode.STANDARD, listPreviewRide = state.selected,
            listPreviewRoute = state.route.takeIf {
                state.selected?.let { historyRouteMatchesRide(state.routeRideId?.bytes, it.id.bytes) } == true
            }, route = null, routeRideId = null, detailTimeline = null, detailAggregates = null,
            detailMeasurements = null, detailAnchorWallClockMs = null,
            musicHistory = null, musicHistoryState = null, musicError = null,
            loading = false, error = null)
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
        if (searchText == value) return
        searchText = value
        state = state.copy(selectedWeek = null)
        refresh()
    }

    fun setVehicle(identity: String?) {
        if (vehicleIdentity == identity) return
        vehicleIdentity = identity
        state = state.copy(selectedWeek = null)
        refresh()
    }

    fun setIncludeShortRides(value: Boolean) {
        if (includeShortRides == value) return
        includeShortRides = value
        state = state.copy(selectedWeek = null)
        refresh()
    }

    fun setLast30Days(value: Boolean) {
        if (last30Days == value) return
        last30Days = value
        state = state.copy(selectedWeek = null)
        refresh()
    }

    fun clearFilters() {
        if (!hasActiveFilters) return
        val onlyWeekFilter = searchText.isBlank() && last30Days && vehicleIdentity == null && !includeShortRides && state.selectedWeek != null
        searchText = ""
        vehicleIdentity = null
        includeShortRides = false
        last30Days = true
        if (onlyWeekFilter) {
            toggleWeekFilter(null)
        } else {
            state = state.copy(selectedWeek = null)
            refresh()
        }
    }

    private fun filter(): MobileRideHistoryFilterDto {
        val selectedWeek = state.selectedWeek
        val createdAfter = when {
            selectedWeek != null -> selectedWeek.weekStartMs
            last30Days -> {
                val current = now().coerceAtLeast(0).toULong()
                val window = mobileRideMapLimits().historyRecentWindowMilliseconds
                if (current > window) current - window else 0UL
            }
            else -> null
        }
        val createdBeforeExclusive = selectedWeek?.let { bucket ->
            if (bucket.weekIndex == 7u.toUByte()) bucket.weekEndMs + 1uL else bucket.weekEndMs
        }
        return MobileRideHistoryFilterDto(
            createdAfterMilliseconds = createdAfter,
            vehicleIdentity = vehicleIdentity,
            searchText = searchText.trim().takeIf(String::isNotEmpty),
            includeShortRides = includeShortRides,
            createdBeforeExclusiveMilliseconds = createdBeforeExclusive,
        )
    }

    private fun notifyChanged() { onChanged?.invoke() }

    private companion object {
        const val TAG = "RideHistoryController"
    }
}
