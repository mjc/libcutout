package lol.cutout

import android.animation.ValueAnimator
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
import android.graphics.Matrix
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
import android.view.animation.DecelerateInterpolator
import android.view.animation.PathInterpolator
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
import uniffi.cutout_mobile_ffi.MobileHorizonWarningSeverityDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTraceProjectionDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTrendDto
import uniffi.cutout_mobile_ffi.MobileRideFaceStyleDto
import uniffi.cutout_mobile_ffi.MobileRideSessionPeaksDto
import uniffi.cutout_mobile_ffi.MobileRideTelemetryTileKindDto
import uniffi.cutout_mobile_ffi.MobileRiderHeadroomValueDto
import uniffi.cutout_mobile_ffi.ridePermillePercentLabel
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt
import kotlin.math.tan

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
    const val DIVIDER = 0x21FFECD6
    const val TRACK = 0xFF40394C.toInt()
    const val INK = 0xFFFFF5E8.toInt()
    const val MUTED = 0xFFC2B9CF.toInt()
    const val PEACH = 0xFFFFAD83.toInt()
    const val MINT = 0xFF94E2D0.toInt()
    const val AMBER = 0xFFF5B731.toInt()
    const val CORAL = 0xFFFF6B6B.toInt()
    // Warning edge/badge colors from Horizon Ride acceptance (distinct from wash tint).
    const val WARNING_CAUTION = 0xFFFFC063.toInt()
    const val WARNING_ALARM = 0xFFFF776D.toInt()
    const val THRESHOLD_TICK = 0xFFFF6657.toInt()
    const val STALE_BAND = 0xFFC1C6C9.toInt()
    const val BAND_INK = 0xFF18121B.toInt()

    val PALETTE = RideCockpitPalette(
        canvas = CANVAS,
        card = CARD,
        stroke = STROKE,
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
        strokePaint.color = if (level == HorizonAlertLevel.ALARM) HorizonTokens.WARNING_ALARM else HorizonTokens.WARNING_CAUTION
        val inset = strokePx / 2f
        val radius = (29f * density - inset).coerceAtLeast(0f)
        canvas.drawRoundRect(RectF(inset, inset, w - inset, h - inset), radius, radius, strokePaint)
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
 * Deterministic Horizon Ride landscape matching `docs/mockups/ride-cockpit/horizon-drive.html`.
 * Static ridges, flora, valley dots, and trail are cached in a transparent-sky [Bitmap] keyed by
 * pixel dimensions, while deterministic PRNG geometry, static [Path]s, and shaders are cached per
 * `(season, skyTime)` so 60fps draws remain allocation-free.
 */
internal class HorizonBackdropDrawable(
    context: Context? = null,
    private val showWarningWash: Boolean = true,
    private var season: MobileHorizonSeasonDto = MobileHorizonSeasonDto.SUMMER,
    private var skyTime: MobileHorizonSkyTimeDto = MobileHorizonSkyTimeDto.SUNSET,
    private var headerCrop: Boolean = false,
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
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val auroraPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        maskFilter = BlurMaskFilter(5f, BlurMaskFilter.Blur.NORMAL)
    }
    private val staleFilter: ColorMatrixColorFilter by lazy {
        val matrix = ColorMatrix().apply { setSaturation(0.16f) }
        ColorMatrixColorFilter(matrix)
    }
    private val washDrawable: HorizonWarningWashDrawable? =
        if (showWarningWash && context != null) HorizonWarningWashDrawable(context, includeBottomEdge = true) else null

    private var alertLevel: HorizonAlertLevel = HorizonAlertLevel.NONE
    private var drawableAlpha: Int = 255
    private var externalColorFilter: ColorFilter? = null
    private var operatingMoving: Boolean = true
    private var operatingCharging: Boolean = false
    private var chargePercent: Int? = null
    private var chargeSparkActive: Boolean = false
    private var isOfflineDesaturated: Boolean = false
    private var colorSaturation: Float = 1f
    private var saturationAnimator: ValueAnimator? = null
    private var animatedChargeFrac: Float = 0f
    private var chargeAnimator: ValueAnimator? = null
    private var padGlowEngaged: Boolean = false
    private var padGlowReveal: Float = 1f
    private var padGlowAnimator: ValueAnimator? = null
    private var saturationFilter: ColorMatrixColorFilter? = null
    private var lastFilterSaturation: Float = 1f
    private val chargeTrailSegmentPath = Path()
    private val chargeSparkSegmentPath = Path()

    private var cachedScene: SceneGeometry? = null
    private var cachedBitmap: Bitmap? = null
    private var cachedWidth: Int = 0
    private var cachedHeight: Int = 0
    private var cachedSx: Float = 1f
    private var cachedSy: Float = 1f
    private var cachedOffsetY: Float = 0f
    private var cachedCircleScale: Float = 1f
    private var skyShader: LinearGradient? = null
    private var haloShader: RadialGradient? = null
    private var sunShader: LinearGradient? = null
    private var bottomFadeShader: LinearGradient? = null
    private val scaledTrailPath = Path()
    private val travelerSegmentPath = Path()
    private val trailMeasure = PathMeasure()
    private var trailLength: Float = 0f
    private val scratchRect = RectF()
    private val scratchMatrix = Matrix()
    private val footpadPath = Path()
    private val footpadBankPath = Path()
    private val footpadSegmentPath = Path()
    private val footpadGlowSegmentPath = Path()
    private val footpadEchoPath = Path()
    private val footpadMeasure = PathMeasure()
    private val footpadPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val footpadFillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFF151220.toInt() }
    private val footpadBadgePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL; textAlign = Paint.Align.CENTER }
    private var footpadWidth = 0
    private var footpadHeight = 0
    private var footpadSeason: MobileHorizonSeasonDto? = null
    private var footpadGlowShader: LinearGradient? = null
    private var footpadUnavailableEffect: DashPathEffect? = null
    private var footpadContactEffect: DashPathEffect? = null
    private var footpadGlowBlur: BlurMaskFilter? = null
    private val footpadGlowMatrix = Matrix()
    private var chargeTrailBlurScale = Float.NaN
    private var chargeTrailBlur: BlurMaskFilter? = null

    private var footpadRidge: MobileHorizonFootpadRidgeDto? = null
    private var footpadContactLabel: String = ""

    internal fun sceneInk(): Int = if (skyTime in DAY_TIMES) DAY_INK else HorizonTokens.INK
    internal fun sceneAccent(): Int = accentFor(season)

    fun setScene(newSeason: MobileHorizonSeasonDto, newSkyTime: MobileHorizonSkyTimeDto) {
        if (season == newSeason && skyTime == newSkyTime) return
        season = newSeason
        skyTime = newSkyTime
        cachedScene = null
        release()
        invalidateSelf()
    }

    /** Crops the landscape to `viewBox="0 175 390 270"` for compact scenic screen headers. */
    fun setHeaderCrop(enabled: Boolean) {
        if (headerCrop == enabled) return
        headerCrop = enabled
        release()
        invalidateSelf()
    }

    fun setFootpadRidge(
        projection: MobileHorizonFootpadRidgeDto?,
        engaged: Boolean = padGlowEngaged,
        contactLabel: String = footpadContactLabel,
    ) {
        val engagedChanged = engaged != padGlowEngaged
        val ridgeChanged = footpadRidge != projection
        val labelChanged = footpadContactLabel != contactLabel
        if (!engagedChanged && !ridgeChanged && !labelChanged) return
        val hadRidge = footpadRidge != null
        val wasEngaged = padGlowEngaged
        padGlowEngaged = engaged
        footpadRidge = projection
        footpadContactLabel = contactLabel
        if (engagedChanged) {
            padGlowAnimator?.cancel()
            padGlowAnimator = null
            padGlowReveal = 1f
            if (hadRidge && engaged && !wasEngaged && decorativeAnimationsAllowed()) {
                padGlowReveal = 0f
                padGlowAnimator = ValueAnimator.ofFloat(0f, 1f).apply {
                    duration = 800L
                    interpolator = PathInterpolator(0f, 0f, .58f, 1f)
                    addUpdateListener { anim ->
                        if (!decorativeAnimationsAllowed()) {
                            padGlowAnimator?.cancel()
                            padGlowAnimator = null
                            padGlowReveal = 1f
                        } else {
                            padGlowReveal = anim.animatedValue as Float
                        }
                        invalidateSelf()
                    }
                    start()
                }
            }
        }

        invalidateSelf()
    }

    fun setOperatingVisuals(
        moving: Boolean,
        charging: Boolean,
        percent: Int?,
        sparkActive: Boolean,
        offline: Boolean,
        restoredTrigger: Boolean,
    ) {
        val wasCharging = operatingCharging
        val hadPercent = chargePercent != null
        val clampedPercent = percent?.coerceIn(0, 100)
        val targetChargeFrac = (clampedPercent ?: 0) / 100f
        if (clampedPercent != chargePercent || charging != wasCharging) {
            chargePercent = clampedPercent
            chargeAnimator?.cancel()
            chargeAnimator = null
            if (charging && wasCharging && hadPercent && !offline && decorativeAnimationsAllowed()) {
                val startFrac = animatedChargeFrac
                chargeAnimator = ValueAnimator.ofFloat(startFrac, targetChargeFrac).apply {
                    duration = 450L
                    interpolator = DecelerateInterpolator()
                    addUpdateListener { anim ->
                        if (!decorativeAnimationsAllowed()) {
                            chargeAnimator?.cancel()
                            chargeAnimator = null
                            animatedChargeFrac = targetChargeFrac
                            invalidateSelf()
                            return@addUpdateListener
                        }
                        animatedChargeFrac = anim.animatedValue as Float
                        invalidateSelf()
                    }
                    start()
                }
            } else {
                animatedChargeFrac = targetChargeFrac
            }
        } else if (!charging) {
            animatedChargeFrac = targetChargeFrac
        }
        val wasOffline = isOfflineDesaturated
        isOfflineDesaturated = offline
        if (offline) {
            saturationAnimator?.cancel()
            saturationAnimator = null
            colorSaturation = 0.16f
            syncColorFilters()
        } else if (wasOffline || restoredTrigger) {
            saturationAnimator?.cancel()
            saturationAnimator = null
            if (decorativeAnimationsAllowed()) {
                colorSaturation = 0.16f
                syncColorFilters()
                saturationAnimator = ValueAnimator.ofFloat(0.16f, 1f).apply {
                    duration = 450L
                    interpolator = DecelerateInterpolator()
                    addUpdateListener { anim ->
                        if (!decorativeAnimationsAllowed()) {
                            saturationAnimator?.cancel()
                            saturationAnimator = null
                            colorSaturation = 1f
                            syncColorFilters()
                            invalidateSelf()
                            return@addUpdateListener
                        }
                        colorSaturation = anim.animatedValue as Float
                        syncColorFilters()
                        invalidateSelf()
                    }
                    start()
                }
            } else {
                colorSaturation = 1f
                syncColorFilters()
            }
        } else {
            colorSaturation = 1f
            syncColorFilters()
        }
        val changed = operatingMoving != moving ||
            operatingCharging != charging ||
            chargeSparkActive != sparkActive ||
            wasOffline != offline ||
            restoredTrigger
        operatingMoving = moving
        operatingCharging = charging
        chargeSparkActive = sparkActive
        if (changed) invalidateSelf()
    }

    /** Avoid starting or continuing decorative motion for an off-screen or detached image view. */
    private fun decorativeAnimationsAllowed(): Boolean {
        if (!ValueAnimator.areAnimatorsEnabled() || !isVisible) return false
        val owner = callback as? View ?: return false
        return owner.isAttachedToWindow && owner.isShown
    }

    override fun setVisible(visible: Boolean, restart: Boolean): Boolean {
        val changed = super.setVisible(visible, restart)
        if (!visible) stopDecorativeAnimations()
        return changed
    }

    private fun stopDecorativeAnimations() {
        padGlowAnimator?.cancel()
        padGlowAnimator = null
        chargeAnimator?.cancel()
        chargeAnimator = null
        saturationAnimator?.cancel()
        saturationAnimator = null
        if (operatingCharging) animatedChargeFrac = (chargePercent ?: 0) / 100f
        if (isOfflineDesaturated) colorSaturation = 0.16f else colorSaturation = 1f
        padGlowReveal = 1f
        syncColorFilters()
        invalidateSelf()
    }

    fun setAlertLevel(level: HorizonAlertLevel) {
        if (alertLevel != level) {
            alertLevel = level
            syncColorFilters()
            washDrawable?.setAlertLevel(level)
            invalidateSelf()
        }
    }

    override fun draw(canvas: Canvas) {
        val width = bounds.width()
        val height = bounds.height()
        if (width <= 0 || height <= 0 || drawableAlpha <= 0) return

        val scene = ensureScene()
        val landscapeBitmap = ensureRenderCache(width, height, scene)
        val sx = cachedSx
        val sy = cachedSy
        val offsetY = cachedOffsetY
        val circleScale = cachedCircleScale

        val layerSave = if (drawableAlpha < 255) {
            bitmapPaint.alpha = 255
            canvas.saveLayerAlpha(
                bounds.left.toFloat(),
                bounds.top.toFloat(),
                bounds.right.toFloat(),
                bounds.bottom.toFloat(),
                drawableAlpha,
            )
        } else {
            bitmapPaint.alpha = 255
            canvas.save()
        }

        canvas.translate(bounds.left.toFloat(), bounds.top.toFloat())
        canvas.clipRect(0f, 0f, width.toFloat(), height.toFloat())

        // 1. Canvas floor + sky gradient + celestial halo.
        fillPaint.shader = null
        fillPaint.color = HorizonTokens.CANVAS
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), fillPaint)

        val skyBottom = (offsetY + 358f * sy).coerceAtLeast(1f)
        fillPaint.shader = skyShader
        canvas.drawRect(0f, 0f, width.toFloat(), skyBottom, fillPaint)
        fillPaint.shader = null

        val haloCx = scene.celestialX * sx
        val haloCy = offsetY + (scene.celestialY + if (scene.original) 11f else 0f) * sy
        val haloRadius = (if (scene.original) 176f else scene.celestialR * 3.1f) * circleScale
        fillPaint.shader = haloShader
        canvas.drawCircle(haloCx, haloCy, haloRadius.coerceAtLeast(1f), fillPaint)
        fillPaint.shader = null

        // 2. Winter Night dual aurora ribbons (.veil shimmer, staggered -3s).
        if (scene.night && season == MobileHorizonSeasonDto.WINTER) {
            drawAuroraRibbons(canvas, sx, sy, offsetY)
        }

        // 3. Deterministic starfield (.starlight twinkle).
        if (scene.starCount > 0) {
            val twinkle = lerp(0.39f, 1f, easeInOut(alternateProgress(phaseSeconds, 4f)))
            val starSkyScale = if (offsetY > 0f) {
                val maxRefY = if (scene.night) 310f else 225f
                (offsetY + maxRefY * sy) / maxRefY
            } else {
                sy
            }
            for (i in 0 until scene.starCount) {
                val alpha = (scene.starAlpha[i] * twinkle).coerceIn(0f, 1f)
                fillPaint.color = cockpitColorWithAlpha(Color.WHITE, alpha)
                val cx = scene.starX[i] * sx
                val cy = if (offsetY > 0f) scene.starY[i] * starSkyScale else offsetY + scene.starY[i] * sy
                val cr = (scene.starR[i] * circleScale).coerceAtLeast(0.6f)
                canvas.drawCircle(cx, cy, cr, fillPaint)
            }
        }

        // 4. Celestial body: Dawn/Dusk crescent or Sun/Full Moon disc.
        val bodyCx = scene.celestialX * sx
        val bodyCy = offsetY + scene.celestialY * sy
        val crescentPath = scene.crescentPath
        if (crescentPath != null) {
            canvas.save()
            canvas.translate(bodyCx, bodyCy)
            canvas.scale(if (skyTime == MobileHorizonSkyTimeDto.DAWN) -circleScale else circleScale, circleScale)
            fillPaint.color = CRESCENT_COLOR
            canvas.drawPath(crescentPath, fillPaint)
            canvas.restore()
        } else {
            val bodyR = (scene.celestialR * circleScale).coerceAtLeast(1f)
            fillPaint.shader = sunShader
            canvas.drawCircle(bodyCx, bodyCy, bodyR, fillPaint)
            fillPaint.shader = null
        }

        // 5. Drifting clouds / twilight cloud streaks (.sky-drift) and daytime birds.
        val driftX = lerp(-15f, 20f, easeInOut(alternateProgress(phaseSeconds, 14f)))
        if (scene.day) {
            fillPaint.color = DAY_CLOUD_COLOR
            for (i in 0 until DAY_CLOUD_COUNT) {
                val s = scene.cloudScale[i]
                canvas.save()
                canvas.translate((scene.cloudX[i] + driftX) * sx, offsetY + scene.cloudY[i] * sy)
                canvas.scale(s * circleScale, s * circleScale)
                canvas.drawPath(CLOUD_PATH, fillPaint)
                canvas.restore()
            }
            strokePaint.color = BIRD_COLOR
            strokePaint.strokeCap = Paint.Cap.ROUND
            strokePaint.strokeWidth = 1.4f
            for (i in 0 until BIRD_COUNT) {
                val s = scene.birdScale[i]
                canvas.save()
                canvas.translate(scene.birdX[i] * sx, offsetY + scene.birdY[i] * sy)
                canvas.scale(s * circleScale, s * circleScale)
                canvas.drawPath(BIRD_PATH, strokePaint)
                canvas.restore()
            }
        } else if (!scene.night) {
            fillPaint.color = CLOUD_STREAK_COLOR
            val streakRadius = circleScale.coerceAtLeast(0.5f)
            for (i in 0 until CLOUD_COUNT) {
                val left = (scene.streakX[i] + driftX) * sx
                val top = offsetY + scene.streakY[i] * sy
                scratchRect.set(
                    left,
                    top,
                    left + scene.streakW[i] * sx,
                    top + scene.streakH[i] * sy,
                )
                canvas.drawRoundRect(scratchRect, streakRadius, streakRadius, fillPaint)
            }
        }

        // 6. Cached static landscape foreground (5 ridges, snowy peaks, canopy/evergreens, valley dots, trail).
        canvas.drawBitmap(landscapeBitmap, 0f, 0f, bitmapPaint)

        // 7. Animated seasonal particles (.particle / .firefly) and road trail (.traveler or charging).
        drawSeasonalParticles(canvas, scene, sx, sy, offsetY, circleScale)
        if (operatingCharging && !isOfflineDesaturated) {
            drawChargeTrail(canvas, sx, sy, offsetY, circleScale)
        } else if (operatingMoving && !isOfflineDesaturated) {
            drawTraveler(canvas, circleScale)
        }

        // 8. Soft bottom fade into #121019 canvas floor (matching rect(0, 469, 390, 32, "#121019")).
        val fadeTop = offsetY + 456f * sy
        val fadeBottom = height.toFloat()
        if (fadeBottom > fadeTop) {
            fillPaint.shader = bottomFadeShader
            canvas.drawRect(0f, fadeTop, width.toFloat(), fadeBottom, fillPaint)
            fillPaint.shader = null
        }

        // 9. Footpad ridge overlay (if active).
        drawFootpadRidges(canvas, width, height)

        canvas.restoreToCount(layerSave)

        washDrawable?.let { wash ->
            wash.bounds = bounds
            wash.draw(canvas)
        }
    }

    fun release() {
        saturationAnimator?.cancel()
        saturationAnimator = null
        chargeAnimator?.cancel()
        chargeAnimator = null
        padGlowAnimator?.cancel()
        padGlowAnimator = null
        cachedBitmap?.let { if (!it.isRecycled) it.recycle() }
        cachedBitmap = null
        cachedWidth = 0
        cachedHeight = 0
        skyShader = null
        haloShader = null
        sunShader = null
        bottomFadeShader = null
        trailLength = 0f
    }

    override fun setAlpha(alpha: Int) {
        drawableAlpha = alpha.coerceIn(0, 255)
        bitmapPaint.alpha = drawableAlpha
    }

    override fun setColorFilter(colorFilter: ColorFilter?) {
        externalColorFilter = colorFilter
        syncColorFilters()
    }

    @Deprecated("Deprecated in Java")
    override fun getOpacity(): Int = PixelFormat.OPAQUE

    private fun syncColorFilters() {
        val sat = if (isOfflineDesaturated || alertLevel == HorizonAlertLevel.STALE) 0.16f else colorSaturation.coerceIn(0f, 1f)
        val filter = when {
            sat <= 0.165f -> staleFilter
            sat < 0.995f -> {
                if (saturationFilter == null || kotlin.math.abs(sat - lastFilterSaturation) > 0.005f) {
                    lastFilterSaturation = sat
                    saturationFilter = ColorMatrixColorFilter(ColorMatrix().apply { setSaturation(sat) })
                }
                saturationFilter
            }
            else -> externalColorFilter
        }
        bitmapPaint.colorFilter = filter
        fillPaint.colorFilter = filter
        strokePaint.colorFilter = filter
        auroraPaint.colorFilter = filter
    }

    private fun ensureScene(): SceneGeometry {
        cachedScene?.let { return it }
        return buildSceneGeometry(season, skyTime).also { cachedScene = it }
    }

    private fun ensureRenderCache(width: Int, height: Int, scene: SceneGeometry): Bitmap {
        val existing = cachedBitmap
        if (existing != null && !existing.isRecycled && cachedWidth == width && cachedHeight == height) {
            return existing
        }
        existing?.let { if (!it.isRecycled) it.recycle() }

        val sx = width / REF_W
        val sy: Float
        val offsetY: Float
        val circleScale: Float
        if (headerCrop) {
            sy = height / HEADER_CROP_H
            offsetY = -HEADER_CROP_Y * sy
            circleScale = sqrt(sx * sy)
        } else {
            val naturalH = REF_H * sx
            if (height >= naturalH) {
                sy = sx
                offsetY = height - naturalH
            } else {
                sy = height / REF_H
                offsetY = 0f
            }
            circleScale = minOf(sx, sy)
        }

        cachedSx = sx
        cachedSy = sy
        cachedOffsetY = offsetY
        cachedCircleScale = circleScale
        cachedWidth = width
        cachedHeight = height

        val skyTop = if (headerCrop) offsetY else 0f
        val skyBottom = (offsetY + 358f * sy).coerceAtLeast(1f)
        skyShader = LinearGradient(
            0f, skyTop, 0f, skyBottom,
            scene.skyColors, scene.skyStops,
            Shader.TileMode.CLAMP,
        )

        val haloCx = scene.celestialX * sx
        val haloCy = offsetY + (scene.celestialY + if (scene.original) 11f else 0f) * sy
        val haloRadius = ((if (scene.original) 176f else scene.celestialR * 3.1f) * circleScale).coerceAtLeast(1f)
        val haloInnerColor = cockpitColorWithAlpha(
            if (scene.moon) 0xFF98C9FF.toInt() else if (scene.day) 0xFFFFFFED.toInt() else 0xFFFFE997.toInt(),
            if (scene.moon) 0.43f else 0.87f,
        )
        val haloOuterColor = if (scene.moon) 0x0089A9FF else if (scene.day) 0x00FFFBE0 else 0x00FF9345
        haloShader = RadialGradient(
            haloCx, haloCy, haloRadius,
            intArrayOf(haloInnerColor, haloOuterColor),
            floatArrayOf(0f, 1f),
            Shader.TileMode.CLAMP,
        )

        if (scene.crescentPath == null) {
            val bodyCx = scene.celestialX * sx
            val bodyCy = offsetY + scene.celestialY * sy
            val bodyR = (scene.celestialR * circleScale).coerceAtLeast(1f)
            sunShader = LinearGradient(
                bodyCx, bodyCy - bodyR, bodyCx, bodyCy + bodyR,
                if (scene.moon) MOON_COLORS else if (scene.day) DAY_SUN_COLORS else SUN_COLORS,
                if (scene.day) DAY_SUN_STOPS else SUN_STOPS,
                Shader.TileMode.CLAMP,
            )
        } else {
            sunShader = null
        }

        val fadeTop = offsetY + 456f * sy
        val fadeEnd = (offsetY + REF_H * sy).coerceAtLeast(fadeTop + 1f)
        bottomFadeShader = LinearGradient(
            0f, fadeTop, 0f, fadeEnd,
            0x00121019, HorizonTokens.CANVAS,
            Shader.TileMode.CLAMP,
        )

        scratchMatrix.reset()
        scratchMatrix.setScale(sx, sy)
        scratchMatrix.postTranslate(0f, offsetY)
        TRAIL_CENTER_PATH.transform(scratchMatrix, scaledTrailPath)
        trailMeasure.setPath(scaledTrailPath, false)
        trailLength = trailMeasure.length

        val created = renderLandscapeBitmap(width, height, scene, sx, sy, offsetY, circleScale)
        cachedBitmap = created
        return created
    }

    private fun drawAuroraRibbons(canvas: Canvas, sx: Float, sy: Float, offsetY: Float) {
        drawSingleAuroraRibbon(canvas, AURORA_A_PATH, AURORA_A_SHADER, baseOpacity = 0.64f, delaySeconds = 0f, sx, sy, offsetY)
        drawSingleAuroraRibbon(canvas, AURORA_B_PATH, AURORA_B_SHADER, baseOpacity = 0.45f, delaySeconds = 3f, sx, sy, offsetY)
    }

    private fun drawSingleAuroraRibbon(
        canvas: Canvas,
        ribbonPath: Path,
        shader: LinearGradient,
        baseOpacity: Float,
        delaySeconds: Float,
        sx: Float,
        sy: Float,
        offsetY: Float,
    ) {
        val p = easeInOut(alternateProgress(phaseSeconds + delaySeconds, 6f))
        val tx = lerp(-8f, 3f, p)
        val ty = lerp(-5f, 10f, p)
        val skewYRad = lerp(-2f, 2f, p) * (PI.toFloat() / 180f)
        // Scales exact .veil shimmer opacity (0.32..0.87 for base 0.64) proportionally for the .45 ribbon.
        val opacity = (baseOpacity * lerp(0.5f, 1.36f, p)).coerceIn(0f, 1f)

        canvas.save()
        canvas.translate(0f, offsetY)
        canvas.scale(sx, sy)
        canvas.translate(tx, ty)
        canvas.skew(0f, tan(skewYRad))
        auroraPaint.shader = shader
        auroraPaint.alpha = (opacity * 255f).roundToInt().coerceIn(0, 255)
        canvas.drawPath(ribbonPath, auroraPaint)
        auroraPaint.shader = null
        auroraPaint.alpha = 255
        canvas.restore()
    }

    private fun drawSeasonalParticles(
        canvas: Canvas,
        scene: SceneGeometry,
        sx: Float,
        sy: Float,
        offsetY: Float,
        circleScale: Float,
    ) {
        val count = scene.particleCount
        if (count <= 0) return

        val phase = phaseSeconds
        when (season) {
            MobileHorizonSeasonDto.SUMMER -> {
                val haloR = 4f * circleScale
                val coreR = (1.25f * circleScale).coerceAtLeast(0.6f)
                for (i in 0 until count) {
                    val dur = scene.particleDuration[i]
                    val u = ((phase + scene.particleDelay[i]) % dur) / dur
                    val opacity: Float
                    val tx: Float
                    val ty: Float
                    when {
                        u < 0.35f -> {
                            val k = easeInOut(u / 0.35f)
                            opacity = k
                            tx = 8f * k
                            ty = -11f * k
                        }
                        u < 0.75f -> {
                            val k = easeInOut((u - 0.35f) / 0.40f)
                            opacity = lerp(1f, 0.44f, k)
                            tx = lerp(8f, -7f, k)
                            ty = lerp(-11f, -25f, k)
                        }
                        else -> {
                            val k = easeInOut((u - 0.75f) / 0.25f)
                            opacity = lerp(0.44f, 0f, k)
                            tx = lerp(-7f, 0f, k)
                            ty = lerp(-25f, 0f, k)
                        }
                    }
                    if (opacity <= 0.004f) continue
                    val cx = (scene.particleX[i] + tx) * sx
                    val cy = offsetY + (scene.particleY[i] + ty) * sy
                    fillPaint.color = cockpitColorWithAlpha(FIREFLY_HALO_COLOR, 0.2f * opacity)
                    canvas.drawCircle(cx, cy, haloR, fillPaint)
                    fillPaint.color = cockpitColorWithAlpha(FIREFLY_CORE_COLOR, opacity)
                    canvas.drawCircle(cx, cy, coreR, fillPaint)
                }
            }
            MobileHorizonSeasonDto.WINTER -> {
                for (i in 0 until count) {
                    val dur = scene.particleDuration[i]
                    val u = ((phase + scene.particleDelay[i]) % dur) / dur
                    val opacity = fallOpacity(u)
                    if (opacity <= 0.004f) continue
                    val tx = fallTx(u)
                    val ty = fallTy(u)
                    val cx = (scene.particleX[i] + tx) * sx
                    val cy = offsetY + (scene.particleY[i] + ty) * sy
                    val r = (scene.particleRadius[i] * circleScale).coerceAtLeast(0.6f)
                    fillPaint.color = cockpitColorWithAlpha(SNOW_PARTICLE_COLOR, opacity)
                    canvas.drawCircle(cx, cy, r, fillPaint)
                }
            }
            MobileHorizonSeasonDto.SPRING, MobileHorizonSeasonDto.AUTUMN -> {
                val shape = if (season == MobileHorizonSeasonDto.SPRING) PETAL_PATH else MAPLE_LEAF_PATH
                for (i in 0 until count) {
                    val dur = scene.particleDuration[i]
                    val u = ((phase + scene.particleDelay[i]) % dur) / dur
                    val opacity = fallOpacity(u)
                    if (opacity <= 0.004f) continue
                    val tx = fallTx(u)
                    val ty = fallTy(u)
                    val rot = fallRotationDeg(u)
                    val cx = (scene.particleX[i] + tx) * sx
                    val cy = offsetY + (scene.particleY[i] + ty) * sy
                    fillPaint.color = cockpitColorWithAlpha(scene.particleColor[i], opacity)
                    canvas.save()
                    canvas.translate(cx, cy)
                    canvas.scale(circleScale, circleScale)
                    canvas.rotate(rot)
                    canvas.drawPath(shape, fillPaint)
                    canvas.restore()
                }
            }
        }
    }

    private fun drawChargeTrail(
        canvas: Canvas,
        sx: Float,
        sy: Float,
        offsetY: Float,
        circleScale: Float,
    ) {
        if (trailLength <= 0f) return
        strokePaint.shader = null
        strokePaint.maskFilter = null
        strokePaint.strokeCap = Paint.Cap.ROUND
        strokePaint.strokeJoin = Paint.Join.ROUND
        strokePaint.color = cockpitColorWithAlpha(0xFF181527.toInt(), 0.65f)
        strokePaint.strokeWidth = (6f * circleScale).coerceAtLeast(1f)
        canvas.drawPath(scaledTrailPath, strokePaint)

        val frac = (if (ValueAnimator.areAnimatorsEnabled()) animatedChargeFrac else ((chargePercent ?: 0) / 100f)).coerceIn(0f, 1f)
        if (frac > 0.001f) {
            chargeTrailSegmentPath.reset()
            trailMeasure.getSegment(0f, frac * trailLength, chargeTrailSegmentPath, true)
            val aqua = 0xFF86FFE1.toInt()
            strokePaint.color = aqua
            strokePaint.strokeWidth = (11f * circleScale).coerceAtLeast(2f)
            if (chargeTrailBlurScale != circleScale) {
                chargeTrailBlurScale = circleScale
                chargeTrailBlur = BlurMaskFilter((6f * circleScale).coerceAtLeast(1f), BlurMaskFilter.Blur.NORMAL)
            }
            strokePaint.maskFilter = chargeTrailBlur
            canvas.drawPath(chargeTrailSegmentPath, strokePaint)
            strokePaint.maskFilter = null
            strokePaint.strokeWidth = (4f * circleScale).coerceAtLeast(1f)
            canvas.drawPath(chargeTrailSegmentPath, strokePaint)

            if (chargeSparkActive && phaseSeconds > 0f && ValueAnimator.areAnimatorsEnabled()) {
                val p = (phaseSeconds % 3.6f) / 3.6f
                val span = 0.04f
                val pos = frac * p
                val startFrac = (pos - span).coerceAtLeast(0f)
                val endFrac = pos.coerceAtMost(frac)
                val opacity = when {
                    p < 0.12f -> p / 0.12f
                    p <= 0.82f -> 1f
                    else -> ((1f - p) / 0.18f).coerceAtLeast(0f)
                }
                if (endFrac > startFrac && opacity > 0.004f) {
                    chargeSparkSegmentPath.reset()
                    trailMeasure.getSegment(startFrac * trailLength, endFrac * trailLength, chargeSparkSegmentPath, true)
                    strokePaint.color = cockpitColorWithAlpha(HorizonTokens.INK, opacity)
                    strokePaint.strokeWidth = (2.4f * circleScale).coerceAtLeast(1f)
                    canvas.drawPath(chargeSparkSegmentPath, strokePaint)
                }
            }
        }
        fillPaint.shader = null
        fillPaint.color = HorizonTokens.INK
        canvas.drawCircle(81f * sx, offsetY + 446f * sy, (5f * circleScale).coerceAtLeast(1f), fillPaint)
    }

    private fun drawTraveler(canvas: Canvas, circleScale: Float) {
        if (phaseSeconds <= 0f || trailLength <= 0f) return
        val u = (phaseSeconds % 7f) / 7f
        val opacity = when {
            u <= 0f -> 0f
            u < 0.10f -> 0.92f * (u / 0.10f)
            u <= 0.85f -> 0.92f
            else -> 0.92f * ((1f - u) / 0.15f)
        }
        if (opacity <= 0.004f) return
        // SVG stroke-dasharray="5 95" animated from stroke-dashoffset -95 -> +5.
        val startFrac = (0.95f - u).coerceIn(0f, 1f)
        val endFrac = (1.00f - u).coerceIn(0f, 1f)
        if (endFrac <= startFrac) return
        travelerSegmentPath.reset()
        trailMeasure.getSegment(startFrac * trailLength, endFrac * trailLength, travelerSegmentPath, true)
        strokePaint.color = cockpitColorWithAlpha(TRAVELER_COLOR, opacity)
        strokePaint.strokeWidth = (2.6f * circleScale).coerceAtLeast(1f)
        strokePaint.strokeCap = Paint.Cap.ROUND
        canvas.drawPath(travelerSegmentPath, strokePaint)
    }

    private fun drawFootpadRidges(canvas: Canvas, width: Int, height: Int) {
        val projection = footpadRidge ?: return
        if (projection.mode == MobileHorizonFootpadRidgeModeDto.HIDDEN) return
        val sx = cachedSx
        val sy = cachedSy
        val offsetY = cachedOffsetY
        val circleScale = cachedCircleScale
        if (footpadWidth != width || footpadHeight != height) {
            footpadWidth = width
            footpadHeight = height
            footpadPath.reset()
            footpadPath.moveTo(0f, offsetY + 382f * sy)
            footpadPath.quadTo(32f * sx, offsetY + 390f * sy, 65f * sx, offsetY + 414f * sy)
            footpadPath.cubicTo(98f * sx, offsetY + 438f * sy, 134f * sx, offsetY + 441f * sy, 183f * sx, offsetY + 464f * sy)
            footpadBankPath.set(footpadPath)
            footpadBankPath.lineTo(184f * sx, offsetY + 471f * sy)
            footpadBankPath.lineTo(-4f * sx, offsetY + 471f * sy)
            footpadBankPath.close()
            footpadMeasure.setPath(footpadPath, false)
            footpadUnavailableEffect = DashPathEffect(floatArrayOf(4f * sx, 6f * sx), 0f)
            footpadContactEffect = DashPathEffect(floatArrayOf(3f * sx, 4f * sx), 0f)
            footpadGlowBlur = BlurMaskFilter(5f * circleScale, BlurMaskFilter.Blur.NORMAL)
            footpadGlowShader = null
        }
        if (footpadSeason != season || footpadGlowShader == null) {
            footpadSeason = season
            footpadGlowShader = LinearGradient(
                0f, 0f, 183f * sx, 0f,
                intArrayOf(0xFFEF603E.toInt(), LANDSCAPES.getValue(season).accent, 0xFFFFF5CC.toInt()),
                floatArrayOf(0f, .6f, 1f), Shader.TileMode.CLAMP,
            )
        }
        val length = footpadMeasure.length
        val contactUnavailable = projection.contactSummary == MobileHorizonFootpadContactSummaryDto.UNAVAILABLE
        fun side(index: Int, amountPermille: UShort, active: Boolean) {
            canvas.save()
            if (index == 1) canvas.scale(-1f, 1f, width / 2f, 0f)
            canvas.drawPath(footpadBankPath, footpadFillPaint)
            footpadPaint.style = Paint.Style.STROKE
            footpadPaint.color = 0xFF71667A.toInt(); footpadPaint.strokeWidth = 1.5f * circleScale
            footpadPaint.pathEffect = if (contactUnavailable) footpadUnavailableEffect else null
            canvas.drawPath(footpadPath, footpadPaint); footpadPaint.pathEffect = null
            if (projection.mode == MobileHorizonFootpadRidgeModeDto.ANALOG) {
                val amount = (amountPermille.toFloat() / 1000f).coerceIn(0f, 1f)
                if (amount > 0f) {
                    footpadGlowSegmentPath.reset()
                    footpadMeasure.getSegment(0f, length * amount * padGlowReveal, footpadGlowSegmentPath, true)
                    footpadGlowMatrix.setScale(amount.coerceAtLeast(0.01f), 1f)
                    footpadGlowShader?.setLocalMatrix(footpadGlowMatrix)
                    footpadPaint.shader = footpadGlowShader
                    footpadPaint.strokeWidth = (12f + 18f * amount) * circleScale
                    footpadPaint.alpha = (255 * (.2f + .55f * amount)).roundToInt()
                    footpadPaint.maskFilter = footpadGlowBlur
                    canvas.drawPath(footpadGlowSegmentPath, footpadPaint)
                    footpadPaint.maskFilter = null

                    footpadSegmentPath.reset()
                    footpadMeasure.getSegment(0f, length * amount, footpadSegmentPath, true)
                    footpadPaint.strokeWidth = (3f + 8f * amount) * circleScale
                    footpadPaint.alpha = (255 * (.65f + .35f * amount)).roundToInt()
                    canvas.drawPath(footpadSegmentPath, footpadPaint)
                    for (ripple in 0..2) {
                        val echoExtent = (90f - 9f * ripple) / 100f
                        footpadEchoPath.reset()
                        footpadMeasure.getSegment(0f, length * amount * echoExtent, footpadEchoPath, true)
                        canvas.save()
                        canvas.translate(0f, (10f + ripple * 7f) * sy)
                        footpadPaint.strokeWidth = 2f * circleScale
                        footpadPaint.alpha = (255f * .8f * amount / (ripple + 1)).roundToInt()
                        canvas.drawPath(footpadEchoPath, footpadPaint)
                        canvas.restore()
                    }
                    footpadPaint.shader = null
                    footpadPaint.alpha = 255
                }
            }
            canvas.restore()
            val x = if (index == 0) 35f * sx else 355f * sx; val y = offsetY + 436f * sy; val radius = 16f * circleScale
            footpadPaint.style = Paint.Style.FILL; footpadPaint.color = if (active) 0xFFFFF6EC.toInt() else 0xFF181622.toInt(); canvas.drawCircle(x, y, radius, footpadPaint)
            footpadPaint.style = Paint.Style.STROKE
            footpadPaint.color = if (active) 0xFFFFF6EC.toInt() else 0xFFC4BCCF.toInt()
            footpadPaint.strokeWidth = 2f * circleScale
            if (contactUnavailable) footpadPaint.pathEffect = footpadContactEffect
            canvas.drawCircle(x, y, radius, footpadPaint)
            footpadPaint.pathEffect = null
            footpadPaint.style = Paint.Style.FILL; footpadPaint.shader = null; footpadPaint.color = if (active) 0xFF211522.toInt() else 0xFFFFF6EC.toInt(); footpadPaint.textAlign = Paint.Align.CENTER; footpadPaint.textSize = 17f * circleScale; footpadPaint.typeface = FOOTPAD_TYPEFACE; canvas.drawText(if (contactUnavailable) "?" else if (index == 0) "L" else "R", x, y + 6f * sy, footpadPaint)
        }
        side(0, projection.leftGlowPermille, projection.leftContact)
        side(1, projection.rightGlowPermille, projection.rightContact)
        val badgePaint = footpadBadgePaint
        val cx = width * 0.5f
        val baseline = offsetY + 432f * sy
        badgePaint.textSize = 16f * circleScale
        badgePaint.style = Paint.Style.FILL
        badgePaint.setShadowLayer(2.5f * circleScale, 0f, 0f, 0xFF151220.toInt())
        badgePaint.color = HorizonTokens.INK
        canvas.drawText(footpadContactLabel, cx, baseline, badgePaint)
        badgePaint.clearShadowLayer()
    }

    /**
     * Renders all static foreground landscape layers (5 ridges, winter snowy peaks, seasonal flora,
     * foreground valley dots, trail glow, tapered trail, endpoint dot) into a transparent-sky bitmap.
     */
    private fun renderLandscapeBitmap(
        width: Int,
        height: Int,
        scene: SceneGeometry,
        sx: Float,
        sy: Float,
        offsetY: Float,
        circleScale: Float,
    ): Bitmap {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }

        val hills = scene.hillColors

        // Reference-space static geometry (ridges, winter snowy peaks, seasonal flora).
        canvas.save()
        canvas.translate(0f, offsetY)
        canvas.scale(sx, sy)

        for (index in scene.ridgePaths.indices) {
            if (index == scene.ridgePaths.lastIndex) {
                fill.shader = LinearGradient(
                    0f, 337f, 0f, REF_H,
                    hills[index], HorizonTokens.CANVAS,
                    Shader.TileMode.CLAMP,
                )
            } else {
                fill.shader = null
                fill.color = hills[index]
            }
            canvas.drawPath(scene.ridgePaths[index], fill)

            if (index == 0 && season == MobileHorizonSeasonDto.WINTER) {
                fill.shader = null
                fill.color = hills[0]
                canvas.drawPath(SNOWY_PEAK_BASE_PATH, fill)
                fill.color = hills[1]
                canvas.drawPath(SNOWY_PEAK_SHADE_PATH, fill)
                fill.color = if (scene.night) 0xFF90B2DA.toInt() else 0xFFF4F8FF.toInt()
                canvas.drawPath(SNOWY_PEAK_HIGHLIGHT_PATH, fill)
            }
        }
        fill.shader = null

        if (!scene.original) {
            val canopy = scene.canopy
            val evergreens = scene.evergreens
            if (canopy != null) {
                for (side in 0..1) {
                    canvas.save()
                    if (side == 1) {
                        canvas.translate(REF_W, 0f)
                        canvas.scale(-0.79f, 0.9f)
                        canvas.translate(0f, 48f)
                    }
                    fill.color = CANOPY_BRANCH_COLOR
                    canvas.drawPath(CANOPY_BRANCH_PATH, fill)
                    val dots = if (side == 0) canopy.left else canopy.right
                    for (i in 0 until dots.count) {
                        fill.color = dots.color[i]
                        canvas.drawCircle(dots.x[i], dots.y[i], dots.r[i], fill)
                    }
                    canvas.restore()
                }
            } else if (evergreens != null) {
                val showFrost = season == MobileHorizonSeasonDto.WINTER
                val frostColor = if (scene.night) 0xFF759BBB.toInt() else 0xFFD9EFFF.toInt()
                for (side in 0..1) {
                    canvas.save()
                    if (side == 1) {
                        canvas.translate(REF_W, 0f)
                        canvas.scale(-1f, 1f)
                    }
                    val trees = if (side == 0) evergreens.left else evergreens.right
                    for (i in 0 until trees.count) {
                        canvas.save()
                        canvas.translate(trees.x[i], trees.y[i])
                        val s = trees.scale[i]
                        canvas.scale(s, s)
                        fill.color = trees.color[i]
                        canvas.drawPath(PINE_PATH, fill)
                        if (showFrost) {
                            fill.color = frostColor
                            canvas.drawPath(PINE_FROST_PATH, fill)
                        }
                        canvas.restore()
                    }
                    canvas.restore()
                }
            }
        }
        canvas.restore()

        // 55 foreground valley dots (#ffc597, non-day only).
        for (i in 0 until scene.valleyDotCount) {
            fill.color = cockpitColorWithAlpha(FOREGROUND_DOT_COLOR, scene.valleyAlpha[i])
            canvas.drawCircle(
                scene.valleyX[i] * sx,
                offsetY + scene.valleyY[i] * sy,
                (scene.valleyR[i] * circleScale).coerceAtLeast(0.55f),
                fill,
            )
        }

        // Soft glow under the S-shaped light trail.
        stroke.color = cockpitColorWithAlpha(if (scene.original) TRAIL_ORIGINAL_GLOW else scene.accent, 0.65f)
        stroke.strokeWidth = (6f * circleScale).coerceAtLeast(1.5f)
        stroke.maskFilter = BlurMaskFilter((5f * circleScale).coerceAtLeast(1f), BlurMaskFilter.Blur.NORMAL)
        canvas.drawPath(scaledTrailPath, stroke)
        stroke.maskFilter = null

        // Tapered filled S-shaped trail.
        canvas.save()
        canvas.translate(0f, offsetY)
        canvas.scale(sx, sy)
        val trailColors = if (scene.original) {
            TRAIL_COLORS
        } else {
            intArrayOf(0xFFFFF6DC.toInt(), scene.accent, blend(scene.accent, Color.WHITE, 0.2f))
        }
        fill.shader = LinearGradient(
            0f, 347f, 0f, 451f,
            trailColors, TRAIL_STOPS,
            Shader.TileMode.CLAMP,
        )
        canvas.drawPath(TRAIL_FILL_PATH, fill)
        fill.shader = null
        canvas.restore()

        // Glowing endpoint dot at (81, 448).
        val dotX = 81f * sx
        val dotY = offsetY + 448f * sy
        fill.color = cockpitColorWithAlpha(if (scene.original) TRAIL_ORIGINAL_DOT else scene.accent, 0.25f)
        canvas.drawCircle(dotX, dotY, (11f * circleScale).coerceAtLeast(2f), fill)
        fill.color = HorizonTokens.INK
        canvas.drawCircle(dotX, dotY, (5f * circleScale).coerceAtLeast(1f), fill)

        return bitmap
    }

    private class CanopyDots(
        val count: Int,
        val x: FloatArray,
        val y: FloatArray,
        val r: FloatArray,
        val color: IntArray,
    )

    private class CanopyGeometry(
        val left: CanopyDots,
        val right: CanopyDots,
    )

    private class EvergreenTrees(
        val count: Int,
        val x: FloatArray,
        val y: FloatArray,
        val scale: FloatArray,
        val color: IntArray,
    )

    private class EvergreenGeometry(
        val left: EvergreenTrees,
        val right: EvergreenTrees,
    )

    private class SceneGeometry(
        val original: Boolean,
        val day: Boolean,
        val night: Boolean,
        val moon: Boolean,
        val skyColors: IntArray,
        val skyStops: FloatArray?,
        val hillColors: IntArray,
        val accent: Int,
        val celestialX: Float,
        val celestialY: Float,
        val celestialR: Float,
        val crescentPath: Path?,
        val starCount: Int,
        val starX: FloatArray,
        val starY: FloatArray,
        val starR: FloatArray,
        val starAlpha: FloatArray,
        val cloudX: FloatArray,
        val cloudY: FloatArray,
        val cloudScale: FloatArray,
        val birdX: FloatArray,
        val birdY: FloatArray,
        val birdScale: FloatArray,
        val streakX: FloatArray,
        val streakY: FloatArray,
        val streakW: FloatArray,
        val streakH: FloatArray,
        val ridgePaths: Array<Path>,
        val canopy: CanopyGeometry?,
        val evergreens: EvergreenGeometry?,
        val valleyDotCount: Int,
        val valleyX: FloatArray,
        val valleyY: FloatArray,
        val valleyR: FloatArray,
        val valleyAlpha: FloatArray,
        val particleCount: Int,
        val particleX: FloatArray,
        val particleY: FloatArray,
        val particleDelay: FloatArray,
        val particleDuration: FloatArray,
        val particleRadius: FloatArray,
        val particleColor: IntArray,
    )

    private data class RidgePoint(val x: Float, val y: Float)

    private class RidgeLayer(
        val points: List<RidgePoint>,
        val rough: Float,
    )

    private data class CanopyClusterSpec(val x: Float, val y: Float, val size: Float)

    private companion object {
        val FOOTPAD_TYPEFACE: Typeface = Typeface.create("sans-serif-black", Typeface.NORMAL)
        const val REF_W = 390f
        const val REF_H = 470f
        const val HEADER_CROP_Y = 175f
        const val HEADER_CROP_H = 270f
        const val INITIAL_SEED = 177L
        const val PRNG_MULTIPLIER = 16807L
        const val PRNG_MODULUS = 2147483647L
        const val DAY_CLOUD_COUNT = 6
        const val BIRD_COUNT = 5
        const val CLOUD_COUNT = 13
        const val FOREGROUND_DOT_COUNT = 55
        const val EVERGREEN_DISTANT_COUNT = 12
        const val EVERGREEN_TOTAL_PER_SIDE = EVERGREEN_DISTANT_COUNT + 3
        const val CANOPY_CLUSTER_PRIMARY_DOTS = 45
        const val CANOPY_CLUSTER_ACCENT_DOTS = 20
        const val CANOPY_DOTS_PER_CLUSTER = CANOPY_CLUSTER_PRIMARY_DOTS + CANOPY_CLUSTER_ACCENT_DOTS

        const val DAY_INK = 0xFF102238.toInt()
        const val CRESCENT_COLOR = 0xFFFFF7DF.toInt()
        const val DAY_CLOUD_COLOR = 0xC4FFFEFA.toInt() // #fffefa @ 0.77
        const val BIRD_COLOR = 0xFF29415A.toInt()
        const val CLOUD_STREAK_COLOR = 0x47FFF1BE // #fff1be @ 0.28
        const val CANOPY_BRANCH_COLOR = 0xFF21162A.toInt()
        const val FOREGROUND_DOT_COLOR = 0xFFFFC597.toInt()
        const val FIREFLY_HALO_COLOR = 0xFFFFE680.toInt()
        const val FIREFLY_CORE_COLOR = 0xFFFFF0A6.toInt()
        const val SNOW_PARTICLE_COLOR = 0xFFF6FCFF.toInt()
        const val SPRING_PETAL_COLOR = 0xFFFFCEE6.toInt()
        const val TRAIL_ORIGINAL_GLOW = 0xFFFF805C.toInt()
        const val TRAIL_ORIGINAL_DOT = 0xFFFA7753.toInt()
        const val TRAVELER_COLOR = 0xFFFFFCE8.toInt()

        val DAY_TIMES = setOf(
            MobileHorizonSkyTimeDto.MORNING,
            MobileHorizonSkyTimeDto.NOON,
            MobileHorizonSkyTimeDto.AFTERNOON,
        )
        val CRESCENT_TIMES = setOf(
            MobileHorizonSkyTimeDto.DAWN,
            MobileHorizonSkyTimeDto.DUSK,
        )

        data class Land(val accent: Int, val tint: Int, val hills: IntArray, val leaves: IntArray?)

        fun accentFor(s: MobileHorizonSeasonDto) = LANDSCAPES.getValue(s).accent

        val LANDSCAPES = mapOf(
            MobileHorizonSeasonDto.SPRING to Land(
                accent = 0xFFFFADCA.toInt(),
                tint = 0xFFFFAFCE.toInt(),
                hills = intArrayOf(0xFFECC3D5.toInt(), 0xFF92657C.toInt(), 0xFF624052.toInt(), 0xFF3B2B46.toInt(), 0xFF26182E.toInt()),
                leaves = intArrayOf(0xFFFFDFEB.toInt(), 0xFFF9A5C1.toInt(), 0xFFC45E88.toInt(), 0xFF963E69.toInt()),
            ),
            MobileHorizonSeasonDto.SUMMER to Land(
                accent = 0xFFFFAD83.toInt(),
                tint = 0xFFFFDC89.toInt(),
                hills = intArrayOf(0xFF95CEBF.toInt(), 0xFF429E8B.toInt(), 0xFF1D736C.toInt(), 0xFF115253.toInt(), 0xFF122E38.toInt()),
                leaves = null,
            ),
            MobileHorizonSeasonDto.AUTUMN to Land(
                accent = 0xFFFFC066.toInt(),
                tint = 0xFFFFB95D.toInt(),
                hills = intArrayOf(0xFFFFB946.toInt(), 0xFFD67022.toInt(), 0xFF993916.toInt(), 0xFF622021.toInt(), 0xFF301A27.toInt()),
                leaves = intArrayOf(0xFFFFD876.toInt(), 0xFFFF972A.toInt(), 0xFFE84919.toInt(), 0xFFA32217.toInt()),
            ),
            MobileHorizonSeasonDto.WINTER to Land(
                accent = 0xFFA4E4FF.toInt(),
                tint = 0xFF8BDDFF.toInt(),
                hills = intArrayOf(0xFFD0EBFF.toInt(), 0xFF90B7DE.toInt(), 0xFF537EAF.toInt(), 0xFF2B507E.toInt(), 0xFF172C51.toInt()),
                leaves = null,
            ),
        )

        val CELESTIAL = mapOf(
            MobileHorizonSkyTimeDto.DAWN to floatArrayOf(82f, 228f, 17f),
            MobileHorizonSkyTimeDto.SUNRISE to floatArrayOf(113f, 301f, 49f),
            MobileHorizonSkyTimeDto.MORNING to floatArrayOf(61f, 231f, 32f),
            MobileHorizonSkyTimeDto.NOON to floatArrayOf(211f, 58f, 20f),
            MobileHorizonSkyTimeDto.AFTERNOON to floatArrayOf(327f, 232f, 37f),
            MobileHorizonSkyTimeDto.SUNSET to floatArrayOf(270f, 303f, 57f),
            MobileHorizonSkyTimeDto.DUSK to floatArrayOf(314f, 227f, 21f),
            MobileHorizonSkyTimeDto.NIGHT to floatArrayOf(286f, 242f, 32f),
        )

        val SKY_STARS = mapOf(
            MobileHorizonSkyTimeDto.DAWN to 84,
            MobileHorizonSkyTimeDto.SUNRISE to 18,
            MobileHorizonSkyTimeDto.MORNING to 0,
            MobileHorizonSkyTimeDto.NOON to 0,
            MobileHorizonSkyTimeDto.AFTERNOON to 0,
            MobileHorizonSkyTimeDto.SUNSET to 61,
            MobileHorizonSkyTimeDto.DUSK to 112,
            MobileHorizonSkyTimeDto.NIGHT to 180,
        )

        val SKY_PALETTES = mapOf(
            MobileHorizonSkyTimeDto.DAWN to intArrayOf(0xFF0E193C.toInt(), 0xFF253467.toInt(), 0xFF665494.toInt(), 0xFFE69CA7.toInt(), 0xFFFFDFAB.toInt()),
            MobileHorizonSkyTimeDto.SUNRISE to intArrayOf(0xFF201936.toInt(), 0xFF5C385B.toInt(), 0xFFA0505F.toInt(), 0xFFFFAC66.toInt(), 0xFFFFF5AC.toInt()),
            MobileHorizonSkyTimeDto.MORNING to intArrayOf(0xFF79B9E4.toInt(), 0xFFA9DEF1.toInt(), 0xFFF7EADB.toInt(), 0xFFFFF6D6.toInt(), 0xFFFFF2CF.toInt()),
            MobileHorizonSkyTimeDto.NOON to intArrayOf(0xFF59B9F4.toInt(), 0xFF7DD4F9.toInt(), 0xFFA8E4F7.toInt(), 0xFFCCF6FF.toInt(), 0xFFE3F9FF.toInt()),
            MobileHorizonSkyTimeDto.AFTERNOON to intArrayOf(0xFF84BECC.toInt(), 0xFFA5D0CE.toInt(), 0xFFFFDFA6.toInt(), 0xFFFFCD78.toInt(), 0xFFFFAF5B.toInt()),
            MobileHorizonSkyTimeDto.SUNSET to intArrayOf(0xFF161326.toInt(), 0xFF3C2E54.toInt(), 0xFF9B5873.toInt(), 0xFFFF966E.toInt(), 0xFFFFCC82.toInt()),
            MobileHorizonSkyTimeDto.DUSK to intArrayOf(0xFF0A0B29.toInt(), 0xFF262154.toInt(), 0xFF54347F.toInt(), 0xFFA2539C.toInt(), 0xFFFF906C.toInt()),
            MobileHorizonSkyTimeDto.NIGHT to intArrayOf(0xFF030918.toInt(), 0xFF07122C.toInt(), 0xFF0D2050.toInt(), 0xFF214576.toInt(), 0xFF3D7399.toInt()),
        )

        val HILL_PALETTES = mapOf(
            MobileHorizonSkyTimeDto.DAWN to intArrayOf(0xFFB37798.toInt(), 0xFF755782.toInt(), 0xFF423D68.toInt(), 0xFF282744.toInt(), 0xFF1F1B36.toInt()),
            MobileHorizonSkyTimeDto.SUNRISE to intArrayOf(0xFFF09A62.toInt(), 0xFFB55857.toInt(), 0xFF773850.toInt(), 0xFF4A2748.toInt(), 0xFF2C1F35.toInt()),
            MobileHorizonSkyTimeDto.MORNING to intArrayOf(0xFFA2B9B9.toInt(), 0xFF779B9C.toInt(), 0xFF466E80.toInt(), 0xFF2F485F.toInt(), 0xFF1B293E.toInt()),
            MobileHorizonSkyTimeDto.NOON to intArrayOf(0xFF7BB3CF.toInt(), 0xFF528FAE.toInt(), 0xFF376387.toInt(), 0xFF263F63.toInt(), 0xFF142038.toInt()),
            MobileHorizonSkyTimeDto.AFTERNOON to intArrayOf(0xFFDB9E65.toInt(), 0xFFA27059.toInt(), 0xFF725055.toInt(), 0xFF44364B.toInt(), 0xFF251D34.toInt()),
            MobileHorizonSkyTimeDto.SUNSET to intArrayOf(0xFFDC7565.toInt(), 0xFFA54F5E.toInt(), 0xFF733B56.toInt(), 0xFF452A47.toInt(), 0xFF261D34.toInt()),
            MobileHorizonSkyTimeDto.DUSK to intArrayOf(0xFF995897.toInt(), 0xFF663D80.toInt(), 0xFF392862.toInt(), 0xFF211C42.toInt(), 0xFF181630.toInt()),
            MobileHorizonSkyTimeDto.NIGHT to intArrayOf(0xFF34557E.toInt(), 0xFF243862.toInt(), 0xFF19254B.toInt(), 0xFF121932.toInt(), 0xFF101527.toInt()),
        )

        val SKY_STOPS = floatArrayOf(0f, 0.25f, 0.61f, 0.82f, 1f)
        val DAY_SUN_COLORS = intArrayOf(0xFFFFFFFF.toInt(), 0xFFFFFDE5.toInt())
        val DAY_SUN_STOPS = floatArrayOf(0f, 1f)
        val MOON_COLORS = intArrayOf(0xFFFFFFFF.toInt(), 0xFFD4EDFF.toInt(), 0xFFB5D6FF.toInt())
        val SUN_COLORS = intArrayOf(0xFFFFFECD.toInt(), 0xFFFFE5A1.toInt(), 0xFFFFA36A.toInt())
        val SUN_STOPS = floatArrayOf(0f, 0.5f, 1f)
        val TRAIL_COLORS = intArrayOf(0xFFFFF1BF.toInt(), 0xFFFFAD79.toInt(), 0xFFF76A58.toInt())
        val TRAIL_STOPS = floatArrayOf(0f, 0.5f, 1f)

        // CSS #RRGGBBAA -> Android 0xAARRGGBB: #63ffee00, #58ffd994, #b2ffe393
        val AURORA_COLORS = intArrayOf(0x0063FFEE, 0x9458FFD9.toInt(), 0x93B2FFE3.toInt())
        val AURORA_STOPS = floatArrayOf(0f, 0.5f, 1f)

        val CANOPY_CLUSTERS = listOf(
            CanopyClusterSpec(10f, 348f, 1.25f),
            CanopyClusterSpec(33f, 315f, 1.1f),
            CanopyClusterSpec(68f, 328f, 0.77f),
            CanopyClusterSpec(89f, 311f, 0.56f),
            CanopyClusterSpec(53f, 366f, 0.69f),
            CanopyClusterSpec(80f, 354f, 0.44f),
        )

        val RIDGE_LAYERS = listOf(
            RidgeLayer(
                points = listOf(
                    RidgePoint(0f, 297f), RidgePoint(26f, 284f), RidgePoint(64f, 305f),
                    RidgePoint(110f, 284f), RidgePoint(122f, 288f), RidgePoint(145f, 278f),
                    RidgePoint(173f, 296f), RidgePoint(189f, 292f), RidgePoint(225f, 314f),
                    RidgePoint(248f, 315f), RidgePoint(278f, 309f), RidgePoint(300f, 314f),
                    RidgePoint(344f, 289f), RidgePoint(364f, 297f), RidgePoint(390f, 285f),
                ),
                rough = 1.3f,
            ),
            RidgeLayer(
                points = listOf(
                    RidgePoint(0f, 279f), RidgePoint(51f, 299f), RidgePoint(74f, 292f),
                    RidgePoint(117f, 314f), RidgePoint(145f, 307f), RidgePoint(192f, 326f),
                    RidgePoint(224f, 324f), RidgePoint(259f, 339f), RidgePoint(322f, 311f),
                    RidgePoint(339f, 313f), RidgePoint(390f, 297f),
                ),
                rough = 1.5f,
            ),
            RidgeLayer(
                points = listOf(
                    RidgePoint(0f, 308f), RidgePoint(29f, 314f), RidgePoint(55f, 311f),
                    RidgePoint(77f, 324f), RidgePoint(103f, 322f), RidgePoint(168f, 345f),
                    RidgePoint(212f, 343f), RidgePoint(257f, 352f), RidgePoint(309f, 326f),
                    RidgePoint(323f, 331f), RidgePoint(370f, 305f), RidgePoint(390f, 302f),
                ),
                rough = 1.8f,
            ),
            RidgeLayer(
                points = listOf(
                    RidgePoint(0f, 325f), RidgePoint(28f, 342f), RidgePoint(61f, 343f),
                    RidgePoint(106f, 362f), RidgePoint(145f, 355f), RidgePoint(173f, 363f),
                    RidgePoint(232f, 355f), RidgePoint(250f, 351f), RidgePoint(304f, 342f),
                    RidgePoint(332f, 349f), RidgePoint(390f, 322f),
                ),
                rough = 1.1f,
            ),
            RidgeLayer(
                points = listOf(
                    RidgePoint(0f, 346f), RidgePoint(26f, 356f), RidgePoint(73f, 363f),
                    RidgePoint(139f, 381f), RidgePoint(219f, 370f), RidgePoint(306f, 361f),
                    RidgePoint(390f, 337f),
                ),
                rough = 1.1f,
            ),
        )

        val DAWN_CRESCENT_PATH: Path = buildCrescentPath(17f)
        val DUSK_CRESCENT_PATH: Path = buildCrescentPath(21f)

        // M0 0Q6 -7 23 -6Q32 -19 43 -15Q54 -40 79 -22Q89 -23 97 -11Q118 -12 121 -6Q132 -6 144 0Z
        val CLOUD_PATH: Path = Path().apply {
            moveTo(0f, 0f)
            quadTo(6f, -7f, 23f, -6f)
            quadTo(32f, -19f, 43f, -15f)
            quadTo(54f, -40f, 79f, -22f)
            quadTo(89f, -23f, 97f, -11f)
            quadTo(118f, -12f, 121f, -6f)
            quadTo(132f, -6f, 144f, 0f)
            close()
        }

        // M-7 -2Q-2 -3 0 2Q3 -3 8 -2
        val BIRD_PATH: Path = Path().apply {
            moveTo(-7f, -2f)
            quadTo(-2f, -3f, 0f, 2f)
            quadTo(3f, -3f, 8f, -2f)
        }

        // M-15 75 Q70 52 146 115 T404 38 L402 156 C310 172 267 218 194 205 S98 98 -15 164Z
        val AURORA_A_PATH: Path = Path().apply {
            moveTo(-15f, 75f)
            quadTo(70f, 52f, 146f, 115f)
            quadTo(222f, 178f, 404f, 38f)
            lineTo(402f, 156f)
            cubicTo(310f, 172f, 267f, 218f, 194f, 205f)
            cubicTo(121f, 192f, 98f, 98f, -15f, 164f)
            close()
        }

        // M-10 114 C119 50 141 255 400 126 L400 194 Q279 267 154 208 T-10 213Z
        val AURORA_B_PATH: Path = Path().apply {
            moveTo(-10f, 114f)
            cubicTo(119f, 50f, 141f, 255f, 400f, 126f)
            lineTo(400f, 194f)
            quadTo(279f, 267f, 154f, 208f)
            quadTo(29f, 149f, -10f, 213f)
            close()
        }

        val AURORA_A_SHADER: LinearGradient = RectF().also { AURORA_A_PATH.computeBounds(it, true) }.let { b ->
            LinearGradient(0f, b.top, 0f, b.bottom.coerceAtLeast(b.top + 1f), AURORA_COLORS, AURORA_STOPS, Shader.TileMode.CLAMP)
        }

        val AURORA_B_SHADER: LinearGradient = RectF().also { AURORA_B_PATH.computeBounds(it, true) }.let { b ->
            LinearGradient(0f, b.top, 0f, b.bottom.coerceAtLeast(b.top + 1f), AURORA_COLORS, AURORA_STOPS, Shader.TileMode.CLAMP)
        }

        val SNOWY_PEAK_BASE_PATH: Path = Path().apply {
            moveTo(-8f, 325f)
            lineTo(89f, 245f)
            lineTo(125f, 283f)
            lineTo(145f, 268f)
            lineTo(208f, 333f)
            lineTo(300f, 272f)
            lineTo(321f, 290f)
            lineTo(361f, 244f)
            lineTo(405f, 292f)
            lineTo(405f, 360f)
            lineTo(-8f, 360f)
            close()
        }

        val SNOWY_PEAK_SHADE_PATH: Path = Path().apply {
            moveTo(89f, 245f)
            lineTo(120f, 326f)
            lineTo(173f, 329f)
            lineTo(145f, 268f)
            lineTo(125f, 283f)
            close()

            moveTo(300f, 272f)
            lineTo(334f, 340f)
            lineTo(389f, 317f)
            lineTo(361f, 244f)
            lineTo(321f, 290f)
            close()
        }

        val SNOWY_PEAK_HIGHLIGHT_PATH: Path = Path().apply {
            moveTo(42f, 284f)
            lineTo(89f, 245f)
            lineTo(125f, 283f)
            lineTo(100f, 271f)
            lineTo(106f, 284f)
            lineTo(82f, 260f)
            lineTo(78f, 279f)
            lineTo(73f, 270f)
            close()

            moveTo(125f, 283f)
            lineTo(145f, 268f)
            lineTo(176f, 300f)
            lineTo(145f, 281f)
            lineTo(137f, 293f)
            lineTo(139f, 281f)
            close()

            moveTo(272f, 291f)
            lineTo(300f, 272f)
            lineTo(321f, 290f)
            lineTo(296f, 282f)
            lineTo(292f, 292f)
            lineTo(288f, 286f)
            close()

            moveTo(321f, 290f)
            lineTo(361f, 244f)
            lineTo(392f, 278f)
            lineTo(365f, 259f)
            lineTo(358f, 278f)
            lineTo(354f, 264f)
            close()
        }

        val CANOPY_BRANCH_PATH: Path = Path().apply {
            moveTo(-8f, 453f)
            quadTo(23f, 390f, 10f, 362f)
            lineTo(-5f, 350f)
            lineTo(-5f, 340f)
            lineTo(13f, 357f)
            quadTo(15f, 336f, 34f, 312f)
            lineTo(23f, 342f)
            quadTo(65f, 337f, 93f, 310f)
            quadTo(76f, 335f, 47f, 343f)
            lineTo(54f, 344f)
            lineTo(84f, 347f)
            lineTo(39f, 347f)
            quadTo(10f, 364f, 45f, 370f)
            lineTo(80f, 359f)
            lineTo(45f, 375f)
            lineTo(26f, 374f)
            lineTo(15f, 446f)
            close()
        }

        val PINE_PATH: Path = Path().apply {
            moveTo(0f, -104f)
            lineTo(-8f, -82f)
            lineTo(-4f, -83f)
            lineTo(-14f, -64f)
            lineTo(-8f, -66f)
            lineTo(-19f, -48f)
            lineTo(-11f, -50f)
            lineTo(-24f, -31f)
            lineTo(-14f, -34f)
            lineTo(-29f, -10f)
            lineTo(-3f, -15f)
            lineTo(-2f, 0f)
            lineTo(2f, 0f)
            lineTo(3f, -15f)
            lineTo(29f, -10f)
            lineTo(14f, -34f)
            lineTo(24f, -31f)
            lineTo(11f, -50f)
            lineTo(19f, -48f)
            lineTo(8f, -66f)
            lineTo(14f, -64f)
            lineTo(4f, -83f)
            lineTo(8f, -82f)
            close()
        }

        val PINE_FROST_PATH: Path = Path().apply {
            moveTo(0f, -104f)
            lineTo(-8f, -82f)
            lineTo(-2f, -87f)
            lineTo(2f, -84f)
            lineTo(3f, -89f)
            lineTo(8f, -82f)
            close()

            moveTo(-5f, -80f)
            lineTo(-14f, -64f)
            lineTo(-3f, -70f)
            lineTo(2f, -67f)
            lineTo(4f, -72f)
            lineTo(14f, -64f)
            lineTo(8f, -76f)
            lineTo(1f, -77f)
            close()

            moveTo(-10f, -62f)
            lineTo(-19f, -48f)
            lineTo(-5f, -54f)
            lineTo(0f, -52f)
            lineTo(4f, -56f)
            lineTo(19f, -48f)
            lineTo(12f, -58f)
            lineTo(4f, -58f)
            close()

            moveTo(-14f, -46f)
            lineTo(-24f, -31f)
            lineTo(-5f, -39f)
            lineTo(2f, -36f)
            lineTo(7f, -42f)
            lineTo(24f, -31f)
            lineTo(16f, -42f)
            lineTo(6f, -43f)
            close()

            moveTo(-18f, -28f)
            lineTo(-29f, -10f)
            lineTo(-9f, -20f)
            lineTo(-1f, -17f)
            lineTo(9f, -22f)
            lineTo(29f, -10f)
            lineTo(18f, -25f)
            lineTo(6f, -26f)
            close()
        }

        // M-4 1Q0 -5 4 -2Q4 2 -4 1
        val PETAL_PATH: Path = Path().apply {
            moveTo(-4f, 1f)
            quadTo(0f, -5f, 4f, -2f)
            quadTo(4f, 2f, -4f, 1f)
            close()
        }

        // M-4 0L-3 -2L-1 -1L0 -5L2 -2L4 -3L3 0L5 1L0 3Z
        val MAPLE_LEAF_PATH: Path = Path().apply {
            moveTo(-4f, 0f)
            lineTo(-3f, -2f)
            lineTo(-1f, -1f)
            lineTo(0f, -5f)
            lineTo(2f, -2f)
            lineTo(4f, -3f)
            lineTo(3f, 0f)
            lineTo(5f, 1f)
            lineTo(0f, 3f)
            close()
        }

        val TRAIL_CENTER_PATH: Path = Path().apply {
            moveTo(248f, 347f)
            cubicTo(192f, 357f, 323f, 357f, 206f, 367f)
            cubicTo(89f, 377f, 85f, 384f, 164f, 390f)
            cubicTo(243f, 396f, 310f, 408f, 81f, 446f)
        }

        val TRAIL_FILL_PATH: Path = Path().apply {
            moveTo(248f, 347f)
            cubicTo(192f, 357f, 323f, 357f, 206f, 367f)
            cubicTo(89f, 377f, 85f, 384f, 164f, 390f)
            cubicTo(243f, 396f, 310f, 408f, 94f, 448f)
            lineTo(80f, 451f)
            cubicTo(310f, 410f, 215f, 398f, 158f, 393f)
            cubicTo(101f, 388f, 86f, 376f, 205f, 366f)
            cubicTo(324f, 356f, 191f, 357f, 248f, 347f)
            close()
        }

        private fun buildCrescentPath(r: Float): Path = Path().apply {
            // M0 -r a r r 0 1 1 -r r Q(r*0.4) (r*0.15) 0 -r Z
            arcTo(RectF(-r, -r, r, r), -90f, 270f, true)
            quadTo(r * 0.4f, r * 0.15f, 0f, -r)
            close()
        }

        private fun blend(a: Int, b: Int, amount: Float): Int {
            fun channel(shift: Int): Int {
                val start = (a ushr shift) and 255
                val end = (b ushr shift) and 255
                return (start + (end - start) * amount).roundToInt().coerceIn(0, 255)
            }
            return Color.argb(255, channel(16), channel(8), channel(0))
        }

        private fun lerp(a: Float, b: Float, t: Float): Float = a + (b - a) * t

        private fun easeInOut(t: Float): Float {
            val c = t.coerceIn(0f, 1f)
            return c * c * (3f - 2f * c)
        }

        private fun alternateProgress(timeSeconds: Float, durationSeconds: Float): Float {
            val period = durationSeconds * 2f
            val cycle = ((timeSeconds % period) + period) % period
            return if (cycle <= durationSeconds) cycle / durationSeconds else (period - cycle) / durationSeconds
        }

        private fun fallOpacity(u: Float): Float = when {
            u < 0.17f -> 0.95f * (u / 0.17f)
            u < 0.70f -> lerp(0.95f, 0.83f, (u - 0.17f) / 0.53f)
            else -> lerp(0.83f, 0f, (u - 0.70f) / 0.30f)
        }

        private fun fallTx(u: Float): Float = when {
            u < 0.42f -> lerp(0f, 19f, u / 0.42f)
            u < 0.70f -> lerp(19f, 9f, (u - 0.42f) / 0.28f)
            else -> lerp(9f, 41f, (u - 0.70f) / 0.30f)
        }

        private fun fallTy(u: Float): Float = when {
            u < 0.42f -> lerp(0f, 61f, u / 0.42f)
            u < 0.70f -> lerp(61f, 99f, (u - 0.42f) / 0.28f)
            else -> lerp(99f, 148f, (u - 0.70f) / 0.30f)
        }

        private fun fallRotationDeg(u: Float): Float = when {
            u < 0.42f -> lerp(0f, 145f, u / 0.42f)
            u < 0.70f -> lerp(145f, 247f, (u - 0.42f) / 0.28f)
            else -> lerp(247f, 385f, (u - 0.70f) / 0.30f)
        }

        /**
         * Precomputes every deterministic PRNG element in the exact call order of `landscape()`
         * in `docs/mockups/ride-cockpit/horizon-drive.html`.
         */
        private fun buildSceneGeometry(
            season: MobileHorizonSeasonDto,
            skyTime: MobileHorizonSkyTimeDto,
        ): SceneGeometry {
            val land = LANDSCAPES.getValue(season)
            val original = season == MobileHorizonSeasonDto.SUMMER && skyTime == MobileHorizonSkyTimeDto.SUNSET
            val day = skyTime in DAY_TIMES
            val night = skyTime == MobileHorizonSkyTimeDto.NIGHT
            val crescent = skyTime in CRESCENT_TIMES
            val moon = crescent || night

            val skyBase = SKY_PALETTES.getValue(skyTime)
            val skyColors = IntArray(skyBase.size) { i ->
                var blended = blend(
                    skyBase[i],
                    land.tint,
                    if (original) 0f else (i + 1) * if (night) 0.009f else 0.042f,
                )
                if (!day && i == 2) blended = blend(blended, 0xFF191035.toInt(), 0.24f)
                blended
            }
            val skyStops = if (day) null else SKY_STOPS

            val hillBase = HILL_PALETTES.getValue(skyTime)
            val hillWeight = when {
                original -> 0f
                night -> 0.24f
                day -> 0.75f
                skyTime == MobileHorizonSkyTimeDto.DUSK -> 0.35f
                else -> 0.5f
            }
            val hillColors = IntArray(hillBase.size) { i -> blend(hillBase[i], land.hills[i], hillWeight) }

            val celestial = CELESTIAL.getValue(skyTime)
            val crescentPath = when (skyTime) {
                MobileHorizonSkyTimeDto.DAWN -> DAWN_CRESCENT_PATH
                MobileHorizonSkyTimeDto.DUSK -> DUSK_CRESCENT_PATH
                else -> null
            }

            var seed = INITIAL_SEED
            fun nextRand(): Double {
                seed = (seed * PRNG_MULTIPLIER) % PRNG_MODULUS
                return seed.toDouble() / PRNG_MODULUS.toDouble()
            }

            // 1. Stars (lighting -> starlight)
            val starCount = SKY_STARS.getValue(skyTime)
            val starX = FloatArray(starCount)
            val starY = FloatArray(starCount)
            val starR = FloatArray(starCount)
            val starAlpha = FloatArray(starCount)
            val starMaxY = if (night) 310.0 else 225.0
            val starRSpread = if (night) 1.0 else 0.66
            val starASpread = if (night) 0.84 else 0.5
            for (i in 0 until starCount) {
                starX[i] = (nextRand() * REF_W).toFloat()
                starY[i] = (nextRand() * starMaxY).toFloat()
                starR[i] = (0.35 + nextRand() * starRSpread).toFloat()
                starAlpha[i] = (0.1 + nextRand() * starASpread).toFloat()
            }

            // 2. Daytime clouds + birds, OR non-night twilight cloud streaks.
            val cloudX = FloatArray(if (day) DAY_CLOUD_COUNT else 0)
            val cloudY = FloatArray(if (day) DAY_CLOUD_COUNT else 0)
            val cloudScale = FloatArray(if (day) DAY_CLOUD_COUNT else 0)
            val birdX = FloatArray(if (day) BIRD_COUNT else 0)
            val birdY = FloatArray(if (day) BIRD_COUNT else 0)
            val birdScale = FloatArray(if (day) BIRD_COUNT else 0)
            val streakCount = if (!day && !night) CLOUD_COUNT else 0
            val streakX = FloatArray(streakCount)
            val streakY = FloatArray(streakCount)
            val streakW = FloatArray(streakCount)
            val streakH = FloatArray(streakCount)

            if (day) {
                val shift = when (skyTime) {
                    MobileHorizonSkyTimeDto.MORNING -> 65f
                    MobileHorizonSkyTimeDto.AFTERNOON -> -80f
                    else -> 0f
                }
                for (i in 0 until DAY_CLOUD_COUNT) {
                    cloudX[i] = -93f + i * 81f + shift
                    cloudY[i] = (235.0 + nextRand() * 55.0).toFloat()
                    cloudScale[i] = (0.46 + nextRand() * 0.76).toFloat()
                }
                val birdBaseX = if (skyTime == MobileHorizonSkyTimeDto.MORNING) 256f else 91f
                for (i in 0 until BIRD_COUNT) {
                    birdX[i] = birdBaseX + i * 13f
                    birdY[i] = (245.0 + abs(2 - i) * 5.0 + nextRand() * 5.0).toFloat()
                    birdScale[i] = (0.52 + nextRand() * 0.64).toFloat()
                }
            } else if (!night) {
                for (i in 0 until CLOUD_COUNT) {
                    streakX[i] = (nextRand() * 350.0).toFloat()
                    streakY[i] = (236.0 + nextRand() * 81.0).toFloat()
                    streakW[i] = (32.0 + nextRand() * 98.0).toFloat()
                    streakH[i] = (0.45 + nextRand() * 1.4).toFloat()
                }
            }

            // 3. Five deterministic mountain ridges.
            val ridgePaths = Array(RIDGE_LAYERS.size) { layerIndex ->
                val layer = RIDGE_LAYERS[layerIndex]
                val pts = layer.points
                Path().apply {
                    moveTo(-2f, REF_H)
                    for (j in 1 until pts.size) {
                        val x = pts[j - 1].x.toDouble()
                        val y = pts[j - 1].y.toDouble()
                        val b = pts[j].x.toDouble()
                        val h = pts[j].y.toDouble()
                        var u = x
                        while (u < b) {
                            val v = y + ((h - y) * (u - x)) / (b - x) +
                                layer.rough * (sin(u / 6.0) + 0.45 * sin(u / 2.0) + nextRand() * 1.4)
                            lineTo(u.toFloat(), v.toFloat())
                            u += 1.5
                        }
                    }
                    lineTo(392f, 405f)
                    lineTo(392f, REF_H)
                    close()
                }
            }

            // 4. Non-original seasonal flora (canopy for Spring/Autumn, evergreens for Summer/Winter).
            var canopy: CanopyGeometry? = null
            var evergreens: EvergreenGeometry? = null
            if (!original) {
                val rawLeaves = land.leaves
                if (rawLeaves != null) {
                    val spring = season == MobileHorizonSeasonDto.SPRING
                    val leafBlend = if (night) 0.53f else 0.06f
                    val leaves = IntArray(rawLeaves.size) { i -> blend(rawLeaves[i], hillColors[4], leafBlend) }
                    val totalPerSide = CANOPY_CLUSTERS.size * CANOPY_DOTS_PER_CLUSTER
                    fun buildSide(): CanopyDots {
                        val dx = FloatArray(totalPerSide)
                        val dy = FloatArray(totalPerSide)
                        val dr = FloatArray(totalPerSide)
                        val dc = IntArray(totalPerSide)
                        var idx = 0
                        for (cluster in CANOPY_CLUSTERS) {
                            val cx = cluster.x
                            val cy = cluster.y
                            val size = cluster.size
                            for (k in 0 until CANOPY_CLUSTER_PRIMARY_DOTS) {
                                val a = nextRand() * Math.PI * 2.0
                                val r = sqrt(nextRand())
                                val u = r * cos(a) * 23.0
                                val v = r * sin(a) * 16.0
                                val level = floor((v + 16.0) / 10.0 + nextRand() * 0.8).toInt().coerceIn(0, 3)
                                val dotR = (if (spring) 3.4 else 4.5) + nextRand() * 3.8
                                dx[idx] = (cx + u * size).toFloat()
                                dy[idx] = (cy + v * size).toFloat()
                                dr[idx] = (dotR * size).toFloat()
                                dc[idx] = leaves[level]
                                idx++
                            }
                            for (k in 0 until CANOPY_CLUSTER_ACCENT_DOTS) {
                                val u = nextRand() * 46.0 - 23.0
                                val v = nextRand() * 22.0 - 15.0
                                val dotR = nextRand() * 1.5 + 0.8
                                dx[idx] = (cx + u * size).toFloat()
                                dy[idx] = (cy + v * size).toFloat()
                                dr[idx] = (dotR * size).toFloat()
                                dc[idx] = leaves[0]
                                idx++
                            }
                        }
                        return CanopyDots(totalPerSide, dx, dy, dr, dc)
                    }
                    canopy = CanopyGeometry(left = buildSide(), right = buildSide())
                } else {
                    fun buildSide(sideIndex: Int): EvergreenTrees {
                        val tx = FloatArray(EVERGREEN_TOTAL_PER_SIDE)
                        val ty = FloatArray(EVERGREEN_TOTAL_PER_SIDE)
                        val ts = FloatArray(EVERGREEN_TOTAL_PER_SIDE)
                        val tc = IntArray(EVERGREEN_TOTAL_PER_SIDE)
                        for (j in 0 until EVERGREEN_DISTANT_COUNT) {
                            tx[j] = j * 8f
                            ty[j] = (377.0 + nextRand() * 15.0).toFloat()
                            ts[j] = (0.15 + nextRand() * 0.35).toFloat()
                            tc[j] = hillColors[3]
                        }
                        tx[12] = 49f; ty[12] = 404f; ts[12] = 0.68f; tc[12] = hillColors[4]
                        tx[13] = 11f; ty[13] = 426f; ts[13] = if (sideIndex == 1) 1.24f else 1.04f; tc[13] = 0xFF111B28.toInt()
                        tx[14] = 73f; ty[14] = 399f; ts[14] = 0.39f; tc[14] = 0xFF121625.toInt()
                        return EvergreenTrees(EVERGREEN_TOTAL_PER_SIDE, tx, ty, ts, tc)
                    }
                    evergreens = EvergreenGeometry(left = buildSide(0), right = buildSide(1))
                }
            }

            // 5. Foreground valley dots (non-day only: 55 dots).
            val valleyDotCount = if (day) 0 else FOREGROUND_DOT_COUNT
            val valleyX = FloatArray(valleyDotCount)
            val valleyY = FloatArray(valleyDotCount)
            val valleyR = FloatArray(valleyDotCount)
            val valleyAlpha = FloatArray(valleyDotCount)
            for (i in 0 until valleyDotCount) {
                val x = nextRand() * REF_W
                val y = 360.0 + nextRand() * 15.0 - abs(x - 180.0) * 0.095
                valleyX[i] = x.toFloat()
                valleyY[i] = y.toFloat()
                valleyR[i] = (0.35 + nextRand() * 0.85).toFloat()
                valleyAlpha[i] = (0.32 + nextRand() * 0.64).toFloat()
            }

            // 6. Seasonal particles (Winter 56, Summer 18, Spring/Autumn 23).
            val summer = season == MobileHorizonSeasonDto.SUMMER
            val winter = season == MobileHorizonSeasonDto.WINTER
            val particleCount = if (winter) 56 else if (summer) 18 else 23
            val particleX = FloatArray(particleCount)
            val particleY = FloatArray(particleCount)
            val particleDelay = FloatArray(particleCount)
            val particleDuration = FloatArray(particleCount)
            val particleRadius = FloatArray(particleCount)
            val particleColor = IntArray(particleCount)
            val autumnLeaves = land.leaves
            for (i in 0 until particleCount) {
                val x = nextRand() * 420.0 - 35.0
                val y = when {
                    summer -> 365.0 + nextRand() * 84.0
                    winter -> 276.0 + nextRand() * 40.0
                    else -> 300.0 + nextRand() * 17.0
                }
                val delay = ((nextRand() * 12.0) * 100.0).roundToInt() / 100f
                val duration = ((4.0 + nextRand() * 6.0) * 100.0).roundToInt() / 100f
                particleX[i] = x.roundToInt().toFloat()
                particleY[i] = y.roundToInt().toFloat()
                particleDelay[i] = delay
                particleDuration[i] = duration
                if (winter) {
                    particleRadius[i] = (0.6 + nextRand() * 1.4).toFloat()
                    particleColor[i] = SNOW_PARTICLE_COLOR
                } else if (summer) {
                    particleColor[i] = FIREFLY_CORE_COLOR
                } else if (season == MobileHorizonSeasonDto.SPRING) {
                    particleColor[i] = SPRING_PETAL_COLOR
                } else {
                    particleColor[i] = autumnLeaves?.get(i % 3) ?: land.accent
                }
            }

            return SceneGeometry(
                original = original,
                day = day,
                night = night,
                moon = moon,
                skyColors = skyColors,
                skyStops = skyStops,
                hillColors = hillColors,
                accent = land.accent,
                celestialX = celestial[0],
                celestialY = celestial[1],
                celestialR = celestial[2],
                crescentPath = crescentPath,
                starCount = starCount,
                starX = starX,
                starY = starY,
                starR = starR,
                starAlpha = starAlpha,
                cloudX = cloudX,
                cloudY = cloudY,
                cloudScale = cloudScale,
                birdX = birdX,
                birdY = birdY,
                birdScale = birdScale,
                streakX = streakX,
                streakY = streakY,
                streakW = streakW,
                streakH = streakH,
                ridgePaths = ridgePaths,
                canopy = canopy,
                evergreens = evergreens,
                valleyDotCount = valleyDotCount,
                valleyX = valleyX,
                valleyY = valleyY,
                valleyR = valleyR,
                valleyAlpha = valleyAlpha,
                particleCount = particleCount,
                particleX = particleX,
                particleY = particleY,
                particleDelay = particleDelay,
                particleDuration = particleDuration,
                particleRadius = particleRadius,
                particleColor = particleColor,
            )
        }
    }
}

