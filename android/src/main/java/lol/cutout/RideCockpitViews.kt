package lol.cutout

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BlurMaskFilter
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.DashPathEffect
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PathMeasure
import android.graphics.PixelFormat
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.LinearLayout
import android.widget.Space
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileFootpadContactState
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeModeDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadContactSummaryDto
import uniffi.cutout_mobile_ffi.MobileHorizonSeasonDto
import uniffi.cutout_mobile_ffi.MobileHorizonSkyTimeDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowStateDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTraceProjectionDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTrendDto
import uniffi.cutout_mobile_ffi.MobileRideFaceStyleDto
import uniffi.cutout_mobile_ffi.MobileRideSessionPeaksDto
import uniffi.cutout_mobile_ffi.MobileRideTelemetryTileKindDto
import uniffi.cutout_mobile_ffi.MobileRiderHeadroomValueDto
import uniffi.cutout_mobile_ffi.ridePermillePercentLabel
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin

/** Screen-wide visual warning & telemetry-loss state for the Horizon cockpit surface. */
internal enum class HorizonAlertLevel {
    NONE,
    CAUTION,
    ALARM,
    STALE,
}

/** Horizon palette tokens matching the Horizon Ride cockpit specification. */
internal object HorizonTokens {
    const val CANVAS = 0xFF121019.toInt()
    const val CARD = 0xFF1C1725.toInt()
    const val STROKE = 0xFF241D2D.toInt()
    const val DIVIDER = STROKE
    const val TRACK = 0xFF413648.toInt()
    const val INK = 0xFFFFF5E8.toInt()
    const val MUTED = 0xFF9C8FA8.toInt()
    const val PEACH = 0xFFFFAD83.toInt()
    const val MINT = 0xFF7DE2B8.toInt()
    const val AMBER = 0xFFF5B731.toInt()
    const val CORAL = 0xFFFF6B6B.toInt()
    const val THRESHOLD_TICK = 0xFFFF6657.toInt()
    const val STALE_BAND = 0xFFC1C6C9.toInt()
    const val BAND_INK = 0xFF110E10.toInt()

    val PALETTE = RideCockpitPalette(
        canvas = CANVAS,
        card = CARD,
        stroke = DIVIDER,
        ink = INK,
        muted = MUTED,
        accent = PEACH,
        safe = MINT,
        caution = AMBER,
        alert = CORAL,
        dark = true,
    )
}

/** Geometric peach CutOut mark matching the Horizon top bar logo (`27 x 26` reference box). */
internal class HorizonLogoDrawable(color: Int = HorizonTokens.PEACH) : Drawable() {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        this.color = color
    }
    private val logoPath = Path().apply {
        // M27 1H12L0 13V25H15L22 18H8V15L15 8H21Z
        moveTo(27f, 1f)
        lineTo(12f, 1f)
        lineTo(0f, 13f)
        lineTo(0f, 25f)
        lineTo(15f, 25f)
        lineTo(22f, 18f)
        lineTo(8f, 18f)
        lineTo(8f, 15f)
        lineTo(15f, 8f)
        lineTo(21f, 8f)
        close()
        // M27 10L12 25H20L27 18Z
        moveTo(27f, 10f)
        lineTo(12f, 25f)
        lineTo(20f, 25f)
        lineTo(27f, 18f)
        close()
    }

    override fun draw(canvas: Canvas) {
        val w = bounds.width().toFloat()
        val h = bounds.height().toFloat()
        if (w <= 0f || h <= 0f) return
        val save = canvas.save()
        canvas.translate(bounds.left.toFloat(), bounds.top.toFloat())
        canvas.scale(w / 27f, h / 26f)
        canvas.drawPath(logoPath, paint)
        canvas.restoreToCount(save)
    }

    override fun setAlpha(alpha: Int) {
        paint.alpha = alpha
    }

    override fun setColorFilter(colorFilter: ColorFilter?) {
        paint.colorFilter = colorFilter
    }

    @Deprecated("Deprecated in Java")
    override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
}

/**
 * Screen-wide soft amber/coral edge glow & wash matching the Horizon warning overlay spec,
 * intended to render behind foreground text and controls.
 */
internal class HorizonWarningWashDrawable(
    context: Context,
    private val includeBottomEdge: Boolean = true,
) : Drawable() {
    private val density = context.resources.displayMetrics.density
    private var level: HorizonAlertLevel = HorizonAlertLevel.NONE
    private var cachedWidth: Int = 0
    private var cachedHeight: Int = 0
    private var cachedLevel: HorizonAlertLevel = HorizonAlertLevel.NONE
    private var sideShader: LinearGradient? = null
    private var endShader: LinearGradient? = null
    private val fillPaint = Paint()

    fun setAlertLevel(newLevel: HorizonAlertLevel) {
        if (level != newLevel) {
            level = newLevel
            invalidateSelf()
        }
    }

    override fun draw(canvas: Canvas) {
        if (level != HorizonAlertLevel.CAUTION && level != HorizonAlertLevel.ALARM) return
        val w = bounds.width().toFloat()
        val h = bounds.height().toFloat()
        if (w <= 0f || h <= 0f) return
        ensureShaders(w.roundToInt(), h.roundToInt())

        val washAlpha = if (level == HorizonAlertLevel.ALARM) 0.105f else 0.055f
        val tint = if (level == HorizonAlertLevel.ALARM) ALARM_TINT else CAUTION_TINT
        canvas.save()
        canvas.translate(bounds.left.toFloat(), bounds.top.toFloat())
        fillPaint.shader = null
        fillPaint.color = cockpitColorWithAlpha(tint, washAlpha)
        canvas.drawRect(0f, 0f, w, h, fillPaint)

        sideShader?.let {
            fillPaint.shader = it
            canvas.drawRect(0f, 0f, w, h, fillPaint)
        }
        endShader?.let {
            fillPaint.shader = it
            canvas.drawRect(0f, 0f, w, h, fillPaint)
        }
        fillPaint.shader = null
        canvas.restore()
    }

    override fun setAlpha(alpha: Int) {
        fillPaint.alpha = alpha
    }

    override fun setColorFilter(colorFilter: ColorFilter?) {
        fillPaint.colorFilter = colorFilter
    }

    @Deprecated("Deprecated in Java")
    override fun getOpacity(): Int = PixelFormat.TRANSLUCENT

    private fun ensureShaders(width: Int, height: Int) {
        if (cachedWidth == width && cachedHeight == height && cachedLevel == level) return
        cachedWidth = width
        cachedHeight = height
        cachedLevel = level

        val w = width.toFloat()
        val h = height.toFloat()
        val tint = if (level == HorizonAlertLevel.ALARM) ALARM_TINT else CAUTION_TINT
        val edgeAlpha = if (level == HorizonAlertLevel.ALARM) 0.52f else 0.38f
        val midAlpha = 0.10f
        val edgeColor = cockpitColorWithAlpha(tint, edgeAlpha)
        val midColor = cockpitColorWithAlpha(tint, midAlpha)
        val clearColor = cockpitColorWithAlpha(tint, 0f)
        val colors = intArrayOf(edgeColor, midColor, clearColor, clearColor, midColor, edgeColor)

        val xInner = (w * 0.08f).coerceAtMost(32f * density) / w.coerceAtLeast(1f)
        val xOuter = (w * 0.24f).coerceAtMost(96f * density) / w.coerceAtLeast(1f)
        sideShader = LinearGradient(
            0f, 0f, w, 0f,
            colors,
            floatArrayOf(0f, xInner, xOuter, 1f - xOuter, 1f - xInner, 1f),
            Shader.TileMode.CLAMP,
        )

        val yInner = (h * 0.05f).coerceAtMost(40f * density) / h.coerceAtLeast(1f)
        val yOuter = (h * 0.17f).coerceAtMost(132f * density) / h.coerceAtLeast(1f)
        val endBottomMid = if (includeBottomEdge) midColor else clearColor
        val endBottomEdge = if (includeBottomEdge) edgeColor else clearColor
        endShader = LinearGradient(
            0f, 0f, 0f, h,
            intArrayOf(edgeColor, midColor, clearColor, clearColor, endBottomMid, endBottomEdge),
            floatArrayOf(0f, yInner, yOuter, 1f - yOuter, 1f - yInner, 1f),
            Shader.TileMode.CLAMP,
        )
    }

    private companion object {
        const val CAUTION_TINT = 0xFFFF9F16.toInt()
        const val ALARM_TINT = 0xFFFF3626.toInt()
    }
}

/**
 * Non-interactive full-screen warning outline for Horizon low-headroom (2.5dp amber)
 * and alarm (5dp coral) states.
 */
internal class HorizonWarningEdgeView(context: Context) : View(context) {
    private val density = context.resources.displayMetrics.density
    private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private var level: HorizonAlertLevel = HorizonAlertLevel.NONE

    init {
        isClickable = false
        isFocusable = false
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        visibility = GONE
    }

    fun setAlertLevel(newLevel: HorizonAlertLevel) {
        if (level != newLevel) {
            level = newLevel
            visibility = if (newLevel == HorizonAlertLevel.CAUTION || newLevel == HorizonAlertLevel.ALARM) VISIBLE else GONE
            invalidate()
        }
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (level != HorizonAlertLevel.CAUTION && level != HorizonAlertLevel.ALARM) return
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        val strokeDp = if (level == HorizonAlertLevel.ALARM) 5f else 2.5f
        val strokePx = strokeDp * density
        strokePaint.strokeWidth = strokePx
        strokePaint.color = if (level == HorizonAlertLevel.ALARM) HorizonTokens.CORAL else HorizonTokens.AMBER
        val inset = strokePx / 2f
        canvas.drawRect(inset, inset, w - inset, h - inset, strokePaint)
    }
}

/** Sculpted card background shared across Ride cockpit panels. */
internal fun cockpitCardDrawable(
    context: Context,
    fill: Int,
    stroke: Int,
    radiusDp: Float = 16f,
    strokeDp: Float = 1f,
): GradientDrawable {
    val density = context.resources.displayMetrics.density
    return GradientDrawable().apply {
        setColor(fill)
        cornerRadius = radiusDp * density
        if (strokeDp > 0f) {
            setStroke((strokeDp * density).roundToInt().coerceAtLeast(1), stroke)
        }
    }
}

internal fun cockpitColorWithAlpha(color: Int, alphaFraction: Float): Int {
    val alpha = (alphaFraction.coerceIn(0f, 1f) * 255f).roundToInt().coerceIn(0, 255)
    return Color.argb(alpha, Color.red(color), Color.green(color), Color.blue(color))
}

private const val COCKPIT_DARK_INK = 0xFF0F1F17.toInt()

internal fun cockpitContrastInk(background: Int, lightInk: Int = Color.WHITE, darkInk: Int = COCKPIT_DARK_INK): Int {
    fun channel(c: Int): Double {
        val s = c / 255.0
        return if (s <= 0.03928) s / 12.92 else ((s + 0.055) / 1.055).pow(2.4)
    }
    val luminance = 0.2126 * channel(Color.red(background)) +
        0.7152 * channel(Color.green(background)) +
        0.0722 * channel(Color.blue(background))
    return if (luminance > 0.36) darkInk else lightInk
}

internal fun cockpitHeadroomTrendLabel(context: Context, trend: MobileHeadroomTrendDto): String = when (trend) {
    MobileHeadroomTrendDto.UNAVAILABLE -> context.getString(R.string.ride_cockpit_trend_unavailable)
    MobileHeadroomTrendDto.NEAR_LIMIT -> context.getString(R.string.ride_cockpit_trend_near_limit)
    MobileHeadroomTrendDto.DIPPING -> context.getString(R.string.ride_cockpit_trend_dipping)
    MobileHeadroomTrendDto.RECOVERING -> context.getString(R.string.ride_cockpit_trend_recovering)
    MobileHeadroomTrendDto.STEADY -> context.getString(R.string.ride_cockpit_trend_steady)
}

