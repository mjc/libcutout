package lol.cutout

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.LinearLayout
import android.widget.Space
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileFootpadContactState
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTraceProjectionDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTrendDto
import uniffi.cutout_mobile_ffi.MobileRideFaceStyleDto
import uniffi.cutout_mobile_ffi.MobileRidePaletteDto
import uniffi.cutout_mobile_ffi.MobileRideSessionPeaksDto
import uniffi.cutout_mobile_ffi.MobileRideTelemetryTileKindDto
import uniffi.cutout_mobile_ffi.MobileRiderHeadroomValueDto
import uniffi.cutout_mobile_ffi.ridePermillePercentLabel
import kotlin.math.pow
import kotlin.math.roundToInt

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
        setStroke((strokeDp * density).roundToInt().coerceAtLeast(1), stroke)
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
 * Custom Canvas instrument rendering all six configurable headroom face styles,
 * explicit telemetry dropout gaps, and truthful stale/warning states.
 */
class HeadroomCockpitView(context: Context) : View(context) {
    private var faceStyle: MobileRideFaceStyleDto = MobileRideFaceStyleDto.FUSED
    private var palette: RideCockpitPalette = RideCockpitPalette.resolve(MobileRidePaletteDto.TRAIL_PINE, context)
    private var traceProjection: MobileHeadroomTraceProjectionDto? = null
    private var headroomValue: MobileRiderHeadroomValueDto? = null
    private var telemetryFresh: Boolean = false
    private var showEnvelopeRibbon: Boolean = true
    private var alarmHeadroomPermille: UShort = 200u
    private var warningActive: Boolean = false
    private var integratedInHero: Boolean = false

    fun setIntegratedInHero(integrated: Boolean) {
        if (this.integratedInHero != integrated) {
            this.integratedInHero = integrated
            requestLayout()
            invalidate()
        }
    }