/** Canvas power instrument with a stable zero point and Rust-projected signed magnitude. */
internal class HorizonPowerFlowView(context: Context) : View(context) {
    private val spScale = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, 1f, resources.displayMetrics)
    private val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        textAlign = Paint.Align.LEFT
        letterSpacing = -0.02f
    }
    private val numPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = cockpitSemiboldTypeface()
        textAlign = Paint.Align.LEFT
        letterSpacing = -0.045f
        fontFeatureSettings = "tnum"
    }
    private val unitPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        textAlign = Paint.Align.LEFT
        letterSpacing = -0.01f
    }
    private val railPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val tickPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
    }
    private val pulsePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
    }
    private val orbPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val trackRect = RectF()
    private var projection: MobileHorizonPowerFlowDto? = null
    private var summary = context.getString(R.string.ride_horizon_power_label)
    private var reading = "—"
    private var numberText = reading
    private var unitText = ""
    private var signalLost = false
    private var flowPulseProgress = 1f
    private var flowPulseOpacity = 1f
    private var flowAnimator: ValueAnimator? = null

    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        minimumHeight = (108f * resources.displayMetrics.density).roundToInt()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val defaultHeight = suggestedMinimumHeight
        val width = resolveSize(suggestedMinimumWidth, widthMeasureSpec)
        val height = resolveSize(defaultHeight, heightMeasureSpec)
        setMeasuredDimension(width, height)
    }

    fun update(value: MobileHorizonPowerFlowDto?, text: String, signalLost: Boolean = false) {
        projection = value
        this.signalLost = signalLost
        summary = if (signalLost) context.getString(R.string.ride_horizon_power_label) else when (value?.state) {
            MobileHorizonPowerFlowStateDto.DRAW -> context.getString(R.string.ride_horizon_power_draw)
            MobileHorizonPowerFlowStateDto.COASTING -> context.getString(R.string.ride_horizon_power_coasting)
            MobileHorizonPowerFlowStateDto.REGEN -> context.getString(R.string.ride_horizon_power_regen)
            MobileHorizonPowerFlowStateDto.CHARGING -> context.getString(R.string.ride_horizon_power_charging)
            MobileHorizonPowerFlowStateDto.IDLE -> context.getString(R.string.ride_horizon_power_idle_draw)
            MobileHorizonPowerFlowStateDto.STOPPED_ZERO -> context.getString(R.string.ride_horizon_power_stopped)
            MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION -> context.getString(R.string.ride_horizon_power_label)
            MobileHorizonPowerFlowStateDto.UNAVAILABLE, null -> context.getString(R.string.ride_horizon_power_label)
        }
        reading = if (signalLost) "—" else text
        val splitAt = reading.lastIndexOf(' ')
        numberText = if (splitAt > 0) reading.substring(0, splitAt) else reading
        unitText = if (splitAt > 0) reading.substring(splitAt + 1) else ""
        val stateDetail = if (signalLost) context.getString(R.string.ride_horizon_power_signal_lost) else when (value?.state) {
            MobileHorizonPowerFlowStateDto.CHARGING -> context.getString(R.string.ride_horizon_power_external)
            MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION -> context.getString(R.string.ride_horizon_power_flow_unavailable)
            MobileHorizonPowerFlowStateDto.UNAVAILABLE, null -> context.getString(R.string.ride_horizon_power_flow_unavailable)
            else -> null
        }
        contentDescription = if (stateDetail == null) "$summary, $reading" else "$summary, $reading, $stateDetail"
        syncFlowAnimator()
        invalidate()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        syncFlowAnimator()
    }

    override fun onDetachedFromWindow() {
        stopFlowAnimator()
        super.onDetachedFromWindow()
    }

    override fun onVisibilityChanged(changedView: View, visibility: Int) {
        super.onVisibilityChanged(changedView, visibility)
        syncFlowAnimator()
    }

    override fun onWindowVisibilityChanged(visibility: Int) {
        super.onWindowVisibilityChanged(visibility)
        syncFlowAnimator()
    }

    private fun syncFlowAnimator() {
        val state = projection?.state
        val magnitude = projection?.normalizedMagnitudePermille ?: 0.toUShort()
        val hasDirectionalPower = !signalLost && magnitude > 0.toUShort() && (
            state == MobileHorizonPowerFlowStateDto.DRAW ||
                state == MobileHorizonPowerFlowStateDto.REGEN ||
                state == MobileHorizonPowerFlowStateDto.IDLE
            )
        if (!isAttachedToWindow || !isShown || !ValueAnimator.areAnimatorsEnabled() || !hasDirectionalPower) {
            stopFlowAnimator()
            flowPulseProgress = 1f
            flowPulseOpacity = 1f
            return
        }
        if (flowAnimator != null) return

        flowPulseProgress = 0.05f
        flowPulseOpacity = 0f
        flowAnimator = ValueAnimator.ofFloat(0f, 1f).apply {
            duration = 1_700L
            repeatCount = ValueAnimator.INFINITE
            interpolator = android.view.animation.LinearInterpolator()
            addUpdateListener { animator ->
                if (!isAttachedToWindow || !isShown || !ValueAnimator.areAnimatorsEnabled()) {
                    stopFlowAnimator()
                    flowPulseProgress = 1f
                    flowPulseOpacity = 1f
                    invalidate()
                    return@addUpdateListener
                }
                val progress = animator.animatedFraction.coerceIn(0f, 1f)
                val ease = PathInterpolator(0.42f, 0f, 0.58f, 1f)
                flowPulseProgress = 0.05f + 0.95f * ease.getInterpolation(progress)
                flowPulseOpacity = if (progress < 0.3f) {
                    ease.getInterpolation(progress / 0.3f)
                } else {
                    1f - ease.getInterpolation((progress - 0.3f) / 0.7f)
                }.coerceIn(0f, 1f)
                invalidate()
            }
            start()
        }
    }

    private fun stopFlowAnimator() {
        flowAnimator?.cancel()
        flowAnimator = null
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return

        val density = resources.displayMetrics.density
        val paddingTop = 2f * density
        val paddingBottom = 0f
        val trackAreaHeight = 18f * density
        val trackTopGap = 2f * density
        val trackY = h - paddingBottom - trackAreaHeight / 2f
        val valueBottom = h - paddingBottom - trackAreaHeight - trackTopGap

        val state = projection?.state
        val activeColor = if (signalLost) HorizonTokens.INK else when (state) {
            MobileHorizonPowerFlowStateDto.DRAW -> DRAW_COLOR
            MobileHorizonPowerFlowStateDto.REGEN -> REGEN_COLOR
            MobileHorizonPowerFlowStateDto.IDLE -> DRAW_COLOR
            else -> HorizonTokens.INK
        }
        val labelColor = if (signalLost) HorizonTokens.INK else when (state) {
            MobileHorizonPowerFlowStateDto.DRAW -> DRAW_COLOR
            MobileHorizonPowerFlowStateDto.REGEN -> REGEN_COLOR
            MobileHorizonPowerFlowStateDto.IDLE -> DRAW_COLOR
            MobileHorizonPowerFlowStateDto.STOPPED_ZERO,
            MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION,
            MobileHorizonPowerFlowStateDto.UNAVAILABLE, null,
            -> HorizonTokens.INK
            else -> HorizonTokens.INK
        }

        // Top label aligned to the same 2dp top inset and 15.5sp muted/active scale as HorizonBatteryView.
        labelPaint.textSize = fittedCanvasTextSize(
            summary,
            15.5f * spScale,
            10f * density,
            w,
            (valueBottom - paddingTop).coerceAtLeast(1f) * 0.36f,
        )
        labelPaint.color = labelColor
        val labelMetrics = labelPaint.fontMetrics
        val labelBaseline = paddingTop - labelMetrics.ascent
        val labelBottom = labelBaseline + labelMetrics.descent
        canvas.drawText(ellipsizeCanvasText(summary, labelPaint, w), 0f, labelBaseline, labelPaint)

        // Split display value into bold display numeral (46sp) and smaller inline unit (21sp).
        val baseNumSize = 46f * spScale
        val baseUnitSize = 21f * spScale
        val unitGap = 4f * density
        numPaint.textSize = baseNumSize
        unitPaint.textSize = baseUnitSize

        val availHeight = (valueBottom - labelBottom).coerceAtLeast(1f)
        val rawNumMetrics = numPaint.fontMetrics
        val rawHeight = (rawNumMetrics.descent - rawNumMetrics.ascent).coerceAtLeast(1f)
        val hScale = if (rawHeight > availHeight) availHeight / rawHeight else 1f
        val rawWidth = numPaint.measureText(numberText) +
            if (unitText.isNotEmpty()) unitGap + unitPaint.measureText(unitText) else 0f
        val wScale = if (rawWidth > w) w / rawWidth else 1f
        val fitScale = minOf(hScale, wScale).coerceIn(0.01f, 1f)

        numPaint.textSize = baseNumSize * fitScale
        unitPaint.textSize = baseUnitSize * fitScale
        numPaint.color = activeColor
        unitPaint.color = activeColor

        val fittedMetrics = numPaint.fontMetrics
        val valueBaseline = valueBottom - fittedMetrics.descent
        canvas.drawText(numberText, 0f, valueBaseline, numPaint)
        if (unitText.isNotEmpty()) {
            val unitX = numPaint.measureText(numberText) + unitGap * fitScale
            canvas.drawText(unitText, unitX, valueBaseline, unitPaint)
        }

        // 8dp centered flow rail on the same vertical center as HorizonBatteryView's bar.
        val barH = 8f * density
        val radius = barH / 2f
        val cx = w / 2f
        val halfSpan = (cx - 2f * density).coerceAtLeast(1f)
        val magnitude = (projection?.normalizedMagnitudePermille?.toFloat()?.div(1000f) ?: 0f).coerceIn(0f, 1f)
        val activeFlow = state == MobileHorizonPowerFlowStateDto.DRAW ||
            state == MobileHorizonPowerFlowStateDto.REGEN ||
            state == MobileHorizonPowerFlowStateDto.IDLE
        val measuredZero = state == MobileHorizonPowerFlowStateDto.COASTING ||
            state == MobileHorizonPowerFlowStateDto.STOPPED_ZERO
        val unavailableDetail = if (signalLost) context.getString(R.string.ride_horizon_power_signal_lost) else when (state) {
            MobileHorizonPowerFlowStateDto.CHARGING -> context.getString(R.string.ride_horizon_power_external)
            MobileHorizonPowerFlowStateDto.UNKNOWN_DIRECTION -> context.getString(R.string.ride_horizon_power_flow_unavailable)
            MobileHorizonPowerFlowStateDto.UNAVAILABLE, null -> context.getString(R.string.ride_horizon_power_flow_unavailable)
            else -> null
        }

        if (!signalLost && (activeFlow || measuredZero)) {
            drawMeasuredRail(canvas, state, magnitude, cx, halfSpan, trackY, radius, activeColor, density)
        } else if (unavailableDetail != null) {
            labelPaint.textSize = fittedCanvasTextSize(unavailableDetail, 13f * spScale, 9f * density, w, trackAreaHeight * 0.78f)
            labelPaint.color = HorizonTokens.MUTED
            labelPaint.textAlign = Paint.Align.LEFT
            val metrics = labelPaint.fontMetrics
            val baseline = trackY - (metrics.ascent + metrics.descent) / 2f
            canvas.drawText(ellipsizeCanvasText(unavailableDetail, labelPaint, w), 0f, baseline, labelPaint)
        }
    }

    private fun fittedCanvasTextSize(
        text: String,
        requested: Float,
        minimum: Float,
        maxWidth: Float,
        maxHeight: Float = Float.POSITIVE_INFINITY,
    ): Float {
        labelPaint.textSize = requested
        val measuredWidth = labelPaint.measureText(text)
        val metrics = labelPaint.fontMetrics
        val measuredHeight = (metrics.descent - metrics.ascent).coerceAtLeast(1f)
        val widthScale = if (measuredWidth > maxWidth && measuredWidth > 0f) maxWidth / measuredWidth else 1f
        val heightScale = if (measuredHeight > maxHeight && measuredHeight > 0f) maxHeight / measuredHeight else 1f
        return (requested * minOf(widthScale, heightScale)).coerceAtLeast(minimum)
    }

    private fun ellipsizeCanvasText(text: String, paint: Paint, maxWidth: Float): String {
        if (paint.measureText(text) <= maxWidth) return text
        val ellipsis = "…"
        if (paint.measureText(ellipsis) >= maxWidth) return ""
        var end = text.length
        while (end > 0 && paint.measureText(text.substring(0, end) + ellipsis) > maxWidth) end--
        return text.substring(0, end).trimEnd() + ellipsis
    }

    private fun drawMeasuredRail(
        canvas: Canvas,
        state: MobileHorizonPowerFlowStateDto?,
        magnitude: Float,
        centerX: Float,
        halfSpan: Float,
        trackY: Float,
        radius: Float,
        activeColor: Int,
        density: Float,
    ) {
        trackRect.set(0f, trackY - radius, centerX * 2f, trackY + radius)
        railPaint.color = HorizonTokens.TRACK
        canvas.drawRoundRect(trackRect, radius, radius, railPaint)

        val endX = when (state) {
            MobileHorizonPowerFlowStateDto.DRAW,
            MobileHorizonPowerFlowStateDto.IDLE,
            -> centerX + halfSpan * magnitude
            MobileHorizonPowerFlowStateDto.REGEN -> centerX - halfSpan * magnitude
            MobileHorizonPowerFlowStateDto.COASTING,
            MobileHorizonPowerFlowStateDto.STOPPED_ZERO,
            -> centerX
            else -> return
        }
        val hasDirectionalPower = state in setOf(
            MobileHorizonPowerFlowStateDto.DRAW,
            MobileHorizonPowerFlowStateDto.REGEN,
            MobileHorizonPowerFlowStateDto.IDLE,
        ) && magnitude > 0f
        if (hasDirectionalPower) {
            val left = minOf(centerX, endX)
            val right = maxOf(centerX, endX)
            trackRect.set(left, trackY - radius, right, trackY + radius)
            railPaint.color = activeColor
            canvas.drawRoundRect(trackRect, radius, radius, railPaint)
        }

        // Stable zero tick (18dp tall ivory line).
        tickPaint.color = HorizonTokens.INK
        tickPaint.strokeWidth = 2f * density
        canvas.drawLine(centerX, trackY - 9f * density, centerX, trackY + 9f * density, tickPaint)

        if (hasDirectionalPower) {
            drawFlowPulse(canvas, centerX, endX, trackY, density)
            drawFlowOrb(canvas, endX, trackY, activeColor, density)
        }
    }

    private fun drawFlowPulse(canvas: Canvas, centerX: Float, endX: Float, y: Float, density: Float) {
        val animated = flowAnimator != null
        val progress = if (animated) flowPulseProgress else 1f
        pulsePaint.color = HorizonTokens.INK
        pulsePaint.alpha = (255f * if (animated) flowPulseOpacity else 1f).roundToInt().coerceIn(0, 255)
        pulsePaint.strokeWidth = 3f * density
        val pulseEndX = centerX + (endX - centerX) * progress
        canvas.drawLine(centerX, y, pulseEndX, y, pulsePaint)
        pulsePaint.alpha = 255
    }

    private fun drawFlowOrb(canvas: Canvas, x: Float, y: Float, color: Int, density: Float) {
        orbPaint.style = Paint.Style.FILL
        orbPaint.color = cockpitColorWithAlpha(color, 0.22f)
        canvas.drawCircle(x, y, 12f * density, orbPaint)
        orbPaint.color = HorizonTokens.INK
        canvas.drawCircle(x, y, 5f * density, orbPaint)
        orbPaint.color = color
        orbPaint.style = Paint.Style.STROKE
        orbPaint.strokeWidth = 2f * density
        canvas.drawCircle(x, y, 5f * density, orbPaint)
    }

    private companion object {
        const val DRAW_COLOR = 0xFFFFAC76.toInt()
        const val REGEN_COLOR = 0xFF69E7D0.toInt()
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
        maxLines = 2
        ellipsize = TextUtils.TruncateAt.END
    }
    private val percentView = TextView(context).apply {
        text = context.getString(R.string.unavailable)
        textSize = 51f
        typeface = cockpitSemiboldTypeface()
        letterSpacing = -0.045f
        fontFeatureSettings = "tnum"
        setTextColor(HorizonTokens.INK)
        gravity = Gravity.END or Gravity.BOTTOM
        includeFontPadding = false
        minimumHeight = ui.dp(HorizonInstrumentPanelView.VALUE_MIN_HEIGHT_DP)
        maxLines = 1
        setHorizontallyScrolling(false)
        setAutoSizeTextTypeUniformWithConfiguration(14, 51, 1, TypedValue.COMPLEX_UNIT_SP)
    }
    private val trackView = BatteryTrackView(context)

    init {
        orientation = VERTICAL
        gravity = Gravity.END
        minimumHeight = ui.dp(HorizonInstrumentPanelView.SUMMARY_MIN_HEIGHT_DP)
        setPadding(0, ui.dp(2), 0, 0)
        tag = "ride.readings.open"
        isClickable = true
        isFocusable = true
        setOnClickListener { onOpenDetails() }
        accessibilityDelegate = HorizonScreenChrome.buttonRoleDelegate

        addView(labelView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        addView(
            percentView,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(HorizonInstrumentPanelView.SUMMARY_LABEL_TO_VALUE_DP)
            },
        )
        addView(
            trackView,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(HorizonInstrumentPanelView.TRACK_AREA_HEIGHT_DP)).apply {
                topMargin = ui.dp(HorizonInstrumentPanelView.SUMMARY_VALUE_TO_TRACK_DP)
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
            val barH = minOf(h, 8f * resources.displayMetrics.density)
            val centerY = h / 2f
            val radius = barH / 2f
            rect.set(0f, centerY - radius, w, centerY + radius)
            paint.color = trackColor
            canvas.drawRoundRect(rect, radius, radius, paint)
            val pct = percent ?: return
            val frac = (pct / 100f).coerceIn(0f, 1f)
            if (frac <= 0f) return
            rect.set(0f, centerY - radius, (w * frac).coerceAtLeast(barH), centerY + radius)
            paint.color = fillColor
            canvas.drawRoundRect(rect, radius, radius, paint)
        }
    }
}

