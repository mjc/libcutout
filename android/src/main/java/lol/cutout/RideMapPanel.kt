package lol.cutout

import android.content.Context
import android.app.AlertDialog
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.view.MotionEvent
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.RelativeLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.ImageButton
import org.maplibre.android.MapLibre
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.geometry.LatLngBounds
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.MapLibreMapOptions
import org.maplibre.android.maps.MapView
import org.maplibre.android.maps.Style
import org.maplibre.android.style.layers.LineLayer
import org.maplibre.android.style.layers.CircleLayer
import org.maplibre.android.style.layers.SymbolLayer
import org.maplibre.android.style.layers.PropertyFactory
import org.maplibre.android.style.sources.GeoJsonSource
import kotlin.math.roundToInt
import kotlin.math.roundToLong
import uniffi.cutout_mobile_ffi.MobileChargingLocationFixDto
import uniffi.cutout_mobile_ffi.MobileChargingSpotDto
import uniffi.cutout_mobile_ffi.MobileGeoBoundsDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineDto
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.MobileRideEventDto
import uniffi.cutout_mobile_ffi.MobileRideIdDto
import uniffi.cutout_mobile_ffi.MobileRideLifecycleStateDto
import uniffi.cutout_mobile_ffi.MobileRideMapAvailabilityDto
import uniffi.cutout_mobile_ffi.MobileRideMapCameraRegionDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSnapshotDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreTelemetryStateDto
import uniffi.cutout_mobile_ffi.MobileRideMapLocationRecoveryActionDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteDisplayPointDto
import uniffi.cutout_mobile_ffi.MobileRideMapRoutePrivacyPolicyDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionOptionsDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoordinateDto
import uniffi.cutout_mobile_ffi.MobileRideMapSpeedSourceDto
import uniffi.cutout_mobile_ffi.MobileRideMovingTimeDto
import uniffi.cutout_mobile_ffi.MobileRideRecordDto
import uniffi.cutout_mobile_ffi.MobileRideSegmentStartReasonDto
import uniffi.cutout_mobile_ffi.MobileRideSpeedIntensityTierDto
import uniffi.cutout_mobile_ffi.MobileSpeedColoredRouteSegmentDto
import uniffi.cutout_mobile_ffi.mobileMapChargingSpotsGeojson
import uniffi.cutout_mobile_ffi.mobileMapPointGeojson
import uniffi.cutout_mobile_ffi.mobileMapRouteEndpointsGeojson
import uniffi.cutout_mobile_ffi.mobileMapRouteProjectionGeojson
import uniffi.cutout_mobile_ffi.mobileMapRouteSingletonsGeojson
import uniffi.cutout_mobile_ffi.mobileMapSpeedSegmentsGeojson
import uniffi.cutout_mobile_ffi.mobileClassifyRouteIntensityTiers
import uniffi.cutout_mobile_ffi.mobileRideMapLimits
import uniffi.cutout_mobile_ffi.mobileSharedRideRoute
import uniffi.cutout_mobile_ffi.rideSpeedDisplayForUnits
import uniffi.cutout_mobile_ffi.shouldPublishRideSnapshot

internal fun isBackgroundGap(reason: MobileRideSegmentStartReasonDto?): Boolean =
    reason == MobileRideSegmentStartReasonDto.BACKGROUND_GAP

internal fun <T> routeSegmentsForStyle(
    points: List<T>,
    segmentId: (T) -> ULong,
    reasons: Map<ULong, MobileRideSegmentStartReasonDto>,
    backgroundGap: Boolean,
    connectedToPrevious: (T) -> Boolean = { true },
): List<List<T>> {
    val runs = mutableListOf<MutableList<T>>()
    var previousId: ULong? = null
    for (point in points) {
        val id = segmentId(point)
        if (isBackgroundGap(reasons[id]) == backgroundGap) {
            if (previousId != id || !connectedToPrevious(point)) runs.add(mutableListOf())
            runs.last().add(point)
        }
        previousId = id
    }
    return runs
}

private fun segmentReasonString(reason: MobileRideSegmentStartReasonDto): Int = when (reason) {
    MobileRideSegmentStartReasonDto.INITIAL -> R.string.ride_map_segment_reason_initial
    MobileRideSegmentStartReasonDto.RESUME -> R.string.ride_map_segment_reason_resume
    MobileRideSegmentStartReasonDto.BACKGROUND_GAP -> R.string.ride_map_segment_reason_gap
    MobileRideSegmentStartReasonDto.IMPORT_BOUNDARY -> R.string.ride_map_segment_reason_import
    MobileRideSegmentStartReasonDto.STATIONARY -> R.string.ride_map_segment_reason_stationary
}

enum class RideMapLayerMode { STANDARD, SATELLITE, HYBRID }

data class SpeedColoredRouteSegment(
    val points: List<LatLng>,
    val intensity: MobileRideSpeedIntensityTierDto,
    val isBackgroundGap: Boolean = false,
)

internal fun buildSpeedColoredRouteSegments(
    projection: MobileRideMapRouteProjectionDto,
    timeline: MobileRideDetailTimelineDto?,
): List<SpeedColoredRouteSegment> {
    if (projection.speedColoredSegments.isNotEmpty()) {
        return projection.speedColoredSegments.map { segment ->
            SpeedColoredRouteSegment(
                points = segment.points.map { LatLng(it.latitudeDegrees, it.longitudeDegrees) },
                intensity = segment.tier,
                isBackgroundGap = segment.isBackgroundGap,
            )
        }
    }

    val reasons = projection.segments.associate { it.segmentId to it.startReason }
    val projectedPoints = projection.points
    if (projectedPoints.size >= 2 && projectedPoints.any { it.speedIntensity != MobileRideSpeedIntensityTierDto.UNKNOWN }) {
        val segments = mutableListOf<SpeedColoredRouteSegment>()
        var activePoints: MutableList<LatLng>? = null
        var activeTier: MobileRideSpeedIntensityTierDto? = null
        var activeGap = false

        fun flush() {
            val pts = activePoints
            val tier = activeTier
            if (pts != null && tier != null && pts.size >= 2) {
                segments += SpeedColoredRouteSegment(pts, tier, activeGap)
            }
            activePoints = null
            activeTier = null
        }

        for (i in 1 until projectedPoints.size) {
            val prev = projectedPoints[i - 1]
            val curr = projectedPoints[i]
            if (!curr.connectedToPrevious || curr.segmentId != prev.segmentId) {
                flush()
                continue
            }
            val tier = curr.speedIntensity
            val isGap = isBackgroundGap(reasons[curr.segmentId])
            val prevLatLng = LatLng(prev.latitudeDegrees, prev.longitudeDegrees)
            val currLatLng = LatLng(curr.latitudeDegrees, curr.longitudeDegrees)
            if (activePoints == null || activeTier != tier || activeGap != isGap) {
                flush()
                activePoints = mutableListOf(prevLatLng, currLatLng)
                activeTier = tier
                activeGap = isGap
            } else {
                activePoints?.add(currLatLng)
            }
        }
        flush()
        if (segments.isNotEmpty()) return segments
    }

    val points = timeline?.points.orEmpty()
    if (points.size < 2) return emptyList()
    val tiers = mobileClassifyRouteIntensityTiers(points.map { it.speedMmPerS })
    val segments = mutableListOf<SpeedColoredRouteSegment>()

    var activePoints: MutableList<LatLng>? = null
    var activeTier: MobileRideSpeedIntensityTierDto? = null
    var activeGap = false

    fun flush() {
        val pts = activePoints
        val tier = activeTier
        if (pts != null && tier != null && pts.size >= 2) {
            segments += SpeedColoredRouteSegment(pts, tier, activeGap)
        }
        activePoints = null
        activeTier = null
    }

    for (i in 1 until points.size) {
        val prev = points[i - 1]
        val curr = points[i]
        if (!curr.connectedToPrevious) {
            flush()
            continue
        }
        val tier = tiers.getOrElse(i) { MobileRideSpeedIntensityTierDto.UNKNOWN }
        val isGap = isBackgroundGap(reasons[curr.segmentId.toULong()])
        val prevLatLng = LatLng(prev.latitudeE7.toDouble() / 1e7, prev.longitudeE7.toDouble() / 1e7)
        val currLatLng = LatLng(curr.latitudeE7.toDouble() / 1e7, curr.longitudeE7.toDouble() / 1e7)
        if (activePoints == null || activeTier != tier || activeGap != isGap) {
            flush()
            activePoints = mutableListOf(prevLatLng, currLatLng)
            activeTier = tier
            activeGap = isGap
        } else {
            activePoints?.add(currLatLng)
        }
    }
    flush()
    return segments
}

/** Small renderer contract so layout and mode behavior can be tested without MapLibre JNI. */
interface RideMapSurface {
    val view: View
    var onViewportChanged: ((MobileGeoBoundsDto) -> Unit)?
    var onChargingSpotSelected: ((String) -> Unit)?
    fun show(projection: MobileRideMapRouteProjectionDto)
    fun showRoute(projection: MobileRideMapRouteProjectionDto, fitCamera: Boolean) = show(projection)
    fun showSpeedColoredRoute(
        projection: MobileRideMapRouteProjectionDto,
        segments: List<SpeedColoredRouteSegment>,
        fitCamera: Boolean,
    ) = showRoute(projection, fitCamera)
    fun setLayerMode(mode: RideMapLayerMode) = Unit
    fun currentLayerMode(): RideMapLayerMode = RideMapLayerMode.STANDARD
    fun followLatestPoint() = recenter()
    var onCameraGesture: (() -> Unit)?
        get() = null
        set(value) {}
    fun showCurrentLocation(latitude: Double, longitude: Double)
    fun centerOn(latitude: Double, longitude: Double) = Unit
    fun showDetailCursorMarker(latitude: Double, longitude: Double) = Unit
    fun clearDetailCursorMarker() = Unit
    fun clearRoute()
    fun currentMapCenter(): LatLng?
    fun currentCameraPosition(): CameraPosition?
    fun restoreCameraPosition(position: CameraPosition?)
    fun showChargingSpots(spots: List<MobileChargingSpotDto>, selectedId: String? = null)
    /** Places a compact, interactive selection card over the map while charging mode is active. */
    fun showChargingPopup(view: View?) = Unit
    fun setBottomOverlayInset(px: Int) = Unit
    fun recenter()
    fun setActive(value: Boolean)
    fun onHostStart()
    fun onHostResume()
    fun onHostPause()
    fun onHostStop()
    fun onHostDestroy()
    fun onHostLowMemory()
}

object RideMapViewportSizing {
    fun mapHeightPx(availableHeightPx: Int, density: Float): Int {
        return scaledMapHeightPx(availableHeightPx, density, .46f, 160f, 360f)
    }

    fun historyDetailHeightPx(availableHeightPx: Int, density: Float): Int {
        return scaledMapHeightPx(availableHeightPx, density, .58f, 240f, 520f)
    }

    private fun scaledMapHeightPx(availableHeightPx: Int, density: Float, fraction: Float, minDp: Float, maxDp: Float): Int {
        if (availableHeightPx <= 0 || !density.isFinite() || density <= 0f) return 0
        val availableDp = availableHeightPx / density
        val heightDp = minOf(availableDp, minOf(maxOf(availableDp * fraction, minDp), maxDp))
        return (heightDp * density).roundToInt()
    }
}

