package lol.cutout

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BlurMaskFilter
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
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
    const val CARD = 0xFF1C1626.toInt()
    const val DIVIDER = 0xFF382E3B.toInt()
    const val TRACK = 0xFF413648.toInt()
    const val INK = 0xFFFFF5E8.toInt()
    const val MUTED = 0xFFC9BDCA.toInt()
    const val PEACH = 0xFFFFAD83.toInt()
    const val AMBER = 0xFFFFC248.toInt()
    const val CORAL = 0xFFFF6859.toInt()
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
        safe = PEACH,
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
        fillPaint.shader = LinearGradient(
            0f, 0f, 0f, skyBottom,
            SKY_COLORS, SKY_STOPS,
            Shader.TileMode.CLAMP,
        )
        canvas.drawRect(0f, 0f, width.toFloat(), skyBottom, fillPaint)
        fillPaint.shader = null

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

/**
 * Custom Canvas instrument rendering the Horizon headroom gauge, alarm threshold tick,
 * and truthful stale/warning states with zero per-frame allocations.
 */
class HeadroomCockpitView(context: Context) : View(context) {
    private var faceStyle: MobileRideFaceStyleDto = MobileRideFaceStyleDto.HORIZON
    private var traceProjection: MobileHeadroomTraceProjectionDto? = null
    private var headroomValue: MobileRiderHeadroomValueDto? = null
    private var telemetryFresh: Boolean = false
    private var alarmHeadroomPermille: UShort = 200u
    private var warningActive: Boolean = false
    private var integratedInHero: Boolean = false
    private var headroomLabel: String = context.getString(R.string.pwm_headroom)