/** Compact PWM headroom readout with its configured alarm threshold marked on the track. */
internal class HorizonHeadroomView(context: Context) : LinearLayout(context) {
    private val label = TextView(context).apply {
        text = context.getString(R.string.pwm_headroom)
        textSize = 15.5f
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        setTextColor(HorizonTokens.MUTED)
        includeFontPadding = false
        maxLines = 2
        ellipsize = TextUtils.TruncateAt.END
    }
    private val value = TextView(context).apply {
        textSize = 51f
        typeface = cockpitSemiboldTypeface()
        letterSpacing = -0.045f
        fontFeatureSettings = "tnum"
        setTextColor(HorizonTokens.INK)
        gravity = Gravity.START or Gravity.BOTTOM
        includeFontPadding = false
        minimumHeight = dp(context, HorizonInstrumentPanelView.VALUE_MIN_HEIGHT_DP)
        maxLines = 1
        setHorizontallyScrolling(false)
        setAutoSizeTextTypeUniformWithConfiguration(14, 51, 1, TypedValue.COMPLEX_UNIT_SP)
    }
    private val track = HeadroomTrack(context)

    init {
        orientation = VERTICAL
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        minimumHeight = dp(context, HorizonInstrumentPanelView.SUMMARY_MIN_HEIGHT_DP)
        setPadding(0, dp(context, 2), 0, 0)
        tag = "euc.ride.headroom"
        addView(label, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        addView(
            value,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(context, HorizonInstrumentPanelView.SUMMARY_LABEL_TO_VALUE_DP)
            },
        )
        addView(
            track,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(context, HorizonInstrumentPanelView.TRACK_AREA_HEIGHT_DP)).apply {
                topMargin = dp(context, HorizonInstrumentPanelView.SUMMARY_VALUE_TO_TRACK_DP)
            },
        )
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
            alert == HorizonAlertLevel.ALARM -> HEADROOM_ALARM_COLOR
            alert == HorizonAlertLevel.CAUTION -> HEADROOM_CAUTION_COLOR
            else -> HorizonTokens.INK
        }
        value.setTextColor(color)
        track.update(available, thresholdPermille.coerceIn(0, 1_000), color, stale)
        contentDescription = if (available == null) {
            context.getString(
                R.string.ride_horizon_headroom_unavailable,
                context.getString(R.string.pwm_headroom),
            )
        } else {
            context.getString(
                R.string.ride_horizon_headroom_alarm_at,
                context.getString(R.string.pwm_headroom),
                value.text,
                ridePermillePercentLabel(thresholdPermille.toLong()).text,
            )
        }
    }

    private class HeadroomTrack(context: Context) : View(context) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        private val rect = RectF()
        private var valuePermille: Int? = null
        private var thresholdPermille = 200
        private var fill = HorizonTokens.INK
        private var stale = false
        fun update(value: Int?, threshold: Int, color: Int, isStale: Boolean) {
            valuePermille = value; thresholdPermille = threshold; fill = color; stale = isStale; invalidate()
        }
        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val w = width.toFloat()
            val h = height.toFloat()
            if (w <= 0f || h <= 0f) return
            val density = resources.displayMetrics.density
            val barH = minOf(h, 8f * density)
            val center = h / 2f
            val radius = barH / 2f
            rect.set(0f, center - radius, w, center + radius)
            paint.color = HorizonTokens.TRACK
            canvas.drawRoundRect(rect, radius, radius, paint)
            if (!stale) {
                val frac = ((valuePermille ?: 0) / 1_000f).coerceIn(0f, 1f)
                if (frac > 0f) {
                    rect.set(0f, center - radius, (w * frac).coerceAtLeast(barH), center + radius)
                    paint.color = fill
                    canvas.drawRoundRect(rect, radius, radius, paint)
                }
            }
            paint.color = HEADROOM_MARKER_COLOR
            val markerW = 2f * density
            val x = (w * (thresholdPermille / 1_000f)).coerceIn(markerW / 2f, w - markerW / 2f)
            canvas.drawRect(x - markerW / 2f, 0f, x + markerW / 2f, h, paint)
        }
    }

    companion object {
        private const val HEADROOM_CAUTION_COLOR = 0xFFFFBD60.toInt()
        private const val HEADROOM_ALARM_COLOR = 0xFFFF766B.toInt()
        private const val HEADROOM_MARKER_COLOR = 0xFFFF7464.toInt()
        private fun dp(context: Context, value: Int) = (value * context.resources.displayMetrics.density).toInt().coerceAtLeast(1)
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
        setSingleLine(false)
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
            glyphView.visibility = VISIBLE
            textView.textSize = 14f
            textView.gravity = Gravity.START or Gravity.CENTER_VERTICAL
            textView.maxLines = 2
            textView.setSingleLine(false)
            textView.maxWidth = Int.MAX_VALUE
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
            glyphView.visibility = GONE
            textView.textSize = 16f
            textView.gravity = Gravity.CENTER
            textView.maxLines = 1
            textView.setSingleLine(true)
            textView.maxWidth = ui.dp(320)
            textView.layoutParams = LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        }
        minimumWidth = ui.dp((message.length * 9 + 42).coerceIn(122, 358))
        layoutParams?.let { params ->
            params.width = minimumWidth
            if (params is android.widget.FrameLayout.LayoutParams) {
                params.gravity = Gravity.TOP or Gravity.CENTER_HORIZONTAL
            }
            params.height = ui.dp(34)
            layoutParams = params
        }
        background = cockpitCardDrawable(context, backgroundColor, backgroundColor, radiusDp = 17f, strokeDp = 0f)
        glyphView.setTint(0xFF241520.toInt(), backgroundColor)
        textView.setTextColor(0xFF241520.toInt())
        textView.text = message
        contentDescription = message
        visibility = VISIBLE
    }

    fun updateHorizon(message: String?, severity: MobileHorizonWarningSeverityDto?) {
        val backgroundColor = when (severity) {
            MobileHorizonWarningSeverityDto.CAUTION -> HorizonTokens.WARNING_CAUTION
            MobileHorizonWarningSeverityDto.CRITICAL -> HorizonTokens.WARNING_ALARM
            null -> {
                updateHorizon(null, HorizonTokens.WARNING_CAUTION)
                return
            }
        }
        updateHorizon(message, backgroundColor)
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
    private var lastCardColor: Int? = null
    private var lastStrokeColor: Int? = null
    private var lastMutedColor: Int? = null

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
                setHorizontallyScrolling(false)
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
        if (lastCardColor != palette.card || lastStrokeColor != palette.stroke) {
            lastCardColor = palette.card
            lastStrokeColor = palette.stroke
            background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 14f)
            dividers.forEach { it.setBackgroundColor(palette.stroke) }
        }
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
        if (lastMutedColor != palette.muted) {
            lastMutedColor = palette.muted
            labels.forEach { it.setTextColor(palette.muted) }
        }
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
    private var lastStyleKey: TileStyleKey? = null
    private val tileViews = linkedMapOf<MobileRideTelemetryTileKindDto, TileSlot>()

    private data class TileStyleKey(
        val card: Int,
        val stroke: Int,
        val muted: Int,
        val ink: Int,
    )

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
                lastStyleKey = null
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
        val rebuilt = signature != activeTileSignature
        if (rebuilt) {
            activeTileSignature = signature
            rebuild(tiles, standardVesc, boardDistances)
            lastStyleKey = null
        }
        val styleKey = TileStyleKey(palette.card, palette.stroke, palette.muted, palette.ink)
        val restyle = rebuilt || lastStyleKey != styleKey
        if (restyle) {
            lastStyleKey = styleKey
        }
        tiles.forEach { tile ->
            val slot = tileViews[tile] ?: return@forEach
            if (restyle) {
                slot.card.background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 12f)
                slot.label.setTextColor(palette.muted)
                slot.value.setTextColor(palette.ink)
            }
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

