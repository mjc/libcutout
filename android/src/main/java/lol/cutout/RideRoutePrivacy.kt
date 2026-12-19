package lol.cutout

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.util.AttributeSet
import android.view.View
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.LinearLayout
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionDto
import uniffi.cutout_mobile_ffi.MobileShareRoutePointDto
import uniffi.cutout_mobile_ffi.MobileSharedRideRouteDto
import uniffi.cutout_mobile_ffi.mobileShareRouteRadiiM
import uniffi.cutout_mobile_ffi.mobileSharedRideRoute

internal class RideRoutePrivacyPreferences(context: Context) {
    private val preferences = context.getSharedPreferences("cutout.privacy", Context.MODE_PRIVATE)
    private val supportedRadii = mobileShareRouteRadiiM().map(UInt::toInt)

    val radiiMeters: List<Int> get() = supportedRadii

    var defaultRadiusMeters: Int
        get() = preferences.getInt(KEY_RADIUS_METERS, supportedRadii.firstOrNull() ?: 200)
            .takeIf(supportedRadii::contains) ?: (supportedRadii.firstOrNull() ?: 200)
        set(value) {
            require(value in supportedRadii)
            preferences.edit().putInt(KEY_RADIUS_METERS, value).apply()
        }

    companion object {
        private const val KEY_RADIUS_METERS = "ride_share_trim_radius_m"
    }
}

internal fun MobileRideMapRouteProjectionDto.shareRoutePoints(): List<MobileShareRoutePointDto> =
    points.map { point ->
        MobileShareRoutePointDto(
            latitudeDegrees = point.latitudeDegrees,
            longitudeDegrees = point.longitudeDegrees,
            connectedToPrevious = point.connectedToPrevious,
        )
    }

internal fun shareRouteProjectionCoversRide(
    hasPoints: Boolean,
    sourcePointCount: ULong,
    candidatePointCount: ULong,
    canonicalStartVisible: Boolean,
    canonicalEndVisible: Boolean,
    firstSequence: ULong?,
    canonicalStartSequence: ULong?,
    lastSequence: ULong?,
    canonicalEndSequence: ULong?,
): Boolean = hasPoints &&
    canonicalStartVisible && canonicalEndVisible &&
    sourcePointCount > 0uL && candidatePointCount == sourcePointCount &&
    firstSequence != null && firstSequence == canonicalStartSequence &&
    lastSequence != null && lastSequence == canonicalEndSequence

internal fun MobileRideMapRouteProjectionDto.hasCompleteRouteScope(): Boolean = shareRouteProjectionCoversRide(
    hasPoints = points.isNotEmpty(),
    sourcePointCount = sourcePointCount,
    candidatePointCount = candidatePointCount,
    canonicalStartVisible = canonicalStartVisible,
    canonicalEndVisible = canonicalEndVisible,
    firstSequence = points.firstOrNull()?.sequence,
    canonicalStartSequence = canonicalStartSequence,
    lastSequence = points.lastOrNull()?.sequence,
    canonicalEndSequence = canonicalEndSequence,
)

internal fun MobileRideMapRouteProjectionDto.isSimplifiedRoutePreview(): Boolean =
    points.size.toULong() < sourcePointCount

internal fun trimShareRoute(
    points: List<MobileShareRoutePointDto>,
    radiusMeters: Int,
): MobileSharedRideRouteDto = mobileSharedRideRoute(points, radiusMeters.toUInt(), emptyList())