internal fun cockpitTileLabel(
    context: Context,
    ui: CutoutUi,
    tile: MobileRideTelemetryTileKindDto,
    standardVesc: Boolean = false,
): String = when (tile) {
    MobileRideTelemetryTileKindDto.PACK_VOLTAGE -> context.getString(R.string.ride_tile_pack_voltage)
    MobileRideTelemetryTileKindDto.BATTERY_CURRENT ->
        if (standardVesc) ui.label("vesc.metric.battery_current") else context.getString(R.string.ride_tile_battery_current)
    MobileRideTelemetryTileKindDto.MOTOR_CURRENT -> context.getString(R.string.ride_tile_motor_current)
    MobileRideTelemetryTileKindDto.POWER -> context.getString(R.string.ride_tile_power)
    MobileRideTelemetryTileKindDto.TEMPERATURE -> context.getString(R.string.ride_tile_temperature)
    MobileRideTelemetryTileKindDto.CONTROLLER_TEMPERATURE ->
        if (standardVesc) ui.label("vesc.metric.controller_temperature") else context.getString(R.string.ride_tile_controller_temperature)
    MobileRideTelemetryTileKindDto.MOTOR_TEMPERATURE ->
        if (standardVesc) ui.label("vesc.metric.motor_temperature") else context.getString(R.string.ride_tile_motor_temperature)
    MobileRideTelemetryTileKindDto.PITCH -> context.getString(R.string.ride_tile_pitch)
    MobileRideTelemetryTileKindDto.ROLL -> context.getString(R.string.ride_tile_roll)
    MobileRideTelemetryTileKindDto.ODOMETER -> ui.label("ride.metric.odometer")
    MobileRideTelemetryTileKindDto.TRIP_DISTANCE -> ui.label("vesc.metric.trip")
    MobileRideTelemetryTileKindDto.GPS_SPEED -> context.getString(R.string.ride_tile_gps_speed)
    MobileRideTelemetryTileKindDto.CELL_SPREAD -> context.getString(R.string.ride_tile_cell_spread)
}

/**
 * Deterministic Horizon sunset landscape cached in an offscreen [Bitmap] keyed by pixel dimensions.
 * Steady-state draws only blit the cached bitmap with zero per-frame allocations.
 */