/** Semicircular charging arc + hero readout (`M50 188 A150 150 0 0 1 340 188`). */
internal class HorizonChargingArcView(context: Context) : View(context) {
    private val trackPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
    }
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
    }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
    }
    private val titlePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
    }
    private val arcPath = Path()
    private val arcMeasure = PathMeasure()
    private val progressPath = Path()
    private var lastWidth = 0
    private var lastHeight = 0
    private var percent: Int? = null
    private var titleText = context.getString(R.string.ride_horizon_power_charging)
    private var arcProgressFraction = 0f
    private var progressAnimator: ValueAnimator? = null
    private var inkColor = HorizonTokens.INK
    private var isDay = false

    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
    }

    fun setSceneInk(ink: Int, day: Boolean) {
        if (inkColor != ink || isDay != day) {
            inkColor = ink
            isDay = day
            invalidate()
        }
    }

    fun setProgress(value: Int?, title: String) {
        val clamped = value?.coerceIn(0, 100)
        val hadPercent = percent != null
        val changed = clamped != percent || titleText != title
        if (!changed) return
        titleText = title
        percent = clamped
        contentDescription = if (clamped == null) {
            context.getString(
                R.string.ride_horizon_charge_accessibility_unavailable,
                titleText,
                context.getString(R.string.ride_horizon_instrument_unavailable),
            )
        } else {
            context.getString(R.string.ride_horizon_charge_accessibility_percent, titleText, clamped)
        }
        val target = (clamped ?: 0) / 100f
        progressAnimator?.cancel()
        progressAnimator = null
        if (hadPercent && isAttachedToWindow && isShown && ValueAnimator.areAnimatorsEnabled()) {
            val start = arcProgressFraction
            progressAnimator = ValueAnimator.ofFloat(start, target).apply {
                duration = 450L
                interpolator = DecelerateInterpolator()
                addUpdateListener { anim ->
                    if (!isAttachedToWindow || !isShown || !ValueAnimator.areAnimatorsEnabled()) {
                        progressAnimator?.cancel()
                        progressAnimator = null
                        arcProgressFraction = target
                        invalidate()
                        return@addUpdateListener
                    }
                    arcProgressFraction = anim.animatedValue as Float
                    invalidate()
                }
                start()
            }
        } else {
            arcProgressFraction = target
            invalidate()
        }
        invalidate()
    }

    override fun onDetachedFromWindow() {
        progressAnimator?.cancel()
        progressAnimator = null
        arcProgressFraction = (percent ?: 0) / 100f
        super.onDetachedFromWindow()
    }

    override fun onVisibilityChanged(changedView: View, visibility: Int) {
        super.onVisibilityChanged(changedView, visibility)
        if (!isShown) {
            progressAnimator?.cancel()
            progressAnimator = null
            arcProgressFraction = (percent ?: 0) / 100f
            invalidate()
        }
    }

    override fun onWindowVisibilityChanged(visibility: Int) {
        super.onWindowVisibilityChanged(visibility)
        if (visibility != VISIBLE) {
            progressAnimator?.cancel()
            progressAnimator = null
            arcProgressFraction = (percent ?: 0) / 100f
            invalidate()
        }
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        val scale = minOf(w / 390f, h / 190f)
        if (lastWidth != width || lastHeight != height) {
            lastWidth = width
            lastHeight = height
            arcPath.reset()
            val radius = 150f * scale
            val cx = w * 0.5f
            val cy = 123f * scale + 38.4057f * scale
            arcPath.addArc(cx - radius, cy - radius, cx + radius, cy + radius, 194.8395f, 150.321f)
            arcMeasure.setPath(arcPath, false)
        }
        val length = arcMeasure.length
        if (length <= 0f) return
        trackPaint.color = cockpitColorWithAlpha(inkColor, 0.19f)
        trackPaint.strokeWidth = maxOf(2.5f, 4f * scale)
        canvas.drawPath(arcPath, trackPaint)

        val frac = (if (ValueAnimator.areAnimatorsEnabled()) arcProgressFraction else (percent ?: 0) / 100f).coerceIn(0f, 1f)
        if (frac > 0.001f) {
            progressPath.reset()
            arcMeasure.getSegment(0f, frac * length, progressPath, true)
            fillPaint.color = if (isDay) 0xFF075958.toInt() else 0xFF86FFE1.toInt()
            fillPaint.strokeWidth = maxOf(3f, 5f * scale)
            canvas.drawPath(progressPath, fillPaint)
        }

        val cx = w * 0.5f
        val pText = percent?.toString() ?: "—"
        val percentUnitPaint = Paint(textPaint).apply {
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        }
        textPaint.color = inkColor
        textPaint.textSize = (if (percent == 100) 90f else 102f) * scale * resources.configuration.fontScale
        textPaint.fontFeatureSettings = "tnum"
        percentUnitPaint.textSize = kotlin.math.round((if (percent == 100) 90f else 102f) * .48f) * scale * resources.configuration.fontScale
        val unitText = if (percent == null) "" else " %"
        val percentWidth = w * 0.88f
        val percentMetrics = textPaint.fontMetrics
        val percentHeight = (percentMetrics.descent - percentMetrics.ascent).coerceAtLeast(1f)
        val percentScale = minOf(
            1f,
            percentWidth / (textPaint.measureText(pText) + percentUnitPaint.measureText(unitText)).coerceAtLeast(1f),
            (118f * scale - 3f * resources.displayMetrics.density).coerceAtLeast(1f) / percentHeight,
        ).coerceAtLeast(0.01f)
        textPaint.textSize *= percentScale
        percentUnitPaint.textSize *= percentScale
        percentUnitPaint.color = inkColor
        val numberWidth = textPaint.measureText(pText)
        val unitWidth = percentUnitPaint.measureText(unitText)
        val left = cx - (numberWidth + unitWidth) / 2f
        textPaint.textAlign = Paint.Align.LEFT
        percentUnitPaint.textAlign = Paint.Align.LEFT
        canvas.drawText(pText, left, 118f * scale, textPaint)
        canvas.drawText(unitText, left + numberWidth, 118f * scale, percentUnitPaint)

        titlePaint.color = inkColor
        val titleSize = 23f * scale * resources.configuration.fontScale
        titlePaint.textSize = titleSize
        val titleWidth = w * 0.9f
        val titleMetrics = titlePaint.fontMetrics
        val titleHeight = (titleMetrics.descent - titleMetrics.ascent).coerceAtLeast(1f)
        val titleScale = minOf(
            1f,
            titleWidth / titlePaint.measureText(titleText).coerceAtLeast(1f),
            ((154f - 118f) * scale * 0.9f) / titleHeight,
        ).coerceAtLeast(0.01f)
        titlePaint.textSize = (titleSize * titleScale).coerceAtLeast(10f * resources.displayMetrics.density)
        titlePaint.setShadowLayer(4f, 0f, 1.5f, 0x99161023.toInt())
        val title = if (titlePaint.measureText(titleText) <= titleWidth) titleText else {
            var end = titleText.length
            while (end > 0 && titlePaint.measureText(titleText.substring(0, end) + "…") > titleWidth) end--
            titleText.substring(0, end).trimEnd() + "…"
        }
        canvas.drawText(title, cx, 159f * scale, titlePaint)
    }
}

/** Ivory pill progress bar shared by ChargingStopped battery panel. */
internal class HorizonBatteryBarView(context: Context) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val rect = RectF()
    private var percent: Int? = null

    fun update(value: Int?) {
        val normalized = value?.coerceIn(0, 100)
        if (percent != normalized) {
            percent = normalized
            invalidate()
        }
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        val density = resources.displayMetrics.density
        val barH = minOf(h, 8f * density)
        val center = h / 2f
        val radius = barH / 2f
        rect.set(0f, center - radius, w, center + radius)
        paint.color = HorizonTokens.TRACK
        canvas.drawRoundRect(rect, radius, radius, paint)
        val frac = (percent ?: 0) / 100f
        if (frac > 0f && percent != null) {
            rect.set(0f, center - radius, (w * frac).coerceAtLeast(barH), center + radius)
            paint.color = HorizonTokens.INK
            canvas.drawRoundRect(rect, radius, radius, paint)
        }
    }
}
