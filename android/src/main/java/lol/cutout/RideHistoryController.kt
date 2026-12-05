package lol.cutout

import uniffi.cutout_mobile_ffi.MobileRideCursorDto
import uniffi.cutout_mobile_ffi.MobileRideDetailSampleInputDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineDto
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryFilterDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryRollupInputDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryVehicleOptionDto
import uniffi.cutout_mobile_ffi.MobileRideIdDto
import uniffi.cutout_mobile_ffi.MobileRideMapRoutePrivacyPolicyDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionOptionsDto
import uniffi.cutout_mobile_ffi.MobileRideRecordDto
import uniffi.cutout_mobile_ffi.MobileRoutePointCursorDto
import uniffi.cutout_mobile_ffi.MobileRoutePointDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryStateDto
import uniffi.cutout_mobile_ffi.mobileBuildRideDetailTimeline
import uniffi.cutout_mobile_ffi.mobileRideMapLimits
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt

data class RideHistoryState(
    val rides: List<MobileRideRecordDto> = emptyList(),
    val rollupItems: List<MobileRideHistoryRollupInputDto> = emptyList(),
    val vehicles: List<MobileRideHistoryVehicleOptionDto> = emptyList(),
    val nextCursor: MobileRideCursorDto? = null,
    val selected: MobileRideRecordDto? = null,
    val listPreviewRide: MobileRideRecordDto? = null,
    val listPreviewRoute: MobileRideMapRouteProjectionDto? = null,
    val route: MobileRideMapRouteProjectionDto? = null,
    val routeRideId: MobileRideIdDto? = null,
    val detailTimeline: MobileRideDetailTimelineDto? = null,
    val detailAnchorWallClockMs: ULong? = null,
    val musicHistory: MobileMusicHistoryDto? = null,
    val musicHistoryState: MobileMusicHistoryStateDto? = null,
    val musicError: String? = null,
    val loading: Boolean = false,
    val loadingMore: Boolean = false,
    val error: String? = null,
)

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