internal class HorizonBackdropDrawable(
    context: Context? = null,
    private val showWarningWash: Boolean = true,
    private var season: MobileHorizonSeasonDto = MobileHorizonSeasonDto.SUMMER,
    private var skyTime: MobileHorizonSkyTimeDto = MobileHorizonSkyTimeDto.SUNSET,
) : Drawable() {
    /** Animation time is deliberately opt-in; static previews and Robolectric start at phase zero. */
    var phaseSeconds: Float = 0f
        set(value) {
            val normalized = if (value.isFinite()) value.coerceAtLeast(0f) else 0f
            if (field != normalized) {
                field = normalized
                invalidateSelf()
            }
        }
    private val bitmapPaint = Paint(Paint.FILTER_BITMAP_FLAG)
    private val staleFilter: ColorMatrixColorFilter by lazy {
        val matrix = ColorMatrix().apply { setSaturation(0.18f) }
        ColorMatrixColorFilter(matrix)
    }
    private val washDrawable: HorizonWarningWashDrawable? =
        if (showWarningWash && context != null) HorizonWarningWashDrawable(context, includeBottomEdge = false) else null
    private var alertLevel: HorizonAlertLevel = HorizonAlertLevel.NONE
    private var cachedBitmap: Bitmap? = null
    private var cachedWidth: Int = 0
    private var cachedHeight: Int = 0
    private var footpadRidge: MobileHorizonFootpadRidgeDto? = null

    internal fun sceneInk(): Int = if (skyTime in DAY_TIMES) DAY_INK else HorizonTokens.INK
    internal fun sceneAccent(): Int = accentFor(season)

    fun setScene(newSeason: MobileHorizonSeasonDto, newSkyTime: MobileHorizonSkyTimeDto) {
        if (season == newSeason && skyTime == newSkyTime) return
        season = newSeason
        skyTime = newSkyTime
        release()
        invalidateSelf()
    }

    fun setFootpadRidge(projection: MobileHorizonFootpadRidgeDto?) {
        if (footpadRidge == projection) return
        footpadRidge = projection
        invalidateSelf()
    }

    fun setAlertLevel(level: HorizonAlertLevel) {
        if (alertLevel != level) {
            alertLevel = level
            bitmapPaint.colorFilter = if (level == HorizonAlertLevel.STALE) staleFilter else null
            washDrawable?.setAlertLevel(level)
            invalidateSelf()
        }
    }

    override fun draw(canvas: Canvas) {
        val width = bounds.width()
        val height = bounds.height()
        if (width <= 0 || height <= 0) return
        val bitmap = ensureBitmap(width, height)
        canvas.drawBitmap(bitmap, bounds.left.toFloat(), bounds.top.toFloat(), bitmapPaint)
        drawAnimatedHorizonDetails(canvas, width, height)
        drawFootpadRidges(canvas, width, height)
        washDrawable?.let { wash ->
            wash.bounds = bounds
            wash.draw(canvas)
        }
    }

    fun release() {
        cachedBitmap?.let { if (!it.isRecycled) it.recycle() }
        cachedBitmap = null
        cachedWidth = 0
        cachedHeight = 0
    }

    override fun setAlpha(alpha: Int) {
        bitmapPaint.alpha = alpha
    }

    override fun setColorFilter(colorFilter: ColorFilter?) {
        bitmapPaint.colorFilter = colorFilter
    }

    @Deprecated("Deprecated in Java")
    override fun getOpacity(): Int = PixelFormat.OPAQUE

    private fun ensureBitmap(width: Int, height: Int): Bitmap {
        val existing = cachedBitmap
        if (existing != null && !existing.isRecycled && cachedWidth == width && cachedHeight == height) {
            return existing
        }
        existing?.let { if (!it.isRecycled) it.recycle() }
        val created = renderSceneBitmap(width, height)
        cachedBitmap = created
        cachedWidth = width
        cachedHeight = height
        return created
    }

    private fun skyPalette(): IntArray {
        val light = SKY_PALETTES.getValue(skyTime)
        val tint = LANDSCAPES.getValue(season).tint
        val original = season == MobileHorizonSeasonDto.SUMMER && skyTime == MobileHorizonSkyTimeDto.SUNSET
        val night = skyTime == MobileHorizonSkyTimeDto.NIGHT
        return light.mapIndexed { i, color ->
            var blended = blend(color, tint, if (original) 0f else (i + 1) * if (night) 0.009f else 0.042f)
            if (skyTime !in DAY_TIMES && i == 2) blended = blend(blended, 0xFF191035.toInt(), 0.24f)
            blended
        }.toIntArray()
    }

    private fun hillPalette(): IntArray {
        val light = HILL_PALETTES.getValue(skyTime)
        val land = LANDSCAPES.getValue(season).hills
        val original = season == MobileHorizonSeasonDto.SUMMER && skyTime == MobileHorizonSkyTimeDto.SUNSET
        val weight = when { original -> 0f; skyTime == MobileHorizonSkyTimeDto.NIGHT -> 0.24f; skyTime in DAY_TIMES -> 0.75f; skyTime == MobileHorizonSkyTimeDto.DUSK -> 0.35f; else -> 0.5f }
        return light.indices.map { blend(light[it], land[it], weight) }.toIntArray()
    }

    private fun blend(a: Int, b: Int, amount: Float): Int {
        fun channel(shift: Int) = (((a ushr shift) and 255) + ((((b ushr shift) and 255) - ((a ushr shift) and 255)) * amount).roundToInt()).coerceIn(0, 255)
        return Color.argb(255, channel(16), channel(8), channel(0))
    }

    private fun drawSeasonParticles(
        canvas: Canvas, width: Int, height: Int,
        px: (Float) -> Float, py: (Float) -> Float, pr: (Float) -> Float, paint: Paint,
    ) {
        if (season == MobileHorizonSeasonDto.SUMMER && skyTime !in setOf(MobileHorizonSkyTimeDto.DUSK, MobileHorizonSkyTimeDto.NIGHT)) return
        var seed = INITIAL_SEED + season.ordinal * 37L + skyTime.ordinal * 13L
        fun next(): Float { seed = (seed * PRNG_MULTIPLIER) % PRNG_MODULUS; return seed.toFloat() / PRNG_MODULUS }
        val count = if (season == MobileHorizonSeasonDto.WINTER) 34 else 18
        val color = when (season) {
            MobileHorizonSeasonDto.SPRING -> 0xBFFFC2D7.toInt()
            MobileHorizonSeasonDto.SUMMER -> FIREFLY_CORE_COLOR
            MobileHorizonSeasonDto.AUTUMN -> 0xCCF2A774.toInt()
            MobileHorizonSeasonDto.WINTER -> 0xD8EAF7FF.toInt()
        }
        paint.color = color
        for (i in 0 until count) {
            val x = next() * width
            val y = next() * height * 0.76f
            val radius = pr(if (season == MobileHorizonSeasonDto.WINTER) 1.4f else 1.8f).coerceAtLeast(1f)
            if (season == MobileHorizonSeasonDto.SPRING || season == MobileHorizonSeasonDto.AUTUMN) {
                canvas.save()
                canvas.rotate(next() * 90f, x, y)
                canvas.drawOval(x - radius, y - radius * 0.45f, x + radius, y + radius * 0.45f, paint)
                canvas.restore()
            } else canvas.drawCircle(x, y, radius, paint)
        }
        if (season == MobileHorizonSeasonDto.WINTER && skyTime in setOf(MobileHorizonSkyTimeDto.DAWN, MobileHorizonSkyTimeDto.DUSK, MobileHorizonSkyTimeDto.NIGHT)) {
            paint.shader = RadialGradient(width * 0.58f, height * 0.23f, width * 0.48f, intArrayOf(0x2D70E8C8, 0x0070E8C8), null, Shader.TileMode.CLAMP)
            canvas.drawRect(0f, 0f, width.toFloat(), height * 0.55f, paint)
            paint.shader = null
        }
    }

    private fun drawFootpadRidges(canvas: Canvas, width: Int, height: Int) {
        val projection = footpadRidge ?: return
        if (projection.mode == MobileHorizonFootpadRidgeModeDto.HIDDEN) return
        val sx = width / REF_W
        val sy = height / REF_H
        val px: (Float) -> Float = { it * sx }
        val py: (Float) -> Float = { it * sy }
        val leftPath = Path().apply { moveTo(px(0f), py(382f)); quadTo(px(32f), py(390f), px(65f), py(414f)); cubicTo(px(98f), py(438f), px(134f), py(441f), px(183f), py(464f)) }
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.ROUND; strokeJoin = Paint.Join.ROUND }
        val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFF151220.toInt() }
        val ridgeMeasure = PathMeasure(leftPath, false)
        val length = ridgeMeasure.length
        val unavailable = projection.mode == MobileHorizonFootpadRidgeModeDto.UNAVAILABLE
        fun side(index: Int, amountPermille: UShort, active: Boolean) {
            canvas.save()
            if (index == 1) canvas.scale(-1f, 1f, width / 2f, 0f)
            val bank = Path(leftPath).apply { lineTo(px(184f), py(471f)); lineTo(px(-4f), py(471f)); close() }
            canvas.drawPath(bank, fill)
            paint.color = 0xFF71667A.toInt(); paint.strokeWidth = 1.5f * minOf(sx, sy)
            paint.pathEffect = if (unavailable) DashPathEffect(floatArrayOf(4f * sx, 6f * sx), 0f) else null
            canvas.drawPath(leftPath, paint); paint.pathEffect = null
            if (projection.mode == MobileHorizonFootpadRidgeModeDto.ANALOG) {
                val amount = (amountPermille.toFloat() / 3300f).coerceIn(0f, 1f)
                if (amount > 0f) {
                    val segment = Path(); ridgeMeasure.getSegment(0f, length * amount, segment, true)
                    val colors = intArrayOf(0xFFEF603E.toInt(), LANDSCAPES.getValue(season).accent, 0xFFFFF5CC.toInt())
                    paint.shader = LinearGradient(0f, 0f, px(183f), 0f, colors, floatArrayOf(0f, .6f, 1f), Shader.TileMode.CLAMP)
                    paint.strokeWidth = (12f + 18f * amount) * minOf(sx, sy); paint.alpha = (255 * (.2f + .55f * amount)).roundToInt(); paint.maskFilter = BlurMaskFilter(5f * minOf(sx, sy), BlurMaskFilter.Blur.NORMAL)
                    canvas.drawPath(segment, paint); paint.maskFilter = null; paint.alpha = 255
                    paint.strokeWidth = (3f + 8f * amount) * minOf(sx, sy); canvas.drawPath(segment, paint)
                    paint.shader = null
                    for (ripple in 0..2) { canvas.save(); canvas.translate(0f, (10f + ripple * 7f) * sy); paint.strokeWidth = 2f * minOf(sx, sy); paint.alpha = (200f * amount / (ripple + 1)).roundToInt(); canvas.drawPath(segment, paint); canvas.restore() }
                    paint.alpha = 255
                }
            }
            val x = if (index == 0) px(35f) else px(355f); val y = py(436f); val radius = 16f * minOf(sx, sy)
            paint.style = Paint.Style.FILL; paint.color = if (active) 0xFFFFF6EC.toInt() else 0xFF181622.toInt(); canvas.drawCircle(x, y, radius, paint)
            if (!active || unavailable) { paint.style = Paint.Style.STROKE; paint.color = if (unavailable) 0xFFC4BCCF.toInt() else 0xFFC4BCCF.toInt(); paint.strokeWidth = 2f * minOf(sx, sy); if (unavailable) paint.pathEffect = DashPathEffect(floatArrayOf(3f * sx, 4f * sx), 0f); canvas.drawCircle(x, y, radius, paint); paint.pathEffect = null }
            paint.style = Paint.Style.FILL; paint.shader = null; paint.color = if (active) 0xFF211522.toInt() else 0xFFFFF6EC.toInt(); paint.textAlign = Paint.Align.CENTER; paint.textSize = 17f * minOf(sx, sy); paint.typeface = Typeface.create("sans-serif-black", Typeface.NORMAL); canvas.drawText(if (unavailable) "?" else if (index == 0) "L" else "R", x, y + 6f * sy, paint)
            canvas.restore()
        }
        side(0, projection.leftGlowPermille, projection.leftContact)
        side(1, projection.rightGlowPermille, projection.rightContact)
        val badgePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL; textAlign = Paint.Align.CENTER; textSize = 12f * minOf(sx, sy) }
        val labels = when (projection.contactSummary) {
            MobileHorizonFootpadContactSummaryDto.BOTH_ACTIVE -> "Both active"
            MobileHorizonFootpadContactSummaryDto.LEFT_ONLY -> "Left only"
            MobileHorizonFootpadContactSummaryDto.RIGHT_ONLY -> "Right only"
            MobileHorizonFootpadContactSummaryDto.NO_CONTACT -> "No contact"
            MobileHorizonFootpadContactSummaryDto.UNAVAILABLE -> "Pads unavailable"
        }
        val cx = width * 0.5f
        badgePaint.color = 0xDD121019.toInt()
        val baseline = py(432f)
        badgePaint.textSize = 16f * minOf(sx, sy)
        badgePaint.style = Paint.Style.STROKE
        badgePaint.strokeWidth = 5f * minOf(sx, sy)
        badgePaint.color = 0xFF151220.toInt()
        canvas.drawText(labels, cx, baseline, badgePaint)
        badgePaint.style = Paint.Style.FILL
        badgePaint.color = HorizonTokens.INK
        canvas.drawText(labels, cx, baseline, badgePaint)
    }

    /** Small moving accents layered over the cached landscape so animation never rebuilds its bitmap. */
    private fun drawAnimatedHorizonDetails(canvas: Canvas, width: Int, height: Int) {
        if (phaseSeconds <= 0f || width <= 0 || height <= 0) return
        val sx = width / REF_W
        val sy = height / REF_H
        val scale = minOf(sx, sy)
        val phase = phaseSeconds
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        fun x(value: Float) = value * sx
        fun y(value: Float) = value * sy
        fun wrap(value: Float, size: Float): Float = ((value % size) + size) % size

        if (season == MobileHorizonSeasonDto.SUMMER) {
            // Eighteen fireflies share the reference valley, with distinct drift and flicker cycles.
            repeat(FIREFLY_COUNT) { i ->
                val seed = (i * 73 + 19) % 421
                val baseX = seed - 35f
                val baseY = 365f + ((i * 47 + 13) % 84)
                val t = phase + i * 0.73f
                val fx = x(wrap(baseX + sin(t * 0.42f + i) * 12f, 455f) - 35f)
                val fy = y(baseY + sin(t * 0.7f + i * 1.9f) * 5f)
                val pulse = (0.28f + 0.72f * (0.5f + 0.5f * sin(t * (1.1f + i % 4 * 0.17f)))).coerceIn(0f, 1f)
                paint.color = cockpitColorWithAlpha(FIREFLY_GLOW_COLOR, pulse * 0.8f)
                paint.maskFilter = BlurMaskFilter((3.8f + 2f * pulse) * scale, BlurMaskFilter.Blur.NORMAL)
                canvas.drawCircle(fx, fy, (2f + pulse * 2f) * scale, paint)
                paint.maskFilter = null
                paint.color = cockpitColorWithAlpha(FIREFLY_CORE_COLOR, pulse)
                canvas.drawCircle(fx, fy, (0.65f + pulse * 0.45f) * scale, paint)
            }
        } else {
            val count = if (season == MobileHorizonSeasonDto.WINTER) 56 else 23
            repeat(count) { i ->
                val seed = (i * 67 + 29) % 421
                val baseX = seed - 35f
                val startY = when (season) {
                    MobileHorizonSeasonDto.WINTER -> 276f + ((i * 17) % 40)
                    else -> 300f + ((i * 11) % 17)
                }
                val fall = phase * (if (season == MobileHorizonSeasonDto.WINTER) 12f else 7f) + i * 19f
                val px = x(wrap(baseX + sin(phase * 0.8f + i) * 13f + 35f, 420f) - 35f)
                val py = y(wrap(startY + fall, 150f) + 275f)
                paint.color = when (season) {
                    MobileHorizonSeasonDto.SPRING -> 0xCCFFCEE6.toInt()
                    MobileHorizonSeasonDto.AUTUMN -> 0xCCF2A774.toInt()
                    else -> 0xD8F6FCFF.toInt()
                }
                val radius = (if (season == MobileHorizonSeasonDto.WINTER) 1f else 2f) * scale
                if (season == MobileHorizonSeasonDto.WINTER) canvas.drawCircle(px, py, radius, paint)
                else {
                    canvas.save()
                    canvas.rotate((i * 31f + phase * 28f) % 360f, px, py)
                    canvas.drawOval(px - radius * 2, py - radius, px + radius * 2, py + radius, paint)
                    canvas.restore()
                }
            }
        }

        // Twinkle overlay across all night scenes and a slow drift for the fine cloud streaks.
        if (skyTime == MobileHorizonSkyTimeDto.NIGHT || skyTime == MobileHorizonSkyTimeDto.DUSK) {
            repeat(24) { i ->
                val twinkle = (0.15f + 0.7f * (0.5f + 0.5f * sin(phase * 1.7f + i * 2.13f))).coerceIn(0f, 1f)
                paint.color = cockpitColorWithAlpha(Color.WHITE, twinkle)
                canvas.drawCircle(x(((i * 83 + 11) % 392).toFloat()), y(((i * 37 + 17) % 220).toFloat()), (0.5f + twinkle) * scale, paint)
            }
        }
        paint.color = cockpitColorWithAlpha(CLOUD_STREAK_COLOR, 0.32f)
        repeat(CLOUD_COUNT) { i ->
            val cx = wrap((i * 41f + phase * 2.4f) % 420f, 420f) - 20f
            val cy = 236f + (i * 29 % 81)
            val rect = RectF(x(cx), y(cy), x(cx + 32f + (i * 17 % 98)), y(cy + 1.2f))
            canvas.drawRoundRect(rect, scale, scale, paint)
        }
        if (skyTime in DAY_TIMES) {
            paint.color = cockpitColorWithAlpha(0xFFFFFEFA.toInt(), 0.16f)
            repeat(6) { i ->
                val cx = wrap(-93f + i * 81f + phase * 1.8f, 486f) - 93f
                val cy = 225f + (i * 13 % 46)
                canvas.drawOval(x(cx), y(cy - 4f), x(cx + 62f), y(cy + 2f), paint)
            }
        }

        // Traveler pulse glides along the same S-curve used by the static trail.
        val trail = Path().apply {
            moveTo(x(248f), y(347f))
            cubicTo(x(192f), y(357f), x(323f), y(357f), x(206f), y(367f))
            cubicTo(x(89f), y(377f), x(85f), y(384f), x(164f), y(390f))
            cubicTo(x(243f), y(396f), x(310f), y(408f), x(81f), y(446f))
        }
        val measure = PathMeasure(trail, false)
        val distance = (phase % 7f) / 7f * measure.length
        val traveler = Path()
        measure.getSegment((distance - 16f * scale).coerceAtLeast(0f), distance, traveler, true)
        paint.style = Paint.Style.STROKE
        paint.strokeCap = Paint.Cap.ROUND
        paint.color = cockpitColorWithAlpha(sceneAccent(), 0.8f)
        paint.strokeWidth = 3.5f * scale
        paint.maskFilter = BlurMaskFilter(3f * scale, BlurMaskFilter.Blur.NORMAL)
        canvas.drawPath(traveler, paint)
        paint.maskFilter = null
        paint.style = Paint.Style.FILL
        val pos = FloatArray(2)
        measure.getPosTan(distance, pos, null)
        paint.color = sceneInk()
        canvas.drawCircle(pos[0], pos[1], 2.5f * scale, paint)
    }

    private fun renderSceneBitmap(width: Int, height: Int): Bitmap {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.drawColor(HorizonTokens.CANVAS)

        val sx = width / REF_W
        val naturalH = REF_H * sx
        val sy: Float
        val offsetY: Float
        if (height >= naturalH) {
            sy = sx
            offsetY = height - naturalH
        } else {
            sy = height / REF_H
            offsetY = 0f
        }
        val circleScale = minOf(sx, sy)

        fun px(x: Float): Float = x * sx
        fun py(y: Float): Float = offsetY + y * sy
        fun pr(r: Float): Float = r * circleScale

        var seed = INITIAL_SEED
        fun nextRand(): Double {
            seed = (seed * PRNG_MULTIPLIER) % PRNG_MODULUS
            return seed.toDouble() / PRNG_MODULUS.toDouble()
        }

        val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }

        // 1. Sky gradient from top edge to horizon floor.
        val skyBottom = py(358f).coerceAtLeast(1f)
        val skyColors = skyPalette()
        fillPaint.shader = LinearGradient(
            0f, 0f, 0f, skyBottom,
            skyColors, SKY_STOPS,
            Shader.TileMode.CLAMP,
        )
        canvas.drawRect(0f, 0f, width.toFloat(), skyBottom, fillPaint)
        fillPaint.shader = null

        drawSeasonParticles(canvas, width, height, { px(it) }, { py(it) }, { pr(it) }, fillPaint)

        // 2. Sun halo behind stars/sun/ridges.
        val celestial = CELESTIAL.getValue(skyTime)
        val original = season == MobileHorizonSeasonDto.SUMMER && skyTime == MobileHorizonSkyTimeDto.SUNSET
        val night = skyTime == MobileHorizonSkyTimeDto.NIGHT
        val day = skyTime in DAY_TIMES
        val haloCx = px(celestial[0])
        val haloCy = py(celestial[1] + if (original) 11f else 0f)
        val haloRadius = pr(if (original) 176f else celestial[2] * 3.1f).coerceAtLeast(1f)
        fillPaint.shader = RadialGradient(
            haloCx, haloCy, haloRadius,
            intArrayOf(if (night || skyTime in MOON_TIMES) 0x6E98C9FF else if (day) 0xDEFFFFED.toInt() else 0xDEFFE997.toInt(), 0x0089A9FF),
            floatArrayOf(0f, 1f),
            Shader.TileMode.CLAMP,
        )
        canvas.drawCircle(haloCx, haloCy, haloRadius, fillPaint)
        fillPaint.shader = null

        // Deterministic stars use the exact count and upper-sky extent for each time.
        val starSkyHeight = offsetY + (if (night) 310f else 225f) * sy
        val starCount = SKY_STARS.getValue(skyTime)
        for (i in 0 until starCount) {
            val x = px((nextRand() * REF_W).toFloat())
            val y = (nextRand() * starSkyHeight).toFloat()
            val radius = pr((0.35 + nextRand() * if (night) 1.0 else 0.66).toFloat()).coerceAtLeast(0.6f)
            val opacity = (0.1 + nextRand() * if (night) 0.84 else 0.5).toFloat()
            fillPaint.color = cockpitColorWithAlpha(Color.WHITE, opacity)
            canvas.drawCircle(x, y, radius, fillPaint)
        }

        // Exact celestial location from the selected sky time.
        val body = CELESTIAL.getValue(skyTime)
        val sunCx = px(body[0])
        val sunCy = py(body[1])
        val sunR = pr(body[2]).coerceAtLeast(1f)
        fillPaint.shader = LinearGradient(
            sunCx, sunCy - sunR, sunCx, sunCy + sunR,
            if (night) MOON_COLORS else if (day) DAY_SUN_COLORS else SUN_COLORS,
            if (night) floatArrayOf(0f, 0.5f, 1f) else if (day) floatArrayOf(0f, 1f) else SUN_STOPS,
            Shader.TileMode.CLAMP,
        )
        if (skyTime in MOON_TIMES) {
            canvas.drawCircle(sunCx, sunCy, sunR, fillPaint.apply { color = 0xFFFFF7DF.toInt(); shader = null })
        } else canvas.drawCircle(sunCx, sunCy, sunR, fillPaint)

        if (day) {
            fillPaint.color = cockpitColorWithAlpha(0xFFFFFEFA.toInt(), .77f)
            val cloud = RectF()
            for (i in 0 until 6) {
                val shift = when (skyTime) { MobileHorizonSkyTimeDto.MORNING -> 65f; MobileHorizonSkyTimeDto.AFTERNOON -> -80f; else -> 0f }
                val x = -93f + i * 81f + shift
                val y = 235f + nextRand().toFloat() * 55f
                val scale = .46f + nextRand().toFloat() * .76f
                cloud.set(px(x), py(y - 10f * scale), px(x + 144f * scale), py(y + 2f * scale))
                canvas.drawOval(cloud, fillPaint)
                canvas.drawCircle(px(x + 58f * scale), py(y - 9f * scale), pr(17f * scale), fillPaint)
                canvas.drawCircle(px(x + 84f * scale), py(y - 13f * scale), pr(15f * scale), fillPaint)
            }
            strokePaint.color = 0xFF29415A.toInt()
            strokePaint.strokeWidth = pr(1.4f)
            for (i in 0 until 5) {
                val x = if (skyTime == MobileHorizonSkyTimeDto.MORNING) 256f else 91f
                val y = 245f + abs(2 - i) * 5f + nextRand().toFloat() * 5f
                val bird = Path().apply { moveTo(px(x + i * 13f - 7f), py(y - 2f)); quadTo(px(x + i * 13f - 2f), py(y - 3f), px(x + i * 13f), py(y + 2f)); quadTo(px(x + i * 13f + 3f), py(y - 3f), px(x + i * 13f + 8f), py(y - 2f)) }
                canvas.drawPath(bird, strokePaint)
            }
        }
        if (night && season == MobileHorizonSeasonDto.WINTER) {
            fillPaint.shader = LinearGradient(0f, py(70f), 0f, py(220f), intArrayOf(0x0063FFEE, 0x5858FFD9, 0xB2FFE393.toInt()), null, Shader.TileMode.CLAMP)
            val auroraA = Path().apply { moveTo(px(-15f),py(75f)); quadTo(px(70f),py(52f),px(146f),py(115f)); cubicTo(px(230f),py(184f),px(310f),py(65f),px(404f),py(38f)); lineTo(px(402f),py(156f)); cubicTo(px(310f),py(172f),px(267f),py(218f),px(194f),py(205f)); quadTo(px(98f),py(98f),px(-15f),py(164f)); close() }
            canvas.drawPath(auroraA, fillPaint)
            val auroraB = Path().apply { moveTo(px(-10f),py(114f)); cubicTo(px(119f),py(50f),px(141f),py(255f),px(400f),py(126f)); lineTo(px(400f),py(194f)); quadTo(px(279f),py(267f),px(154f),py(208f)); lineTo(px(-10f),py(213f)); close() }
            fillPaint.alpha = 180; canvas.drawPath(auroraB, fillPaint); fillPaint.alpha = 255; fillPaint.shader = null
        }
        fillPaint.shader = null

        // 5. 13 faint #fff1be cloud streaks.
        fillPaint.color = CLOUD_STREAK_COLOR
        val cloudRadius = pr(1f).coerceAtLeast(0.5f)
        val rect = RectF()
        for (i in 0 until if (day || night) 0 else CLOUD_COUNT) {
            val cx = (nextRand() * 350.0).toFloat()
            val cy = (236.0 + nextRand() * 81.0).toFloat()
            val cw = (32.0 + nextRand() * 98.0).toFloat()
            val ch = (0.45 + nextRand() * 1.4).toFloat()
            rect.set(px(cx), py(cy), px(cx + cw), py(cy + ch))
            canvas.drawRoundRect(rect, cloudRadius, cloudRadius, fillPaint)
        }

        // 6. Five deterministic mountain ridges occluding the lower sun.
        val ridgePath = Path()
        val hills = hillPalette()
        for ((index, layer) in RIDGE_LAYERS.withIndex()) {
            ridgePath.reset()
            ridgePath.moveTo(px(-2f), py(REF_H))
            val pts = layer.points
            for (j in 1 until pts.size) {
                val (x, y) = pts[j - 1]
                val (b, h) = pts[j]
                var u = x
                while (u < b) {
                    val v = y + ((h - y) * (u - x)) / (b - x) +
                        layer.rough * (sin(u / 6.0) + 0.45 * sin(u / 2.0) + nextRand() * 1.4).toFloat()
                    ridgePath.lineTo(px(u), py(v))
                    u += 1.5f
                }
            }
            ridgePath.lineTo(px(392f), py(405f))
            ridgePath.lineTo(px(392f), py(REF_H))
            ridgePath.close()

            fillPaint.color = hills[index]
            val endColor = if (index == RIDGE_LAYERS.lastIndex) HorizonTokens.CANVAS else null
            if (endColor != null) {
                fillPaint.shader = LinearGradient(
                    0f, py(337f), 0f, py(REF_H),
                    hills[index], endColor,
                    Shader.TileMode.CLAMP,
                )
            } else {
                fillPaint.shader = null
                fillPaint.color = hills[index]
            }
            canvas.drawPath(ridgePath, fillPaint)
            if (index == 0 && season == MobileHorizonSeasonDto.WINTER) {
                val peak = Path().apply { moveTo(px(-8f), py(325f)); lineTo(px(89f), py(245f)); lineTo(px(125f), py(283f)); lineTo(px(145f), py(268f)); lineTo(px(208f), py(333f)); lineTo(px(300f), py(272f)); lineTo(px(321f), py(290f)); lineTo(px(361f), py(244f)); lineTo(px(405f), py(292f)); lineTo(px(405f), py(360f)); lineTo(px(-8f), py(360f)); close() }
                fillPaint.color = hills[0]
                canvas.drawPath(peak, fillPaint)
                fillPaint.color = hills[1]
                val shade = Path().apply { moveTo(px(89f), py(245f)); lineTo(px(120f), py(326f)); lineTo(px(173f), py(329f)); lineTo(px(145f), py(268f)); close(); moveTo(px(300f), py(272f)); lineTo(px(334f), py(340f)); lineTo(px(389f), py(317f)); lineTo(px(361f), py(244f)); lineTo(px(321f), py(290f)); close() }
                canvas.drawPath(shade, fillPaint)
                fillPaint.color = if (night) 0xFF90B2DA.toInt() else 0xFFF4F8FF.toInt()
                val snow = Path().apply { moveTo(px(42f), py(284f)); lineTo(px(89f), py(245f)); lineTo(px(125f), py(283f)); lineTo(px(100f), py(271f)); lineTo(px(106f), py(284f)); lineTo(px(82f), py(260f)); lineTo(px(78f), py(279f)); lineTo(px(73f), py(270f)); close(); moveTo(px(321f), py(290f)); lineTo(px(361f), py(244f)); lineTo(px(392f), py(278f)); lineTo(px(365f), py(259f)); lineTo(px(358f), py(278f)); lineTo(px(354f), py(264f)); close() }
                canvas.drawPath(snow, fillPaint)
            }
        }
        fillPaint.shader = null

        if (!original) drawSeasonalFlora(canvas, season, hills, skyTime == MobileHorizonSkyTimeDto.NIGHT, { px(it) }, { py(it) }, { pr(it) }, { nextRand() })

        // 7. 55 foreground valley dots (#ffc597).
        for (i in 0 until FOREGROUND_DOT_COUNT) {
            val dx = (nextRand() * REF_W).toFloat()
            val dy = 360f + (nextRand() * 15.0).toFloat() - abs(dx - 180f) * 0.095f
            val dr = pr((0.35 + nextRand() * 0.85).toFloat()).coerceAtLeast(0.55f)
            val opacity = (0.32 + nextRand() * 0.64).toFloat()
            fillPaint.color = cockpitColorWithAlpha(FOREGROUND_DOT_COLOR, opacity)
            canvas.drawCircle(px(dx), py(dy), dr, fillPaint)
        }

        // 7b. Deterministic fireflies belong to summer scenes only.
        if (season == MobileHorizonSeasonDto.SUMMER) {
            fillPaint.maskFilter = BlurMaskFilter(pr(1.6f).coerceAtLeast(0.8f), BlurMaskFilter.Blur.NORMAL)
            fillPaint.color = FIREFLY_GLOW_COLOR
            val glowR = pr(2.4f).coerceAtLeast(1.1f)
            val coreR = pr(0.95f).coerceAtLeast(0.6f)
            val fireflies = ArrayList<Pair<Float, Float>>(FIREFLY_COUNT)
            for (i in 0 until FIREFLY_COUNT) {
                val fx = (nextRand() * 420.0 - 35.0).toFloat()
                val fy = (365.0 + nextRand() * 84.0).toFloat()
                val cx = px(fx)
                val cy = py(fy)
                fireflies.add(cx to cy)
                canvas.drawCircle(cx, cy, glowR, fillPaint)
            }
            fillPaint.maskFilter = null
            fillPaint.color = FIREFLY_CORE_COLOR
            for ((cx, cy) in fireflies) {
                canvas.drawCircle(cx, cy, coreR, fillPaint)
            }
        }

        // 8. Soft #ff805c glow under the S-shaped light trail.
        val glowPath = Path().apply {
            moveTo(px(248f), py(347f))
            cubicTo(px(192f), py(357f), px(323f), py(357f), px(206f), py(367f))
            cubicTo(px(89f), py(377f), px(85f), py(384f), px(164f), py(390f))
            cubicTo(px(243f), py(396f), px(310f), py(408f), px(81f), py(446f))
        }
        strokePaint.color = TRAIL_GLOW_COLOR
        strokePaint.strokeWidth = pr(6f).coerceAtLeast(1.5f)
        strokePaint.maskFilter = BlurMaskFilter(pr(5f).coerceAtLeast(1f), BlurMaskFilter.Blur.NORMAL)
        canvas.drawPath(glowPath, strokePaint)
        strokePaint.maskFilter = null

        // 9. Tapered filled S-shaped trail (#fff1bf -> #ffad79 -> #f76a58).
        val trailPath = Path().apply {
            moveTo(px(248f), py(347f))
            cubicTo(px(192f), py(357f), px(323f), py(357f), px(206f), py(367f))
            cubicTo(px(89f), py(377f), px(85f), py(384f), px(164f), py(390f))
            cubicTo(px(243f), py(396f), px(310f), py(408f), px(94f), py(448f))
            lineTo(px(80f), py(451f))
            cubicTo(px(310f), py(410f), px(215f), py(398f), px(158f), py(393f))
            cubicTo(px(101f), py(388f), px(86f), py(376f), px(205f), py(366f))
            cubicTo(px(324f), py(356f), px(191f), py(357f), px(248f), py(347f))
            close()
        }
        val accent = LANDSCAPES.getValue(season).accent
        val trailColors = if (original) TRAIL_COLORS else intArrayOf(0xFFFFF6DC.toInt(), accent, blend(accent, Color.WHITE, .2f))
        fillPaint.shader = LinearGradient(
            0f, py(347f), 0f, py(451f),
            trailColors, TRAIL_STOPS,
            Shader.TileMode.CLAMP,
        )
        canvas.drawPath(trailPath, fillPaint)
        fillPaint.shader = null

        // 10. Glowing endpoint dot at (81/390, 448/470).
        val dotX = px(81f)
        val dotY = py(448f)
        fillPaint.color = cockpitColorWithAlpha(accent, .25f)
        canvas.drawCircle(dotX, dotY, pr(11f).coerceAtLeast(2f), fillPaint)
        fillPaint.color = sceneInk()
        canvas.drawCircle(dotX, dotY, pr(5f).coerceAtLeast(1f), fillPaint)

        // 11. Bottom fade into #121019 canvas floor.
        val fadeTop = py(456f)
        val fadeBottom = height.toFloat()
        if (fadeBottom > fadeTop) {
            fillPaint.shader = LinearGradient(
                0f, fadeTop, 0f, py(REF_H).coerceAtLeast(fadeTop + 1f),
                0x00121019, HorizonTokens.CANVAS,
                Shader.TileMode.CLAMP,
            )
            canvas.drawRect(0f, fadeTop, width.toFloat(), fadeBottom, fillPaint)
            fillPaint.shader = null
        }

        return bitmap
    }

    private fun drawSeasonalFlora(
        canvas: Canvas,
        season: MobileHorizonSeasonDto,
        hills: IntArray,
        night: Boolean,
        px: (Float) -> Float,
        py: (Float) -> Float,
        pr: (Float) -> Float,
        random: () -> Double,
    ) {
        val branchColors = when (season) {
            MobileHorizonSeasonDto.SPRING -> intArrayOf(0xFFFFDFEB.toInt(), 0xFFF9A5C1.toInt(), 0xFFC45E88.toInt(), 0xFF963E69.toInt())
            else -> intArrayOf(0xFFFFD876.toInt(), 0xFFFF972A.toInt(), 0xFFE84919.toInt(), 0xFFA32217.toInt())
        }
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        if (season == MobileHorizonSeasonDto.SPRING || season == MobileHorizonSeasonDto.AUTUMN) {
            for (side in 0..1) {
                canvas.save(); if (side == 1) canvas.scale(-1f, 1f, REF_W / 2f, 0f)
                val branch = Path().apply { moveTo(px(-8f),py(453f)); quadTo(px(23f),py(390f),px(10f),py(362f)); lineTo(px(-5f),py(350f)); lineTo(px(-5f),py(340f)); lineTo(px(13f),py(357f)); quadTo(px(15f),py(336f),px(34f),py(312f)); lineTo(px(23f),py(342f)); quadTo(px(65f),py(337f),px(93f),py(310f)); quadTo(px(76f),py(335f),px(47f),py(343f)); lineTo(px(84f),py(347f)); lineTo(px(39f),py(347f)); quadTo(px(10f),py(364f),px(45f),py(370f)); lineTo(px(80f),py(359f)); lineTo(px(45f),py(375f)); lineTo(px(26f),py(374f)); lineTo(px(15f),py(446f)); close() }
                paint.color = 0xFF21162A.toInt(); canvas.drawPath(branch, paint)
                for (i in 0 until 250) {
                    val x = px((random() * 100).toFloat()); val y = py((304 + random() * 70).toFloat())
                    val color = branchColors[(random() * branchColors.size).toInt().coerceIn(0, branchColors.lastIndex)]
                    paint.color = blend(color, hills[4], if (night) .53f else .06f)
                    canvas.drawCircle(x, y, pr((3.4 + random() * 4.0).toFloat()), paint)
                }
                canvas.restore()
            }
        } else {
            val pine = Path().apply { moveTo(0f, -104f); lineTo(-8f,-82f); lineTo(-4f,-83f); lineTo(-14f,-64f); lineTo(-8f,-66f); lineTo(-19f,-48f); lineTo(-11f,-50f); lineTo(-24f,-31f); lineTo(-14f,-34f); lineTo(-29f,-10f); lineTo(-3f,-15f); lineTo(-2f,0f); lineTo(2f,0f); lineTo(3f,-15f); lineTo(29f,-10f); lineTo(14f,-34f); lineTo(24f,-31f); lineTo(11f,-50f); lineTo(19f,-48f); lineTo(8f,-66f); lineTo(14f,-64f); lineTo(4f,-83f); lineTo(8f,-82f); close() }
            for (side in 0..1) {
                canvas.save(); if (side == 1) canvas.scale(-1f, 1f, REF_W / 2f, 0f)
                fun tree(x: Float, y: Float, scale: Float, color: Int) { canvas.save(); canvas.translate(px(x),py(y)); canvas.scale(scale * px(1f), scale * py(1f)); paint.color = color; canvas.drawPath(pine,paint); if (season == MobileHorizonSeasonDto.WINTER) { paint.color = if (night) 0xFF759BBB.toInt() else 0xFFD9EFFF.toInt(); val cap = Path().apply { moveTo(0f,-104f); lineTo(-8f,-82f); lineTo(-2f,-87f); lineTo(2f,-84f); lineTo(3f,-89f); close(); moveTo(-5f,-80f); lineTo(-14f,-64f); lineTo(-3f,-70f); lineTo(2f,-67f); lineTo(4f,-72f); lineTo(14f,-64f); close() }; canvas.drawPath(cap,paint) }; canvas.restore() }
                for (i in 0..11) tree(i * 8f, 377f + random().toFloat() * 15f, .15f + random().toFloat() * .35f, hills[3])
                tree(49f,404f,.68f,hills[4]); tree(11f,426f,if(side == 0)1.04f else 1.24f,0xFF111B28.toInt()); tree(73f,399f,.39f,0xFF121625.toInt())
                canvas.restore()
            }
        }
    }

    private data class RidgePoint(val x: Float, val y: Float)

    private class RidgeLayer(
        val points: List<RidgePoint>,
        val topColor: Int,
        val bottomColor: Int?,
        val rough: Float,
    )

    private companion object {
        const val REF_W = 390f
        const val REF_H = 470f
        const val INITIAL_SEED = 177L
        const val PRNG_MULTIPLIER = 16807L
        const val PRNG_MODULUS = 2147483647L
        const val STAR_COUNT = 61
        const val CLOUD_COUNT = 13
        const val FOREGROUND_DOT_COUNT = 55
        const val FIREFLY_COUNT = 18

        val DAY_INK = 0xFF102238.toInt()
        val DAY_TIMES = setOf(MobileHorizonSkyTimeDto.MORNING, MobileHorizonSkyTimeDto.NOON, MobileHorizonSkyTimeDto.AFTERNOON)
        val MOON_TIMES = setOf(MobileHorizonSkyTimeDto.DAWN, MobileHorizonSkyTimeDto.DUSK)
        data class Land(val accent: Int, val tint: Int, val hills: IntArray)
        fun accentFor(s: MobileHorizonSeasonDto) = LANDSCAPES.getValue(s).accent
        val LANDSCAPES = mapOf(
            MobileHorizonSeasonDto.SPRING to Land(0xFFFFADCA.toInt(), 0xFFFFAFCE.toInt(), intArrayOf(0xFFECC3D5.toInt(), 0xFF92657C.toInt(), 0xFF624052.toInt(), 0xFF3B2B46.toInt(), 0xFF26182E.toInt())),
            MobileHorizonSeasonDto.SUMMER to Land(0xFFFFAD83.toInt(), 0xFFFFDC89.toInt(), intArrayOf(0xFF95CEBF.toInt(), 0xFF429E8B.toInt(), 0xFF1D736C.toInt(), 0xFF115253.toInt(), 0xFF122E38.toInt())),
            MobileHorizonSeasonDto.AUTUMN to Land(0xFFFFC066.toInt(), 0xFFFFB95D.toInt(), intArrayOf(0xFFFFB946.toInt(), 0xFFD67022.toInt(), 0xFF993916.toInt(), 0xFF622021.toInt(), 0xFF301A27.toInt())),
            MobileHorizonSeasonDto.WINTER to Land(0xFFA4E4FF.toInt(), 0xFF8BDDFF.toInt(), intArrayOf(0xFFD0EBFF.toInt(), 0xFF90B7DE.toInt(), 0xFF537EAF.toInt(), 0xFF2B507E.toInt(), 0xFF172C51.toInt())),
        )
        val CELESTIAL = mapOf(
            MobileHorizonSkyTimeDto.DAWN to floatArrayOf(82f, 228f, 17f), MobileHorizonSkyTimeDto.SUNRISE to floatArrayOf(113f, 301f, 49f),
            MobileHorizonSkyTimeDto.MORNING to floatArrayOf(61f, 231f, 32f), MobileHorizonSkyTimeDto.NOON to floatArrayOf(211f, 58f, 20f),
            MobileHorizonSkyTimeDto.AFTERNOON to floatArrayOf(327f, 232f, 37f), MobileHorizonSkyTimeDto.SUNSET to floatArrayOf(270f, 303f, 57f),
            MobileHorizonSkyTimeDto.DUSK to floatArrayOf(314f, 227f, 21f), MobileHorizonSkyTimeDto.NIGHT to floatArrayOf(286f, 242f, 32f),
        )
        val SKY_STARS = mapOf(
            MobileHorizonSkyTimeDto.DAWN to 84, MobileHorizonSkyTimeDto.SUNRISE to 18,
            MobileHorizonSkyTimeDto.MORNING to 0, MobileHorizonSkyTimeDto.NOON to 0,
            MobileHorizonSkyTimeDto.AFTERNOON to 0, MobileHorizonSkyTimeDto.SUNSET to 61,
            MobileHorizonSkyTimeDto.DUSK to 112, MobileHorizonSkyTimeDto.NIGHT to 180,
        )
        val SKY_PALETTES = mapOf(
            MobileHorizonSkyTimeDto.DAWN to intArrayOf(0xFF0E193C.toInt(),0xFF253467.toInt(),0xFF665494.toInt(),0xFFE69CA7.toInt(),0xFFFFDFAB.toInt()),
            MobileHorizonSkyTimeDto.SUNRISE to intArrayOf(0xFF201936.toInt(),0xFF5C385B.toInt(),0xFFA0505F.toInt(),0xFFFFAC66.toInt(),0xFFFFF5AC.toInt()),
            MobileHorizonSkyTimeDto.MORNING to intArrayOf(0xFF79B9E4.toInt(),0xFFA9DEF1.toInt(),0xFFF7EADB.toInt(),0xFFFFF6D6.toInt(),0xFFFFF2CF.toInt()),
            MobileHorizonSkyTimeDto.NOON to intArrayOf(0xFF59B9F4.toInt(),0xFF7DD4F9.toInt(),0xFFA8E4F7.toInt(),0xFFCCF6FF.toInt(),0xFFE3F9FF.toInt()),
            MobileHorizonSkyTimeDto.AFTERNOON to intArrayOf(0xFF84BECC.toInt(),0xFFA5D0CE.toInt(),0xFFFFDFA6.toInt(),0xFFFFCD78.toInt(),0xFFFFAF5B.toInt()),
            MobileHorizonSkyTimeDto.SUNSET to intArrayOf(0xFF161326.toInt(),0xFF3C2E54.toInt(),0xFF9B5873.toInt(),0xFFFF966E.toInt(),0xFFFFCC82.toInt()),
            MobileHorizonSkyTimeDto.DUSK to intArrayOf(0xFF0A0B29.toInt(),0xFF262154.toInt(),0xFF54347F.toInt(),0xFFA2539C.toInt(),0xFFFF906C.toInt()),
            MobileHorizonSkyTimeDto.NIGHT to intArrayOf(0xFF030918.toInt(),0xFF07122C.toInt(),0xFF0D2050.toInt(),0xFF214576.toInt(),0xFF3D7399.toInt()),
        )
        val HILL_PALETTES = mapOf(
            MobileHorizonSkyTimeDto.DAWN to intArrayOf(0xFFB37798.toInt(),0xFF755782.toInt(),0xFF423D68.toInt(),0xFF282744.toInt(),0xFF1F1B36.toInt()),
            MobileHorizonSkyTimeDto.SUNRISE to intArrayOf(0xFFF09A62.toInt(),0xFFB55857.toInt(),0xFF773850.toInt(),0xFF4A2748.toInt(),0xFF2C1F35.toInt()),
            MobileHorizonSkyTimeDto.MORNING to intArrayOf(0xFFA2B9B9.toInt(),0xFF779B9C.toInt(),0xFF466E80.toInt(),0xFF2F485F.toInt(),0xFF1B293E.toInt()),
            MobileHorizonSkyTimeDto.NOON to intArrayOf(0xFF7BB3CF.toInt(),0xFF528FAE.toInt(),0xFF376387.toInt(),0xFF263F63.toInt(),0xFF142038.toInt()),
            MobileHorizonSkyTimeDto.AFTERNOON to intArrayOf(0xFFDB9E65.toInt(),0xFFA27059.toInt(),0xFF725055.toInt(),0xFF44364B.toInt(),0xFF251D34.toInt()),
            MobileHorizonSkyTimeDto.SUNSET to intArrayOf(0xFFDC7565.toInt(),0xFFA54F5E.toInt(),0xFF9B5873.toInt(),0xFF452A47.toInt(),0xFF261D34.toInt()),
            MobileHorizonSkyTimeDto.DUSK to intArrayOf(0xFF995897.toInt(),0xFF663D80.toInt(),0xFF392862.toInt(),0xFF211C42.toInt(),0xFF181630.toInt()),
            MobileHorizonSkyTimeDto.NIGHT to intArrayOf(0xFF34557E.toInt(),0xFF243862.toInt(),0xFF19254B.toInt(),0xFF121932.toInt(),0xFF101527.toInt()),
        )
        val DAY_SUN_COLORS = intArrayOf(0xFFFFFFFF.toInt(), 0xFFFFFDE5.toInt())
        val MOON_COLORS = intArrayOf(0xFFFFFFFF.toInt(), 0xFFD4EDFF.toInt(), 0xFFB5D6FF.toInt())

        val SKY_COLORS = intArrayOf(
            0xFF161326.toInt(),
            0xFF3C2E54.toInt(),
            0xFF7C4764.toInt(),
            0xFFFF966E.toInt(),
            0xFFFFCC82.toInt(),
        )
        val SKY_STOPS = floatArrayOf(0f, 0.25f, 0.61f, 0.82f, 1f)
        val SUN_COLORS = intArrayOf(
            0xFFFFFECD.toInt(),
            0xFFFFE5A1.toInt(),
            0xFFFFA36A.toInt(),
        )
        val SUN_STOPS = floatArrayOf(0f, 0.5f, 1f)
        val TRAIL_COLORS = intArrayOf(
            0xFFFFF1BF.toInt(),
            0xFFFFAD79.toInt(),
            0xFFF76A58.toInt(),
        )
        val TRAIL_STOPS = floatArrayOf(0f, 0.5f, 1f)

        const val HALO_CENTER_COLOR = 0xDEFFE997.toInt()
        const val HALO_EDGE_COLOR = 0x00FF9345
        const val CLOUD_STREAK_COLOR = 0x47FFF1BE
        const val FOREGROUND_DOT_COLOR = 0xFFFFC597.toInt()
        const val FIREFLY_GLOW_COLOR = 0x22FFE680
        const val FIREFLY_CORE_COLOR = 0xCCFFF0A6.toInt()
        const val TRAIL_GLOW_COLOR = 0xA6FF805C.toInt()
        const val ENDPOINT_HALO_COLOR = 0x40FA7753

        val RIDGE_LAYERS = listOf(
            RidgeLayer(
                points = listOf(
                    RidgePoint(0f, 297f), RidgePoint(26f, 284f), RidgePoint(64f, 305f),
                    RidgePoint(110f, 284f), RidgePoint(122f, 288f), RidgePoint(145f, 278f),
                    RidgePoint(173f, 296f), RidgePoint(189f, 292f), RidgePoint(225f, 314f),
                    RidgePoint(248f, 315f), RidgePoint(278f, 309f), RidgePoint(300f, 314f),
                    RidgePoint(344f, 289f), RidgePoint(364f, 297f), RidgePoint(390f, 285f),
                ),
                topColor = 0xFFDC7565.toInt(),
                bottomColor = null,
                rough = 1.3f,
            ),
            RidgeLayer(
                points = listOf(
                    RidgePoint(0f, 279f), RidgePoint(51f, 299f), RidgePoint(74f, 292f),
                    RidgePoint(117f, 314f), RidgePoint(145f, 307f), RidgePoint(192f, 326f),
                    RidgePoint(224f, 324f), RidgePoint(259f, 339f), RidgePoint(322f, 311f),
                    RidgePoint(339f, 313f), RidgePoint(390f, 297f),
                ),
                topColor = 0xFFA54F5E.toInt(),
                bottomColor = null,
                rough = 1.5f,
            ),
            RidgeLayer(
                points = listOf(
                    RidgePoint(0f, 308f), RidgePoint(29f, 314f), RidgePoint(55f, 311f),
                    RidgePoint(77f, 324f), RidgePoint(103f, 322f), RidgePoint(168f, 345f),
                    RidgePoint(212f, 343f), RidgePoint(257f, 352f), RidgePoint(309f, 326f),
                    RidgePoint(323f, 331f), RidgePoint(370f, 305f), RidgePoint(390f, 302f),
                ),
                topColor = 0xFF733B56.toInt(),
                bottomColor = null,
                rough = 1.8f,
            ),
            RidgeLayer(
                points = listOf(
                    RidgePoint(0f, 325f), RidgePoint(28f, 342f), RidgePoint(61f, 343f),
                    RidgePoint(106f, 362f), RidgePoint(145f, 355f), RidgePoint(173f, 363f),
                    RidgePoint(232f, 355f), RidgePoint(250f, 351f), RidgePoint(304f, 342f),
                    RidgePoint(332f, 349f), RidgePoint(390f, 322f),
                ),
                topColor = 0xFF452A47.toInt(),
                bottomColor = null,
                rough = 1.1f,
            ),
            RidgeLayer(
                points = listOf(
                    RidgePoint(0f, 346f), RidgePoint(26f, 356f), RidgePoint(73f, 363f),
                    RidgePoint(139f, 381f), RidgePoint(219f, 370f), RidgePoint(306f, 361f),
                    RidgePoint(390f, 337f),
                ),
                topColor = 0xFF261D34.toInt(),
                bottomColor = HorizonTokens.CANVAS,
                rough = 1.1f,
            ),
        )
    }
}