    private val mediumBoldTypeface: Typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
    private val semiboldTypeface: Typeface = cockpitSemiboldTypeface()
    private val mediumNormalTypeface: Typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)

    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = mediumNormalTypeface }
    private val valuePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = semiboldTypeface
        fontFeatureSettings = "tnum"
        letterSpacing = -0.045f
    }
    private val badgePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = mediumBoldTypeface }

    private val cardRect = RectF()
    private val trackRect = RectF()
    private val fillRect = RectF()
    private val pillRect = RectF()
    private val clipPath = Path()
    private val standaloneBackdrop = HorizonBackdropDrawable(context, showWarningWash = false)

    fun setIntegratedInHero(integrated: Boolean) {
        if (this.integratedInHero != integrated) {
            this.integratedInHero = integrated
            if (integrated) {
                standaloneBackdrop.release()
            }
            requestLayout()
            invalidate()
        }
    }

    fun setHeadroomLabel(label: String) {
        if (this.headroomLabel != label) {
            this.headroomLabel = label
            updateAccessibilityDescription()
            invalidate()
        }
    }

    private fun dp(v: Float): Float = v * resources.displayMetrics.density
    private fun sp(v: Float): Float = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, v, resources.displayMetrics)

    fun update(
        faceStyle: MobileRideFaceStyleDto,
        traceProjection: MobileHeadroomTraceProjectionDto?,
        headroomValue: MobileRiderHeadroomValueDto?,
        telemetryFresh: Boolean,
        alarmHeadroomPermille: UShort,
        warningActive: Boolean,
    ) {
        val styleChanged = this.faceStyle != faceStyle
        this.faceStyle = faceStyle
        this.traceProjection = traceProjection
        this.headroomValue = headroomValue
        this.telemetryFresh = telemetryFresh
        this.alarmHeadroomPermille = alarmHeadroomPermille
        this.warningActive = warningActive

        updateAccessibilityDescription()
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        if (styleChanged) requestLayout()
        invalidate()
    }

    override fun onDetachedFromWindow() {
        standaloneBackdrop.release()
        super.onDetachedFromWindow()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val desiredIntegratedHeightDp = 104f
        val desiredWidth = dp(if (integratedInHero) 160f else 320f).roundToInt()
        val desiredHeightDp = when (faceStyle) {
            MobileRideFaceStyleDto.HORIZON -> if (integratedInHero) desiredIntegratedHeightDp else 156f
        }
        val desiredHeight = dp(desiredHeightDp).roundToInt()
        setMeasuredDimension(
            resolveSize(desiredWidth, widthMeasureSpec),
            resolveSize(desiredHeight, heightMeasureSpec),
        )
    }

    private fun updateAccessibilityDescription() {
        val stale = isEffectivelyStale()
        val livePermille = currentLivePermille(stale)
        contentDescription = when {
            stale -> "$headroomLabel: ${context.getString(R.string.ride_cockpit_telemetry_lost)}"
            livePermille != null -> {
                val pct = (livePermille / 10f).roundToInt()
                val trend = traceProjection?.trend?.let { cockpitHeadroomTrendLabel(context, it) }
                    ?: context.getString(R.string.ride_cockpit_nominal)
                "$headroomLabel $pct%, $trend"
            }
            else -> "$headroomLabel ${context.getString(R.string.unavailable)}"
        }
    }

    private fun isEffectivelyStale(): Boolean = !telemetryFresh || (traceProjection?.isStale == true)

    private fun currentLivePermille(stale: Boolean): Int? {
        if (stale) return null
        return when (val value = headroomValue) {
            is MobileRiderHeadroomValueDto.Available -> value.permille.toInt()
            is MobileRiderHeadroomValueDto.Unavailable,
            is MobileRiderHeadroomValueDto.NotApplicable,
            -> null
            null -> traceProjection?.latestHeadroomPermille?.toInt()
        }
    }

    private fun statusColor(livePermille: Int?, stale: Boolean): Int {
        if (stale || livePermille == null) return HorizonTokens.MUTED
        val alarm = alarmHeadroomPermille.toInt()
        val trend = traceProjection?.trend
        return when {
            warningActive || livePermille <= alarm || trend == MobileHeadroomTrendDto.NEAR_LIMIT -> HorizonTokens.CORAL
            livePermille <= alarm + 120 || trend == MobileHeadroomTrendDto.DIPPING -> HorizonTokens.AMBER
            else -> HorizonTokens.PEACH
        }
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= dp(12f) || h <= dp(12f)) return

        val stale = isEffectivelyStale()
        val livePermille = currentLivePermille(stale)
        val activeColor = statusColor(livePermille, stale)

        when (faceStyle) {
            MobileRideFaceStyleDto.HORIZON -> drawHorizonFace(canvas, w, h, stale, livePermille, activeColor)
        }
    }

    private fun drawHorizonFace(
        canvas: Canvas,
        w: Float,
        h: Float,
        stale: Boolean,
        livePermille: Int?,
        activeColor: Int,
    ) {
        if (!integratedInHero) {
            drawStandaloneHorizonFace(canvas, w, h, stale, livePermille, activeColor)
            return
        }

        val left = paddingLeft.toFloat()
        val right = (w - paddingRight).coerceAtLeast(left + dp(20f))
        val top = paddingTop.toFloat()
        val bottom = (h - paddingBottom).coerceAtLeast(top + dp(40f))
        val availW = right - left

        // Caption ("PWM headroom" / "Duty headroom")
        labelPaint.color = HorizonTokens.MUTED
        labelPaint.textSize = sp(15.5f)
        labelPaint.textAlign = Paint.Align.LEFT
        val labelTop = top + dp(2f)
        val labelBaseline = labelTop - labelPaint.fontMetrics.ascent
        canvas.drawText(headroomLabel, left, labelBaseline, labelPaint)

        // Track + alarm threshold tick anchored cleanly above the bottom edge.
        val trackH = dp(6f)
        val tickOverhang = dp(4f)
        val trackBottom = bottom - tickOverhang
        val trackTop = (trackBottom - trackH).coerceAtLeast(labelBaseline + dp(18f))
        val trackRadius = trackH / 2f
        trackRect.set(left, trackTop, right, trackBottom)

        fillPaint.color = HorizonTokens.TRACK
        canvas.drawRoundRect(trackRect, trackRadius, trackRadius, fillPaint)

        if (!stale && livePermille != null && livePermille > 0) {
            val frac = (livePermille / 1000f).coerceIn(0f, 1f)
            val fillW = (availW * frac).coerceAtLeast(trackH)
            fillRect.set(left, trackTop, (left + fillW).coerceAtMost(right), trackBottom)
            fillPaint.color = activeColor
            canvas.drawRoundRect(fillRect, trackRadius, trackRadius, fillPaint)
        }

        val alarmFrac = (alarmHeadroomPermille.toFloat().coerceIn(50f, 500f) / 1000f)
        val tickX = left + availW * alarmFrac
        strokePaint.color = HorizonTokens.THRESHOLD_TICK
        strokePaint.strokeWidth = dp(2f)
        canvas.drawLine(tickX, trackTop - tickOverhang, tickX, trackBottom + tickOverhang, strokePaint)

        // Large percentage value between caption and track.
        val valueText = if (stale || livePermille == null) {
            context.getString(R.string.unavailable)
        } else {
            "${(livePermille / 10f).roundToInt()}%"
        }
        val maxSize = sp(54f)
        val minSize = sp(24f)
        var targetSize = maxSize
        valuePaint.textSize = targetSize
        val measured = valuePaint.measureText(valueText)
        if (measured > availW && measured > 0f) {
            targetSize = (targetSize * (availW / measured)).coerceIn(minSize, maxSize)
            valuePaint.textSize = targetSize
        }
        valuePaint.color = activeColor
        valuePaint.textAlign = Paint.Align.LEFT
        val valueTopLimit = labelBaseline + dp(4f)
        val valueBottom = (trackTop - dp(4f)).coerceAtLeast(valueTopLimit + sp(18f))
        val valueBaseline = valueBottom - valuePaint.fontMetrics.descent
        canvas.drawText(valueText, left, valueBaseline, valuePaint)
    }

    private fun drawStandaloneHorizonFace(
        canvas: Canvas,
        w: Float,
        h: Float,
        stale: Boolean,
        livePermille: Int?,
        activeColor: Int,
    ) {
        val pad = dp(1f)
        val radius = dp(16f)
        cardRect.set(pad, pad, w - pad, h - pad)

        clipPath.reset()
        clipPath.addRoundRect(cardRect, radius, radius, Path.Direction.CW)
        val save = canvas.save()
        canvas.clipPath(clipPath)

        fillPaint.color = HorizonTokens.CANVAS
        canvas.drawRect(cardRect, fillPaint)

        val backdropBottom = (cardRect.top + cardRect.height() * 0.56f).roundToInt()
        standaloneBackdrop.setBounds(
            cardRect.left.roundToInt(),
            cardRect.top.roundToInt(),
            cardRect.right.roundToInt(),
            backdropBottom,
        )
        standaloneBackdrop.draw(canvas)

        val insetX = dp(14f)
        val left = cardRect.left + insetX
        val right = cardRect.right - insetX
        val availW = (right - left).coerceAtLeast(dp(40f))

        // Header row
        val headerY = cardRect.top + dp(20f)
        labelPaint.color = HorizonTokens.INK
        labelPaint.textSize = sp(12f)
        labelPaint.textAlign = Paint.Align.LEFT
        val titleBaseline = headerY - (labelPaint.fontMetrics.ascent + labelPaint.fontMetrics.descent) / 2f
        canvas.drawText(headroomLabel, left, titleBaseline, labelPaint)

        val trend = if (stale) MobileHeadroomTrendDto.UNAVAILABLE else (traceProjection?.trend ?: MobileHeadroomTrendDto.UNAVAILABLE)
        val pillText = when {
            stale -> context.getString(R.string.ride_cockpit_telemetry_lost)
            headroomValue is MobileRiderHeadroomValueDto.NotApplicable && livePermille == null ->
                context.getString(R.string.ride_cockpit_standby)
            else -> cockpitHeadroomTrendLabel(context, trend)
        }
        val pillColor = if (stale) HorizonTokens.STALE_BAND else activeColor
        badgePaint.textSize = sp(11f)
        val pillPadH = dp(8f)
        val pillW = badgePaint.measureText(pillText) + pillPadH * 2f
        val pillH = dp(22f)
        pillRect.set(right - pillW, headerY - pillH / 2f, right, headerY + pillH / 2f)
        fillPaint.color = cockpitColorWithAlpha(HorizonTokens.CANVAS, 0.72f)
        canvas.drawRoundRect(pillRect, pillH / 2f, pillH / 2f, fillPaint)
        strokePaint.color = cockpitColorWithAlpha(pillColor, 0.65f)
        strokePaint.strokeWidth = dp(1f)
        canvas.drawRoundRect(pillRect, pillH / 2f, pillH / 2f, strokePaint)
        badgePaint.color = pillColor
        badgePaint.textAlign = Paint.Align.CENTER
        val pillBaseline = headerY - (badgePaint.fontMetrics.ascent + badgePaint.fontMetrics.descent) / 2f
        canvas.drawText(pillText, pillRect.centerX(), pillBaseline, badgePaint)

        // Large headroom % + bar track in the dark valley lower section
        val trackH = dp(6f)
        val tickOverhang = dp(4f)
        val trackBottom = cardRect.bottom - dp(14f)
        val trackTop = trackBottom - trackH
        trackRect.set(left, trackTop, right, trackBottom)

        val valueText = if (stale || livePermille == null) {
            context.getString(R.string.unavailable)
        } else {
            "${(livePermille / 10f).roundToInt()}%"
        }
        valuePaint.textSize = sp(38f)
        valuePaint.color = activeColor
        valuePaint.textAlign = Paint.Align.LEFT
        val valueBaseline = trackTop - dp(10f) - valuePaint.fontMetrics.descent
        canvas.drawText(valueText, left, valueBaseline, valuePaint)

        fillPaint.color = HorizonTokens.TRACK
        canvas.drawRoundRect(trackRect, trackH / 2f, trackH / 2f, fillPaint)
        if (!stale && livePermille != null && livePermille > 0) {
            val frac = (livePermille / 1000f).coerceIn(0f, 1f)
            val fillW = (availW * frac).coerceAtLeast(trackH)
            fillRect.set(left, trackTop, (left + fillW).coerceAtMost(right), trackBottom)
            fillPaint.color = activeColor
            canvas.drawRoundRect(fillRect, trackH / 2f, trackH / 2f, fillPaint)
        }
        val alarmFrac = (alarmHeadroomPermille.toFloat().coerceIn(50f, 500f) / 1000f)
        val tickX = left + availW * alarmFrac
        strokePaint.color = HorizonTokens.THRESHOLD_TICK
        strokePaint.strokeWidth = dp(2f)
        canvas.drawLine(tickX, trackTop - tickOverhang, tickX, trackBottom + tickOverhang, strokePaint)

        canvas.restoreToCount(save)

        strokePaint.color = if (!stale && (warningActive || (livePermille != null && livePermille <= alarmHeadroomPermille.toInt()))) {
            HorizonTokens.CORAL
        } else {
            HorizonTokens.DIVIDER
        }
        strokePaint.strokeWidth = dp(1.2f)
        canvas.drawRoundRect(cardRect, radius, radius, strokePaint)
    }
}