/** Native MapLibre renderer. Route geometry and camera bounds are Rust projections. */
class RideRouteMapView(context: Context) : FrameLayout(context), RideMapSurface {
    override val view: View get() = this
    private val ui = CutoutUi(context)
    private val mapView: MapView
    private var map: MapLibreMap? = null
    private var latestProjection: MobileRideMapRouteProjectionDto? = null
    private var latestSpeedSegments: List<SpeedColoredRouteSegment> = emptyList()
    private var layerMode: RideMapLayerMode = RideMapLayerMode.STANDARD
    private var actualLocation: LatLng? = null
    private var detailCursorPoint: LatLng? = null
    private var styleLoaded = false
    private var styleGeneration = 0L
    private var hostStarted = false
    private var hostResumed = false
    private var active = false
    private var started = false
    private var resumed = false
    private var destroyed = false
    override var onViewportChanged: ((MobileGeoBoundsDto) -> Unit)? = null
    override var onChargingSpotSelected: ((String) -> Unit)? = null
    private var chargingSpots: List<MobileChargingSpotDto> = emptyList()
    private var selectedChargingSpotId: String? = null
    private var chargingPopup: View? = null
    private var bottomOverlayInsetPx = 0
    private var pendingCameraPosition: CameraPosition? = null
    override var onCameraGesture: (() -> Unit)? = null
    private var pendingFollow = false
    private var pendingFit = false
    private var failLoadingListener: MapView.OnDidFailLoadingMapListener? = null
    private var mapClickListener: MapLibreMap.OnMapClickListener? = null
    private var cameraIdleListener: MapLibreMap.OnCameraIdleListener? = null
    private val retry = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.ride_map_retry), primary = false, tag = "ride_map_retry", minHeightDp = 48) { retryStyle() }.apply {
        visibility = View.GONE
        contentDescription = context.getString(R.string.ride_map_retry)
    }
    private val failure = ui.text(context.getString(R.string.ride_map_failed), 14f, false, HorizonChromeColors.MUTED_INK).apply {
        gravity = Gravity.CENTER
        visibility = View.GONE
    }

    init {
        MapLibre.getInstance(context.applicationContext)
        mapView = MapView(context, MapLibreMapOptions().attributionEnabled(true).compassEnabled(true))
        mapView.contentDescription = context.getString(R.string.ride_map_title)
        addView(mapView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        addView(failure, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        mapView.onCreate(null)
        mapView.getMapAsync { readyMap ->
            if (destroyed) return@getMapAsync
            map = readyMap
            readyMap.uiSettings.isAttributionEnabled = true
            readyMap.uiSettings.isCompassEnabled = true
            val generation = ++styleGeneration
            readyMap.setStyle(styleBuilderFor(layerMode)) {
                applyLoadedStyle(readyMap, generation, fallbackCamera = null, isInitialLoad = true)
            }
            failLoadingListener = MapView.OnDidFailLoadingMapListener { _ ->
                if (destroyed) return@OnDidFailLoadingMapListener
                failure.visibility = View.VISIBLE
                retry.visibility = View.VISIBLE
            }.also { mapView.addOnDidFailLoadingMapListener(it) }
            mapClickListener = MapLibreMap.OnMapClickListener { point ->
                if (destroyed) return@OnMapClickListener false
                val screenPoint = readyMap.projection.toScreenLocation(point)
                val feature = readyMap.queryRenderedFeatures(screenPoint, CHARGING_LAYER).firstOrNull()
                val id = feature?.getStringProperty("spotId")
                if (id != null) onChargingSpotSelected?.invoke(id)
                id != null
            }.also { readyMap.addOnMapClickListener(it) }
            cameraIdleListener = MapLibreMap.OnCameraIdleListener {
                if (destroyed) return@OnCameraIdleListener
                val bounds = readyMap.projection.visibleRegion.latLngBounds
                onViewportChanged?.invoke(MobileGeoBoundsDto(
                    bounds.getLatSouth(), bounds.getLatNorth(), bounds.getLonWest(), bounds.getLonEast(),
                ))
            }.also { readyMap.addOnCameraIdleListener(it) }
            readyMap.cameraPosition = CameraPosition.Builder().target(LatLng(0.0, 0.0)).zoom(1.0).build()
        }
        addView(retry, LayoutParams(LayoutParams.WRAP_CONTENT, ui.dp(48), Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL)
            .apply { bottomMargin = ui.dp(12) })
        failure.setOnClickListener { retryStyle() }
    }

    override fun onInterceptTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_MOVE) {
            pendingFollow = false
            onCameraGesture?.invoke()
        }
        return super.onInterceptTouchEvent(event)
    }

    override fun show(projection: MobileRideMapRouteProjectionDto) = showRoute(projection, true)

    override fun showRoute(projection: MobileRideMapRouteProjectionDto, fitCamera: Boolean) {
        latestProjection = projection
        latestSpeedSegments = emptyList()
        pendingFit = pendingFit || fitCamera
        val activeMap = map ?: return
        if (!styleLoaded) return
        val normalJson = mobileMapRouteProjectionGeojson(projection, backgroundGap = false)
        val gapJson = mobileMapRouteProjectionGeojson(projection, backgroundGap = true)
        val style = activeMap.style ?: return
        installRouteLayer()
        style.getSourceAs<GeoJsonSource>(ROUTE_SOURCE)?.setGeoJson(normalJson)
        clearSpeedTierSources(style)
        style.getSourceAs<GeoJsonSource>(GAP_ROUTE_SOURCE)?.setGeoJson(gapJson)
        style.getSourceAs<GeoJsonSource>(ENDPOINT_SOURCE)?.setGeoJson(mobileMapRouteEndpointsGeojson(projection.points))
        style.getSourceAs<GeoJsonSource>(SINGLETON_SOURCE)?.setGeoJson(mobileMapRouteSingletonsGeojson(projection, backgroundGap = false))
        style.getSourceAs<GeoJsonSource>(GAP_SINGLETON_SOURCE)?.setGeoJson(mobileMapRouteSingletonsGeojson(projection, backgroundGap = true))
        updateRouteAccessibilityDescription(projection)
        if (pendingFit) {
            pendingFit = false
            fit(projection.cameraRegion)
        }
    }

    override fun showSpeedColoredRoute(
        projection: MobileRideMapRouteProjectionDto,
        segments: List<SpeedColoredRouteSegment>,
        fitCamera: Boolean,
    ) {
        if (segments.isEmpty()) {
            showRoute(projection, fitCamera)
            return
        }
        latestProjection = projection
        latestSpeedSegments = segments
        pendingFit = pendingFit || fitCamera
        val activeMap = map ?: return
        if (!styleLoaded) return
        val style = activeMap.style ?: return
        installRouteLayer()
        style.getSourceAs<GeoJsonSource>(ROUTE_SOURCE)?.setGeoJson(emptyMapFeatureCollection())
        style.getSourceAs<GeoJsonSource>(ROUTE_CRUISE_SOURCE)?.setGeoJson(
            speedSegmentFeatureCollection(segments.filter { !it.isBackgroundGap && it.intensity == MobileRideSpeedIntensityTierDto.CRUISE }),
        )
        style.getSourceAs<GeoJsonSource>(ROUTE_FAST_SOURCE)?.setGeoJson(
            speedSegmentFeatureCollection(segments.filter { !it.isBackgroundGap && it.intensity == MobileRideSpeedIntensityTierDto.FAST }),
        )
        style.getSourceAs<GeoJsonSource>(ROUTE_SEND_SOURCE)?.setGeoJson(
            speedSegmentFeatureCollection(segments.filter { !it.isBackgroundGap && it.intensity == MobileRideSpeedIntensityTierDto.SEND }),
        )
        style.getSourceAs<GeoJsonSource>(ROUTE_UNKNOWN_SOURCE)?.setGeoJson(
            speedSegmentFeatureCollection(segments.filter { !it.isBackgroundGap && it.intensity == MobileRideSpeedIntensityTierDto.UNKNOWN }),
        )
        val gapSegments = segments.filter { it.isBackgroundGap }
        val gapJson = if (gapSegments.isNotEmpty()) speedSegmentFeatureCollection(gapSegments)
        else mobileMapRouteProjectionGeojson(projection, backgroundGap = true)
        style.getSourceAs<GeoJsonSource>(GAP_ROUTE_SOURCE)?.setGeoJson(gapJson)
        style.getSourceAs<GeoJsonSource>(ENDPOINT_SOURCE)?.setGeoJson(mobileMapRouteEndpointsGeojson(projection.points))
        style.getSourceAs<GeoJsonSource>(SINGLETON_SOURCE)?.setGeoJson(mobileMapRouteSingletonsGeojson(projection, backgroundGap = false))
        style.getSourceAs<GeoJsonSource>(GAP_SINGLETON_SOURCE)?.setGeoJson(mobileMapRouteSingletonsGeojson(projection, backgroundGap = true))
        updateRouteAccessibilityDescription(projection)
        if (pendingFit) {
            pendingFit = false
            fit(projection.cameraRegion)
        }
    }

    override fun setLayerMode(mode: RideMapLayerMode) {
        if (layerMode == mode) return
        layerMode = mode
        val activeMap = map ?: return
        val cameraBeforeSwitch = activeMap.cameraPosition
        val generation = ++styleGeneration
        styleLoaded = false
        failure.visibility = View.GONE
        retry.visibility = View.GONE
        activeMap.setStyle(styleBuilderFor(mode)) {
            applyLoadedStyle(activeMap, generation, fallbackCamera = cameraBeforeSwitch, isInitialLoad = false)
        }
    }

    private fun applyLoadedStyle(
        activeMap: MapLibreMap,
        generation: Long,
        fallbackCamera: CameraPosition?,
        isInitialLoad: Boolean,
    ) {
        if (destroyed || generation != styleGeneration) return
        styleLoaded = true
        failure.visibility = View.GONE
        retry.visibility = View.GONE
        installRouteLayer()
        val restoredCamera = pendingCameraPosition
        pendingCameraPosition = null
        val fit = restoredCamera == null && pendingFit
        if (restoredCamera != null) {
            pendingFit = false
            pendingFollow = false
        }
        renderActiveProjection(fitCamera = fit)
        if (fit) {
            pendingFit = false
        } else if (restoredCamera != null) {
            activeMap.cameraPosition = restoredCamera
        } else if (pendingFollow) {
            followLatestPoint()
        } else if (isInitialLoad) {
            if (latestProjection == null) focusActualLocationIfAvailable()
        } else {
            fallbackCamera?.let { activeMap.cameraPosition = it }
        }
    }

    override fun currentLayerMode(): RideMapLayerMode = layerMode

    private fun renderActiveProjection(fitCamera: Boolean) {
        val projection = latestProjection ?: return
        if (latestSpeedSegments.isNotEmpty()) {
            showSpeedColoredRoute(projection, latestSpeedSegments, fitCamera)
        } else {
            showRoute(projection, fitCamera)
        }
    }

    private fun updateRouteAccessibilityDescription(projection: MobileRideMapRouteProjectionDto) {
        val singletonLabels = projection.segments.filter { it.visiblePointCount == 1uL }.map {
            context.getString(R.string.ride_map_singleton_marker_accessibility,
                context.getString(segmentReasonString(it.startReason)))
        }
        mapView.contentDescription = listOf(context.getString(R.string.ride_map_title), *singletonLabels.toTypedArray())
            .joinToString(". ")
    }

    private fun clearSpeedTierSources(style: Style) {
        style.getSourceAs<GeoJsonSource>(ROUTE_CRUISE_SOURCE)?.setGeoJson(emptyMapFeatureCollection())
        style.getSourceAs<GeoJsonSource>(ROUTE_FAST_SOURCE)?.setGeoJson(emptyMapFeatureCollection())
        style.getSourceAs<GeoJsonSource>(ROUTE_SEND_SOURCE)?.setGeoJson(emptyMapFeatureCollection())
        style.getSourceAs<GeoJsonSource>(ROUTE_UNKNOWN_SOURCE)?.setGeoJson(emptyMapFeatureCollection())
    }

    override fun showCurrentLocation(latitude: Double, longitude: Double) {
        if (!latitude.isFinite() || !longitude.isFinite() || latitude !in -90.0..90.0 || longitude !in -180.0..180.0) return
        val firstLocation = actualLocation == null
        actualLocation = LatLng(latitude, longitude)
        map?.style?.getSourceAs<GeoJsonSource>(USER_LOCATION_SOURCE)?.setGeoJson(locationFeatureCollection(actualLocation))
        if (firstLocation && latestProjection == null) focusActualLocationIfAvailable()
    }

    override fun centerOn(latitude: Double, longitude: Double) {
        if (!latitude.isFinite() || !longitude.isFinite() || latitude !in -90.0..90.0 || longitude !in -180.0..180.0) return
        val target = LatLng(latitude, longitude)
        val activeMap = map
        if (activeMap == null || !styleLoaded) {
            pendingCameraPosition = CameraPosition.Builder()
                .target(target)
                .zoom(pendingCameraPosition?.zoom?.coerceAtLeast(14.0) ?: 14.0)
                .build()
            return
        }
        pendingFollow = false
        pendingFit = false
        activeMap.cameraPosition = CameraPosition.Builder(activeMap.cameraPosition)
            .target(target)
            .zoom(activeMap.cameraPosition.zoom.coerceAtLeast(14.0))
            .build()
    }

    override fun showDetailCursorMarker(latitude: Double, longitude: Double) {
        if (!latitude.isFinite() || !longitude.isFinite() || latitude !in -90.0..90.0 || longitude !in -180.0..180.0) return
        detailCursorPoint = LatLng(latitude, longitude)
        map?.style?.getSourceAs<GeoJsonSource>(DETAIL_CURSOR_SOURCE)?.setGeoJson(locationFeatureCollection(detailCursorPoint))
    }

    override fun clearDetailCursorMarker() {
        detailCursorPoint = null
        map?.style?.getSourceAs<GeoJsonSource>(DETAIL_CURSOR_SOURCE)?.setGeoJson(emptyMapFeatureCollection())
    }

    override fun clearRoute() {
        latestProjection = null
        latestSpeedSegments = emptyList()
        pendingFit = false
        pendingFollow = false
        clearDetailCursorMarker()
        val style = map?.style ?: return
        style.getSourceAs<GeoJsonSource>(ROUTE_SOURCE)?.setGeoJson(emptyMapFeatureCollection())
        clearSpeedTierSources(style)
        style.getSourceAs<GeoJsonSource>(GAP_ROUTE_SOURCE)?.setGeoJson(emptyMapFeatureCollection())
        style.getSourceAs<GeoJsonSource>(ENDPOINT_SOURCE)?.setGeoJson(emptyMapFeatureCollection())
        style.getSourceAs<GeoJsonSource>(SINGLETON_SOURCE)?.setGeoJson(emptyMapFeatureCollection())
        style.getSourceAs<GeoJsonSource>(GAP_SINGLETON_SOURCE)?.setGeoJson(emptyMapFeatureCollection())
        mapView.contentDescription = context.getString(R.string.ride_map_title)
        focusActualLocationIfAvailable()
    }

    override fun currentMapCenter(): LatLng? = map?.cameraPosition?.takeIf { it.zoom >= 5.0 }?.target

    override fun currentCameraPosition(): CameraPosition? = map?.cameraPosition

    override fun restoreCameraPosition(position: CameraPosition?) {
        if (position == null) return
        val activeMap = map
        if (activeMap == null || !styleLoaded) pendingCameraPosition = position
        else activeMap.cameraPosition = position
    }

    override fun showChargingSpots(spots: List<MobileChargingSpotDto>, selectedId: String?) {
        chargingSpots = spots
        selectedChargingSpotId = selectedId
        val style = map?.style ?: return
        val source = style.getSourceAs<GeoJsonSource>(CHARGING_SOURCE) ?: return
        source.setGeoJson(mobileMapChargingSpotsGeojson(spots, selectedId))
    }

    override fun showChargingPopup(view: View?) {
        chargingPopup?.let(::removeView)
        chargingPopup = view
        view?.let {
            addView(it, chargingPopupLayoutParams())
            it.bringToFront()
        }
    }

    override fun setBottomOverlayInset(px: Int) {
        val next = px.coerceAtLeast(0)
        if (bottomOverlayInsetPx == next) return
        bottomOverlayInsetPx = next
        chargingPopup?.let { popup ->
            val current = popup.layoutParams as? LayoutParams
            val desired = chargingPopupLayoutParams()
            if (current == null || current.bottomMargin != desired.bottomMargin || current.rightMargin != desired.rightMargin) {
                popup.layoutParams = desired
            }
        }
        val retryParams = retry.layoutParams as? LayoutParams
        val desiredRetryBottom = next + ui.dp(12)
        if (retryParams != null && retryParams.bottomMargin != desiredRetryBottom) {
            retryParams.bottomMargin = desiredRetryBottom
            retry.layoutParams = retryParams
        }
    }

    private fun chargingPopupLayoutParams() =
        LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply {
            leftMargin = ui.dp(16)
            rightMargin = if (bottomOverlayInsetPx > 0) ui.dp(84) else ui.dp(16)
            bottomMargin = bottomOverlayInsetPx + ui.dp(12)
        }

    override fun recenter() {
        pendingFollow = false
        pendingFit = true
        latestProjection?.let { fit(it.cameraRegion) } ?: focusActualLocationIfAvailable()
    }

    override fun followLatestPoint() {
        pendingFollow = true
        val point = latestProjection?.points?.lastOrNull() ?: return
        val activeMap = map ?: return
        // Preserve the user's zoom when following; the first local view uses a street-scale camera.
        activeMap.cameraPosition = CameraPosition.Builder(activeMap.cameraPosition)
            .target(LatLng(point.latitudeDegrees, point.longitudeDegrees))
            .zoom(activeMap.cameraPosition.zoom.coerceAtLeast(14.0)).build()
    }

    override fun setActive(value: Boolean) { active = value; updateLifecycle() }
    override fun onHostStart() { hostStarted = true; updateLifecycle() }
    override fun onHostResume() { hostResumed = true; updateLifecycle() }
    override fun onHostPause() { hostResumed = false; updateLifecycle() }
    override fun onHostStop() { hostStarted = false; hostResumed = false; updateLifecycle() }
    override fun onHostDestroy() {
        onHostStop()
        showChargingPopup(null)
        failLoadingListener?.let { mapView.removeOnDidFailLoadingMapListener(it) }
        failLoadingListener = null
        val currentMap = map
        mapClickListener?.let { currentMap?.removeOnMapClickListener(it) }
        mapClickListener = null
        cameraIdleListener?.let { currentMap?.removeOnCameraIdleListener(it) }
        cameraIdleListener = null
        map = null
        styleLoaded = false
        onViewportChanged = null
        onChargingSpotSelected = null
        onCameraGesture = null
        if (!destroyed) { mapView.onDestroy(); destroyed = true }
    }

    override fun onHostLowMemory() {
        if (!destroyed) mapView.onLowMemory()
    }

    private fun updateLifecycle() {
        val shouldStart = hostStarted && active && !destroyed
        val shouldResume = shouldStart && hostResumed
        if (!shouldResume && resumed) { mapView.onPause(); resumed = false }
        if (!shouldStart && started) { mapView.onStop(); started = false }
        if (shouldStart && !started) { mapView.onStart(); started = true }
        if (shouldResume && !resumed) { mapView.onResume(); resumed = true }
    }

    private fun installRouteLayer() {
        val style = map?.style ?: return
        val palette = analyticsPalette(ui)
        if (style.getSource(ROUTE_SOURCE) == null) style.addSource(GeoJsonSource(ROUTE_SOURCE, emptyMapFeatureCollection()))
        if (style.getLayer(ROUTE_LAYER) == null) style.addLayer(LineLayer(ROUTE_LAYER, ROUTE_SOURCE).withProperties(
            PropertyFactory.lineColor(HorizonChromeColors.PEACH), PropertyFactory.lineWidth(4f), PropertyFactory.lineOpacity(0.92f),
            PropertyFactory.lineCap("round"), PropertyFactory.lineJoin("round"),
        ))
        fun ensureTierLayer(sourceId: String, layerId: String, color: Int) {
            if (style.getSource(sourceId) == null) style.addSource(GeoJsonSource(sourceId, emptyMapFeatureCollection()))
            if (style.getLayer(layerId) == null) style.addLayer(LineLayer(layerId, sourceId).withProperties(
                PropertyFactory.lineColor(color), PropertyFactory.lineWidth(4.5f), PropertyFactory.lineOpacity(0.95f),
                PropertyFactory.lineCap("round"), PropertyFactory.lineJoin("round"),
            ))
        }
        ensureTierLayer(ROUTE_UNKNOWN_SOURCE, ROUTE_UNKNOWN_LAYER, palette.muted)
        ensureTierLayer(ROUTE_CRUISE_SOURCE, ROUTE_CRUISE_LAYER, palette.safe)
        ensureTierLayer(ROUTE_FAST_SOURCE, ROUTE_FAST_LAYER, palette.caution)
        ensureTierLayer(ROUTE_SEND_SOURCE, ROUTE_SEND_LAYER, palette.alert)
        if (style.getSource(GAP_ROUTE_SOURCE) == null) style.addSource(GeoJsonSource(GAP_ROUTE_SOURCE, emptyMapFeatureCollection()))
        if (style.getLayer(GAP_ROUTE_LAYER) == null) style.addLayer(LineLayer(GAP_ROUTE_LAYER, GAP_ROUTE_SOURCE).withProperties(
            PropertyFactory.lineColor(HorizonChromeColors.PEACH), PropertyFactory.lineWidth(4f), PropertyFactory.lineOpacity(0.92f),
            PropertyFactory.lineCap("round"), PropertyFactory.lineJoin("round"),
            PropertyFactory.lineDasharray(arrayOf(2f, 1.5f)),
        ))
        if (style.getSource(ENDPOINT_SOURCE) == null) style.addSource(GeoJsonSource(ENDPOINT_SOURCE, emptyMapFeatureCollection()))
        if (style.getLayer(ENDPOINT_LAYER) == null) style.addLayer(CircleLayer(ENDPOINT_LAYER, ENDPOINT_SOURCE).withProperties(
            PropertyFactory.circleRadius(5f), PropertyFactory.circleColor(HorizonChromeColors.PEACH),
            PropertyFactory.circleStrokeColor(HorizonChromeColors.CANVAS), PropertyFactory.circleStrokeWidth(2f),
        ))
        if (style.getSource(SINGLETON_SOURCE) == null) style.addSource(GeoJsonSource(SINGLETON_SOURCE, emptyMapFeatureCollection()))
        if (style.getLayer(SINGLETON_LAYER) == null) style.addLayer(CircleLayer(SINGLETON_LAYER, SINGLETON_SOURCE).withProperties(
            PropertyFactory.circleRadius(7f), PropertyFactory.circleColor(ui.cyan),
            PropertyFactory.circleStrokeColor(HorizonChromeColors.CANVAS), PropertyFactory.circleStrokeWidth(2f),
        ))
        if (style.getSource(GAP_SINGLETON_SOURCE) == null) style.addSource(GeoJsonSource(GAP_SINGLETON_SOURCE, emptyMapFeatureCollection()))
        if (style.getLayer(GAP_SINGLETON_LAYER) == null) style.addLayer(CircleLayer(GAP_SINGLETON_LAYER, GAP_SINGLETON_SOURCE).withProperties(
            PropertyFactory.circleRadius(7f), PropertyFactory.circleColor(ui.orange),
            PropertyFactory.circleStrokeColor(HorizonChromeColors.CANVAS), PropertyFactory.circleStrokeWidth(2f),
        ))
        if (style.getSource(CHARGING_SOURCE) == null) style.addSource(GeoJsonSource(CHARGING_SOURCE, emptyMapFeatureCollection()))
        if (style.getLayer(CHARGING_LAYER) == null) style.addLayer(CircleLayer(CHARGING_LAYER, CHARGING_SOURCE).withProperties(
            PropertyFactory.circleRadius(11f), PropertyFactory.circleColor(HorizonChromeColors.PEACH),
            PropertyFactory.circleStrokeColor(HorizonChromeColors.PEACH), PropertyFactory.circleStrokeWidth(1f),
        ))
        if (style.getLayer(CHARGING_GLYPH_LAYER) == null) style.addLayer(SymbolLayer(CHARGING_GLYPH_LAYER, CHARGING_SOURCE).withProperties(
            PropertyFactory.textField("ϟ"), PropertyFactory.textSize(15f),
            PropertyFactory.textColor(HorizonChromeColors.CANVAS), PropertyFactory.textIgnorePlacement(true),
            PropertyFactory.textAllowOverlap(true),
        ))
        style.getSourceAs<GeoJsonSource>(CHARGING_SOURCE)?.setGeoJson(mobileMapChargingSpotsGeojson(chargingSpots, selectedChargingSpotId))
        if (style.getSource(USER_LOCATION_SOURCE) == null) {
            style.addSource(GeoJsonSource(USER_LOCATION_SOURCE, locationFeatureCollection(actualLocation)))
        }
        if (style.getLayer(USER_LOCATION_LAYER) == null) style.addLayer(CircleLayer(USER_LOCATION_LAYER, USER_LOCATION_SOURCE).withProperties(
            PropertyFactory.circleRadius(6f), PropertyFactory.circleColor(ui.cyan),
            PropertyFactory.circleStrokeColor(HorizonChromeColors.CANVAS), PropertyFactory.circleStrokeWidth(2f),
        ))
        if (style.getSource(DETAIL_CURSOR_SOURCE) == null) {
            style.addSource(GeoJsonSource(DETAIL_CURSOR_SOURCE, locationFeatureCollection(detailCursorPoint)))
        }
        if (style.getLayer(DETAIL_CURSOR_LAYER) == null) style.addLayer(CircleLayer(DETAIL_CURSOR_LAYER, DETAIL_CURSOR_SOURCE).withProperties(
            PropertyFactory.circleRadius(8f), PropertyFactory.circleColor(HorizonChromeColors.PEACH),
            PropertyFactory.circleStrokeColor(HorizonChromeColors.CANVAS), PropertyFactory.circleStrokeWidth(2.5f),
        ))
    }

    private fun fit(region: MobileRideMapCameraRegionDto?) {
        val activeMap = map ?: return
        if (region != null && region.latitudeSpanDegrees > 0 && region.longitudeSpanDegrees > 0) {
            val south = (region.centerLatitudeDegrees - region.latitudeSpanDegrees / 2).coerceAtLeast(-85.0)
            val north = (region.centerLatitudeDegrees + region.latitudeSpanDegrees / 2).coerceAtMost(85.0)
            val west = (region.centerLongitudeDegrees - region.longitudeSpanDegrees / 2).coerceAtLeast(-180.0)
            val east = (region.centerLongitudeDegrees + region.longitudeSpanDegrees / 2).coerceAtMost(180.0)
            if (north >= south && east >= west) {
                val bounds = LatLngBounds.from(north, east, south, west)
                activeMap.getCameraForLatLngBounds(bounds, intArrayOf(ui.dp(32), ui.dp(32), ui.dp(32), ui.dp(32)))?.let {
                    activeMap.cameraPosition = it
                }
            }
        } else {
            val points = latestProjection?.points.orEmpty()
            if (points.isNotEmpty()) {
                val bounds = LatLngBounds.fromLatLngs(points.map { LatLng(it.latitudeDegrees, it.longitudeDegrees) })
                activeMap.getCameraForLatLngBounds(bounds, intArrayOf(ui.dp(32), ui.dp(32), ui.dp(32), ui.dp(32)))?.let {
                    activeMap.cameraPosition = it
                }
            } else focusActualLocationIfAvailable()
        }
    }

    private fun focusActualLocationIfAvailable() {
        val point = actualLocation ?: return
        map?.cameraPosition = CameraPosition.Builder().target(point).zoom(14.0).build()
    }

    private fun retryStyle() {
        val activeMap = map ?: return
        val cameraBeforeRetry = activeMap.cameraPosition
        val generation = ++styleGeneration
        styleLoaded = false
        failure.visibility = View.GONE
        retry.visibility = View.GONE
        activeMap.setStyle(styleBuilderFor(layerMode)) {
            applyLoadedStyle(activeMap, generation, fallbackCamera = cameraBeforeRetry, isInitialLoad = false)
        }
    }

    private fun styleBuilderFor(mode: RideMapLayerMode): Style.Builder = when (mode) {
        RideMapLayerMode.STANDARD -> Style.Builder().fromUri(if (ui.dark) DARK_STYLE else LIGHT_STYLE)
        RideMapLayerMode.SATELLITE -> Style.Builder().fromJson(SATELLITE_STYLE_JSON)
        RideMapLayerMode.HYBRID -> Style.Builder().fromJson(HYBRID_STYLE_JSON)
    }

    private fun speedSegmentFeatureCollection(segments: List<SpeedColoredRouteSegment>): String =
        mobileMapSpeedSegmentsGeojson(segments.map { segment ->
            MobileSpeedColoredRouteSegmentDto(
                tier = segment.intensity,
                isBackgroundGap = segment.isBackgroundGap,
                points = segment.points.map { point ->
                    MobileRideMapCoordinateDto(
                        latitudeDegrees = point.latitude,
                        longitudeDegrees = point.longitude,
                    )
                },
            )
        })

    private fun locationFeatureCollection(point: LatLng?): String =
        mobileMapPointGeojson(
            latitudeDegrees = point?.latitude ?: Double.NaN,
            longitudeDegrees = point?.longitude ?: Double.NaN,
        )

    private fun emptyMapFeatureCollection(): String = mobileMapPointGeojson(Double.NaN, Double.NaN)

    companion object {
        private const val ROUTE_SOURCE = "cutout-ride-route"
        private const val ROUTE_LAYER = "cutout-ride-route-line"
        private const val ROUTE_CRUISE_SOURCE = "cutout-ride-route-cruise"
        private const val ROUTE_CRUISE_LAYER = "cutout-ride-route-cruise-line"
        private const val ROUTE_FAST_SOURCE = "cutout-ride-route-fast"
        private const val ROUTE_FAST_LAYER = "cutout-ride-route-fast-line"
        private const val ROUTE_SEND_SOURCE = "cutout-ride-route-send"
        private const val ROUTE_SEND_LAYER = "cutout-ride-route-send-line"
        private const val ROUTE_UNKNOWN_SOURCE = "cutout-ride-route-unknown"
        private const val ROUTE_UNKNOWN_LAYER = "cutout-ride-route-unknown-line"
        private const val GAP_ROUTE_SOURCE = "cutout-ride-route-gaps"
        private const val GAP_ROUTE_LAYER = "cutout-ride-route-gap-line"
        private const val ENDPOINT_SOURCE = "cutout-ride-endpoints"
        private const val ENDPOINT_LAYER = "cutout-ride-endpoint-circles"
        private const val SINGLETON_SOURCE = "cutout-ride-route-singletons"
        private const val SINGLETON_LAYER = "cutout-ride-route-singleton-marker"
        private const val GAP_SINGLETON_SOURCE = "cutout-ride-route-gap-singletons"
        private const val GAP_SINGLETON_LAYER = "cutout-ride-route-gap-singleton-marker"
        private const val CHARGING_SOURCE = "cutout-charging-spots"
        private const val CHARGING_LAYER = "cutout-charging-spots-circles"
        private const val CHARGING_GLYPH_LAYER = "cutout-charging-spots-lightning"
        private const val USER_LOCATION_SOURCE = "cutout-user-location"
        private const val USER_LOCATION_LAYER = "cutout-user-location-dot"
        private const val DETAIL_CURSOR_SOURCE = "cutout-ride-detail-cursor"
        private const val DETAIL_CURSOR_LAYER = "cutout-ride-detail-cursor-marker"
        private const val LIGHT_STYLE = "https://tiles.openfreemap.org/styles/positron"
        private const val DARK_STYLE = "https://tiles.openfreemap.org/styles/dark"
        private const val SATELLITE_STYLE_JSON =
            "{\"version\":8,\"sources\":{\"esri-sat\":{\"type\":\"raster\",\"tiles\":[\"https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}\"],\"tileSize\":256}},\"layers\":[{\"id\":\"esri-sat-layer\",\"type\":\"raster\",\"source\":\"esri-sat\"}]}"
        private const val HYBRID_STYLE_JSON =
            "{\"version\":8,\"sources\":{\"esri-sat\":{\"type\":\"raster\",\"tiles\":[\"https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}\"],\"tileSize\":256},\"osm-labels\":{\"type\":\"raster\",\"tiles\":[\"https://services.arcgisonline.com/ArcGIS/rest/services/Reference/World_Boundaries_and_Places/MapServer/tile/{z}/{y}/{x}\"],\"tileSize\":256}},\"layers\":[{\"id\":\"esri-sat-layer\",\"type\":\"raster\",\"source\":\"esri-sat\"},{\"id\":\"osm-labels-layer\",\"type\":\"raster\",\"source\":\"osm-labels\"}]}"
    }
}