/** Canvas power instrument with a stable zero point and Rust-projected signed magnitude. */
internal class HorizonPowerFlowView(context: Context) : View(context) {
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL) }
    private val trackPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.ROUND }
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.ROUND }
    private var projection: MobileHorizonPowerFlowDto? = null
    private var summary = "Power"
    private var reading = "—"

    fun update(value: MobileHorizonPowerFlowDto?, text: String) {
        projection = value
        summary = when (value?.state) {
            MobileHorizonPowerFlowStateDto.DRAW -> "Power →"
            MobileHorizonPowerFlowStateDto.COASTING -> "Coasting"
            MobileHorizonPowerFlowStateDto.REGEN -> "← Regen"
            MobileHorizonPowerFlowStateDto.CHARGING -> "Charging"
            MobileHorizonPowerFlowStateDto.IDLE -> "Idle"
            MobileHorizonPowerFlowStateDto.UNAVAILABLE, null -> "Power"
        }
        reading = text
        contentDescription = "$summary, $reading"
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val cx = width / 2f
        val trackY = height * 0.77f
        textPaint.textAlign = Paint.Align.CENTER
        textPaint.textSize = 14f * resources.displayMetrics.scaledDensity
        textPaint.color = when (projection?.state) {
            MobileHorizonPowerFlowStateDto.DRAW -> 0xFFFFAC76.toInt()
            MobileHorizonPowerFlowStateDto.REGEN, MobileHorizonPowerFlowStateDto.CHARGING -> 0xFF69E7D0.toInt()
            else -> HorizonTokens.MUTED
        }
        canvas.drawText(summary, cx, height * 0.24f, textPaint)
        textPaint.textSize = 25f * resources.displayMetrics.scaledDensity
        textPaint.color = HorizonTokens.INK
        canvas.drawText(reading, cx, height * 0.56f, textPaint)
        trackPaint.color = HorizonTokens.TRACK
        trackPaint.strokeWidth = 7f * resources.displayMetrics.density
        canvas.drawLine(width * 0.08f, trackY, width * 0.92f, trackY, trackPaint)
        val p = projection
        val magnitude = (p?.normalizedMagnitudePermille?.toFloat()?.div(1000f) ?: 0f).coerceIn(0f, 1f)
        fillPaint.strokeWidth = trackPaint.strokeWidth
        when (p?.state) {
            MobileHorizonPowerFlowStateDto.DRAW -> { fillPaint.color = 0xFFFFAC76.toInt(); canvas.drawLine(cx, trackY, cx + (width * 0.42f * magnitude), trackY, fillPaint); drawFlowOrb(canvas, cx + width * 0.42f * magnitude, trackY, fillPaint.color) }
            MobileHorizonPowerFlowStateDto.REGEN -> { fillPaint.color = 0xFF69E7D0.toInt(); canvas.drawLine(cx, trackY, cx - (width * 0.42f * magnitude), trackY, fillPaint); drawFlowOrb(canvas, cx - width * 0.42f * magnitude, trackY, fillPaint.color) }
            else -> Unit
        }
        trackPaint.color = HorizonTokens.INK
        trackPaint.strokeWidth = 2f * resources.displayMetrics.density
        canvas.drawLine(cx, trackY - 9f, cx, trackY + 9f, trackPaint)
    }

    private fun drawFlowOrb(canvas: Canvas, x: Float, y: Float, color: Int) {
        val glow = Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = cockpitColorWithAlpha(color, 0.22f); style = Paint.Style.FILL }
        canvas.drawCircle(x, y, 12f * resources.displayMetrics.density, glow)
        val orb = Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = HorizonTokens.INK; style = Paint.Style.FILL }
        canvas.drawCircle(x, y, 5f * resources.displayMetrics.density, orb)
        orb.color = color
        orb.style = Paint.Style.STROKE
        orb.strokeWidth = 2f * resources.displayMetrics.density
        canvas.drawCircle(x, y, 5f * resources.displayMetrics.density, orb)
    }
}

