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

/** Horizon sunset palette tokens matching the Horizon Ride cockpit specification. */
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
        val created = renderSunsetBitmap(width, height)
        cachedBitmap = created
        cachedWidth = width
        cachedHeight = height
        return created
    }

    private fun skyPalette(): IntArray = when (skyTime) {
        MobileHorizonSkyTimeDto.DAWN -> intArrayOf(0xFF25213F.toInt(), 0xFF684B77.toInt(), 0xFFDA826F.toInt(), 0xFFFFC58D.toInt(), 0xFFFFD9A4.toInt())
        MobileHorizonSkyTimeDto.SUNRISE -> intArrayOf(0xFF32436C.toInt(), 0xFF7589A7.toInt(), 0xFFEBA58A.toInt(), 0xFFFFD394.toInt(), 0xFFFFE6AE.toInt())
        MobileHorizonSkyTimeDto.MORNING -> intArrayOf(0xFF386B9A.toInt(), 0xFF6E9FC1.toInt(), 0xFF9BC5D1.toInt(), 0xFFFFD7A0.toInt(), 0xFFFFE6B4.toInt())
        MobileHorizonSkyTimeDto.NOON -> intArrayOf(0xFF27639A.toInt(), 0xFF4C8CBC.toInt(), 0xFF84B9CE.toInt(), 0xFFE5D1AA.toInt(), 0xFFFFE1A8.toInt())
        MobileHorizonSkyTimeDto.AFTERNOON -> intArrayOf(0xFF315A8B.toInt(), 0xFF6C7FA5.toInt(), 0xFFC28D89.toInt(), 0xFFF0B282.toInt(), 0xFFFFD09A.toInt())
        MobileHorizonSkyTimeDto.SUNSET -> SKY_COLORS
        MobileHorizonSkyTimeDto.DUSK -> intArrayOf(0xFF101427.toInt(), 0xFF282746.toInt(), 0xFF56385A.toInt(), 0xFF8A4E68.toInt(), 0xFFD07870.toInt())
        MobileHorizonSkyTimeDto.NIGHT -> intArrayOf(0xFF080F22.toInt(), 0xFF101D3C.toInt(), 0xFF1D3151.toInt(), 0xFF354562.toInt(), 0xFF596477.toInt())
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
        val leftPath = Path().apply {
            moveTo(0f, height * 0.78f)
            cubicTo(width * 0.20f, height * 0.75f, width * 0.34f, height * 0.83f, width * 0.50f, height * 0.81f)
        }
        val rightPath = Path().apply {
            moveTo(width * 0.50f, height * 0.81f)
            cubicTo(width * 0.67f, height * 0.80f, width * 0.81f, height * 0.76f, width.toFloat(), height * 0.73f)
        }
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.ROUND; strokeWidth = 3f * minOf(sx, sy) }
        if (projection.mode == MobileHorizonFootpadRidgeModeDto.ANALOG) {
            paint.color = cockpitColorWithAlpha(0xFFFFD9AD.toInt(), projection.leftGlowPermille.toFloat() / 1800f)
            paint.strokeWidth *= 3f
            canvas.drawPath(leftPath, paint)
            paint.color = cockpitColorWithAlpha(0xFFFFA879.toInt(), projection.rightGlowPermille.toFloat() / 1800f)
            canvas.drawPath(rightPath, paint)
        }
        val badgePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL; textAlign = Paint.Align.CENTER; textSize = 12f * minOf(sx, sy) }
        val labels = when (projection.contactSummary) {
            MobileHorizonFootpadContactSummaryDto.BOTH_ACTIVE -> "Both active"
            MobileHorizonFootpadContactSummaryDto.LEFT_ONLY -> "Left only"
            MobileHorizonFootpadContactSummaryDto.RIGHT_ONLY -> "Right only"
            MobileHorizonFootpadContactSummaryDto.NO_CONTACT -> "No contact"
            MobileHorizonFootpadContactSummaryDto.UNAVAILABLE -> "Footpad unavailable"
        }
        val cx = width * 0.5f
        badgePaint.color = 0xDD121019.toInt()
        val baseline = height * 0.80f
        canvas.drawRoundRect(cx - 54f * sx, baseline - 10f * sy, cx + 54f * sx, baseline + 9f * sy, 9f * sx, 9f * sx, badgePaint)
        badgePaint.color = HorizonTokens.INK
        canvas.drawText(labels, cx, baseline + 4f * sy, badgePaint)
        listOf(width * 0.18f to (if (projection.mode == MobileHorizonFootpadRidgeModeDto.UNAVAILABLE) "?" else "L"), width * 0.82f to (if (projection.mode == MobileHorizonFootpadRidgeModeDto.UNAVAILABLE) "?" else "R")).forEachIndexed { index, (x, label) ->
            badgePaint.color = when {
                projection.mode == MobileHorizonFootpadRidgeModeDto.UNAVAILABLE -> 0xCC121019.toInt()
                index == 0 && projection.leftContact || index == 1 && projection.rightContact -> 0xE8F2A774.toInt()
                else -> 0xAA25232D.toInt()
            }
            canvas.drawCircle(x, baseline, 13f * minOf(sx, sy), badgePaint)
            if (projection.mode == MobileHorizonFootpadRidgeModeDto.UNAVAILABLE) {
                badgePaint.style = Paint.Style.STROKE
                badgePaint.strokeWidth = 1.4f * minOf(sx, sy)
                badgePaint.color = 0xBFF5F4F6.toInt()
                badgePaint.pathEffect = DashPathEffect(floatArrayOf(3f * sx, 2f * sx), 0f)
                canvas.drawCircle(x, baseline, 12f * minOf(sx, sy), badgePaint)
                badgePaint.pathEffect = null
                badgePaint.style = Paint.Style.FILL
            }
            badgePaint.color = HorizonTokens.INK
            canvas.drawText(label, x, baseline + 4f * sy, badgePaint)
        }
    }

    private fun renderSunsetBitmap(width: Int, height: Int): Bitmap {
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
        val haloCx = px(270f)
        val haloCy = py(314f)
        val haloRadius = pr(176f).coerceAtLeast(1f)
        fillPaint.shader = RadialGradient(
            haloCx, haloCy, haloRadius,
            intArrayOf(HALO_CENTER_COLOR, HALO_EDGE_COLOR),
            floatArrayOf(0f, 1f),
            Shader.TileMode.CLAMP,
        )
        canvas.drawCircle(haloCx, haloCy, haloRadius, fillPaint)
        fillPaint.shader = null

        // 3. 61 deterministic stars in the upper sky.
        val starSkyHeight = offsetY + 225f * sy
        for (i in 0 until STAR_COUNT) {
            val x = px((nextRand() * REF_W).toFloat())
            val y = (nextRand() * starSkyHeight).toFloat()
            val radius = pr((0.35 + nextRand() * 0.66).toFloat()).coerceAtLeast(0.6f)
            val opacity = (0.1 + nextRand() * 0.5).toFloat()
            fillPaint.color = cockpitColorWithAlpha(Color.WHITE, opacity)
            canvas.drawCircle(x, y, radius, fillPaint)
        }

        // 4. Pale sun circle drawn behind the mountain ridges.
        val sunCx = px(270f)
        val sunCy = py(303f)
        val sunR = pr(57f).coerceAtLeast(1f)
        fillPaint.shader = LinearGradient(
            sunCx, sunCy - sunR, sunCx, sunCy + sunR,
            SUN_COLORS, SUN_STOPS,
            Shader.TileMode.CLAMP,
        )
        canvas.drawCircle(sunCx, sunCy, sunR, fillPaint)
        fillPaint.shader = null

        // 5. 13 faint #fff1be cloud streaks.
        fillPaint.color = CLOUD_STREAK_COLOR
        val cloudRadius = pr(1f).coerceAtLeast(0.5f)
        val rect = RectF()
        for (i in 0 until CLOUD_COUNT) {
            val cx = (nextRand() * 350.0).toFloat()
            val cy = (236.0 + nextRand() * 81.0).toFloat()
            val cw = (32.0 + nextRand() * 98.0).toFloat()
            val ch = (0.45 + nextRand() * 1.4).toFloat()
            rect.set(px(cx), py(cy), px(cx + cw), py(cy + ch))
            canvas.drawRoundRect(rect, cloudRadius, cloudRadius, fillPaint)
        }

        // 6. Five deterministic mountain ridges occluding the lower sun.
        val ridgePath = Path()
        for (layer in RIDGE_LAYERS) {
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

            val endColor = layer.bottomColor
            if (endColor != null) {
                fillPaint.shader = LinearGradient(
                    0f, py(337f), 0f, py(REF_H),
                    layer.topColor, endColor,
                    Shader.TileMode.CLAMP,
                )
            } else {
                fillPaint.shader = null
                fillPaint.color = layer.topColor
            }
            canvas.drawPath(ridgePath, fillPaint)
        }
        fillPaint.shader = null

        // 7. 55 foreground valley dots (#ffc597).
        for (i in 0 until FOREGROUND_DOT_COUNT) {
            val dx = (nextRand() * REF_W).toFloat()
            val dy = 360f + (nextRand() * 15.0).toFloat() - abs(dx - 180f) * 0.095f
            val dr = pr((0.35 + nextRand() * 0.85).toFloat()).coerceAtLeast(0.55f)
            val opacity = (0.32 + nextRand() * 0.64).toFloat()
            fillPaint.color = cockpitColorWithAlpha(FOREGROUND_DOT_COLOR, opacity)
            canvas.drawCircle(px(dx), py(dy), dr, fillPaint)
        }

        // 7b. 18 deterministic summer fireflies scattered across the dark valley as subtle sparkles.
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
        fillPaint.shader = LinearGradient(
            0f, py(347f), 0f, py(451f),
            TRAIL_COLORS, TRAIL_STOPS,
            Shader.TileMode.CLAMP,
        )
        canvas.drawPath(trailPath, fillPaint)
        fillPaint.shader = null

        // 10. Glowing endpoint dot at (81/390, 448/470).
        val dotX = px(81f)
        val dotY = py(448f)
        fillPaint.color = ENDPOINT_HALO_COLOR
        canvas.drawCircle(dotX, dotY, pr(11f).coerceAtLeast(2f), fillPaint)
        fillPaint.color = HorizonTokens.INK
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
            MobileHorizonPowerFlowStateDto.DRAW -> 0xFFF2A774.toInt()
            MobileHorizonPowerFlowStateDto.REGEN, MobileHorizonPowerFlowStateDto.CHARGING -> 0xFF7BE4C3.toInt()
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
            MobileHorizonPowerFlowStateDto.DRAW -> { fillPaint.color = 0xFFF2A774.toInt(); canvas.drawLine(cx, trackY, cx + (width * 0.42f * magnitude), trackY, fillPaint) }
            MobileHorizonPowerFlowStateDto.REGEN -> { fillPaint.color = 0xFF7BE4C3.toInt(); canvas.drawLine(cx, trackY, cx - (width * 0.42f * magnitude), trackY, fillPaint) }
            else -> Unit
        }
        trackPaint.color = HorizonTokens.INK
        trackPaint.strokeWidth = 2f * resources.displayMetrics.density
        canvas.drawLine(cx, trackY - 9f, cx, trackY + 9f, trackPaint)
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
        speedUnit: String,
    ) {
        background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 14f)
        dividers.forEach { it.setBackgroundColor(palette.stroke) }
        val unavailable = context.getString(R.string.unavailable)
        val maxSpeedText = peaks.maxSpeedMmPerS?.let {
            "${RideMetricFormatting.speed(it.toLong())} $speedUnit"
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
