package lol.cutout

import android.util.Log
import uniffi.cutout_mobile_ffi.MobileMusicHistoryDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryStateDto
import uniffi.cutout_mobile_ffi.MobileRideCursorDto
import uniffi.cutout_mobile_ffi.MobileRideDatabaseException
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
import uniffi.cutout_mobile_ffi.MobileRideMapRoutePrivacyPolicyDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionOptionsDto
import uniffi.cutout_mobile_ffi.MobileRideRecordDto
import uniffi.cutout_mobile_ffi.MobileRouteThumbnailInputPointDto
import uniffi.cutout_mobile_ffi.MobileRouteThumbnailPointDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.mobileRideMapLimits

data class RideHistoryState(
    val rides: List<MobileRideRecordDto> = emptyList(),
    val rollups: Map<MobileRideHistoryPeriodDto, MobileRideHistoryRollupDto> = emptyMap(),
    val baseRides: List<MobileRideRecordDto> = emptyList(),
    val allWindowRides: List<MobileRideRecordDto> = emptyList(),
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
    val baseNextCursor: MobileRideCursorDto? = null,
    val selected: MobileRideRecordDto? = null,
    val listPreviewRide: MobileRideRecordDto? = null,
    val listPreviewRoute: MobileRideMapRouteProjectionDto? = null,
    val route: MobileRideMapRouteProjectionDto? = null,
    val routeRideId: MobileRideIdDto? = null,
    val detailTimeline: MobileRideDetailTimelineDto? = null,
    val detailAggregates: MobileRideDetailTelemetryAggregatesDto? = null,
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
    id.bytes.joinToString("") { "%02x".format(it) }

internal fun normalizedRideIdHex(raw: String): String =
    raw.replace("-", "").lowercase()

internal fun parseRideIdKey(raw: String): MobileRideIdDto? {
    val hex = normalizedRideIdHex(raw)
    if (hex.length != 32) return null
    val bytes = ByteArray(16)
    for (i in 0 until 16) {
        val hi = Character.digit(hex[i * 2], 16)
        val lo = Character.digit(hex[i * 2 + 1], 16)
        if (hi < 0 || lo < 0) return null
        bytes[i] = ((hi shl 4) or lo).toByte()
    }
    return MobileRideIdDto(bytes)
}

internal fun filterRidesInWeek(
    rides: List<MobileRideRecordDto>,
    bucket: MobileRideHistoryWeeklyBucketDto,
): List<MobileRideRecordDto> {
    val inclusiveEnd = bucket.weekIndex == 7u.toUByte()
    return rides.filter { ride ->
        val started = ride.createdAtMilliseconds
        if (inclusiveEnd) {
            started >= bucket.weekStartMs && started <= bucket.weekEndMs
        } else {
            started >= bucket.weekStartMs && started < bucket.weekEndMs
        }
    }
}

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
    private var detailGeneration = 0L

    var onChanged: (() -> Unit)? = null

    internal fun currentWallClockMs(): ULong = now().coerceAtLeast(0L).toULong()

    private data class RefreshPayload(
        val rides: List<MobileRideRecordDto>,
        val nextCursor: MobileRideCursorDto?,
        val vehicles: List<MobileRideHistoryVehicleOptionDto>,
        val rollups: Map<MobileRideHistoryPeriodDto, MobileRideHistoryRollupDto>,
        val weeklyBuckets: List<MobileRideHistoryWeeklyBucketDto>,
        val personalRecords: MobileRideHistoryPersonalRecordsDto?,
        val vehicleKindsByPlatformId: Map<String, MobileVehicleKindDto>,
        val allWindowRides: List<MobileRideRecordDto>,
        val rollupItems: List<MobileRideHistoryRollupInputDto>,
        val projectedThumbnails: Map<String, List<MobileRouteThumbnailPointDto>>,
    )

    private data class DetailPayload(
        val route: MobileRideMapRouteProjectionDto,
        val timeline: MobileRideDetailTimelineDto,
        val aggregates: MobileRideDetailTelemetryAggregatesDto,
        val anchorWallClockMs: ULong,
        val music: Result<MobileMusicHistoryDto>,
        val musicState: Result<MobileMusicHistoryStateDto>,
    )

    fun refresh(preserveSelection: Boolean = false) {
        val generation = ++queryGeneration
        detailGeneration++
        val selected = state.selected.takeIf { preserveSelection }
        val preview = state.listPreviewRide.takeIf { preserveSelection }
        val retainedRide = selected ?: preview
        val retainedCount = if (preserveSelection) state.baseRides.size else 0
        state = state.copy(loading = true, loadingMore = false, error = null, selected = selected,
            mapLayerMode = if (selected != null) state.mapLayerMode else RideMapLayerMode.STANDARD,
            listPreviewRide = preview, listPreviewRoute = if (preserveSelection) state.listPreviewRoute else null,
            route = if (preserveSelection) state.route else null,
            routeRideId = if (preserveSelection) state.routeRideId else null,
            detailTimeline = if (preserveSelection) state.detailTimeline else null,
            detailAggregates = if (preserveSelection) state.detailAggregates else null,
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
            while (page.nextCursor != null && (
                rides.size < retainedCount ||
                    (retainedRide != null && rides.none { it.id.bytes.contentEquals(retainedRide.id.bytes) } &&
                        rides.size < retainedCount + pageLimit.toInt())
            )) {
                cursor = page.nextCursor
                page = db.listRidesFiltered(cursor, currentFilter, pageLimit)
                rides.addAll(page.rides)
            }
            val vehicles = db.listRideHistoryVehicleOptions()
            val nowMs = currentWallClockMs()
            val rollups = MobileRideHistoryPeriodDto.entries.associateWith { period ->
                db.rideHistoryRollup(period, nowMs, currentFilter)
            }
            val analytics = try {
                db.rideHistoryAnalytics(nowMs, currentFilter)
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
            val fiftySixDaysMs = 56uL * 24uL * 60uL * 60uL * 1_000uL
            val weeklyCutoff = if (nowMs > fiftySixDaysMs) nowMs - fiftySixDaysMs else 0uL
            val weeklyFilter = currentFilter.copy(createdAfterMilliseconds = weeklyCutoff)
            val rollupRides = mutableListOf<MobileRideRecordDto>()
            try {
                var rollupCursor: MobileRideCursorDto? = null
                do {
                    val rollupPage = db.listRidesFiltered(rollupCursor, weeklyFilter, pageLimit)
                    rollupRides.addAll(rollupPage.rides)
                    rollupCursor = rollupPage.nextCursor
                } while (rollupCursor != null && rollupRides.size < 1_000)
            } catch (error: MobileRideDatabaseException) {
                Log.w(TAG, "Failed to page weekly history window; falling back to loaded page", error)
                if (rollupRides.isEmpty()) {
                    rollupRides.addAll(rides)
                }
            }

            val thumbnailIds = (rides + rollupRides)
                .distinctBy { rideIdKey(it.id) }
                .take(64)
                .map { it.id }
            val projectedThumbnails = try {
                if (thumbnailIds.isEmpty()) {
                    emptyMap()
                } else {
                    db.projectRouteThumbnails(thumbnailIds, 28u)
                        .associate { rideIdKey(it.rideId) to it.points }
                }
            } catch (error: MobileRideDatabaseException) {
                Log.w(TAG, "Failed to project route thumbnails", error)
                emptyMap()
            }
            RefreshPayload(
                rides = rides,
                nextCursor = page.nextCursor,
                vehicles = vehicles,
                rollups = rollups,
                weeklyBuckets = analytics?.weeklyBuckets.orEmpty(),
                personalRecords = analytics?.personalRecords,
                vehicleKindsByPlatformId = vehicleKinds,
                allWindowRides = rollupRides,
                rollupItems = rollupRides.map(::toRollupInput),
                projectedThumbnails = projectedThumbnails,
            )
        }) { result ->
            if (generation != queryGeneration) return@withDatabase
            result.fold(
                onSuccess = { payload ->
                    val week = state.selectedWeek
                    val visibleRides = if (week == null) payload.rides else filterRidesInWeek(payload.allWindowRides, week)
                    val visibleCursor = if (week == null) payload.nextCursor else null
                    val mergedThumbnails = state.projectedThumbnails + payload.projectedThumbnails
                    state = state.copy(
                        rides = visibleRides,
                        rollups = payload.rollups,
                        weeklyBuckets = payload.weeklyBuckets,
                        personalRecords = payload.personalRecords,
                        baseRides = payload.rides,
                        allWindowRides = payload.allWindowRides,
                        rollupItems = payload.rollupItems,
                        nextCursor = visibleCursor,
                        baseNextCursor = payload.nextCursor,
                        vehicles = payload.vehicles,
                        vehicleKindsByPlatformId = payload.vehicleKindsByPlatformId,
                        projectedThumbnails = mergedThumbnails,
                        loading = false,
                        error = null,
                    )
                    val searchList = if (week != null) visibleRides else (payload.rides + payload.allWindowRides)
                    val retained = restoreRideSelection(retainedRide?.id?.bytes, searchList) { it.id.bytes }
                    when {
                        selected != null && retained != null -> select(retained)
                        selected != null -> state = state.copy(selected = null, mapLayerMode = RideMapLayerMode.STANDARD)
                        preview != null -> state = state.copy(
                            listPreviewRide = retained,
                            listPreviewRoute = state.listPreviewRoute.takeIf { retained != null },
                        )
                    }
                },
                onFailure = { error -> state = state.copy(loading = false, error = error.message ?: "") },
            )
            notifyChanged()
        }
    }

    fun loadMore() {
        if (state.selectedWeek != null) return
        val cursor = state.baseNextCursor ?: state.nextCursor ?: return
        if (state.loadingMore || state.loading) return
        val generation = queryGeneration
        val knownThumbnailKeys = state.projectedThumbnails.keys.toSet()
        state = state.copy(loadingMore = true, error = null)
        notifyChanged()
        runtime.withDatabase({ db ->
            val page = db.listRidesFiltered(cursor, filter(), mobileRideMapLimits().historyPageLimit)
            val missingThumbIds = page.rides
                .filter { it.summary.pointCount > 0uL && !knownThumbnailKeys.contains(rideIdKey(it.id)) }
                .take(64)
                .map { it.id }
            val thumbs = try {
                if (missingThumbIds.isEmpty()) emptyMap()
                else db.projectRouteThumbnails(missingThumbIds, 28u)
                    .associate { rideIdKey(it.rideId) to it.points }
            } catch (error: MobileRideDatabaseException) {
                Log.w(TAG, "Failed to project thumbnails for loaded history page", error)
                emptyMap()
            }
            page to thumbs
        }) { result ->
            if (generation != queryGeneration) return@withDatabase
            result.fold(
                onSuccess = { (page, thumbs) ->
                    val existing = state.baseRides.mapTo(hashSetOf()) { it.id.bytes.toList() }
                    val updatedBase = state.baseRides + page.rides.filter { existing.add(it.id.bytes.toList()) }
                    state = state.copy(
                        rides = if (state.selectedWeek == null) updatedBase else state.rides,
                        baseRides = updatedBase,
                        nextCursor = if (state.selectedWeek == null) page.nextCursor else null,
                        baseNextCursor = page.nextCursor,
                        projectedThumbnails = state.projectedThumbnails + thumbs,
                        loadingMore = false,
                    )
                },
                onFailure = { error -> state = state.copy(loadingMore = false, error = error.message ?: "") },
            )
            notifyChanged()
        }
    }

    fun select(ride: MobileRideRecordDto) {
        val generation = ++detailGeneration
        val retainMatchingRoute = historyRouteMatchesRide(state.routeRideId?.bytes, ride.id.bytes)
        state = state.copy(selected = ride, listPreviewRide = null, listPreviewRoute = null,
            route = state.route.takeIf { retainMatchingRoute },
            routeRideId = state.routeRideId.takeIf { retainMatchingRoute },
            detailTimeline = state.detailTimeline.takeIf { retainMatchingRoute },
            detailAggregates = state.detailAggregates.takeIf { retainMatchingRoute },
            detailAnchorWallClockMs = state.detailAnchorWallClockMs.takeIf { retainMatchingRoute },
            error = null, loading = true)
        notifyChanged()
        runtime.withDatabase({ db ->
            val budget = mobileRideMapLimits().historyPreviewPointLimit
            val route = db.projectRoutePoints(ride.id, MobileRideMapRouteProjectionOptionsDto(
                null, budget, MobileRideMapRoutePrivacyPolicyDto.Precise,
            ))
            val projected = db.projectRideDetailTimeline(ride.id, 600u)
            val aggregates = projected.aggregates
            val music = runCatching { db.musicHistory(ride.id) }
            val musicState = runCatching { db.musicHistoryState(ride.id) }
            DetailPayload(route, projected.timeline, aggregates, projected.originWallClockMs, music, musicState)
        }) { result ->
            if (generation != detailGeneration) return@withDatabase
            result.fold(
                onSuccess = { payload ->
                    val key = rideIdKey(ride.id)
                    val enrichedThumb = buildThumbnailInputPointsFromTimeline(payload.timeline.points)
                    state = state.copy(
                        route = payload.route,
                        routeRideId = ride.id,
                        detailTimeline = payload.timeline,
                        detailAggregates = payload.aggregates,
                        knownRideAggregates = state.knownRideAggregates + (key to payload.aggregates),
                        contextThumbnailPoints = if (enrichedThumb.isNotEmpty()) {
                            state.contextThumbnailPoints + (key to enrichedThumb)
                        } else state.contextThumbnailPoints,
                        detailAnchorWallClockMs = payload.anchorWallClockMs,
                        loading = false,
                        musicHistory = payload.music.getOrNull(),
                        musicHistoryState = payload.musicState.getOrNull(),
                        musicError = payload.music.exceptionOrNull()?.message
                            ?: payload.musicState.exceptionOrNull()?.message,
                    )
                },
                onFailure = { error -> state = state.copy(loading = false, error = error.message ?: "") },
            )
            notifyChanged()
        }
    }

    fun selectRideById(idKey: String) {
        val targetHex = normalizedRideIdHex(idKey)
        val target = state.rides.firstOrNull { rideIdKey(it.id) == targetHex }
            ?: state.allWindowRides.firstOrNull { rideIdKey(it.id) == targetHex }
        if (target != null) {
            select(target)
            return
        }
        val rideId = parseRideIdKey(idKey) ?: return
        val generation = queryGeneration
        val currentDetailGeneration = detailGeneration
        runtime.withDatabase({ db -> db.findRide(rideId) }) { result ->
            if (generation != queryGeneration || currentDetailGeneration != detailGeneration) return@withDatabase
            val found = result.getOrNull() ?: return@withDatabase
            select(found)
        }
    }

    fun toggleWeekFilter(bucket: MobileRideHistoryWeeklyBucketDto?) {
        val nextWeek = if (bucket == null || state.selectedWeek?.weekIndex == bucket.weekIndex) null else bucket
        val visibleRides = if (nextWeek == null) state.baseRides else filterRidesInWeek(state.allWindowRides, nextWeek)
        val visibleCursor = if (nextWeek == null) state.baseNextCursor else null
        state = state.copy(selectedWeek = nextWeek, rides = visibleRides, nextCursor = visibleCursor)
        notifyChanged()
    }

    fun clearWeekFilter() = toggleWeekFilter(null)

    fun setMapLayerMode(mode: RideMapLayerMode) {
        if (state.mapLayerMode == mode) return
        state = state.copy(mapLayerMode = mode)
        notifyChanged()
    }

    fun forgetMusicHistory(ride: MobileRideRecordDto, completed: (Result<Unit>) -> Unit) {
        val generation = detailGeneration
        runtime.withDatabase({ db ->
            db.deleteMusicHistory(ride.id)
            val history = db.musicHistory(ride.id)
            val status = db.musicHistoryState(ride.id)
            history to status
        }) { result ->
            if (generation != detailGeneration) return@withDatabase
            result.fold(
                onSuccess = { (history, status) ->
                    state = state.copy(musicHistory = history, musicHistoryState = status, musicError = null)
                    notifyChanged()
                    completed(Result.success(Unit))
                },
                onFailure = { error ->
                    state = state.copy(musicError = error.message ?: "")
                    notifyChanged()
                    completed(Result.failure(error))
                },
            )
        }
    }

    fun closeDetail() {
        detailGeneration++
        state = state.copy(selected = null, mapLayerMode = RideMapLayerMode.STANDARD, listPreviewRide = state.selected,
            listPreviewRoute = state.route.takeIf {
                state.selected?.let { historyRouteMatchesRide(state.routeRideId?.bytes, it.id.bytes) } == true
            }, route = null, routeRideId = null, detailTimeline = null, detailAggregates = null,
            detailAnchorWallClockMs = null, loading = false, error = null)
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

    private fun filter() = MobileRideHistoryFilterDto(
        if (last30Days) {
            val current = now().coerceAtLeast(0).toULong()
            val window = mobileRideMapLimits().historyRecentWindowMilliseconds
            if (current > window) current - window else 0UL
        } else null,
        vehicleIdentity,
        searchText.trim().takeIf(String::isNotEmpty),
        includeShortRides,
    )

    private fun notifyChanged() { onChanged?.invoke() }

    private companion object {
        const val TAG = "RideHistoryController"
    }
}