internal enum class HorizonHeaderIconKind {
    SLIDERS,
    CLOSE,
}

/** Crisp 1.9-stroke icon vector matching the Horizon mockup top bar (`24 x 24` reference grid). */
internal class HorizonHeaderIconDrawable(
    private val kind: HorizonHeaderIconKind,
    color: Int = HorizonTokens.INK,
    private val iconSizePx: Int = 0,
) : Drawable() {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
        this.color = color
    }
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        this.color = color
    }

    override fun draw(canvas: Canvas) {
        val bw = bounds.width().toFloat()
        val bh = bounds.height().toFloat()
        if (bw <= 0f || bh <= 0f) return
        val size = if (iconSizePx > 0) minOf(iconSizePx.toFloat(), bw, bh) else minOf(bw, bh)
        val ox = bounds.left + (bw - size) / 2f
        val oy = bounds.top + (bh - size) / 2f
        val s = size / 24f

        paint.strokeWidth = 1.9f * s
        when (kind) {
            HorizonHeaderIconKind.SLIDERS -> {
                // M2 6h10m5 0h5M2 18h4m5 0h11M12 6a2.5 2.5 0 1 0 5 0...M6 18a2.5 2.5 0 1 0 5 0...
                canvas.drawLine(ox + 2f * s, oy + 6f * s, ox + 12f * s, oy + 6f * s, paint)
                canvas.drawLine(ox + 17f * s, oy + 6f * s, ox + 22f * s, oy + 6f * s, paint)
                canvas.drawCircle(ox + 14.5f * s, oy + 6f * s, 2.5f * s, paint)

                canvas.drawLine(ox + 2f * s, oy + 18f * s, ox + 6f * s, oy + 18f * s, paint)
                canvas.drawLine(ox + 11f * s, oy + 18f * s, ox + 22f * s, oy + 18f * s, paint)
                canvas.drawCircle(ox + 8.5f * s, oy + 18f * s, 2.5f * s, paint)
            }
            HorizonHeaderIconKind.CLOSE -> {
                canvas.drawLine(ox + 5f * s, oy + 5f * s, ox + 19f * s, oy + 19f * s, paint)
                canvas.drawLine(ox + 19f * s, oy + 5f * s, ox + 5f * s, oy + 19f * s, paint)
            }
        }
    }

    override fun setAlpha(alpha: Int) {
        paint.alpha = alpha
        fillPaint.alpha = alpha
    }

    override fun setColorFilter(colorFilter: ColorFilter?) {
        paint.colorFilter = colorFilter
        fillPaint.colorFilter = colorFilter
    }

    @Deprecated("Deprecated in Java")
    override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
}