internal fun buildRideDetailSamplesFromRoutePoints(
    ride: MobileRideRecordDto,
    points: List<MobileRoutePointDto>,
): List<MobileRideDetailSampleInputDto> {
    if (points.isEmpty()) return emptyList()
    val useMonotonic = points.zipWithNext().all { (a, b) ->
        b.location.monotonicMilliseconds >= a.location.monotonicMilliseconds
    }
    val elapsedList = if (useMonotonic) {
        val anchor = ride.monotonicCreatedAtMilliseconds
            ?.takeIf { it <= points.first().location.monotonicMilliseconds }
            ?: points.first().location.monotonicMilliseconds
        points.map { it.location.monotonicMilliseconds - anchor }
    } else {
        val anchor = ride.createdAtMilliseconds
            .takeIf { it > 0uL && it <= points.first().location.wallClockUnixMilliseconds }
            ?: points.first().location.wallClockUnixMilliseconds
        points.map { point ->
            val wall = point.location.wallClockUnixMilliseconds
            if (wall >= anchor) wall - anchor else 0uL
        }
    }

    fun haversineMeters(lat1: Double, lon1: Double, lat2: Double, lon2: Double): Double {
        val r = 6_371_000.0
        val dLat = Math.toRadians(lat2 - lat1)
        val dLon = Math.toRadians(lon2 - lon1)
        val a = sin(dLat / 2) * sin(dLat / 2) +
            cos(Math.toRadians(lat1)) * cos(Math.toRadians(lat2)) * sin(dLon / 2) * sin(dLon / 2)
        return r * 2.0 * atan2(sqrt(a), sqrt(1.0 - a))
    }

    fun segmentSpeedMmPerS(i: Int, j: Int): Int? {
        val a = points[i]
        val b = points[j]
        if (a.segmentId != b.segmentId) return null
        val dtMs = if (elapsedList[j] > elapsedList[i]) elapsedList[j] - elapsedList[i] else return null
        if (dtMs == 0uL || dtMs > 5_000uL) return null
        val distM = haversineMeters(
            a.location.latitudeDegrees,
            a.location.longitudeDegrees,
            b.location.latitudeDegrees,
            b.location.longitudeDegrees,
        )
        return ((distM * 1_000.0) / (dtMs.toDouble() / 1_000.0)).roundToInt()
    }

    return points.mapIndexed { index, point ->
        val speed = (if (index > 0) segmentSpeedMmPerS(index - 1, index) else null)
            ?: (if (index + 1 < points.size) segmentSpeedMmPerS(index, index + 1) else null)
        MobileRideDetailSampleInputDto(
            elapsedMs = elapsedList[index],
            latitudeE7 = (point.location.latitudeDegrees * 1e7).roundToInt(),
            longitudeE7 = (point.location.longitudeDegrees * 1e7).roundToInt(),
            speedMmPerS = speed,
            headroomPermille = null,
            batteryPercent = null,
            segmentId = point.segmentId.coerceAtMost(UInt.MAX_VALUE.toULong()).toUInt(),
        )
    }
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
        get() = searchText.isNotBlank() || !last30Days || vehicleIdentity != null || includeShortRides
    private var queryGeneration = 0L
    private var detailGeneration = 0L

    var onChanged: (() -> Unit)? = null

    internal fun currentWallClockMs(): ULong = now().coerceAtLeast(0L).toULong()

    private data class RefreshPayload(
        val rides: List<MobileRideRecordDto>,
        val nextCursor: MobileRideCursorDto?,
        val vehicles: List<MobileRideHistoryVehicleOptionDto>,
        val rollupItems: List<MobileRideHistoryRollupInputDto>,
    )

    private data class DetailPayload(
        val route: MobileRideMapRouteProjectionDto,
        val timeline: MobileRideDetailTimelineDto,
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
        val retainedCount = if (preserveSelection) state.rides.size else 0
        state = state.copy(loading = true, loadingMore = false, error = null, selected = selected,
            listPreviewRide = preview, listPreviewRoute = if (preserveSelection) state.listPreviewRoute else null,
            route = if (preserveSelection) state.route else null,
            routeRideId = if (preserveSelection) state.routeRideId else null,
            detailTimeline = if (preserveSelection) state.detailTimeline else null,
            detailAnchorWallClockMs = if (preserveSelection) state.detailAnchorWallClockMs else null,
            musicHistory = if (preserveSelection) state.musicHistory else null,
            musicHistoryState = if (preserveSelection) state.musicHistoryState else null,
            musicError = if (preserveSelection) state.musicError else null)
        notifyChanged()
        val currentFilter = filter()
        runtime.withDatabase({ db ->
            val pageLimit = mobileRideMapLimits().historyPageLimit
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
            val rollupFilter = currentFilter.copy(createdAfterMilliseconds = null)
            val rollupRides = mutableListOf<MobileRideRecordDto>()
            var rollupCursor: MobileRideCursorDto? = null
            do {
                val rollupPage = db.listRidesFiltered(rollupCursor, rollupFilter, pageLimit)
                rollupRides.addAll(rollupPage.rides)
                rollupCursor = rollupPage.nextCursor
            } while (rollupCursor != null && rollupRides.size < 1_000)
            RefreshPayload(
                rides = rides,
                nextCursor = page.nextCursor,
                vehicles = vehicles,
                rollupItems = rollupRides.map(::toRollupInput),
            )
        }) { result ->
            if (generation != queryGeneration) return@withDatabase
            result.fold(
                onSuccess = { payload ->
                    state = state.copy(
                        rides = payload.rides,
                        rollupItems = payload.rollupItems,
                        nextCursor = payload.nextCursor,
                        vehicles = payload.vehicles,
                        loading = false,
                        error = null,
                    )
                    val retained = restoreRideSelection(retainedRide?.id?.bytes, payload.rides) { it.id.bytes }
                    when {
                        selected != null && retained != null -> select(retained)
                        selected != null -> state = state.copy(selected = null)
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
        val cursor = state.nextCursor ?: return
        if (state.loadingMore || state.loading) return
        val generation = queryGeneration
        state = state.copy(loadingMore = true, error = null)
        notifyChanged()
        runtime.withDatabase({ db ->
            db.listRidesFiltered(cursor, filter(), mobileRideMapLimits().historyPageLimit)
        }) { result ->
            if (generation != queryGeneration) return@withDatabase
            result.fold(
                onSuccess = { page ->
                    val existing = state.rides.mapTo(hashSetOf()) { it.id.bytes.toList() }
                    state = state.copy(
                        rides = state.rides + page.rides.filter { existing.add(it.id.bytes.toList()) },
                        nextCursor = page.nextCursor, loadingMore = false,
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
            detailAnchorWallClockMs = state.detailAnchorWallClockMs.takeIf { retainMatchingRoute },
            error = null, loading = true)
        notifyChanged()
        runtime.withDatabase({ db ->
            val budget = mobileRideMapLimits().historyPreviewPointLimit
            val route = db.projectRoutePoints(ride.id, MobileRideMapRouteProjectionOptionsDto(
                null, budget, MobileRideMapRoutePrivacyPolicyDto.Precise,
            ))
            val rawPoints = mutableListOf<MobileRoutePointDto>()
            var pointCursor: MobileRoutePointCursorDto? = null
            do {
                val page = db.routePoints(ride.id, pointCursor, 500u)
                rawPoints.addAll(page.points)
                pointCursor = page.nextCursor
            } while (pointCursor != null && rawPoints.size < 2_000)
            val timeline = mobileBuildRideDetailTimeline(buildRideDetailSamplesFromRoutePoints(ride, rawPoints))
            val anchorWallClock = ride.createdAtMilliseconds.takeIf { it > 0uL }
                ?: rawPoints.firstOrNull()?.location?.wallClockUnixMilliseconds
                ?: 0uL
            val music = runCatching { db.musicHistory(ride.id) }
            val musicState = runCatching { db.musicHistoryState(ride.id) }
            DetailPayload(route, timeline, anchorWallClock, music, musicState)
        }) { result ->
            if (generation != detailGeneration) return@withDatabase
            result.fold(
                onSuccess = { payload ->
                    state = state.copy(
                        route = payload.route,
                        routeRideId = ride.id,
                        detailTimeline = payload.timeline,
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
        state = state.copy(selected = null, listPreviewRide = state.selected,
            listPreviewRoute = state.route.takeIf {
                state.selected?.let { historyRouteMatchesRide(state.routeRideId?.bytes, it.id.bytes) } == true
            }, route = null, routeRideId = null, detailTimeline = null, detailAnchorWallClockMs = null,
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
        refresh()
    }

    fun setVehicle(identity: String?) {
        if (vehicleIdentity == identity) return
        vehicleIdentity = identity
        refresh()
    }

    fun setIncludeShortRides(value: Boolean) {
        if (includeShortRides == value) return
        includeShortRides = value
        refresh()
    }

    fun setLast30Days(value: Boolean) {
        if (last30Days == value) return
        last30Days = value
        refresh()
    }

    fun clearFilters() {
        if (!hasActiveFilters) return
        searchText = ""
        vehicleIdentity = null
        includeShortRides = false
        last30Days = true
        refresh()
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
}