/**
 * Right-column Battery counterpart for Horizon, exposing `ride.readings.open` to open detailed readings
 * while keeping the resting surface aligned to the Headroom gauge.
 */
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
class CockpitBatteryBarView(
    context: Context,
    onOpenDetails: () -> Unit,
) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private val labelView = TextView(context).apply {
        text = context.getString(R.string.battery)
        textSize = 12f
        typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
        includeFontPadding = false
    }
    private val percentView = TextView(context).apply {
        text = context.getString(R.string.unavailable)
        textSize = 20f
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        fontFeatureSettings = "tnum"
        includeFontPadding = false
    }
    private val percentUnitView = TextView(context).apply {
        text = "%"
        textSize = 13f
        typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
        includeFontPadding = false
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    private val voltageView = TextView(context).apply {
        text = context.getString(R.string.unavailable)
        textSize = 14f
        typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
        fontFeatureSettings = "tnum"
        includeFontPadding = false
    }
    private val spreadView = TextView(context).apply {
        textSize = 12f
        typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
        fontFeatureSettings = "tnum"
        includeFontPadding = false
        visibility = GONE
    }
    private val barView = BatteryBarTrackView(context)

    init {
        orientation = VERTICAL
        setPadding(ui.dp(14), ui.dp(10), ui.dp(14), ui.dp(10))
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

        val topRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val left = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        left.addView(percentView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        left.addView(
            percentUnitView,
            LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                marginStart = ui.dp(2)
                marginEnd = ui.dp(8)
            },
        )
        left.addView(labelView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        topRow.addView(left, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        topRow.addView(
            spreadView,
            LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                marginEnd = ui.dp(8)
            },
        )
        topRow.addView(voltageView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        addView(topRow, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        addView(barView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(8)).apply { topMargin = ui.dp(7) })
    }

    fun update(
        palette: RideCockpitPalette,
        batteryPercent: Int?,
        batteryEstimated: Boolean,
        voltageText: String,
        cellSpreadMv: Int?,
    ) {
        background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 16f)
        labelView.setTextColor(palette.muted)
        val unavailable = context.getString(R.string.unavailable)
        val pctNumber = batteryPercent?.let { "${if (batteryEstimated) "≈" else ""}$it" } ?: unavailable
        val pctString = batteryPercent?.let { "$pctNumber%" } ?: unavailable
        percentView.text = pctNumber
        percentView.setTextColor(palette.ink)
        percentUnitView.visibility = if (batteryPercent != null) VISIBLE else GONE
        percentUnitView.setTextColor(palette.muted)
        voltageView.text = voltageText
        voltageView.setTextColor(palette.ink)

        if (cellSpreadMv != null) {
            spreadView.text = context.getString(R.string.ride_cockpit_cell_spread_value, cellSpreadMv)
            spreadView.setTextColor(if (cellSpreadMv >= 60) palette.caution else palette.muted)
            spreadView.visibility = VISIBLE
        } else {
            spreadView.text = ""
            spreadView.visibility = GONE
        }

        val fillColor = when {
            batteryPercent == null -> palette.muted
            batteryPercent <= 15 -> palette.alert
            batteryPercent <= 30 -> palette.caution
            else -> palette.safe
        }
        barView.update(batteryPercent, fillColor, cockpitColorWithAlpha(palette.stroke, 0.55f))
        contentDescription = buildString {
            append("${context.getString(R.string.battery)} $pctString, $voltageText")
            if (cellSpreadMv != null) append(", ${spreadView.text}")
        }
    }

    private class BatteryBarTrackView(context: Context) : View(context) {
        private var percent: Int? = null
        private var fillColor = Color.GREEN
        private var trackColor = Color.GRAY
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