internal fun cockpitSemiboldTypeface(): Typeface =
    if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.P) {
        Typeface.create(Typeface.SANS_SERIF, 650, false)
    } else {
        Typeface.DEFAULT_BOLD
    }

/** Horizon battery module that exposes `ride.readings.open` for detailed readings. */
internal class HorizonBatteryView(
    context: Context,
    onOpenDetails: () -> Unit,
) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private val labelView = TextView(context).apply {
        text = context.getString(R.string.battery)
        textSize = 15.5f
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        setTextColor(HorizonTokens.MUTED)
        gravity = Gravity.END
        includeFontPadding = false
        maxLines = 1
        setSingleLine(true)
    }
    private val percentView = TextView(context).apply {
        text = context.getString(R.string.unavailable)
        textSize = 54f
        typeface = cockpitSemiboldTypeface()
        letterSpacing = -0.048f
        fontFeatureSettings = "tnum"
        setTextColor(HorizonTokens.INK)
        gravity = Gravity.END or Gravity.BOTTOM
        includeFontPadding = false
        maxLines = 1
        setSingleLine(true)
        setAutoSizeTextTypeUniformWithConfiguration(24, 54, 1, TypedValue.COMPLEX_UNIT_SP)
    }
    private val trackView = BatteryTrackView(context)

    init {
        orientation = VERTICAL
        gravity = Gravity.END
        setPadding(0, ui.dp(2), 0, ui.dp(4))
        tag = "ride.readings.open"
        isClickable = true
        isFocusable = true
        minimumHeight = ui.dp(48)
        setOnClickListener { onOpenDetails() }
        accessibilityDelegate = object : AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = Button::class.java.name
            }
        }

        addView(labelView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        addView(
            percentView,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f).apply {
                topMargin = 0
                bottomMargin = 0
            },
        )
        addView(
            trackView,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(6)).apply {
                topMargin = ui.dp(2)
            },
        )
    }

    fun update(
        batteryPercent: Int?,
        batteryEstimated: Boolean,
        voltageText: String,
        cellSpreadMv: Int?,
    ) {
        val unavailable = context.getString(R.string.unavailable)
        val pctString = batteryPercent?.let { "${if (batteryEstimated) "≈" else ""}$it%" } ?: unavailable
        percentView.text = pctString
        labelView.text = context.getString(if (batteryEstimated) R.string.estimated_battery else R.string.battery)
        percentView.setTextColor(HorizonTokens.INK)
        trackView.update(batteryPercent, HorizonTokens.INK, HorizonTokens.TRACK)
        contentDescription = buildString {
            append("${context.getString(R.string.battery)} $pctString, $voltageText")
            if (cellSpreadMv != null) {
                append(", ${context.getString(R.string.ride_cockpit_cell_spread_value, cellSpreadMv)}")
            }
        }
    }

    private class BatteryTrackView(context: Context) : View(context) {
        private var percent: Int? = null
        private var fillColor = HorizonTokens.INK
        private var trackColor = HorizonTokens.TRACK
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        private val rect = RectF()

        fun update(percent: Int?, fillColor: Int, trackColor: Int) {
            this.percent = percent
            this.fillColor = fillColor
            this.trackColor = trackColor
            invalidate()
        }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val w = width.toFloat()
            val h = height.toFloat()
            if (w <= 0f || h <= 0f) return
            val radius = h / 2f
            rect.set(0f, 0f, w, h)
            paint.color = trackColor
            canvas.drawRoundRect(rect, radius, radius, paint)
            val pct = percent ?: return
            val frac = (pct / 100f).coerceIn(0f, 1f)
            if (frac <= 0f) return
            rect.set(0f, 0f, (w * frac).coerceAtLeast(h), h)
            paint.color = fillColor
            canvas.drawRoundRect(rect, radius, radius, paint)
        }
    }
}