/** Ride Map screen; the Activity owns bottom navigation and location permissions. */
class RideMapPanel(
    context: Context,
    private val runtime: RideMapRuntime,
    chargingClient: AndroidChargingClient,
    private val onRequestLocation: () -> Unit,
    private val onExport: (String) -> Unit,
    private val historyPolicyForNewRide: () -> uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyDto = {
        uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyDto.DISABLED
    },
    private val resolveVehicleName: (String) -> String? = { null },
    private val onOpenLocationSettings: () -> Unit = onRequestLocation,
    private val onEnsureLocation: ((explicitRetry: Boolean, onGranted: () -> Unit) -> Unit)? = null,
    private val isLocationPermanentlyDenied: () -> Boolean = { false },
    mapSurfaceFactory: (Context) -> RideMapSurface = { RideRouteMapView(it) },
    private val onOpenLocationSourceSettings: () -> Unit = onOpenLocationSettings,
) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private val mapView = mapSurfaceFactory(context)
    private val history = RideHistoryController(runtime)
    private val content = RelativeLayout(context)
    private val headerId = View.generateViewId()
    private val mapSlotId = View.generateViewId()
    private val liveDrawerId = View.generateViewId()
    private val historyPageId = View.generateViewId()
    private val chargingPageId = View.generateViewId()
    private val chargingDrawerId = View.generateViewId()
    private val recenterId = View.generateViewId()
    private val headerContainer = ui.column().apply { id = headerId }
    private val modes = ui.row()
    private val livePage = ui.column()
    private val liveScroll = ScrollView(context).apply { isFillViewport = false }
    private val liveDrawer = OpaqueBottomDrawer(context, ui, "ride_map_live_drawer", maxHeightFraction = 0.64f).apply {
        id = liveDrawerId
    }
    private val historyPage = RideHistoryPanel(
        context,
        history,
        runtime,
        mapView,
        onOpenLiveMap = { setMode(Mode.LIVE) },
        onExport = onExport,
    ).apply {
        id = historyPageId
    }
    private val liveStatusDot = View(context).apply { visibility = View.GONE }
    private val liveStatus = ui.text(context.getString(R.string.ride_map_idle), 15f, true, HorizonChromeColors.MUTED_INK)
    private val liveElapsed = ui.text("", 15f, true, HorizonChromeColors.INK).apply { gravity = Gravity.END }
    private val liveStatusRow = ui.row()
    private val liveActions = ui.row()
    private val liveSummary = ui.column().apply {
        background = ui.rounded(18, HorizonChromeColors.ELEVATED_SURFACE, outlined = true)
        setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
    }
    private val liveMetrics = ui.row()
    private val liveMetricValues = mutableListOf<TextView>()
    private val liveMetricLabels = mutableListOf<TextView>()
    private val liveVehicle = ui.text("", 12f, true, HorizonChromeColors.MUTED_INK)
    private val liveWarning = ui.text("", 13f, true, HorizonChromeColors.PEACH)
    private val apricotFill = HorizonChromeColors.PEACH
    private val apricotInk = HorizonTokens.CANVAS
    private val apricotBorder = HorizonChromeColors.PEACH
    private val locationRecoveryCard = ui.column().apply {
        tag = "ride_map_location_recovery_card"
        background = ui.rounded(18, HorizonChromeColors.ELEVATED_SURFACE, outlined = true)
        setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
        visibility = View.GONE
    }
    private val locationRecoveryTitle = ui.text(context.getString(R.string.live_map_location_off_title), 18f, true).apply {
        isAccessibilityHeading = true
    }
    private val locationRecoveryBody = ui.text(context.getString(R.string.live_map_location_off_body), 14f, false, HorizonChromeColors.MUTED_INK)
    private var locationDeniedThisSession = false
    private var locationPermanentlyDenied = false
    private val locationReviewButton = ui.gloveButton(
        context.getString(R.string.live_map_review_permissions),
        fill = apricotFill,
        textColor = apricotInk,
        borderColor = apricotBorder,
        minHeightDp = 56,
    ) {
        val availability = lastPresentation.locationAcquisition?.availability
            ?: lastPresentation.snapshot?.locationAcquisition?.availability
        val recovery = lastPresentation.locationAcquisition?.recoveryAction
            ?: lastPresentation.snapshot?.locationAcquisition?.recoveryAction
        if (availability == MobileRideMapAvailabilityDto.SERVICES_DISABLED) {
            onOpenLocationSourceSettings()
        } else if (shouldOpenLocationSettings(availability, recovery)) {
            onOpenLocationSettings()
        } else {
            onEnsureLocation?.invoke(true) { liveLocationClient.refresh() } ?: onRequestLocation()
        }
    }.apply { tag = "ride_map_location_review_permissions" }
    private val locationHistoryButton = ui.gloveButton(
        context.getString(R.string.live_map_open_history),
        fill = HorizonChromeColors.CANVAS,
        textColor = HorizonChromeColors.INK,
        borderColor = HorizonChromeColors.DIVIDER,
        minHeightDp = 56,
    ) {
        setMode(Mode.HISTORY)
    }.apply { tag = "ride_map_location_history" }
    private val finishReviewCard = ui.column().apply {
        tag = "ride_map_finish_review"
        background = ui.rounded(18, HorizonChromeColors.ELEVATED_SURFACE, outlined = true)
        setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
        visibility = View.GONE
    }
    private val finishReviewSubtitle = ui.text("", 13f, false, HorizonChromeColors.MUTED_INK)
    private val finishDistanceValue = ui.text("—", 19f, true).apply { fontFeatureSettings = "tnum" }
    private val finishTimeValue = ui.text("—", 19f, true).apply { fontFeatureSettings = "tnum" }
    private val finishClimbValue = ui.text("—", 19f, true).apply { fontFeatureSettings = "tnum" }
    private val saveFailedCard = ui.column().apply {
        tag = "ride_map_save_failed_card"
        background = ui.rounded(18, HorizonChromeColors.ELEVATED_SURFACE, outlined = true)
        setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
        visibility = View.GONE
    }
    private val saveFailedSubtitle = ui.text("", 13f, false, HorizonChromeColors.MUTED_INK)
    private val saveFailedDistanceValue = ui.text("—", 19f, true).apply { fontFeatureSettings = "tnum" }
    private val saveFailedTimeValue = ui.text("—", 19f, true).apply { fontFeatureSettings = "tnum" }
    private val saveFailedMessageView = ui.text("", 14f, false, HorizonChromeColors.INK)
    private var saveFailureMessage: String? = null
    private var finishReviewCollapsed = false
    private var destroyed = false
    private var discardDialog: AlertDialog? = null
    private var hasLiveRouteWarnings = false
    private var stoppedRideElevationGainMm: ULong? = null
    private var stoppedRideElevationId: String? = null
    private var followsLatestPoint = true
    private var liveRideId: String? = null
    private var latestLiveProjection: MobileRideMapRouteProjectionDto? = null
    private var liveLocationFix: MobileChargingLocationFixDto? = null
    private val liveLocationClient = AndroidMapLocationClient(context, onFix = { fix ->
        liveLocationFix = fix
        if (activePage && mode == Mode.LIVE) {
            mapView.showCurrentLocation(fix.latitudeDegrees, fix.longitudeDegrees)
            updateCameraControl()
        }
    })
    private val recenter = ImageButton(context).apply {
        id = recenterId
        tag = "ride_map_recenter"
        minimumWidth = ui.dp(56)
        minimumHeight = ui.dp(56)
        setPadding(ui.dp(14), ui.dp(14), ui.dp(14), ui.dp(14))
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.ELEVATED_SURFACE, radiusDp = 28f)
        elevation = ui.dp(6).toFloat()
        setOnClickListener {
            if (mode == Mode.CHARGING) {
                chargingPage.centerOnUserLocation()
            } else if (mode == Mode.LIVE && supportsFollow() && latestLiveProjection?.points?.isNotEmpty() == true) {
                followsLatestPoint = true
                mapView.followLatestPoint()
            } else if (mode == Mode.LIVE && latestLiveProjection?.points?.isNotEmpty() != true) {
                liveLocationFix?.let { fix ->
                    mapView.showCurrentLocation(fix.latitudeDegrees, fix.longitudeDegrees)
                    mapView.centerOn(fix.latitudeDegrees, fix.longitudeDegrees)
                } ?: run {
                    onEnsureLocation?.invoke(true) { liveLocationClient.refresh() }
                        ?: liveLocationClient.refresh()
                }
            } else mapView.recenter()
            updateCameraControl()
        }
    }
    private lateinit var mapSlot: FrameLayout
    private enum class Mode { LIVE, HISTORY, CHARGING }
    private var mode = Mode.LIVE
    private val chargingPage = ChargingMapPanel(
        context,
        chargingClient,
        mapView,
        onRequestLocation,
        onJumpToLiveMap = { setMode(Mode.LIVE) },
        onOpenLocationSettings = onOpenLocationSettings,
        onEnsureLocation = onEnsureLocation,
        isLocationPermanentlyDenied = isLocationPermanentlyDenied,
        onOpenLocationSourceSettings = onOpenLocationSourceSettings,
    ).apply {
        id = chargingPageId
        tag = "ride_map_charging_page"
        setHostedMapOverlay(true)
        mapBottomDrawer.id = chargingDrawerId
    }
    private var lastProjectionRevision: ULong? = null
    private var lastProjectedRideId: String? = null
    private var lastPresentation = RideMapPresentation()
    private val cameraPositions = mutableMapOf<Mode, CameraPosition>()
    private var historyLoaded = false
    private var activePage = false
    private var useMetricUnits: Boolean = false
    private lateinit var closeObserver: AutoCloseable

    init {
        orientation = VERTICAL
        setBackgroundColor(HorizonChromeColors.CANVAS)
        isSaveEnabled = true
        content.setPadding(0, ui.dp(8), 0, 0)
        addView(content, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        modes.tag = "ride_map_mode_picker"
        modes.background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.SEGMENTED_TRACK, radiusDp = 24f)
        modes.setPadding(ui.dp(4), ui.dp(4), ui.dp(4), ui.dp(4))
        modes.addView(modeButton(R.string.ride_map_live, Mode.LIVE), LayoutParams(0, ui.dp(44), 1f))
        modes.addView(modeButton(R.string.ride_map_history, Mode.HISTORY),
            LayoutParams(0, ui.dp(44), 1f).apply { leftMargin = ui.dp(2) })
        modes.addView(modeButton(R.string.charging_mode, Mode.CHARGING),
            LayoutParams(0, ui.dp(44), 1f).apply { leftMargin = ui.dp(2) })
        headerContainer.setPadding(ui.dp(18), 0, ui.dp(18), ui.dp(10))
        headerContainer.addView(modes, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
        content.addView(headerContainer, RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            addRule(RelativeLayout.ALIGN_PARENT_TOP)
        })
        mapSlot = FrameLayout(context).apply {
            id = mapSlotId
            tag = "ride_map_surface_slot"
        }
        mapSlot.addView(mapView.view, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        mapView.onCameraGesture = { followsLatestPoint = false; updateCameraControl() }
        liveScroll.addView(livePage, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        liveDrawer.addView(liveScroll, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        liveDrawer.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> updateBottomOverlayInset() }
        chargingPage.mapBottomDrawer.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> updateBottomOverlayInset() }
        liveStatusRow.addView(liveStatusDot, LayoutParams(ui.dp(10), ui.dp(10)).apply { marginEnd = ui.dp(8) })
        liveStatusRow.addView(liveStatus, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        livePage.addView(liveStatusRow, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(2) })
        livePage.addView(liveSummary, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
        val labels = listOf(R.string.live_map_distance, R.string.live_map_elapsed, R.string.live_map_moving, R.string.speed)
        labels.forEach { label ->
            val metric = ui.column()
            val value = ui.text("—", 21f, true).apply {
                tag = "live_map_metric_$label"
                fontFeatureSettings = "tnum"
            }
            liveMetricValues += value
            metric.addView(value)
            metric.addView(ui.text(context.getString(label), 12f, false, HorizonChromeColors.MUTED_INK).also { liveMetricLabels += it })
            liveMetrics.addView(metric, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }
        liveMetricValues[0].setTextColor(HorizonChromeColors.PEACH)
        liveSummary.background = HorizonScreenChrome.roundedDrawable(context, 0xFF121019.toInt(), radiusDp = 0f)
        liveSummary.setPadding(ui.dp(16), ui.dp(12), ui.dp(16), ui.dp(14))
        liveSummary.addView(liveMetrics, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        if (resources.configuration.fontScale >= 1.3f) {
            liveMetrics.orientation = VERTICAL
            for (index in 0 until liveMetrics.childCount) liveMetrics.getChildAt(index).layoutParams = LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                if (index > 0) topMargin = ui.dp(10)
            }
        }
        liveVehicle.setTextColor(HorizonChromeColors.INK)
        liveSummary.addView(liveVehicle, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
        liveVehicle.visibility = View.GONE
        liveStatusRow.addView(liveElapsed, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        livePage.addView(liveWarning, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
        buildLocationRecoveryCard()
        buildFinishReviewCard()
        buildSaveFailedCard()
        livePage.addView(locationRecoveryCard, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
        livePage.addView(finishReviewCard, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
        livePage.addView(saveFailedCard, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
        livePage.addView(liveActions, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })
        historyPage.visibility = View.GONE
        chargingPage.visibility = View.GONE
        chargingPage.onLayoutModeChanged = ::updatePresentationOrder
        history.onChanged = {
            if (mode == Mode.HISTORY) {
                historyPage.render()
                updateMapVisibility()
                updateMapHeight(height)
            }
        }
        updatePresentationOrder()
        refreshModeButtons()
        closeObserver = runtime.observe(::render)
    }

    fun onHostStart() = mapView.onHostStart()

    fun setUseMetricUnits(enabled: Boolean) {
        val changed = useMetricUnits != enabled
        useMetricUnits = enabled
        historyPage.setUseMetricUnits(enabled, renderNow = mode == Mode.HISTORY)
        chargingPage.setUseMetricUnits(enabled)
        if (changed && lastPresentation.snapshot != null) {
            render(lastPresentation)
        }
    }

    fun openSavedRideDetail(ride: MobileRideRecordDto) {
        setMode(Mode.HISTORY)
        historyPage.openRideDetail(ride)
    }
    fun onHostResume() = mapView.onHostResume()
    fun onHostPause() = mapView.onHostPause()
    fun onHostStop() = mapView.onHostStop()
    fun onHostDestroy() {
        destroyed = true
        discardDialog?.dismiss()
        discardDialog = null
        closeObserver.close()
        history.onChanged = null
        liveLocationClient.close()
        historyPage.dispose()
        chargingPage.dispose()
        mapView.onViewportChanged = null
        mapView.onChargingSpotSelected = null
        mapView.onCameraGesture = null
        mapView.onHostDestroy()
    }
    fun onHostLowMemory() = mapView.onHostLowMemory()
    fun showCurrentLocation(latitude: Double, longitude: Double) = mapView.showCurrentLocation(latitude, longitude)
    fun updatePhoneLocation(sample: uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto?) {
        if (sample != null) liveLocationClient.observe(sample)
        chargingPage.updateLocation(sample)
    }
    fun saveUiState(): android.os.Bundle = android.os.Bundle().apply {
        putString("mode", mode.name)
        putBoolean("finish_review_collapsed", finishReviewCollapsed)
        saveFailureMessage?.let { putString("save_failure_message", it) }
        putBundle("history_ui", historyPage.saveUiState())
        putBundle("charging_ui", chargingPage.saveUiState())
    }

    /** Restores selected Map tab and nested panel UI state; domain state stays Rust-owned. */
    fun restoreUiState(saved: android.os.Bundle?) {
        if (saved == null) return
        finishReviewCollapsed = saved.getBoolean("finish_review_collapsed", false)
        saveFailureMessage = saved.getString("save_failure_message")
        val restored = saved.getString("mode")?.let { name ->
            Mode.entries.firstOrNull { it.name == name }
        }
        if (restored != null) {
            setMode(restored)
        }
        historyPage.restoreUiState(saved.getBundle("history_ui"), activateNow = mode == Mode.HISTORY)
        chargingPage.restoreUiState(saved.getBundle("charging_ui"))
    }
    fun setActive(value: Boolean) {
        activePage = value
        mapView.setActive(value)
        if (value && mode == Mode.CHARGING) {
            liveLocationClient.cancel()
            chargingPage.activate()
        } else if (value && mode == Mode.LIVE) {
            liveLocationClient.refresh()
        } else if (!value) {
            liveLocationClient.cancel()
            chargingPage.deactivate()
        }
    }
    internal val isHistoryMode: Boolean get() = mode == Mode.HISTORY

    fun onLocationPermissionStateChanged(deniedThisSession: Boolean, permanentlyDenied: Boolean) {
        locationDeniedThisSession = deniedThisSession
        locationPermanentlyDenied = permanentlyDenied
        chargingPage.onLocationPermissionStateChanged(deniedThisSession, permanentlyDenied)
        render(lastPresentation)
    }

    fun refreshLocation() {
        if (!activePage) return
        when (mode) {
            Mode.LIVE -> liveLocationClient.refresh()
            Mode.CHARGING -> chargingPage.refreshLocation()
            Mode.HISTORY -> Unit
        }
    }
    fun handleBack(): Boolean = when (mode) {
        Mode.HISTORY -> historyPage.handleBack()
        Mode.CHARGING -> chargingPage.handleBack()
        Mode.LIVE -> false
    }

    private fun setMode(value: Mode) {
        if (mode == value) return
        mapView.currentCameraPosition()?.let { cameraPositions[mode] = it }
        if (mode == Mode.LIVE) liveLocationClient.cancel()
        if (mode == Mode.CHARGING) chargingPage.deactivate()
        mode = value
        updatePresentationOrder()
        when (value) {
            Mode.LIVE -> {
                mapView.setLayerMode(RideMapLayerMode.STANDARD)
                lastProjectionRevision = null
                lastProjectedRideId = null
                render(lastPresentation)
                if (activePage) liveLocationClient.refresh()
            }
            Mode.HISTORY -> {
                mapView.clearRoute()
                historyLoaded = true
                history.refresh(preserveSelection = true)
                historyPage.applyPendingRestore()
            }
            Mode.CHARGING -> {
                mapView.setLayerMode(RideMapLayerMode.STANDARD)
                mapView.clearRoute()
                chargingPage.activate()
            }
        }
        mapView.restoreCameraPosition(cameraPositions[value])
        updateCameraControl()
        refreshModeButtons()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (mode == Mode.HISTORY) updateMapHeight(h)
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        super.onMeasure(widthMeasureSpec, heightMeasureSpec)
        if (mode == Mode.HISTORY && ::mapSlot.isInitialized) {
            // onSizeChanged runs after this parent's first child measure, too late to affect
            // the map slot's dimensions in that pass. Set the slot from the measured viewport
            // and remeasure once so the first rendered frame uses the Swift viewport formula.
            val viewportHeightPx = getMeasuredHeight()
            val params = mapSlot.layoutParams as? RelativeLayout.LayoutParams
            val desired = if (mapSlot.visibility == View.GONE) 0 else currentMapHeight(viewportHeightPx)
            if (params != null && params.height != desired) {
                params.height = desired
                mapSlot.layoutParams = params
                super.onMeasure(widthMeasureSpec, heightMeasureSpec)
            }
        }
    }

    private fun updateMapHeight(availableHeightPx: Int) {
        if (mode != Mode.HISTORY) return
        val params = mapSlot.layoutParams as? RelativeLayout.LayoutParams ?: return
        val desired = if (mapSlot.visibility == View.GONE) 0 else currentMapHeight(availableHeightPx)
        if (params.height == desired) return
        params.height = desired
        mapSlot.layoutParams = params
    }

    private fun updatePresentationOrder() {
        if (!::mapSlot.isInitialized || content.childCount < 1) return
        content.removeViews(1, content.childCount - 1)
        val mapIsVisible = shouldShowMap()
        val chargingDrawer = chargingPage.mapBottomDrawer
        (chargingDrawer.parent as? ViewGroup)?.removeView(chargingDrawer)
        mapSlot.visibility = if (mapIsVisible) View.VISIBLE else View.GONE

        when (mode) {
            Mode.LIVE -> {
                liveDrawer.visibility = View.VISIBLE
                liveDrawer.maxHeightFraction = if (mapIsVisible) 0.64f else 0.96f
                historyPage.visibility = View.GONE
                chargingPage.visibility = View.GONE
                val mapLayout = RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT).apply {
                    addRule(RelativeLayout.BELOW, headerId)
                    addRule(RelativeLayout.ALIGN_PARENT_BOTTOM)
                }
                content.addView(mapSlot, mapLayout)
                content.addView(liveDrawer, RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    addRule(RelativeLayout.ALIGN_PARENT_BOTTOM)
                })
                recenter.visibility = if (mapIsVisible) View.VISIBLE else View.GONE
                content.addView(recenter, RelativeLayout.LayoutParams(ui.dp(56), ui.dp(56)).apply {
                    addRule(RelativeLayout.ABOVE, liveDrawerId)
                    addRule(RelativeLayout.ALIGN_PARENT_END)
                    rightMargin = ui.dp(16)
                    bottomMargin = ui.dp(12)
                })
                content.addView(historyPage, RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                content.addView(chargingPage, RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            Mode.HISTORY -> {
                liveDrawer.visibility = View.GONE
                historyPage.visibility = View.VISIBLE
                chargingPage.visibility = View.GONE
                val mapLayout = RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, currentMapHeight(height)).apply {
                    addRule(RelativeLayout.BELOW, headerId)
                }
                content.addView(mapSlot, mapLayout)
                historyPage.setPadding(ui.dp(18), ui.dp(10), ui.dp(18), 0)
                content.addView(historyPage, RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT).apply {
                    addRule(RelativeLayout.BELOW, if (mapIsVisible) mapSlotId else headerId)
                    addRule(RelativeLayout.ALIGN_PARENT_BOTTOM)
                })
                recenter.visibility = if (mapIsVisible) View.VISIBLE else View.GONE
                content.addView(recenter, RelativeLayout.LayoutParams(ui.dp(56), ui.dp(56)).apply {
                    addRule(RelativeLayout.ALIGN_BOTTOM, mapSlotId)
                    addRule(RelativeLayout.ALIGN_PARENT_END)
                    rightMargin = ui.dp(16)
                    bottomMargin = ui.dp(12)
                })
                content.addView(liveDrawer, RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                content.addView(chargingPage, RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            Mode.CHARGING -> {
                liveDrawer.visibility = View.GONE
                historyPage.visibility = View.GONE
                chargingPage.visibility = View.VISIBLE
                val chargingParams = RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, if (mapIsVisible) ViewGroup.LayoutParams.WRAP_CONTENT else ViewGroup.LayoutParams.MATCH_PARENT).apply {
                    addRule(RelativeLayout.BELOW, headerId)
                    if (!mapIsVisible) addRule(RelativeLayout.ALIGN_PARENT_BOTTOM)
                }
                content.addView(chargingPage, chargingParams)
                val mapLayout = RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT).apply {
                    addRule(RelativeLayout.BELOW, chargingPageId)
                    addRule(RelativeLayout.ALIGN_PARENT_BOTTOM)
                }
                content.addView(mapSlot, mapLayout)
                if (mapIsVisible) {
                    chargingDrawer.visibility = View.VISIBLE
                    content.addView(chargingDrawer, RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        addRule(RelativeLayout.ALIGN_PARENT_BOTTOM)
                    })
                    recenter.visibility = View.VISIBLE
                    content.addView(recenter, RelativeLayout.LayoutParams(ui.dp(56), ui.dp(56)).apply {
                        addRule(RelativeLayout.ABOVE, chargingDrawerId)
                        addRule(RelativeLayout.ALIGN_PARENT_END)
                        rightMargin = ui.dp(16)
                        bottomMargin = ui.dp(12)
                    })
                } else {
                    recenter.visibility = View.GONE
                    content.addView(recenter, RelativeLayout.LayoutParams(ui.dp(56), ui.dp(56)))
                }
                content.addView(liveDrawer, RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                content.addView(historyPage, RelativeLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }
        }
        updateBottomOverlayInset()
    }

    private fun updateBottomOverlayInset() {
        val inset = when {
            mode == Mode.LIVE && liveDrawer.visibility == View.VISIBLE -> liveDrawer.height
            mode == Mode.CHARGING && chargingPage.isMapMode && chargingPage.mapBottomDrawer.visibility == View.VISIBLE ->
                chargingPage.mapBottomDrawer.height
            else -> 0
        }
        mapView.setBottomOverlayInset(inset)
    }

    private fun shouldShowMap(): Boolean = when (mode) {
        Mode.LIVE -> true
        Mode.HISTORY -> history.state.rides.isNotEmpty() || history.state.selected != null || history.state.selectedWeek != null
        Mode.CHARGING -> chargingPage.isMapMode
    }

    private fun updateMapVisibility() {
        val desired = if (shouldShowMap()) View.VISIBLE else View.GONE
        if (mapSlot.visibility != desired) {
            mapSlot.visibility = desired
            if (mode == Mode.LIVE) {
                recenter.visibility = desired
                liveDrawer.maxHeightFraction = if (desired == View.VISIBLE) 0.64f else 0.96f
            } else if (mode == Mode.HISTORY) {
                recenter.visibility = desired
                updatePresentationOrder()
            }
        }
    }

    private fun currentMapHeight(availableHeightPx: Int): Int =
        if (mode == Mode.HISTORY && history.state.selected != null)
            RideMapViewportSizing.historyDetailHeightPx(availableHeightPx, resources.displayMetrics.density)
        else RideMapViewportSizing.mapHeightPx(availableHeightPx, resources.displayMetrics.density)

    private fun modeButton(label: Int, target: Mode) = ui.action(context.getString(label), false) { setMode(target) }.apply {
        tag = when (target) {
            Mode.LIVE -> "ride_map_mode_live"
            Mode.HISTORY -> "ride_map_mode_history"
            Mode.CHARGING -> "ride_map_mode_charging"
        }
        textSize = 14f
        setPadding(0, 0, 0, 0)
        background = android.graphics.drawable.RippleDrawable(
            android.content.res.ColorStateList.valueOf(if (ui.dark) 0x22FFFFFF else 0x22000000),
            android.graphics.drawable.InsetDrawable(ui.rounded(9, HorizonChromeColors.ELEVATED_SURFACE, false), 0, ui.dp(6), 0, ui.dp(6)),
            null,
        )
        setTextColor(HorizonChromeColors.INK)
        minimumHeight = ui.dp(44)
        minHeight = ui.dp(44)
    }

    private fun refreshModeButtons() {
        val live = modes.getChildAt(0) as android.widget.Button
        val history = modes.getChildAt(1) as android.widget.Button
        val charging = modes.getChildAt(2) as android.widget.Button
        styleMode(live, mode == Mode.LIVE)
        styleMode(history, mode == Mode.HISTORY)
        styleMode(charging, mode == Mode.CHARGING)
    }

    private fun styleMode(button: android.widget.Button, selected: Boolean) {
        val content = if (button.tag == "ride_map_mode_live") R.string.ride_map_live
            else if (button.tag == "ride_map_mode_history") R.string.ride_map_history else R.string.charging_mode
        val ripple = android.graphics.drawable.RippleDrawable(
            android.content.res.ColorStateList.valueOf(if (ui.dark) 0x22FFFFFF else 0x22000000),
            HorizonScreenChrome.roundedDrawable(context, if (selected) HorizonChromeColors.SEGMENTED_ACTIVE else Color.TRANSPARENT, radiusDp = 20f),
            null,
        )
        button.background = ripple
        button.setTextColor(if (selected) HorizonChromeColors.INK else HorizonChromeColors.MUTED_INK)
        button.isSelected = selected
        button.contentDescription = context.getString(content)
        button.setTypeface(null, if (selected) android.graphics.Typeface.BOLD else android.graphics.Typeface.NORMAL)
    }

    private fun buildLocationRecoveryCard() {
        locationRecoveryCard.addView(locationRecoveryTitle)
        locationRecoveryCard.addView(locationRecoveryBody, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(6) })
        locationRecoveryCard.addView(locationReviewButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })
        locationRecoveryCard.addView(locationHistoryButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
    }

    private fun buildFinishReviewCard() {
        finishReviewCard.addView(ui.text(context.getString(R.string.live_map_finish_title), 22f, true).apply {
            isAccessibilityHeading = true
        })
        finishReviewCard.addView(finishReviewSubtitle, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(4) })
        finishReviewCard.addView(
            threeMetricRow(
                MetricField(R.string.live_map_distance, finishDistanceValue),
                MetricField(R.string.ride_history_rollup_time, finishTimeValue),
                MetricField(R.string.live_map_climb, finishClimbValue),
            ),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) },
        )
        val saveButton = ui.gloveButton(
            title = context.getString(R.string.ride_map_save),
            fill = apricotFill,
            textColor = apricotInk,
            borderColor = apricotBorder,
            minHeightDp = 56,
        ) { performSave() }.apply { tag = "ride_map_action_save" }
        val backToMapButton = ui.gloveButton(
            title = context.getString(R.string.live_map_back_to_map),
            fill = HorizonChromeColors.CANVAS,
            textColor = HorizonChromeColors.INK,
            borderColor = HorizonChromeColors.DIVIDER,
            minHeightDp = 56,
        ) {
            finishReviewCollapsed = true
            render(lastPresentation)
        }.apply { tag = "ride_map_action_back_to_map" }
        val discardTint = HorizonTokens.CORAL
        val discardButton = ui.gloveButton(
            title = context.getString(R.string.ride_map_discard),
            fill = ui.drawerFill,
            textColor = discardTint,
            borderColor = discardTint,
            borderWidthDp = 1.5f,
            minHeightDp = 56,
        ) { showDiscardConfirmation(lastPresentation.snapshot) }.apply { tag = "ride_map_action_discard" }
        finishReviewCard.addView(saveButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(14) })
        finishReviewCard.addView(backToMapButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })
        finishReviewCard.addView(discardButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })
    }

    private fun buildSaveFailedCard() {
        saveFailedCard.addView(ui.text(context.getString(R.string.live_map_save_failed_title), 22f, true).apply {
            isAccessibilityHeading = true
        })
        saveFailedCard.addView(saveFailedSubtitle, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(4) })
        saveFailedCard.addView(
            twoMetricRow(
                MetricField(R.string.live_map_distance, saveFailedDistanceValue),
                MetricField(R.string.ride_history_rollup_time, saveFailedTimeValue),
            ),
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) },
        )
        val noteBox = ui.column().apply {
            background = ui.rounded(14, HorizonChromeColors.CANVAS, outlined = true)
            setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
            addView(saveFailedMessageView)
        }
        saveFailedCard.addView(noteBox, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })
        val retrySaveButton = ui.gloveButton(
            title = context.getString(R.string.live_map_retry_save),
            fill = apricotFill,
            textColor = apricotInk,
            borderColor = apricotBorder,
            minHeightDp = 56,
        ) { performSave() }.apply { tag = "ride_map_retry_save" }
        val keepOpenButton = ui.gloveButton(
            title = context.getString(R.string.live_map_keep_ride_open),
            fill = HorizonChromeColors.CANVAS,
            textColor = HorizonChromeColors.INK,
            borderColor = HorizonChromeColors.DIVIDER,
            minHeightDp = 56,
        ) {
            saveFailureMessage = null
            render(lastPresentation)
        }.apply { tag = "ride_map_keep_ride_open" }
        saveFailedCard.addView(retrySaveButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(14) })
        saveFailedCard.addView(keepOpenButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })
    }

    private data class MetricField(val labelRes: Int, val valueView: TextView)

    private fun threeMetricRow(
        first: MetricField,
        second: MetricField,
        third: MetricField,
    ): LinearLayout = ui.row().apply {
        if (resources.configuration.fontScale >= 1.3f) orientation = VERTICAL
        listOf(first, second, third).forEachIndexed { index, field ->
            val cell = ui.column().apply {
                addView(ui.text(context.getString(field.labelRes), 12f, false, HorizonChromeColors.MUTED_INK))
                addView(field.valueView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(2) })
            }
            val lp = if (orientation == VERTICAL) {
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { if (index > 0) topMargin = ui.dp(8) }
            } else {
                LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            addView(cell, lp)
        }
    }

    private fun twoMetricRow(
        first: MetricField,
        second: MetricField,
    ): LinearLayout = ui.row().apply {
        listOf(first, second).forEachIndexed { index, field ->
            val cell = ui.column().apply {
                addView(ui.text(context.getString(field.labelRes), 12f, false, HorizonChromeColors.MUTED_INK))
                addView(field.valueView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(2) })
            }
            addView(cell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                if (index > 0) marginStart = ui.dp(12)
            })
        }
    }

    private fun render(value: RideMapPresentation) {
        lastPresentation = value
        val snapshot = value.snapshot
        chargingPage.renderRecordingState(snapshot)
        if (liveRideId != snapshot?.rideId) {
            liveRideId = snapshot?.rideId
            followsLatestPoint = true
            latestLiveProjection = null
            lastProjectionRevision = null
            lastProjectedRideId = null
            saveFailureMessage = null
            finishReviewCollapsed = false
            stoppedRideElevationId = null
            stoppedRideElevationGainMm = null
            if (mode == Mode.LIVE) {
                mapView.clearRoute()
                liveWarning.visibility = View.GONE
                updateMapVisibility()
            }
        }
        if (snapshot?.state != MobileRideLifecycleStateDto.STOPPED) {
            saveFailureMessage = null
            finishReviewCollapsed = false
        } else {
            loadStoppedRideClimb(snapshot.rideId)
        }

        val acquisition = value.locationAcquisition
        val snapshotAcquisition = snapshot?.locationAcquisition
        val recovery = acquisition?.recoveryAction ?: snapshotAcquisition?.recoveryAction
        val availability = acquisition?.availability ?: snapshotAcquisition?.availability
        if (availability == MobileRideMapAvailabilityDto.READY) {
            locationDeniedThisSession = false
            locationPermanentlyDenied = false
        }
        val locationOff = availability in setOf(
            MobileRideMapAvailabilityDto.DENIED,
            MobileRideMapAvailabilityDto.RESTRICTED,
            MobileRideMapAvailabilityDto.SERVICES_DISABLED,
            MobileRideMapAvailabilityDto.PERMISSION_REQUIRED,
        ) || (recovery != null && recovery != MobileRideMapLocationRecoveryActionDto.NONE) ||
            locationDeniedThisSession || locationPermanentlyDenied
        locationRecoveryCard.visibility = if (locationOff && value.ready) View.VISIBLE else View.GONE
        locationReviewButton.text = context.getString(
            if (shouldOpenLocationSettings(availability, recovery)) R.string.live_map_location_settings
            else R.string.live_map_review_permissions,
        )

        val showSaveFailed = snapshot?.state == MobileRideLifecycleStateDto.STOPPED && saveFailureMessage != null
        val showFinishReview = snapshot?.state == MobileRideLifecycleStateDto.STOPPED && !showSaveFailed && !finishReviewCollapsed
        renderStopCards(snapshot, showSaveFailed, showFinishReview)
        liveWarning.visibility = if (hasLiveRouteWarnings && !showSaveFailed && !showFinishReview && snapshot != null) {
            View.VISIBLE
        } else {
            View.GONE
        }

        val showStandardStatus = !showSaveFailed && !showFinishReview && !(locationOff && snapshot == null)
        liveStatusRow.visibility = if (showStandardStatus) View.VISIBLE else View.GONE
        liveStatus.text = when {
            value.error != null -> value.error
            !value.ready -> context.getString(R.string.ride_map_loading)
            snapshot == null -> context.getString(R.string.ride_map_idle)
            else -> context.getString(when (snapshot.state) {
                MobileRideLifecycleStateDto.ACTIVE -> R.string.live_map_recording
                MobileRideLifecycleStateDto.PAUSED -> R.string.live_map_paused
                MobileRideLifecycleStateDto.STOPPED -> R.string.live_map_stopped
                MobileRideLifecycleStateDto.SAVED -> R.string.live_map_saved
                MobileRideLifecycleStateDto.INTERRUPTED -> R.string.live_map_interrupted
                MobileRideLifecycleStateDto.IMPORTED -> R.string.live_map_imported
                MobileRideLifecycleStateDto.DRAFT, MobileRideLifecycleStateDto.DISCARDED -> R.string.ride_map_idle
            })
        }
        val statusColor = when {
            value.error != null -> ui.highContrastRed
            snapshot?.state == MobileRideLifecycleStateDto.ACTIVE -> HorizonChromeColors.MINT
            snapshot?.state == MobileRideLifecycleStateDto.PAUSED -> HorizonChromeColors.PEACH
            snapshot?.state == MobileRideLifecycleStateDto.STOPPED || snapshot?.state == MobileRideLifecycleStateDto.INTERRUPTED -> ui.highContrastRed
            else -> null
        }
        if (statusColor != null) {
            liveStatusDot.visibility = View.VISIBLE
            liveStatusDot.background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(statusColor)
            }
            liveStatus.setTextColor(HorizonChromeColors.INK)
        } else {
            liveStatusDot.visibility = View.GONE
            liveStatus.setTextColor(HorizonChromeColors.MUTED_INK)
        }
        renderSummary(snapshot.takeUnless { showSaveFailed || showFinishReview })
        // Rust still admits every operation. With no ride, offer Start once storage is ready.
        val actionsToRender = if (showSaveFailed || showFinishReview) {
            emptyList()
        } else {
            snapshot?.allowedActions ?: if (value.ready && value.error == null)
                listOf(MobileRideEventDto.START) else emptyList()
        }
        liveActions.visibility = if (actionsToRender.isEmpty()) View.GONE else View.VISIBLE
        renderActions(actionsToRender, includeFinishReopen = snapshot?.state == MobileRideLifecycleStateDto.STOPPED && finishReviewCollapsed)
        updateCameraControl()
        val revision = snapshot?.revision
        val incomingRide = snapshot?.rideId
        val admitProjection = incomingRide != null && revision != null && shouldPublishRideSnapshot(
            lastProjectedRideId,
            incomingRide,
            lastProjectionRevision ?: 0UL,
            revision,
        ) && (lastProjectedRideId != incomingRide || lastProjectionRevision != revision)
        if (mode == Mode.LIVE && snapshot != null && admitProjection) {
            lastProjectedRideId = snapshot.rideId
            lastProjectionRevision = revision
            val requestedRideId = snapshot.rideId
            val budget = mobileRideMapLimits().liveTailPointLimit
            runtime.withCore({ core ->
                val current = core.currentSnapshot(android.os.SystemClock.elapsedRealtime().toULong())
                if (current == null || current.rideId != requestedRideId || current.revision != revision) null else
                    core.projectPoints(uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionOptionsDto(
                    null, budget, uniffi.cutout_mobile_ffi.MobileRideMapRoutePrivacyPolicyDto.Precise,
                ))
            }) { result ->
                if (!destroyed && liveRideId == requestedRideId && lastProjectionRevision == revision && mode == Mode.LIVE) {
                    result.onSuccess { projection ->
                        val it = projection ?: return@onSuccess
                        latestLiveProjection = it
                        updateMapVisibility()
                        mapView.showRoute(it, !supportsFollow() && cameraPositions[Mode.LIVE] == null)
                        if (supportsFollow() && followsLatestPoint) mapView.followLatestPoint()
                        renderRouteWarnings(it)
                        updateCameraControl()
                    }
                }
            }
        }
        if (snapshot == null && mode == Mode.LIVE) {
            latestLiveProjection = null
            mapView.clearRoute()
            liveWarning.visibility = View.GONE
            updateMapVisibility()
        }
    }

    private fun renderSummary(snapshot: MobileRideMapCoreSnapshotDto?) {
        liveSummary.visibility = if (snapshot == null) View.GONE else View.VISIBLE
        if (snapshot == null) return
        val summary = snapshot.summary
        liveMetricValues[0].text = RideMetricFormatting.rideDistance(
            context,
            distanceMillimetres(summary.distanceMeters),
            useMetricUnits,
        )
        liveMetricValues[1].text = when (val elapsed = summary.elapsedTime) {
            is MobileRideElapsedTimeDto.Complete -> duration(elapsed.durationMilliseconds)
            is MobileRideElapsedTimeDto.Partial -> "≥ ${duration(elapsed.durationMilliseconds)}"
            MobileRideElapsedTimeDto.Unavailable -> "—"
        }
        liveMetricValues[2].text = when (val moving = summary.movingTime) {
            is MobileRideMovingTimeDto.Complete -> duration(moving.movingMilliseconds)
            is MobileRideMovingTimeDto.Partial -> "≥ ${duration(moving.movingMilliseconds)}"
            MobileRideMovingTimeDto.Unavailable -> "—"
        }
        val speed = snapshot.liveSpeed
        liveMetricLabels[3].text = if (speed.source == MobileRideMapSpeedSourceDto.PHONE_GPS) ui.label("euc.metric.gps_speed") else context.getString(R.string.speed)
        liveMetricValues[3].text = if (speed.source == MobileRideMapSpeedSourceDto.UNAVAILABLE) "—" else
            "${RideMetricFormatting.rideSpeed(speed.millimetresPerSecond.toLong(), useMetricUnits)} ${RideMetricFormatting.rideSpeedUnit(context, useMetricUnits)}"
        liveVehicle.text = snapshot.associatedVehicle?.let { resolveVehicleName(it)?.takeIf(String::isNotBlank)
            ?: context.getString(R.string.ride_map_vehicle_name_unavailable) } ?: context.getString(R.string.ride_map_gps_only)
        liveVehicle.setTextColor(when (snapshot.telemetryState) {
            MobileRideMapCoreTelemetryStateDto.ASSOCIATED_FRESH -> HorizonChromeColors.MINT
            MobileRideMapCoreTelemetryStateDto.ASSOCIATED_NO_TELEMETRY, MobileRideMapCoreTelemetryStateDto.ASSOCIATED_STALE -> HorizonChromeColors.PEACH
            MobileRideMapCoreTelemetryStateDto.GPS_ONLY, MobileRideMapCoreTelemetryStateDto.UNKNOWN -> HorizonChromeColors.MUTED_INK
        })
        val telemetryDescription = when (snapshot.telemetryState) {
            MobileRideMapCoreTelemetryStateDto.ASSOCIATED_FRESH -> context.getString(R.string.live_map_receiving_vehicle)
            MobileRideMapCoreTelemetryStateDto.ASSOCIATED_NO_TELEMETRY -> context.getString(R.string.live_map_waiting_vehicle)
            MobileRideMapCoreTelemetryStateDto.ASSOCIATED_STALE -> context.getString(R.string.live_map_vehicle_unavailable)
            MobileRideMapCoreTelemetryStateDto.GPS_ONLY, MobileRideMapCoreTelemetryStateDto.UNKNOWN -> ""
        }
        liveVehicle.contentDescription = listOf(liveVehicle.text, telemetryDescription).filter { it.isNotEmpty() }.joinToString(", ")
        liveElapsed.text = liveMetricValues[1].text
        liveMetricValues[1].visibility = View.GONE
        liveMetricLabels[1].visibility = View.GONE
        liveStatus.text = "${liveStatus.text} · ${liveVehicle.text}"
    }

    private fun distanceMillimetres(meters: Double): Long =
        if (meters.isFinite()) (meters * 1_000.0).roundToLong().coerceAtLeast(0L) else 0L

    private fun duration(milliseconds: ULong): String = RideMetricFormatting.duration(milliseconds)

    private fun renderRouteWarnings(projection: MobileRideMapRouteProjectionDto) {
        val warnings = buildList {
            if (projection.backgroundGapCount > 0u) add(context.getString(R.string.live_map_route_interrupted))
        }
        hasLiveRouteWarnings = warnings.isNotEmpty()
        liveWarning.text = warnings.joinToString("\n")
        val snapshot = lastPresentation.snapshot
        val showStopOverlay = snapshot?.state == MobileRideLifecycleStateDto.STOPPED && (saveFailureMessage != null || !finishReviewCollapsed)
        liveWarning.visibility = if (hasLiveRouteWarnings && !showStopOverlay && snapshot != null) View.VISIBLE else View.GONE
    }

    private fun supportsFollow(): Boolean = lastPresentation.snapshot?.state in listOf(MobileRideLifecycleStateDto.ACTIVE, MobileRideLifecycleStateDto.PAUSED)

    private fun updateCameraControl() {
        val hasLiveRoute = latestLiveProjection?.points?.isNotEmpty() == true
        val title = when {
            mode == Mode.CHARGING -> R.string.charging_location_center
            mode == Mode.LIVE && hasLiveRoute && !supportsFollow() -> R.string.live_map_show_full_ride
            else -> R.string.ride_map_recenter
        }
        recenter.contentDescription = context.getString(title)
        recenter.isSelected = mode == Mode.LIVE && supportsFollow() && followsLatestPoint
        val border = if (recenter.isSelected) HorizonChromeColors.PEACH else Color.TRANSPARENT
        val iconColor = if (recenter.isSelected) HorizonChromeColors.PEACH else HorizonChromeColors.INK
        recenter.background = ui.opaqueFloatingSurface(radiusDp = 28, fill = HorizonChromeColors.ELEVATED_SURFACE, borderColor = border, borderWidthDp = 1f)
        val icon = if (mode == Mode.LIVE && hasLiveRoute && !supportsFollow()) CutoutSymbol.FIT_ROUTE else CutoutSymbol.POSITION
        recenter.setImageDrawable(CutoutIcon(icon, iconColor))
        recenter.isEnabled = mode != Mode.LIVE || hasLiveRoute || liveLocationFix != null
        recenter.alpha = if (recenter.isEnabled) 1f else 0.55f
    }

    private fun renderStopCards(
        snapshot: MobileRideMapCoreSnapshotDto?,
        showSaveFailed: Boolean = snapshot?.state == MobileRideLifecycleStateDto.STOPPED && saveFailureMessage != null,
        showFinishReview: Boolean = snapshot?.state == MobileRideLifecycleStateDto.STOPPED && !showSaveFailed && !finishReviewCollapsed,
    ) {
        finishReviewCard.visibility = if (showFinishReview) View.VISIBLE else View.GONE
        saveFailedCard.visibility = if (showSaveFailed) View.VISIBLE else View.GONE
        if (snapshot == null) return
        val vehicleText = snapshot.associatedVehicle?.let {
            resolveVehicleName(it)?.takeIf(String::isNotBlank) ?: context.getString(R.string.ride_map_vehicle_name_unavailable)
        } ?: context.getString(R.string.ride_map_gps_only)
        val distanceText = RideMetricFormatting.rideDistance(
            context,
            distanceMillimetres(snapshot.summary.distanceMeters),
            useMetricUnits,
        )
        val elapsedText = formatSnapshotElapsed(snapshot)
        val climbText = stoppedRideElevationGainMm?.let { formatElevationFeet(it, useMetricUnits) } ?: context.getString(R.string.unavailable)
        if (showFinishReview) {
            finishReviewSubtitle.text = vehicleText
            finishDistanceValue.text = distanceText
            finishTimeValue.text = elapsedText
            finishClimbValue.text = climbText
        }
        if (showSaveFailed) {
            saveFailedSubtitle.text = vehicleText
            saveFailedDistanceValue.text = distanceText
            saveFailedTimeValue.text = elapsedText
            saveFailedMessageView.text = saveFailureMessage ?: context.getString(R.string.live_map_save_failed_fallback)
        }
    }

    private fun formatSnapshotElapsed(snapshot: MobileRideMapCoreSnapshotDto): String =
        formatRideMapElapsed(snapshot.summary.elapsedTime)

    private fun loadStoppedRideClimb(rideId: String) {
        if (stoppedRideElevationId == rideId) return
        stoppedRideElevationId = rideId
        stoppedRideElevationGainMm = null
        val uuid = try {
            java.util.UUID.fromString(rideId)
        } catch (_: IllegalArgumentException) {
            return
        }
        val bytes = java.nio.ByteBuffer.allocate(16)
            .putLong(uuid.mostSignificantBits)
            .putLong(uuid.leastSignificantBits)
            .array()
        runtime.withDatabase({ db ->
            db.projectRideDetailTimeline(MobileRideIdDto(bytes), 200u).aggregates.elevationGainMm
        }) { result ->
            if (destroyed) return@withDatabase
            result.onSuccess { gainMm ->
                if (stoppedRideElevationId == rideId) {
                    stoppedRideElevationGainMm = gainMm
                    if (lastPresentation.snapshot?.state == MobileRideLifecycleStateDto.STOPPED) {
                        renderStopCards(lastPresentation.snapshot)
                    }
                }
            }
        }
    }

    private fun performSave() {
        runtime.save { result ->
            if (destroyed) return@save
            result.fold(
                onSuccess = {
                    saveFailureMessage = null
                    finishReviewCollapsed = false
                },
                onFailure = { error ->
                    saveFailureMessage = error.message?.takeIf(String::isNotBlank)
                        ?: context.getString(R.string.live_map_save_failed_fallback)
                    render(lastPresentation)
                },
            )
        }
    }

    private fun showDiscardConfirmation(snapshot: MobileRideMapCoreSnapshotDto?) {
        val body = ui.column().apply {
            setPadding(ui.dp(20), ui.dp(16), ui.dp(20), ui.dp(8))
        }
        val vehicleText = snapshot?.associatedVehicle?.let {
            resolveVehicleName(it)?.takeIf(String::isNotBlank) ?: context.getString(R.string.ride_map_vehicle_name_unavailable)
        } ?: context.getString(R.string.ride_map_gps_only)
        body.addView(ui.text(context.getString(R.string.live_map_discard_confirm), 22f, true).apply {
            isAccessibilityHeading = true
        })
        body.addView(ui.text(vehicleText, 13f, false, HorizonChromeColors.MUTED_INK), LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(4) })
        if (snapshot != null) {
            val distVal = ui.text(
                RideMetricFormatting.rideDistance(
                    context,
                    distanceMillimetres(snapshot.summary.distanceMeters),
                    useMetricUnits,
                ),
                18f,
                true,
            ).apply {
                fontFeatureSettings = "tnum"
            }
            val timeVal = ui.text(formatSnapshotElapsed(snapshot), 18f, true).apply {
                fontFeatureSettings = "tnum"
            }
            val climbVal = ui.text(
                stoppedRideElevationGainMm?.let { formatElevationFeet(it, useMetricUnits) } ?: context.getString(R.string.unavailable),
                18f,
                true,
            ).apply { fontFeatureSettings = "tnum" }
            body.addView(
                threeMetricRow(
                    MetricField(R.string.live_map_distance, distVal),
                    MetricField(R.string.ride_history_rollup_time, timeVal),
                    MetricField(R.string.live_map_climb, climbVal),
                ),
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) },
            )
        }
        val note = ui.column().apply {
            background = ui.rounded(14, HorizonChromeColors.ELEVATED_SURFACE, outlined = true)
            setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
            addView(ui.text(context.getString(R.string.live_map_discard_message), 14f, false, HorizonChromeColors.INK))
        }
        body.addView(note, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })
        discardDialog?.dismiss()
        val dialog = AlertDialog.Builder(context)
            .setView(body)
            .setNegativeButton(R.string.live_map_keep_ride, null)
            .setPositiveButton(R.string.live_map_discard_confirm_action) { _, _ ->
                saveFailureMessage = null
                runtime.discard { result ->
                    if (destroyed) return@discard
                    result.onFailure { liveStatus.text = it.message ?: context.getString(R.string.ride_map_error_title) }
                }
            }
            .create()
        discardDialog = dialog
        dialog.setOnDismissListener { if (discardDialog === dialog) discardDialog = null }
        dialog.setOnShowListener {
            HorizonScreenChrome.styleDialog(context, dialog, hideTitlePanel = true)
            dialog.getButton(AlertDialog.BUTTON_NEGATIVE)?.apply {
                isAllCaps = false
                setBackgroundColor(apricotFill)
                setTextColor(apricotInk)
            }
            dialog.getButton(AlertDialog.BUTTON_POSITIVE)?.apply {
                isAllCaps = false
                setTextColor(ui.highContrastRed)
            }
        }
        dialog.show()
    }

    private fun renderActions(
        actions: List<MobileRideEventDto>,
        includeFinishReopen: Boolean = false,
    ) {
        val required = actions.toSet()
        val desired = listOf(
            MobileRideEventDto.START to R.string.ride_map_start,
            MobileRideEventDto.PAUSE to R.string.ride_map_pause,
            MobileRideEventDto.RESUME to R.string.ride_map_resume,
            MobileRideEventDto.STOP to R.string.ride_map_stop,
            MobileRideEventDto.SAVE to R.string.ride_map_save,
            MobileRideEventDto.DISCARD to R.string.ride_map_discard,
        ).filter { it.first in required }
        val key = desired.joinToString("|") { it.first.name } + if (includeFinishReopen) "|FINISH" else ""
        if (liveActions.tag == key) return
        liveActions.tag = key
        liveActions.removeAllViews()
        val totalButtons = desired.size + if (includeFinishReopen) 1 else 0
        val stacked = resources.configuration.fontScale >= 1.3f || (resources.configuration.screenWidthDp < 360 && totalButtons > 2) || includeFinishReopen
        liveActions.orientation = if (stacked) VERTICAL else HORIZONTAL
        val yellowBorder = HorizonChromeColors.PEACH
        val greenFill = HorizonChromeColors.PEACH
        val greenText = HorizonTokens.CANVAS
        val greenBorder = HorizonChromeColors.PEACH
        val stopFill = HorizonChromeColors.SECONDARY_BUTTON_FILL
        val stopBorder = HorizonChromeColors.DIVIDER
        val discardTint = HorizonTokens.CORAL
        var addedCount = 0
        if (includeFinishReopen) {
            val finishButton = ui.gloveButton(
                title = context.getString(R.string.live_map_finish_action),
                fill = apricotFill,
                textColor = apricotInk,
                borderColor = apricotBorder,
                minHeightDp = 56,
            ) {
                finishReviewCollapsed = false
                render(lastPresentation)
            }.apply { tag = "ride_map_finish_reopen" }
            liveActions.addView(finishButton, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addedCount += 1
        }
        desired.forEach { (event, title) ->
            val (fill, textColor, borderColor, borderDp) = when (event) {
                MobileRideEventDto.START, MobileRideEventDto.SAVE ->
                    ActionStyle(apricotFill, apricotInk, apricotBorder, 1.5f)
                MobileRideEventDto.PAUSE ->
                    ActionStyle(HorizonChromeColors.PEACH, HorizonTokens.CANVAS, yellowBorder, 1.5f)
                MobileRideEventDto.RESUME ->
                    ActionStyle(greenFill, greenText, greenBorder, 1.5f)
                MobileRideEventDto.STOP ->
                    ActionStyle(stopFill, HorizonChromeColors.INK, stopBorder, 1.5f)
                MobileRideEventDto.DISCARD ->
                    ActionStyle(ui.drawerFill, discardTint, discardTint, 2f)
                MobileRideEventDto.INTERRUPT, MobileRideEventDto.IMPORT ->
                    ActionStyle(HorizonChromeColors.ELEVATED_SURFACE, HorizonChromeColors.INK, HorizonChromeColors.DIVIDER, 1.5f)
            }
            val action = ui.gloveButton(
                title = context.getString(title),
                fill = fill,
                textColor = textColor,
                borderColor = borderColor,
                borderWidthDp = borderDp,
                minHeightDp = 56,
            ) {
                val completion: (Result<MobileRideMapCoreSnapshotDto>) -> Unit = { result ->
                    result.onFailure { liveStatus.text = it.message ?: context.getString(R.string.ride_map_error_title) }
                }
                when (event) {
                    MobileRideEventDto.START -> {
                        val startRide = {
                            runtime.startGpsRide(
                                policy = historyPolicyForNewRide(), completed = completion,
                            )
                        }
                        if (onEnsureLocation != null) {
                            onEnsureLocation.invoke(true) {
                                liveLocationClient.refresh()
                                startRide()
                            }
                        } else {
                            onRequestLocation()
                            startRide()
                        }
                    }
                    MobileRideEventDto.PAUSE -> runtime.pause(completion)
                    MobileRideEventDto.RESUME -> runtime.resume(completion)
                    MobileRideEventDto.STOP -> {
                        finishReviewCollapsed = false
                        saveFailureMessage = null
                        runtime.stop(completion)
                    }
                    MobileRideEventDto.SAVE -> performSave()
                    MobileRideEventDto.DISCARD -> showDiscardConfirmation(lastPresentation.snapshot)
                    MobileRideEventDto.INTERRUPT, MobileRideEventDto.IMPORT -> Unit
                }
            }.apply { tag = "ride_map_action_${event.name.lowercase()}" }
            liveActions.addView(action, (if (stacked) LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT) else LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)).apply {
                if (addedCount > 0) { if (stacked) topMargin = ui.dp(12) else leftMargin = ui.dp(14) }
            })
            addedCount += 1
        }
    }

    private fun shouldOpenLocationSettings(
        availability: MobileRideMapAvailabilityDto?,
        recovery: MobileRideMapLocationRecoveryActionDto?,
    ): Boolean {
        val servicesDisabled = availability == MobileRideMapAvailabilityDto.SERVICES_DISABLED
        val permanentlyDenied = locationPermanentlyDenied || isLocationPermanentlyDenied()
        return when {
            servicesDisabled || permanentlyDenied -> true
            onEnsureLocation != null -> false
            else -> recovery == MobileRideMapLocationRecoveryActionDto.OPEN_SETTINGS
        }
    }

    private data class ActionStyle(val fill: Int, val textColor: Int, val borderColor: Int, val borderDp: Float)

}

/** Format Rust's canonical elapsed-time availability for stop, retry and discard summaries. */
internal fun formatRideMapElapsed(elapsed: MobileRideElapsedTimeDto): String = when (elapsed) {
    is MobileRideElapsedTimeDto.Complete -> RideMetricFormatting.duration(elapsed.durationMilliseconds)
    is MobileRideElapsedTimeDto.Partial -> "≥ ${RideMetricFormatting.duration(elapsed.durationMilliseconds)}"
    MobileRideElapsedTimeDto.Unavailable -> "—"
}