    private val mediumBoldTypeface: Typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
    private val sansBoldTypeface: Typeface = Typeface.create("sans-serif", Typeface.BOLD)
    private val mediumNormalTypeface: Typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    private val alarmDashEffect: DashPathEffect = DashPathEffect(floatArrayOf(dp(5f), dp(4f)), 0f)

    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val dashPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        pathEffect = alarmDashEffect
    }
    private val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = mediumBoldTypeface
    }
    private val valuePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = sansBoldTypeface
        fontFeatureSettings = "tnum"
    }
    private val bodyPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = mediumNormalTypeface
    }
    private val tracePath = Path()
    private val areaPath = Path()
    private val clipPath = Path()
    private val cardRect = RectF()
    private val innerRect = RectF()
    private val segRect = RectF()
    private var cachedTraceShader: android.graphics.LinearGradient? = null
    private var cachedTraceTop: Float = Float.NaN
    private var cachedTraceBottom: Float = Float.NaN
    private var cachedTraceColor: Int = 0
    private var cachedTraceStale: Boolean = false

    private fun resolveTraceShader(top: Float, bottom: Float, traceColor: Int, stale: Boolean): android.graphics.LinearGradient {
        val existing = cachedTraceShader
        if (
            existing != null &&
            cachedTraceTop == top &&
            cachedTraceBottom == bottom &&
            cachedTraceColor == traceColor &&
            cachedTraceStale == stale
        ) {
            return existing
        }
        return android.graphics.LinearGradient(
            0f, top, 0f, bottom,
            cockpitColorWithAlpha(traceColor, if (stale) 0.10f else 0.28f),
            cockpitColorWithAlpha(traceColor, if (stale) 0.02f else 0.04f),
            android.graphics.Shader.TileMode.CLAMP,
        ).also {
            cachedTraceShader = it
            cachedTraceTop = top
            cachedTraceBottom = bottom
            cachedTraceColor = traceColor
            cachedTraceStale = stale
        }
    }

    private fun dp(v: Float): Float = v * resources.displayMetrics.density
    private fun sp(v: Float): Float = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, v, resources.displayMetrics)

    fun update(
        faceStyle: MobileRideFaceStyleDto,
        palette: RideCockpitPalette,
        traceProjection: MobileHeadroomTraceProjectionDto?,
        headroomValue: MobileRiderHeadroomValueDto?,
        telemetryFresh: Boolean,
        showEnvelopeRibbon: Boolean,
        alarmHeadroomPermille: UShort,
        warningActive: Boolean,
    ) {
        val styleChanged = this.faceStyle != faceStyle || this.showEnvelopeRibbon != showEnvelopeRibbon
        this.faceStyle = faceStyle
        this.palette = palette
        this.traceProjection = traceProjection
        this.headroomValue = headroomValue
        this.telemetryFresh = telemetryFresh
        this.showEnvelopeRibbon = showEnvelopeRibbon
        this.alarmHeadroomPermille = alarmHeadroomPermille
        this.warningActive = warningActive

        val stale = isEffectivelyStale()
        val livePermille = currentLivePermille(stale)
        contentDescription = when {
            stale -> "${context.getString(R.string.pwm_headroom)}: ${context.getString(R.string.ride_cockpit_telemetry_lost)}"
            livePermille != null -> {
                val pct = (livePermille / 10f).roundToInt()
                val trend = traceProjection?.trend?.let { cockpitHeadroomTrendLabel(context, it) }
                    ?: context.getString(R.string.ride_cockpit_nominal)
                "${context.getString(R.string.pwm_headroom)} $pct%, $trend"
            }
            else -> "${context.getString(R.string.pwm_headroom)} ${context.getString(R.string.unavailable)}"
        }
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        if (styleChanged) requestLayout()
        invalidate()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val desiredWidth = dp(320f).roundToInt()
        val desiredHeightDp = when (faceStyle) {
            MobileRideFaceStyleDto.FUSED -> when {
                integratedInHero && showEnvelopeRibbon -> 104f
                integratedInHero -> 80f
                showEnvelopeRibbon -> 148f
                else -> 124f
            }
            MobileRideFaceStyleDto.TRAIL_MAP -> if (integratedInHero) 104f else 148f
            MobileRideFaceStyleDto.ENVELOPE_RIBBON -> if (integratedInHero) 66f else 118f
            MobileRideFaceStyleDto.ROAD_SIGN -> if (integratedInHero) 90f else 132f
            MobileRideFaceStyleDto.MECHANICAL_COUNTER -> 82f
            MobileRideFaceStyleDto.SWEPT_ARC -> if (integratedInHero) 130f else 170f
        }
        val desiredHeight = dp(desiredHeightDp).roundToInt()
        setMeasuredDimension(
            resolveSize(desiredWidth, widthMeasureSpec),
            resolveSize(desiredHeight, heightMeasureSpec),
        )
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
        if (stale) return palette.caution
        if (warningActive) return palette.alert
        val permille = livePermille ?: return palette.muted
        val alarm = alarmHeadroomPermille.toInt()
        return when {
            permille <= alarm -> palette.alert
            permille <= alarm + 120 -> palette.caution
            else -> palette.safe
        }
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= dp(16f) || h <= dp(16f)) return

        val stale = isEffectivelyStale()
        val livePermille = currentLivePermille(stale)
        val activeColor = statusColor(livePermille, stale)
        val radius = if (faceStyle == MobileRideFaceStyleDto.MECHANICAL_COUNTER) dp(16f) else dp(16f)
        val pad = if (integratedInHero) 0f else dp(1f)
        cardRect.set(pad, pad, w - pad, h - pad)

        if (!integratedInHero && faceStyle != MobileRideFaceStyleDto.MECHANICAL_COUNTER) {
            fillPaint.color = palette.card
            canvas.drawRoundRect(cardRect, radius, radius, fillPaint)
            strokePaint.color = if (!stale && (warningActive || (livePermille != null && livePermille <= alarmHeadroomPermille.toInt()))) {
                palette.alert
            } else {
                palette.stroke
            }
            strokePaint.strokeWidth = dp(1.2f)
            canvas.drawRoundRect(cardRect, radius, radius, strokePaint)
        }

        when (faceStyle) {
            MobileRideFaceStyleDto.FUSED -> drawTraceFace(canvas, cardRect, stale, livePermille, activeColor, includeRibbon = showEnvelopeRibbon)
            MobileRideFaceStyleDto.TRAIL_MAP -> drawTraceFace(canvas, cardRect, stale, livePermille, activeColor, includeRibbon = false)
            MobileRideFaceStyleDto.ENVELOPE_RIBBON -> drawEnvelopeRibbonFace(canvas, cardRect, stale, livePermille, activeColor)
            MobileRideFaceStyleDto.ROAD_SIGN -> drawRoadSignFace(canvas, cardRect, radius, stale, livePermille, activeColor)
            MobileRideFaceStyleDto.MECHANICAL_COUNTER -> drawMechanicalCounterFace(canvas, cardRect, stale, livePermille, activeColor)
            MobileRideFaceStyleDto.SWEPT_ARC -> drawSweptArcFace(canvas, cardRect, stale, livePermille, activeColor)
        }
    }

    private fun drawTraceFace(
        canvas: Canvas,
        bounds: RectF,
        stale: Boolean,
        livePermille: Int?,
        activeColor: Int,
        includeRibbon: Boolean,
    ) {
        val insetX = if (integratedInHero) dp(2f) else dp(14f)
        val topPad = if (integratedInHero) dp(2f) else dp(11f)
        val headerHeight = if (integratedInHero) 0f else dp(26f)
        val ribbonHeight = if (includeRibbon) dp(16f) else 0f
        val ribbonGap = if (includeRibbon) dp(8f) else 0f
        val bottomPad = if (integratedInHero) dp(4f) else dp(10f)

        if (!integratedInHero) {
            drawCockpitHeaderRow(
                canvas = canvas,
                left = bounds.left + insetX,
                right = bounds.right - insetX,
                centerY = bounds.top + topPad + headerHeight * 0.5f,
                stale = stale,
                livePermille = livePermille,
                activeColor = activeColor,
            )
        }

        val plotLeft = bounds.left + insetX
        val plotRight = bounds.right - insetX
        val plotTop = bounds.top + topPad + (if (integratedInHero) 0f else headerHeight + dp(6f))
        val plotBottom = (bounds.bottom - bottomPad - ribbonHeight - ribbonGap).coerceAtLeast(plotTop + dp(20f))

        drawRollingTracePlot(
            canvas = canvas,
            left = plotLeft,
            top = plotTop,
            right = plotRight,
            bottom = plotBottom,
            stale = stale,
            livePermille = livePermille,
            activeColor = activeColor,
        )

        if (includeRibbon) {
            val ribbonTop = plotBottom + ribbonGap
            val ribbonBottom = (bounds.bottom - bottomPad).coerceAtLeast(ribbonTop + dp(10f))
            drawSegmentedLoadBar(
                canvas = canvas,
                left = plotLeft,
                top = ribbonTop,
                right = plotRight,
                bottom = ribbonBottom,
                stale = stale,
                livePermille = livePermille,
            )
        }
    }

    private fun drawCockpitHeaderRow(
        canvas: Canvas,
        left: Float,
        right: Float,
        centerY: Float,
        stale: Boolean,
        livePermille: Int?,
        activeColor: Int,
    ) {
        labelPaint.color = palette.muted
        labelPaint.textSize = sp(11f)
        labelPaint.textAlign = Paint.Align.LEFT
        val title = context.getString(R.string.ride_cockpit_headroom).uppercase()
        val titleWidth = labelPaint.measureText(title)
        val titleBaseline = centerY - (labelPaint.fontMetrics.ascent + labelPaint.fontMetrics.descent) / 2f
        canvas.drawText(title, left, titleBaseline, labelPaint)

        val valueText = when {
            stale -> context.getString(R.string.unavailable)
            livePermille != null -> "${(livePermille / 10f).roundToInt()}%"
            else -> context.getString(R.string.unavailable)
        }
        valuePaint.color = if (stale) palette.muted else activeColor
        valuePaint.textSize = sp(20f)
        valuePaint.textAlign = Paint.Align.LEFT
        val valueBaseline = centerY - (valuePaint.fontMetrics.ascent + valuePaint.fontMetrics.descent) / 2f
        canvas.drawText(valueText, left + titleWidth + dp(8f), valueBaseline, valuePaint)

        // Trend / status pill on the right
        val trend = if (stale) MobileHeadroomTrendDto.UNAVAILABLE else (traceProjection?.trend ?: MobileHeadroomTrendDto.UNAVAILABLE)
        val pillText = when {
            stale -> context.getString(R.string.ride_cockpit_telemetry_lost)
            headroomValue is MobileRiderHeadroomValueDto.NotApplicable && livePermille == null ->
                context.getString(R.string.ride_cockpit_standby)
            else -> cockpitHeadroomTrendLabel(context, trend)
        }
        val pillColor = if (stale) palette.caution else activeColor
        bodyPaint.textSize = sp(11f)
        bodyPaint.typeface = mediumBoldTypeface
        val textWidth = bodyPaint.measureText(pillText)
        val glyphSpace = dp(13f)
        val padH = dp(8f)
        val pillW = textWidth + glyphSpace + padH * 2f
        val pillH = dp(22f)
        val pillLeft = (right - pillW).coerceAtLeast(left + titleWidth + dp(56f))
        innerRect.set(pillLeft, centerY - pillH / 2f, right, centerY + pillH / 2f)

        fillPaint.color = cockpitColorWithAlpha(pillColor, if (stale) 0.18f else 0.14f)
        canvas.drawRoundRect(innerRect, pillH / 2f, pillH / 2f, fillPaint)
        strokePaint.color = cockpitColorWithAlpha(pillColor, 0.55f)
        strokePaint.strokeWidth = dp(1f)
        canvas.drawRoundRect(innerRect, pillH / 2f, pillH / 2f, strokePaint)

        drawTrendGlyph(
            canvas = canvas,
            cx = innerRect.left + padH + dp(4f),
            cy = centerY,
            radius = dp(4f),
            color = pillColor,
            stale = stale,
            trend = trend,
        )
        bodyPaint.color = pillColor
        bodyPaint.textAlign = Paint.Align.RIGHT
        val pillBaseline = centerY - (bodyPaint.fontMetrics.ascent + bodyPaint.fontMetrics.descent) / 2f
        canvas.drawText(pillText, innerRect.right - padH, pillBaseline, bodyPaint)
    }

    private fun drawRollingTracePlot(
        canvas: Canvas,
        left: Float,
        top: Float,
        right: Float,
        bottom: Float,
        stale: Boolean,
        livePermille: Int?,
        activeColor: Int,
    ) {
        val plotW = (right - left).coerceAtLeast(1f)
        val plotH = (bottom - top).coerceAtLeast(1f)
        val alarm = (traceProjection?.alarmThresholdPermille ?: alarmHeadroomPermille).toInt().coerceIn(50, 500)
        val alarmY = bottom - (alarm / 1000f) * plotH

        // Subtle danger zone below alarm gate
        fillPaint.color = cockpitColorWithAlpha(palette.alert, 0.08f)
        canvas.drawRect(left, alarmY, right, bottom, fillPaint)

        // Subtle mid grid line
        strokePaint.color = cockpitColorWithAlpha(palette.stroke, 0.5f)
        strokePaint.strokeWidth = dp(0.8f)
        val midY = top + plotH * 0.5f
        canvas.drawLine(left, midY, right, midY, strokePaint)

        // Dashed alarm threshold line
        dashPaint.color = cockpitColorWithAlpha(palette.alert, 0.72f)
        dashPaint.strokeWidth = dp(1.2f)
        canvas.drawLine(left, alarmY, right, alarmY, dashPaint)

        bodyPaint.color = cockpitColorWithAlpha(palette.alert, 0.85f)
        bodyPaint.textSize = sp(9.5f)
        bodyPaint.textAlign = Paint.Align.LEFT
        canvas.drawText(
            context.getString(R.string.ride_cockpit_alarm_at, (alarm + 5) / 10),
            left + dp(2f),
            (alarmY - dp(3f)).coerceAtLeast(top + sp(10f)),
            bodyPaint,
        )

        val projection = traceProjection
        val windowMs = (projection?.windowMs?.toFloat() ?: 10_000f).coerceAtLeast(1f)
        val trailingGap = projection?.trailingGapMs?.toFloat()
        if (trailingGap != null && trailingGap > 0f) {
            val gapFraction = (trailingGap / windowMs).coerceIn(0f, 1f)
            val gapLeft = right - plotW * gapFraction
            fillPaint.color = cockpitColorWithAlpha(palette.muted, 0.14f)
            canvas.drawRect(gapLeft, top, right, bottom, fillPaint)
            strokePaint.color = cockpitColorWithAlpha(palette.muted, 0.25f)
            strokePaint.strokeWidth = dp(1f)
            var hx = gapLeft
            val step = dp(8f)
            while (hx < right) {
                canvas.drawLine(hx, bottom, (hx + step).coerceAtMost(right), top, strokePaint)
                hx += step
            }
        }

        val points = projection?.points.orEmpty()
        if (points.isNotEmpty()) {
            tracePath.reset()
            areaPath.reset()
            var segStarted = false
            var segFirstX = 0f
            var prevX = 0f
            val liveRightEdgeFresh = !stale && trailingGap == null && livePermille != null

            if (points.size == 1 && !stale) {
                val p = points[0]
                val endX = if (liveRightEdgeFresh) right else (left + (p.offsetMs.toFloat() / windowMs).coerceIn(0f, 1f) * plotW)
                val y = bottom - ((livePermille ?: p.headroomPermille.toInt()).toFloat() / 1000f).coerceIn(0f, 1f) * plotH
                val startX = (endX - dp(6f)).coerceAtLeast(left)
                tracePath.moveTo(startX, y)
                tracePath.lineTo(endX, y)
                areaPath.moveTo(startX, y)
                areaPath.lineTo(endX, y)
                areaPath.lineTo(endX, bottom)
                areaPath.lineTo(startX, bottom)
                areaPath.close()
            } else {
                for (i in 0 until points.size) {
                    val point = points[i]
                    val x = left + (point.offsetMs.toFloat() / windowMs).coerceIn(0f, 1f) * plotW
                    val y = bottom - (point.headroomPermille.toFloat() / 1000f).coerceIn(0f, 1f) * plotH
                    if (!point.connectedToPrevious || !segStarted) {
                        if (segStarted) {
                            areaPath.lineTo(prevX, bottom)
                            areaPath.lineTo(segFirstX, bottom)
                            areaPath.close()
                        }
                        tracePath.moveTo(x, y)
                        areaPath.moveTo(x, y)
                        segFirstX = x
                        segStarted = true
                    } else {
                        tracePath.lineTo(x, y)
                        areaPath.lineTo(x, y)
                    }
                    prevX = x
                }
                if (liveRightEdgeFresh && segStarted && prevX < right) {
                    val liveY = bottom - (livePermille.toFloat() / 1000f).coerceIn(0f, 1f) * plotH
                    tracePath.lineTo(right, liveY)
                    areaPath.lineTo(right, liveY)
                    prevX = right
                }
                if (segStarted) {
                    areaPath.lineTo(prevX, bottom)
                    areaPath.lineTo(segFirstX, bottom)
                    areaPath.close()
                }
            }

            val traceColor = if (stale) palette.muted else activeColor
            fillPaint.shader = resolveTraceShader(top, bottom, traceColor, stale)
            canvas.drawPath(areaPath, fillPaint)
            fillPaint.shader = null

            strokePaint.color = traceColor
            strokePaint.strokeWidth = dp(2.2f)
            strokePaint.strokeCap = Paint.Cap.ROUND
            strokePaint.strokeJoin = Paint.Join.ROUND
            canvas.drawPath(tracePath, strokePaint)
            strokePaint.strokeCap = Paint.Cap.BUTT
            strokePaint.strokeJoin = Paint.Join.MITER

            if (!stale && livePermille != null) {
                val last = points[points.lastIndex]
                val lx = if (liveRightEdgeFresh) right else (left + (last.offsetMs.toFloat() / windowMs).coerceIn(0f, 1f) * plotW)
                val ly = bottom - (livePermille.toFloat() / 1000f).coerceIn(0f, 1f) * plotH
                fillPaint.color = cockpitColorWithAlpha(activeColor, 0.28f)
                canvas.drawCircle(lx, ly, dp(6.5f), fillPaint)
                fillPaint.color = activeColor
                canvas.drawCircle(lx, ly, dp(3.5f), fillPaint)
            }
        }

        if (stale) {
            drawStaleOverlay(canvas, left, top, right, bottom)
        }
    }

    private fun drawStaleOverlay(canvas: Canvas, left: Float, top: Float, right: Float, bottom: Float) {
        val cx = (left + right) / 2f
        val cy = (top + bottom) / 2f
        bodyPaint.textSize = sp(14f)
        bodyPaint.typeface = sansBoldTypeface
        val message = context.getString(R.string.ride_cockpit_telemetry_lost)
        val tw = bodyPaint.measureText(message)
        val boxW = tw + dp(34f)
        val boxH = dp(28f)
        innerRect.set(cx - boxW / 2f, cy - boxH / 2f, cx + boxW / 2f, cy + boxH / 2f)
        fillPaint.color = cockpitColorWithAlpha(palette.canvas, 0.90f)
        canvas.drawRoundRect(innerRect, dp(8f), dp(8f), fillPaint)
        strokePaint.color = palette.caution
        strokePaint.strokeWidth = dp(1.2f)
        canvas.drawRoundRect(innerRect, dp(8f), dp(8f), strokePaint)

        drawTrendGlyph(canvas, innerRect.left + dp(13f), cy, dp(5f), palette.caution, stale = true, trend = MobileHeadroomTrendDto.UNAVAILABLE)
        bodyPaint.color = palette.caution
        bodyPaint.textAlign = Paint.Align.LEFT
        val baseline = cy - (bodyPaint.fontMetrics.ascent + bodyPaint.fontMetrics.descent) / 2f
        canvas.drawText(message, innerRect.left + dp(23f), baseline, bodyPaint)
    }

    private fun drawSegmentedLoadBar(
        canvas: Canvas,
        left: Float,
        top: Float,
        right: Float,
        bottom: Float,
        stale: Boolean,
        livePermille: Int?,
    ) {
        val segments = 20
        val gap = dp(3f)
        val totalW = (right - left).coerceAtLeast(segments.toFloat())
        val segW = ((totalW - gap * (segments - 1)) / segments).coerceAtLeast(dp(2f))
        val corner = dp(3f)
        val alarmLoad = (1000 - alarmHeadroomPermille.toInt()).coerceIn(500, 950)
        val cautionLoad = (alarmLoad - 120).coerceAtLeast(350)
        val midLoad = (cautionLoad * 0.72f).roundToInt()
        val currentLoad = if (stale || livePermille == null) -1 else (1000 - livePermille).coerceIn(0, 1000)

        val unlitWell = if (palette.dark) UNLIT_WELL_DARK else UNLIT_WELL_LIGHT

        for (i in 0 until segments) {
            val sx = left + i * (segW + gap)
            segRect.set(sx, top, sx + segW, bottom)
            val segMidLoad = ((i + 0.5f) / segments) * 1000f
            val segUpperLoad = ((i + 1f) / segments) * 1000f
            val active = currentLoad >= 0 && segMidLoad <= currentLoad
            fillPaint.color = if (!active) {
                if (stale) cockpitColorWithAlpha(unlitWell, 0.72f) else unlitWell
            } else {
                when {
                    segUpperLoad >= alarmLoad && currentLoad >= alarmLoad -> palette.alert
                    segMidLoad >= alarmLoad -> palette.alert
                    segMidLoad >= cautionLoad -> palette.caution
                    segMidLoad >= midLoad -> SIGNAL_YELLOW
                    else -> palette.safe
                }
            }
            canvas.drawRoundRect(segRect, corner, corner, fillPaint)
        }

        // Red alarm gate marker
        val gateX = left + (alarmLoad / 1000f) * totalW
        strokePaint.color = palette.alert
        strokePaint.strokeWidth = dp(2.2f)
        canvas.drawLine(gateX, top - dp(2.5f), gateX, bottom + dp(2.5f), strokePaint)
    }

    private fun drawEnvelopeRibbonFace(
        canvas: Canvas,
        bounds: RectF,
        stale: Boolean,
        livePermille: Int?,
        activeColor: Int,
    ) {
        val insetX = if (integratedInHero) dp(2f) else dp(14f)
        val left = bounds.left + insetX
        val right = bounds.right - insetX
        if (!integratedInHero) {
            val headerY = bounds.top + dp(24f)
            drawCockpitHeaderRow(canvas, left, right, headerY, stale, livePermille, activeColor)
        }

        val barTop = if (integratedInHero) bounds.top + dp(4f) else bounds.top + dp(46f)
        val barBottom = (bounds.bottom - dp(32f)).coerceAtLeast(barTop + dp(18f))
        drawSegmentedLoadBar(canvas, left, barTop, right, barBottom, stale, livePermille)

        val axisY = barBottom + dp(12f)
        val axisSpan = right - left
        labelPaint.textSize = sp(8.5f)
        labelPaint.color = palette.muted
        labelPaint.textAlign = Paint.Align.LEFT
        canvas.drawText(context.getString(R.string.ride_cockpit_ribbon_idle), left, axisY, labelPaint)
        val alarmFrac = ((1000 - alarmHeadroomPermille.toInt()).coerceIn(500, 950) / 1000f).coerceIn(0.18f, 0.84f)
        labelPaint.textAlign = Paint.Align.CENTER
        if (kotlin.math.abs(alarmFrac - 0.50f) >= 0.16f) {
            canvas.drawText(context.getString(R.string.ride_cockpit_ribbon_mid), left + axisSpan * 0.50f, axisY, labelPaint)
        }
        labelPaint.color = palette.alert
        canvas.drawText(context.getString(R.string.ride_cockpit_ribbon_alarm), left + axisSpan * alarmFrac, axisY, labelPaint)
        labelPaint.color = palette.muted
        labelPaint.textAlign = Paint.Align.RIGHT
        canvas.drawText(context.getString(R.string.ride_cockpit_ribbon_cutout), right, axisY, labelPaint)

        val footerY = bounds.bottom - dp(3f)
        bodyPaint.textSize = sp(10.5f)
        bodyPaint.typeface = mediumBoldTypeface
        if (stale) {
            bodyPaint.color = palette.caution
            bodyPaint.textAlign = Paint.Align.LEFT
            canvas.drawText(context.getString(R.string.ride_cockpit_telemetry_lost), left, footerY, bodyPaint)
        } else {
            val loadText = livePermille?.let {
                val loadPct = ((1000 - it).coerceIn(0, 1000) / 10f).roundToInt()
                "${context.getString(R.string.ride_cockpit_load)} $loadPct%"
            } ?: "${context.getString(R.string.ride_cockpit_load)} ${context.getString(R.string.unavailable)}"
            bodyPaint.color = palette.muted
            bodyPaint.textAlign = Paint.Align.LEFT
            canvas.drawText(loadText, left, footerY, bodyPaint)

            val alarmPct = (alarmHeadroomPermille.toInt() + 5) / 10
            bodyPaint.color = palette.alert
            bodyPaint.textAlign = Paint.Align.RIGHT
            canvas.drawText(context.getString(R.string.ride_cockpit_alarm_at, alarmPct), right, footerY, bodyPaint)
        }
    }

    private fun drawRoadSignFace(
        canvas: Canvas,
        bounds: RectF,
        radius: Float,
        stale: Boolean,
        livePermille: Int?,
        activeColor: Int,
    ) {
        val signBounds = if (integratedInHero) {
            segRect.set(bounds.left, bounds.top + dp(2f), bounds.right, bounds.bottom - dp(2f))
            segRect
        } else {
            bounds
        }
        val signRadius = if (integratedInHero) dp(14f) else radius
        val usedFill = if (palette.dark) ROAD_SIGN_USED_DARK else ROAD_SIGN_USED_LIGHT
        val rightFill = when {
            stale || livePermille == null -> usedFill
            warningActive || livePermille <= alarmHeadroomPermille.toInt() -> palette.alert
            livePermille <= alarmHeadroomPermille.toInt() + 120 -> palette.caution
            else -> SIGNAL_YELLOW
        }

        clipPath.reset()
        clipPath.addRoundRect(signBounds, signRadius, signRadius, Path.Direction.CW)
        val save = canvas.save()
        canvas.clipPath(clipPath)

        fillPaint.color = usedFill
        canvas.drawRect(signBounds, fillPaint)

        if (!stale && livePermille != null) {
            val roomPct = (livePermille / 10f).coerceIn(0f, 100f)
            val splitFrac = ((100f - roomPct) / 100f).coerceIn(0.12f, 0.88f)
            val w = signBounds.width()
            val topX = signBounds.left + w * splitFrac
            val botX = signBounds.left + w * (splitFrac - 0.09f).coerceAtLeast(0.02f)

            tracePath.reset()
            tracePath.moveTo(topX, signBounds.top)
            tracePath.lineTo(signBounds.right, signBounds.top)
            tracePath.lineTo(signBounds.right, signBounds.bottom)
            tracePath.lineTo(botX, signBounds.bottom)
            tracePath.close()

            fillPaint.color = rightFill
            canvas.drawPath(tracePath, fillPaint)
        }

        if (stale) {
            canvas.restoreToCount(save)
            drawStaleOverlay(canvas, signBounds.left, signBounds.top, signBounds.right, signBounds.bottom)
        } else {
            val headroomStr = livePermille?.let { "${(it / 10f).roundToInt()}%" } ?: context.getString(R.string.unavailable)
            val topRightTag = if (livePermille == null) context.getString(R.string.ride_cockpit_standby).uppercase() else "ROOM"
            drawRoadSignText(canvas, signBounds, LIGHT_TEXT_ON_DARK, headroomStr, topRightTag)
            if (livePermille != null) {
                val polySave = canvas.save()
                canvas.clipPath(tracePath)
                drawRoadSignText(
                    canvas,
                    signBounds,
                    cockpitContrastInk(rightFill, LIGHT_TEXT_ON_DARK, DARK_TEXT_ON_LIGHT),
                    headroomStr,
                    topRightTag,
                )
                canvas.restoreToCount(polySave)
            }
            canvas.restoreToCount(save)
        }

        strokePaint.color = if (stale) palette.caution else palette.stroke
        strokePaint.strokeWidth = dp(1.5f)
        canvas.drawRoundRect(signBounds, signRadius, signRadius, strokePaint)
    }

    private fun drawRoadSignText(
        canvas: Canvas,
        signBounds: RectF,
        inkColor: Int,
        headroomStr: String,
        topRightTag: String,
    ) {
        val padX = dp(14f)
        labelPaint.color = cockpitColorWithAlpha(inkColor, 0.82f)
        labelPaint.textSize = sp(9.5f)
        labelPaint.textAlign = Paint.Align.LEFT
        canvas.drawText(
            context.getString(R.string.ride_cockpit_headroom_remaining_title),
            signBounds.left + padX,
            signBounds.bottom - dp(42f),
            labelPaint,
        )
        valuePaint.color = inkColor
        valuePaint.textSize = sp(32f)
        valuePaint.textAlign = Paint.Align.LEFT
        canvas.drawText(headroomStr, signBounds.left + padX, signBounds.bottom - dp(10f), valuePaint)

        labelPaint.color = cockpitColorWithAlpha(inkColor, 0.85f)
        labelPaint.textSize = sp(10f)
        labelPaint.textAlign = Paint.Align.RIGHT
        canvas.drawText(topRightTag, signBounds.right - padX, signBounds.bottom - dp(26f), labelPaint)
        canvas.drawText("PWM", signBounds.right - padX, signBounds.bottom - dp(11f), labelPaint)
    }

    private fun drawSweptArcFace(
        canvas: Canvas,
        bounds: RectF,
        stale: Boolean,
        livePermille: Int?,
        activeColor: Int,
    ) {
        val insetX = if (integratedInHero) dp(4f) else dp(14f)
        val left = bounds.left + insetX
        val right = bounds.right - insetX
        if (!integratedInHero) {
            drawCockpitHeaderRow(canvas, left, right, bounds.top + dp(24f), stale, livePermille, activeColor)
        }

        val topY = if (integratedInHero) bounds.top + dp(6f) else bounds.top + dp(40f)
        val footerY = bounds.bottom - dp(3f)
        val availableH = (footerY - sp(12f) - topY).coerceAtLeast(dp(64f))
        val availableW = (right - left).coerceAtLeast(dp(120f))
        val strokeW = dp(13f)
        val radius = minOf(availableW * 0.36f, availableH * 0.56f).coerceAtLeast(dp(30f))
        val cx = (left + right) * 0.5f
        val cy = topY + radius + strokeW * 0.65f
        innerRect.set(cx - radius, cy - radius, cx + radius, cy + radius)

        val wellColor = if (palette.dark) UNLIT_WELL_DARK else UNLIT_WELL_LIGHT
        val prevCap = strokePaint.strokeCap
        strokePaint.strokeCap = Paint.Cap.ROUND
        strokePaint.strokeWidth = strokeW
        strokePaint.color = if (stale) cockpitColorWithAlpha(wellColor, 0.72f) else wellColor
        canvas.drawArc(innerRect, 170f, 200f, false, strokePaint)

        val frac = if (stale || livePermille == null) 0f else (livePermille / 1000f).coerceIn(0f, 1f)
        if (frac > 0.005f) {
            strokePaint.color = activeColor
            canvas.drawArc(innerRect, 170f, 200f * frac, false, strokePaint)
        }

        // Radial 20% alarm tick mark.
        val alarmFrac = (alarmHeadroomPermille.toFloat() / 1000f).coerceIn(0.05f, 0.50f)
        val alarmRad = Math.toRadians((170.0 + 200.0 * alarmFrac))
        val cosA = Math.cos(alarmRad).toFloat()
        val sinA = Math.sin(alarmRad).toFloat()
        strokePaint.strokeWidth = dp(2.4f)
        strokePaint.color = palette.alert
        canvas.drawLine(
            cx + (radius - strokeW * 0.62f) * cosA,
            cy + (radius - strokeW * 0.62f) * sinA,
            cx + (radius + strokeW * 0.62f) * cosA,
            cy + (radius + strokeW * 0.62f) * sinA,
            strokePaint,
        )
        strokePaint.strokeCap = prevCap

        val pctText = if (stale || livePermille == null) {
            context.getString(R.string.unavailable)
        } else {
            "${(livePermille / 10f).roundToInt()}%"
        }
        valuePaint.textSize = sp(32f)
        valuePaint.textAlign = Paint.Align.CENTER
        valuePaint.color = if (stale || livePermille == null) palette.muted else activeColor
        canvas.drawText(pctText, cx, cy - radius * 0.06f, valuePaint)

        val trendText = when {
            stale -> context.getString(R.string.ride_cockpit_telemetry_lost)
            else -> traceProjection?.trend?.let { cockpitHeadroomTrendLabel(context, it) }
                ?: context.getString(R.string.ride_cockpit_nominal)
        }.uppercase()
        labelPaint.textSize = sp(9f)
        labelPaint.textAlign = Paint.Align.CENTER
        labelPaint.color = palette.muted
        canvas.drawText(trendText, cx, cy + dp(12f), labelPaint)

        val endY = (cy + radius * Math.sin(Math.toRadians(170.0)).toFloat() + strokeW * 0.75f + dp(4f))
            .coerceAtMost(footerY - sp(12f))
        val zeroX = cx + radius * Math.cos(Math.toRadians(170.0)).toFloat()
        val fullX = cx + radius * Math.cos(Math.toRadians(370.0)).toFloat()
        canvas.drawText("0", zeroX, endY, labelPaint)
        canvas.drawText("100", fullX, endY, labelPaint)

        bodyPaint.textSize = sp(10f)
        bodyPaint.typeface = mediumBoldTypeface
        bodyPaint.color = palette.muted
        bodyPaint.textAlign = Paint.Align.LEFT
        canvas.drawText(context.getString(R.string.ride_cockpit_swept_dial), left, footerY, bodyPaint)
        bodyPaint.textAlign = Paint.Align.RIGHT
        val alarmPct = (alarmHeadroomPermille.toInt() + 5) / 10
        canvas.drawText(context.getString(R.string.ride_cockpit_alarm_at, alarmPct), right, footerY, bodyPaint)
    }

    private fun drawMechanicalCounterFace(
        canvas: Canvas,
        bounds: RectF,
        stale: Boolean,
        livePermille: Int?,
        activeColor: Int,
    ) {
        val alarm = alarmHeadroomPermille.toInt()
        val nearLimit = livePermille != null && (warningActive || livePermille <= alarm)
        val dipping = livePermille != null && !nearLimit && livePermille <= alarm + 120
        val plateBg = when {
            stale || livePermille == null -> if (palette.dark) MECH_STALE_BG_DARK else MECH_STALE_BG_LIGHT
            nearLimit -> if (palette.dark) MECH_ALERT_BG_DARK else MECH_ALERT_BG_LIGHT
            dipping -> if (palette.dark) MECH_CAUTION_BG_DARK else MECH_CAUTION_BG_LIGHT
            else -> if (palette.dark) MECH_SAFE_BG_DARK else MECH_SAFE_BG_LIGHT
        }
        val plateInk = when {
            stale || livePermille == null -> if (palette.dark) MECH_STALE_INK_DARK else MECH_STALE_INK_LIGHT
            nearLimit -> if (palette.dark) MECH_ALERT_INK_DARK else MECH_ALERT_INK_LIGHT
            dipping -> if (palette.dark) MECH_CAUTION_INK_DARK else MECH_CAUTION_INK_LIGHT
            else -> if (palette.dark) MECH_SAFE_INK_DARK else MECH_SAFE_INK_LIGHT
        }

        fillPaint.color = plateBg
        canvas.drawRoundRect(bounds, dp(16f), dp(16f), fillPaint)
        strokePaint.color = if (nearLimit) palette.alert else palette.stroke
        strokePaint.strokeWidth = dp(1.5f)
        canvas.drawRoundRect(bounds, dp(16f), dp(16f), strokePaint)

        val stateText = when {
            stale -> context.getString(R.string.ride_cockpit_telemetry_lost)
            livePermille == null -> context.getString(R.string.ride_cockpit_standby)
            nearLimit -> context.getString(R.string.ride_cockpit_near_limit)
            else -> context.getString(R.string.ride_cockpit_nominal)
        }

        val leftX = bounds.left + dp(14f)
        val cy = bounds.centerY()
        drawMechanicalGlyph(canvas, leftX + dp(6f), cy - dp(10f), dp(5f), plateInk, stale, nearLimit)

        labelPaint.color = plateInk
        labelPaint.textSize = sp(11f)
        labelPaint.textAlign = Paint.Align.LEFT
        canvas.drawText(stateText.uppercase(), leftX + dp(16f), cy - dp(6f), labelPaint)

        val trend = if (stale) MobileHeadroomTrendDto.UNAVAILABLE else (traceProjection?.trend ?: MobileHeadroomTrendDto.UNAVAILABLE)
        bodyPaint.color = cockpitColorWithAlpha(plateInk, 0.84f)
        bodyPaint.textSize = sp(12f)
        bodyPaint.typeface = mediumBoldTypeface
        bodyPaint.textAlign = Paint.Align.LEFT
        canvas.drawText(
            "${context.getString(R.string.ride_cockpit_headroom)} · ${cockpitHeadroomTrendLabel(context, trend)}",
            leftX,
            cy + dp(14f),
            bodyPaint,
        )

        val numText = if (stale || livePermille == null) context.getString(R.string.unavailable) else "${(livePermille / 10f).roundToInt()}%"
        valuePaint.color = plateInk
        valuePaint.textSize = sp(32f)
        valuePaint.textAlign = Paint.Align.RIGHT
        val baseline = cy - (valuePaint.fontMetrics.ascent + valuePaint.fontMetrics.descent) / 2f
        canvas.drawText(numText, bounds.right - dp(14f), baseline, valuePaint)
    }

    private fun drawTrendGlyph(
        canvas: Canvas,
        cx: Float,
        cy: Float,
        radius: Float,
        color: Int,
        stale: Boolean,
        trend: MobileHeadroomTrendDto,
    ) {
        strokePaint.color = color
        strokePaint.strokeWidth = dp(1.6f)
        strokePaint.strokeCap = Paint.Cap.ROUND
        if (stale) {
            canvas.drawCircle(cx, cy, radius, strokePaint)
            canvas.drawLine(cx - radius * 0.7f, cy + radius * 0.7f, cx + radius * 0.7f, cy - radius * 0.7f, strokePaint)
        } else when (trend) {
            MobileHeadroomTrendDto.DIPPING -> {
                canvas.drawLine(cx - radius, cy - radius * 0.6f, cx + radius, cy + radius * 0.6f, strokePaint)
                canvas.drawLine(cx + radius * 0.1f, cy + radius * 0.6f, cx + radius, cy + radius * 0.6f, strokePaint)
                canvas.drawLine(cx + radius, cy - radius * 0.2f, cx + radius, cy + radius * 0.6f, strokePaint)
            }
            MobileHeadroomTrendDto.RECOVERING -> {
                canvas.drawLine(cx - radius, cy + radius * 0.6f, cx + radius, cy - radius * 0.6f, strokePaint)
                canvas.drawLine(cx + radius * 0.1f, cy - radius * 0.6f, cx + radius, cy - radius * 0.6f, strokePaint)
                canvas.drawLine(cx + radius, cy + radius * 0.2f, cx + radius, cy - radius * 0.6f, strokePaint)
            }
            MobileHeadroomTrendDto.NEAR_LIMIT -> {
                tracePath.reset()
                tracePath.moveTo(cx, cy - radius)
                tracePath.lineTo(cx + radius, cy + radius * 0.85f)
                tracePath.lineTo(cx - radius, cy + radius * 0.85f)
                tracePath.close()
                fillPaint.color = color
                canvas.drawPath(tracePath, fillPaint)
            }
            MobileHeadroomTrendDto.STEADY -> {
                canvas.drawLine(cx - radius, cy, cx + radius, cy, strokePaint)
            }
            MobileHeadroomTrendDto.UNAVAILABLE -> {
                canvas.drawCircle(cx, cy, radius * 0.45f, strokePaint)
            }
        }
        strokePaint.strokeCap = Paint.Cap.BUTT
    }

    private fun drawMechanicalGlyph(
        canvas: Canvas,
        cx: Float,
        cy: Float,
        radius: Float,
        color: Int,
        stale: Boolean,
        nearLimit: Boolean,
    ) {
        strokePaint.color = color
        strokePaint.strokeWidth = dp(2f)
        strokePaint.strokeCap = Paint.Cap.ROUND
        if (stale) {
            canvas.drawCircle(cx, cy, radius, strokePaint)
            canvas.drawLine(cx - radius * 0.7f, cy + radius * 0.7f, cx + radius * 0.7f, cy - radius * 0.7f, strokePaint)
        } else if (nearLimit) {
            tracePath.reset()
            tracePath.moveTo(cx, cy - radius)
            tracePath.lineTo(cx + radius, cy + radius * 0.85f)
            tracePath.lineTo(cx - radius, cy + radius * 0.85f)
            tracePath.close()
            canvas.drawPath(tracePath, strokePaint)
            canvas.drawLine(cx, cy - radius * 0.35f, cx, cy + radius * 0.25f, strokePaint)
            canvas.drawPoint(cx, cy + radius * 0.55f, strokePaint)
        } else {
            canvas.drawRect(cx - radius, cy - radius, cx + radius, cy + radius, strokePaint)
            canvas.drawLine(cx - radius * 0.5f, cy, cx - radius * 0.1f, cy + radius * 0.4f, strokePaint)
            canvas.drawLine(cx - radius * 0.1f, cy + radius * 0.4f, cx + radius * 0.55f, cy - radius * 0.4f, strokePaint)
        }
        strokePaint.strokeCap = Paint.Cap.BUTT
    }

    private companion object {
        const val UNLIT_WELL_DARK = 0xFF080D0A.toInt()
        const val UNLIT_WELL_LIGHT = 0xFFE4E7DC.toInt()
        const val SIGNAL_YELLOW = 0xFFFFDF58.toInt()
        const val ROAD_SIGN_USED_DARK = 0xFF232B26.toInt()
        const val ROAD_SIGN_USED_LIGHT = 0xFF181C1A.toInt()
        const val DARK_TEXT_ON_LIGHT = 0xFF111312.toInt()
        const val LIGHT_TEXT_ON_DARK = 0xFFF7F5EE.toInt()
        const val MECH_STALE_BG_DARK = 0xFF262927.toInt()
        const val MECH_STALE_BG_LIGHT = 0xFFE5E5E0.toInt()
        const val MECH_ALERT_BG_DARK = 0xFF451A03.toInt()
        const val MECH_ALERT_BG_LIGHT = 0xFFFEE2E2.toInt()
        const val MECH_CAUTION_BG_DARK = 0xFF451A03.toInt()
        const val MECH_CAUTION_BG_LIGHT = 0xFFFFEDD5.toInt()
        const val MECH_SAFE_BG_DARK = 0xFF203127.toInt()
        const val MECH_SAFE_BG_LIGHT = 0xFFDCFCE7.toInt()
        const val MECH_STALE_INK_DARK = 0xFFD6DAD7.toInt()
        const val MECH_STALE_INK_LIGHT = 0xFF292524.toInt()
        const val MECH_ALERT_INK_DARK = 0xFFFCA5A5.toInt()
        const val MECH_ALERT_INK_LIGHT = 0xFF991B1B.toInt()
        const val MECH_CAUTION_INK_DARK = 0xFFFDBA74.toInt()
        const val MECH_CAUTION_INK_LIGHT = 0xFF9A3412.toInt()
        const val MECH_SAFE_INK_DARK = 0xFF86EFAC.toInt()
        const val MECH_SAFE_INK_LIGHT = 0xFF14532D.toInt()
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
        val ink = cockpitContrastInk(palette.alert)
        background = cockpitCardDrawable(context, palette.alert, ink, radiusDp = 12f, strokeDp = 1.5f)
        glyphView.setTint(ink)
        textView.setTextColor(ink)
        textView.text = message
        contentDescription = message
        visibility = VISIBLE
    }

    private class WarningGlyphView(context: Context) : View(context) {
        private var tint = Color.WHITE
        private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        private val cutPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.ROUND }
        private val path = Path()

        fun setTint(color: Int) {
            if (tint != color) {
                tint = color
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

            val cutColor = if (tint == Color.WHITE) Color.BLACK else Color.WHITE
            cutPaint.color = cutColor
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
                info.className = android.widget.Button::class.java.name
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

        val peakHighlight = if (palette.dark) Color.parseColor("#FFDF58") else palette.caution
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