/** Compact PWM headroom readout with its configured alarm threshold marked on the track. */
internal class HorizonHeadroomView(context: Context) : LinearLayout(context) {
    private val label = TextView(context).apply {
        text = context.getString(R.string.pwm_headroom)
        textSize = 14f
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        setTextColor(HorizonTokens.MUTED)
        includeFontPadding = false
    }
    private val value = TextView(context).apply {
        textSize = 42f
        typeface = cockpitSemiboldTypeface()
        letterSpacing = -0.04f
        fontFeatureSettings = "tnum"
        setTextColor(HorizonTokens.PEACH)
        includeFontPadding = false
        maxLines = 1
        setSingleLine(true)
    }
    private val track = HeadroomTrack(context)

    init {
        orientation = VERTICAL
        tag = "euc.ride.headroom"
        addView(label, LayoutParams(-1, -2))
        addView(value, LayoutParams(-1, 0, 1f))
        addView(track, LayoutParams(-1, dp(context, 8)).apply { topMargin = dp(context, 8) })
    }

    fun update(permille: Int?, thresholdPermille: Int, alert: HorizonAlertLevel, stale: Boolean, supported: Boolean = true) {
        if (!supported) {
            visibility = GONE
            tag = null
            label.text = ""
            value.text = ""
            contentDescription = null
            return
        }
        visibility = VISIBLE
        tag = "euc.ride.headroom"
        label.text = context.getString(R.string.pwm_headroom)
        val available = permille?.coerceIn(0, 1_000)
        value.text = available?.let { "${ridePermillePercentLabel(it.toLong()).text}%" } ?: "--"
        val color = when {
            stale || available == null -> HorizonTokens.MUTED
            alert == HorizonAlertLevel.ALARM -> HorizonTokens.CORAL
            alert == HorizonAlertLevel.CAUTION -> HorizonTokens.AMBER
            else -> HorizonTokens.PEACH
        }
        value.setTextColor(color)
        track.update(available, thresholdPermille.coerceIn(0, 1_000), color, stale)
        contentDescription = if (available == null) "${context.getString(R.string.pwm_headroom)} unavailable" else
            "${context.getString(R.string.pwm_headroom)} ${value.text}, alarm at ${ridePermillePercentLabel(thresholdPermille.toLong()).text}%"
    }

    private class HeadroomTrack(context: Context) : View(context) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        private var valuePermille: Int? = null
        private var thresholdPermille = 200
        private var fill = HorizonTokens.PEACH
        private var stale = false
        fun update(value: Int?, threshold: Int, color: Int, isStale: Boolean) {
            valuePermille = value; thresholdPermille = threshold; fill = color; stale = isStale; invalidate()
        }
        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val radius = height / 2f
            val center = height / 2f
            paint.color = HorizonTokens.TRACK
            canvas.drawRoundRect(0f, center - radius, width.toFloat(), center + radius, radius, radius, paint)
            if (!stale) {
                paint.color = fill
                canvas.drawRoundRect(0f, center - radius, width * ((valuePermille ?: 0) / 1_000f), center + radius, radius, radius, paint)
            }
            paint.color = HorizonTokens.CORAL
            val x = width * (thresholdPermille / 1_000f)
            canvas.drawRect(x - dp(context, 1) / 2f, 0f, x + dp(context, 1) / 2f, height.toFloat(), paint)
        }
    }

    companion object { private fun dp(context: Context, value: Int) = (value * context.resources.displayMetrics.density).toInt().coerceAtLeast(1) }
}