/** Displays the exact points returned by the route privacy projection. */
internal class RideRoutePreviewView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : View(context, attrs) {
    private val routePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = HorizonChromeColors.MINT
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
        strokeWidth = resources.displayMetrics.density * 3f
    }
    private val endpointPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = HorizonChromeColors.PEACH
        style = Paint.Style.FILL
    }
    private var routePoints: List<MobileShareRoutePointDto> = emptyList()

    init {
        minimumHeight = (112 * resources.displayMetrics.density).toInt()
        contentDescription = context.getString(R.string.ride_share_route_preview)
        setBackgroundColor(HorizonChromeColors.ELEVATED_SURFACE)
    }

    fun setRoute(points: List<MobileShareRoutePointDto>) {
        routePoints = points
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (routePoints.size < 2 || width <= 0 || height <= 0) return
        val minLat = routePoints.minOf { it.latitudeDegrees }
        val maxLat = routePoints.maxOf { it.latitudeDegrees }
        val minLon = routePoints.minOf { it.longitudeDegrees }
        val maxLon = routePoints.maxOf { it.longitudeDegrees }
        val span = maxOf(maxLat - minLat, maxLon - minLon).takeIf { it > 0.0 } ?: return
        val padding = resources.displayMetrics.density * 14f
        val size = (width.toFloat() - padding * 2).coerceAtMost(height.toFloat() - padding * 2)
        if (size <= 0f) return
        val left = (width - size) / 2f
        val top = (height - size) / 2f
        fun position(point: MobileShareRoutePointDto) =
            (left + (point.longitudeDegrees - minLon) / span * size).toFloat() to
                (top + (maxLat - point.latitudeDegrees) / span * size).toFloat()

        val path = Path()
        var started = false
        var first: Pair<Float, Float>? = null
        var last: Pair<Float, Float>? = null
        routePoints.forEach { point ->
            val (x, y) = position(point)
            if (!point.connectedToPrevious || !started) {
                path.moveTo(x, y)
                first = first ?: (x to y)
                started = true
            } else {
                path.lineTo(x, y)
            }
            last = x to y
        }
        canvas.drawPath(path, routePaint)
        first?.let { canvas.drawCircle(it.first, it.second, resources.displayMetrics.density * 4f, endpointPaint) }
        last?.let { canvas.drawCircle(it.first, it.second, resources.displayMetrics.density * 4f, endpointPaint) }
    }
}

internal class RideRoutePrivacyPanel(
    context: Context,
    private val onBack: () -> Unit,
) : ScrollView(context) {
    private val ui = CutoutUi(context)
    private val header = HorizonScreenChrome.buildHeader(
        context,
        context.getString(R.string.ride_share_privacy_title),
        "",
        HorizonHeaderStyle.DETAIL,
        onBack,
    )
    private val preferences = RideRoutePrivacyPreferences(context)
    private val choices = RadioGroup(context).apply { orientation = RadioGroup.VERTICAL }

    init {
        tag = "route_privacy.screen"
        isFillViewport = true
        setBackgroundColor(HorizonChromeColors.CANVAS)
        val page = ui.column().apply { setPadding(0, 0, 0, ui.dp(28)) }
        addView(page)
        page.addView(header, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        val body = ui.column().apply { setPadding(ui.dp(20), 0, ui.dp(20), 0) }
        page.addView(body, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        body.addView(ui.text(context.getString(R.string.ride_share_privacy_description), 14f, false, HorizonChromeColors.MUTED_INK), spaced())
        preferences.radiiMeters.forEach { radius ->
            choices.addView(RadioButton(context).apply {
                id = View.generateViewId()
                tag = "route_privacy.radius.$radius"
                text = context.getString(R.string.ride_share_privacy_radius, radius)
                textSize = 16f
                setTextColor(HorizonChromeColors.INK)
                buttonTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
                minimumHeight = ui.dp(52)
                isChecked = radius == preferences.defaultRadiusMeters
            }, RadioGroup.LayoutParams(-1, -2))
        }
        choices.setOnCheckedChangeListener { group, checkedId ->
            (0 until group.childCount).asSequence().map(group::getChildAt)
                .filterIsInstance<RadioButton>().firstOrNull { it.id == checkedId }?.let { selected ->
                    preferences.defaultRadiusMeters = selected.tag.toString().substringAfterLast('.').toInt()
                }
        }
        choices.tag = "route_privacy.radius_choices"
        body.addView(choices, spaced())
        body.addView(HorizonScreenChrome.buildInfoBox(
            context,
            context.getString(R.string.ride_share_privacy_default_note),
            "route_privacy.default_note",
        ), spaced())
    }

    /** Extends the header backdrop into the status-bar inset. */
    fun setTopInset(px: Int) {
        header.setTopInset(px)
    }

    private fun spaced() = LayoutParams(-1, -2).apply { topMargin = ui.dp(12) }
}