/** High-contrast geometric warning plate with live TalkBack announcement support. */
class CockpitWarningBanner(context: Context) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private val glyphView = WarningGlyphView(context)
    private val textView = TextView(context).apply {
        textSize = 14f
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        includeFontPadding = false
        maxLines = 2
        ellipsize = TextUtils.TruncateAt.END
    }
    private var horizonMode = false

    init {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(ui.dp(12), ui.dp(8), ui.dp(12), ui.dp(8))
        tag = "ride.cockpit.warning"
        accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_ASSERTIVE
        addView(glyphView, LayoutParams(ui.dp(20), ui.dp(20)).apply { marginEnd = ui.dp(8) })
        addView(textView, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        visibility = GONE
    }

    fun update(message: String?, palette: RideCockpitPalette) {
        if (message.isNullOrBlank()) {
            visibility = GONE
            contentDescription = null
            return
        }
        if (horizonMode) {
            horizonMode = false
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ui.dp(12), ui.dp(8), ui.dp(12), ui.dp(8))
            textView.layoutParams = LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val ink = cockpitContrastInk(palette.alert)
        background = cockpitCardDrawable(context, palette.alert, ink, radiusDp = 12f, strokeDp = 1.5f)
        glyphView.setTint(ink, palette.alert)
        textView.setTextColor(ink)
        textView.text = message
        contentDescription = message
        visibility = VISIBLE
    }

    fun updateHorizon(message: String?, backgroundColor: Int) {
        if (message.isNullOrBlank()) {
            visibility = GONE
            contentDescription = null
            return
        }
        if (!horizonMode) {
            horizonMode = true
            gravity = Gravity.CENTER
            setPadding(ui.dp(16), ui.dp(7), ui.dp(16), ui.dp(7))
            textView.layoutParams = LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        }
        setBackgroundColor(backgroundColor)
        glyphView.setTint(HorizonTokens.BAND_INK, backgroundColor)
        textView.setTextColor(HorizonTokens.BAND_INK)
        textView.text = message
        contentDescription = message
        visibility = VISIBLE
    }

    private class WarningGlyphView(context: Context) : View(context) {
        private var tint = Color.WHITE
        private var cutout = Color.BLACK
        private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        private val cutPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
        }
        private val path = Path()

        fun setTint(color: Int, cutoutColor: Int) {
            if (tint != color || cutout != cutoutColor) {
                tint = color
                cutout = cutoutColor
                invalidate()
            }
        }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val w = width.toFloat()
            val h = height.toFloat()
            if (w <= 0f || h <= 0f) return
            val cx = w / 2f
            path.reset()
            path.moveTo(cx, h * 0.1f)
            path.lineTo(w * 0.92f, h * 0.88f)
            path.lineTo(w * 0.08f, h * 0.88f)
            path.close()
            fillPaint.color = tint
            canvas.drawPath(path, fillPaint)

            cutPaint.color = cutout
            cutPaint.strokeWidth = (w * 0.11f).coerceAtLeast(2f)
            canvas.drawLine(cx, h * 0.36f, cx, h * 0.62f, cutPaint)
            canvas.drawPoint(cx, h * 0.76f, cutPaint)
        }
    }
}

/** Full-width sculpted battery bar with percentage, pack voltage, and optional BMS cell spread. */
/** Dual L / R footpad indicator + localized contact label for Refloat rides. */
class CockpitFootpadView(context: Context) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private val titleView = TextView(context).apply {
        text = ui.label("footpad.title")
        textSize = 12f
        typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
        includeFontPadding = false
    }
    private val leftPad = padBlock("L")
    private val rightPad = padBlock("R")
    val labelView = TextView(context).apply {
        textSize = 13f
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        includeFontPadding = false
        maxLines = 1
        setSingleLine(true)
        tag = "vesc.ride.footpad"
    }

    init {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(ui.dp(12), ui.dp(6), ui.dp(12), ui.dp(6))
        addView(titleView, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(leftPad, LayoutParams(ui.dp(28), ui.dp(22)).apply { marginEnd = ui.dp(6) })
        addView(rightPad, LayoutParams(ui.dp(28), ui.dp(22)).apply { marginEnd = ui.dp(10) })
        addView(labelView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun padBlock(letter: String): TextView = TextView(context).apply {
        text = letter
        textSize = 11f
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        gravity = Gravity.CENTER
        includeFontPadding = false
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    fun update(palette: RideCockpitPalette, footpad: MobileFootpadTelemetryDto?, text: String) {
        background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 12f)
        titleView.setTextColor(palette.muted)
        val contact = footpad?.contactState
        val leftActive = contact == MobileFootpadContactState.LEFT || contact == MobileFootpadContactState.BOTH
        val rightActive = contact == MobileFootpadContactState.RIGHT || contact == MobileFootpadContactState.BOTH

        stylePad(leftPad, leftActive, palette)
        stylePad(rightPad, rightActive, palette)
        labelView.text = text
        labelView.setTextColor(if (leftActive || rightActive) palette.ink else palette.muted)
        labelView.contentDescription = if (text.isEmpty()) ui.label("footpad.title") else "${ui.label("footpad.title")}: $text"
        contentDescription = labelView.contentDescription
    }

    private fun stylePad(pad: TextView, active: Boolean, palette: RideCockpitPalette) {
        val fill = if (active) palette.safe else palette.canvas
        val stroke = if (active) palette.safe else palette.stroke
        pad.background = cockpitCardDrawable(context, fill, stroke, radiusDp = 6f, strokeDp = 1.2f)
        pad.setTextColor(if (active) cockpitContrastInk(fill) else palette.muted)
    }
}

/** Optional 4-stat live session strip (Ride, Max Spd, Peak PWM, Used %). */
class CockpitSessionStripView(context: Context) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private val labels = mutableListOf<TextView>()
    private val values = mutableListOf<TextView>()
    private val dividers = mutableListOf<View>()

    init {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(ui.dp(10), ui.dp(8), ui.dp(10), ui.dp(8))
        tag = "ride.cockpit.session_strip"
        val titles = listOf(
            R.string.ride_cockpit_session_ride,
            R.string.ride_cockpit_session_max_speed,
            R.string.ride_cockpit_session_peak_pwm,
            R.string.ride_cockpit_session_used_percent,
        )
        titles.forEachIndexed { index, titleRes ->
            if (index > 0) {
                val div = View(context)
                dividers += div
                addView(div, LayoutParams(ui.dp(1), ui.dp(24)).apply {
                    marginStart = ui.dp(4)
                    marginEnd = ui.dp(4)
                })
            }
            val col = LinearLayout(context).apply {
                orientation = VERTICAL
                gravity = Gravity.CENTER
            }
            val label = TextView(context).apply {
                text = context.getString(titleRes).uppercase()
                textSize = 9.5f
                letterSpacing = 0.04f
                typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
                gravity = Gravity.CENTER
                maxLines = 1
                setSingleLine(true)
                ellipsize = TextUtils.TruncateAt.END
                includeFontPadding = false
            }
            val value = TextView(context).apply {
                text = context.getString(R.string.unavailable)
                textSize = 13f
                typeface = Typeface.create("sans-serif", Typeface.BOLD)
                fontFeatureSettings = "tnum"
                gravity = Gravity.CENTER
                maxLines = 1
                setSingleLine(true)
                setAutoSizeTextTypeUniformWithConfiguration(10, 13, 1, TypedValue.COMPLEX_UNIT_SP)
                includeFontPadding = false
            }
            labels += label
            values += value
            col.addView(label, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            col.addView(value, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(2) })
            addView(col, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }
    }

    fun update(
        palette: RideCockpitPalette,
        rideDistanceText: String,
        peaks: MobileRideSessionPeaksDto,
        useMetricUnits: Boolean,
    ) {
        background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 14f)
        dividers.forEach { it.setBackgroundColor(palette.stroke) }
        val unavailable = context.getString(R.string.unavailable)
        val maxSpeedText = peaks.maxSpeedMmPerS?.let {
            "${RideMetricFormatting.rideSpeed(it.toLong(), useMetricUnits)} ${RideMetricFormatting.rideSpeedUnit(context, useMetricUnits)}"
        } ?: unavailable
        val peakPwmText = peaks.peakPwmPermille?.let {
            "${ridePermillePercentLabel(it.toLong()).text}%"
        } ?: unavailable
        val usedText = peaks.batteryUsedPercent?.let { "$it%" } ?: unavailable

        val peakHighlight = if (palette.dark) HorizonTokens.AMBER else palette.caution
        val nextValues = listOf(rideDistanceText, maxSpeedText, peakPwmText, usedText)
        labels.forEach { it.setTextColor(palette.muted) }
        values.forEachIndexed { idx, view ->
            val valueText = nextValues[idx]
            val color = when {
                valueText == unavailable -> palette.muted
                idx == 2 -> peakHighlight
                else -> palette.ink
            }
            view.setTextColor(color)
            view.text = valueText
        }
    }
}

/** 3-column sculpted secondary telemetry tile deck driven by RideDisplayPreferences.tiles. */
class CockpitTileDeckView(context: Context) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private var activeTileSignature: List<TileSignature>? = null
    private val tileViews = linkedMapOf<MobileRideTelemetryTileKindDto, TileSlot>()

    private data class TileSignature(
        val tile: MobileRideTelemetryTileKindDto,
        val standardVesc: Boolean,
        val tagName: String,
    )

    private data class TileSlot(
        val card: LinearLayout,
        val label: TextView,
        val value: TextView,
    )

    init {
        orientation = VERTICAL
        tag = "ride.cockpit.tile_deck"
    }

    fun update(
        palette: RideCockpitPalette,
        tiles: List<MobileRideTelemetryTileKindDto>,
        standardVesc: Boolean,
        boardDistances: Boolean,
        valueProvider: (MobileRideTelemetryTileKindDto) -> String,
    ) {
        if (tiles.isEmpty()) {
            if (activeTileSignature != emptyList<TileSignature>()) {
                removeAllViews()
                tileViews.clear()
                activeTileSignature = emptyList()
            }
            visibility = GONE
            return
        }
        visibility = VISIBLE
        val signature = tiles.map { tile ->
            TileSignature(
                tile = tile,
                standardVesc = standardVesc,
                tagName = tileTagName(tile, boardDistances),
            )
        }
        if (signature != activeTileSignature) {
            activeTileSignature = signature
            rebuild(tiles, standardVesc, boardDistances)
        }
        tiles.forEach { tile ->
            val slot = tileViews[tile] ?: return@forEach
            slot.card.background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 12f)
            slot.label.setTextColor(palette.muted)
            slot.value.setTextColor(palette.ink)
            slot.value.text = valueProvider(tile)
        }
    }

    private fun tileTagName(tile: MobileRideTelemetryTileKindDto, boardDistances: Boolean): String = when {
        boardDistances && tile == MobileRideTelemetryTileKindDto.TRIP_DISTANCE -> "ride.metric.board_trip"
        boardDistances && tile == MobileRideTelemetryTileKindDto.ODOMETER -> "ride.metric.odometer"
        else -> "ride.metric.tile.${tile.name.lowercase()}"
    }

    private fun rebuild(
        tiles: List<MobileRideTelemetryTileKindDto>,
        standardVesc: Boolean,
        boardDistances: Boolean,
    ) {
        removeAllViews()
        tileViews.clear()
        val gap = ui.dp(6)
        tiles.chunked(3).forEachIndexed { rowIndex, rowTiles ->
            val row = LinearLayout(context).apply {
                orientation = HORIZONTAL
            }
            for (colIndex in 0 until 3) {
                val tile = rowTiles.getOrNull(colIndex)
                val params = LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    if (colIndex > 0) marginStart = gap
                }
                if (tile == null) {
                    row.addView(Space(context), LayoutParams(0, 0, 1f).apply {
                        if (colIndex > 0) marginStart = gap
                    })
                } else {
                    val labelView = TextView(context).apply {
                        text = cockpitTileLabel(context, ui, tile, standardVesc)
                        textSize = 10.5f
                        typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
                        maxLines = 1
                        setSingleLine(true)
                        ellipsize = TextUtils.TruncateAt.END
                        includeFontPadding = false
                    }
                    val valueView = TextView(context).apply {
                        text = context.getString(R.string.unavailable)
                        textSize = 16f
                        typeface = Typeface.create("sans-serif", Typeface.BOLD)
                        fontFeatureSettings = "tnum"
                        maxLines = 1
                        setSingleLine(true)
                        setHorizontallyScrolling(false)
                        setAutoSizeTextTypeUniformWithConfiguration(11, 16, 1, TypedValue.COMPLEX_UNIT_SP)
                        includeFontPadding = false
                        tag = tileTagName(tile, boardDistances)
                    }
                    val card = LinearLayout(context).apply {
                        orientation = VERTICAL
                        setPadding(ui.dp(10), ui.dp(7), ui.dp(10), ui.dp(7))
                        addView(labelView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                        addView(
                            valueView,
                            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                                topMargin = ui.dp(2)
                            },
                        )
                    }
                    tileViews[tile] = TileSlot(card, labelView, valueView)
                    row.addView(card, params)
                }
            }
            addView(
                row,
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    if (rowIndex > 0) topMargin = gap
                },
            )
        }
    }
}
