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
 * Custom Canvas instrument rendering all five configurable headroom face styles,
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
            MobileRideFaceStyleDto.FUSED -> if (showEnvelopeRibbon) 148f else 124f
            MobileRideFaceStyleDto.TRAIL_MAP -> 148f
            MobileRideFaceStyleDto.ENVELOPE_RIBBON -> 108f
            MobileRideFaceStyleDto.ROAD_SIGN -> 128f
            MobileRideFaceStyleDto.MECHANICAL_COUNTER -> 114f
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
        val radius = if (faceStyle == MobileRideFaceStyleDto.MECHANICAL_COUNTER) dp(6f) else dp(16f)
        val pad = dp(1f)
        cardRect.set(pad, pad, w - pad, h - pad)

        // Base plate background & border
        fillPaint.color = palette.card
        canvas.drawRoundRect(cardRect, radius, radius, fillPaint)
        strokePaint.color = if (!stale && (warningActive || (livePermille != null && livePermille <= alarmHeadroomPermille.toInt()))) {
            palette.alert
        } else if (faceStyle == MobileRideFaceStyleDto.MECHANICAL_COUNTER) {
            palette.ink
        } else {
            palette.stroke
        }
        strokePaint.strokeWidth = if (faceStyle == MobileRideFaceStyleDto.MECHANICAL_COUNTER) dp(2f) else dp(1.2f)
        canvas.drawRoundRect(cardRect, radius, radius, strokePaint)

        when (faceStyle) {
            MobileRideFaceStyleDto.FUSED -> drawTraceFace(canvas, cardRect, stale, livePermille, activeColor, includeRibbon = showEnvelopeRibbon)
            MobileRideFaceStyleDto.TRAIL_MAP -> drawTraceFace(canvas, cardRect, stale, livePermille, activeColor, includeRibbon = false)
            MobileRideFaceStyleDto.ENVELOPE_RIBBON -> drawEnvelopeRibbonFace(canvas, cardRect, stale, livePermille, activeColor)
            MobileRideFaceStyleDto.ROAD_SIGN -> drawRoadSignFace(canvas, cardRect, radius, stale, livePermille, activeColor)
            MobileRideFaceStyleDto.MECHANICAL_COUNTER -> drawMechanicalCounterFace(canvas, cardRect, stale, livePermille, activeColor)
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
        val insetX = dp(14f)
        val topPad = dp(11f)
        val headerHeight = dp(26f)
        val ribbonHeight = if (includeRibbon) dp(20f) else 0f
        val ribbonGap = if (includeRibbon) dp(8f) else 0f
        val bottomPad = dp(10f)

        drawCockpitHeaderRow(
            canvas = canvas,
            left = bounds.left + insetX,
            right = bounds.right - insetX,
            centerY = bounds.top + topPad + headerHeight * 0.5f,
            stale = stale,
            livePermille = livePermille,
            activeColor = activeColor,
        )

        val plotLeft = bounds.left + insetX
        val plotRight = bounds.right - insetX
        val plotTop = bounds.top + topPad + headerHeight + dp(6f)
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
        val trend = traceProjection?.trend ?: MobileHeadroomTrendDto.UNAVAILABLE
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
            var prevY = 0f

            fun closeArea() {
                if (segStarted) {
                    areaPath.lineTo(prevX, bottom)
                    areaPath.lineTo(segFirstX, bottom)
                    areaPath.close()
                }
            }

            for (point in points) {
                val x = left + (point.offsetMs.toFloat() / windowMs).coerceIn(0f, 1f) * plotW
                val y = bottom - (point.headroomPermille.toFloat() / 1000f).coerceIn(0f, 1f) * plotH
                if (!point.connectedToPrevious || !segStarted) {
                    closeArea()
                    tracePath.moveTo(x, y)
                    areaPath.moveTo(x, y)
                    segFirstX = x
                    segStarted = true
                } else {
                    tracePath.lineTo(x, y)
                    areaPath.lineTo(x, y)
                }
                prevX = x
                prevY = y
            }
            closeArea()

            val traceColor = if (stale) palette.muted else activeColor
            fillPaint.color = cockpitColorWithAlpha(traceColor, if (stale) 0.08f else 0.16f)
            canvas.drawPath(areaPath, fillPaint)

            strokePaint.color = traceColor
            strokePaint.strokeWidth = dp(2.2f)
            strokePaint.strokeCap = Paint.Cap.ROUND
            strokePaint.strokeJoin = Paint.Join.ROUND
            canvas.drawPath(tracePath, strokePaint)
            strokePaint.strokeCap = Paint.Cap.BUTT
            strokePaint.strokeJoin = Paint.Join.MITER

            if (!stale && livePermille != null) {
                val last = points.last()
                val lx = left + (last.offsetMs.toFloat() / windowMs).coerceIn(0f, 1f) * plotW
                val ly = bottom - (last.headroomPermille.toFloat() / 1000f).coerceIn(0f, 1f) * plotH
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
        val currentLoad = if (stale || livePermille == null) -1 else (1000 - livePermille).coerceIn(0, 1000)

        for (i in 0 until segments) {
            val sx = left + i * (segW + gap)
            segRect.set(sx, top, sx + segW, bottom)
            val segMidLoad = ((i + 0.5f) / segments) * 1000f
            val active = currentLoad >= 0 && segMidLoad <= currentLoad
            fillPaint.color = if (!active) {
                cockpitColorWithAlpha(palette.stroke, if (stale) 0.35f else 0.55f)
            } else {
                when {
                    segMidLoad >= alarmLoad -> palette.alert
                    segMidLoad >= alarmLoad - 150 -> palette.caution
                    else -> palette.safe
                }
            }
            canvas.drawRoundRect(segRect, corner, corner, fillPaint)
        }

        // Alarm gate marker
        val gateX = left + (alarmLoad / 1000f) * totalW
        strokePaint.color = palette.ink
        strokePaint.strokeWidth = dp(2f)
        canvas.drawLine(gateX, top - dp(2f), gateX, bottom + dp(2f), strokePaint)
    }

    private fun drawEnvelopeRibbonFace(
        canvas: Canvas,
        bounds: RectF,
        stale: Boolean,
        livePermille: Int?,
        activeColor: Int,
    ) {
        val insetX = dp(14f)
        val left = bounds.left + insetX
        val right = bounds.right - insetX
        val headerY = bounds.top + dp(24f)

        drawCockpitHeaderRow(canvas, left, right, headerY, stale, livePermille, activeColor)

        val barTop = bounds.top + dp(46f)
        val barBottom = (bounds.bottom - dp(28f)).coerceAtLeast(barTop + dp(18f))
        drawSegmentedLoadBar(canvas, left, barTop, right, barBottom, stale, livePermille)

        val footerY = bounds.bottom - dp(12f)
        bodyPaint.textSize = sp(11f)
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
        clipPath.reset()
        clipPath.addRoundRect(bounds, radius, radius, Path.Direction.CW)
        val save = canvas.save()
        canvas.clipPath(clipPath)

        val w = bounds.width()
        val h = bounds.height()
        val fraction = if (stale || livePermille == null) 0f else (livePermille / 1000f).coerceIn(0.08f, 0.92f)
        val slant = dp(24f)
        val topSplitX = bounds.left + w * fraction + slant * 0.5f
        val botSplitX = bounds.left + w * fraction - slant * 0.5f

        val clearFill = when {
            stale -> palette.card
            livePermille == null -> palette.card
            livePermille <= alarmHeadroomPermille.toInt() -> palette.caution
            else -> palette.safe
        }
        val loadFill = when {
            stale -> palette.canvas
            warningActive || (livePermille != null && livePermille <= alarmHeadroomPermille.toInt()) -> palette.alert
            else -> palette.card
        }

        // Right/load region
        fillPaint.color = loadFill
        canvas.drawRect(bounds, fillPaint)

        // Left/clear region split by diagonal edge
        if (!stale && livePermille != null) {
            tracePath.reset()
            tracePath.moveTo(bounds.left, bounds.top)
            tracePath.lineTo(topSplitX.coerceIn(bounds.left, bounds.right), bounds.top)
            tracePath.lineTo(botSplitX.coerceIn(bounds.left, bounds.right), bounds.bottom)
            tracePath.lineTo(bounds.left, bounds.bottom)
            tracePath.close()
            fillPaint.color = clearFill
            canvas.drawPath(tracePath, fillPaint)

            strokePaint.color = palette.ink
            strokePaint.strokeWidth = dp(2.5f)
            canvas.drawLine(topSplitX, bounds.top, botSplitX, bounds.bottom, strokePaint)
        }

        canvas.restoreToCount(save)

        // Re-stroke rounded frame on top
        strokePaint.color = if (stale) palette.caution else palette.stroke
        strokePaint.strokeWidth = dp(1.5f)
        canvas.drawRoundRect(bounds, radius, radius, strokePaint)

        val insetX = dp(16f)
        if (stale) {
            drawStaleOverlay(canvas, bounds.left, bounds.top, bounds.right, bounds.bottom)
            return
        }

        val leftInk = if (livePermille != null) cockpitContrastInk(clearFill) else palette.ink
        val rightInk = cockpitContrastInk(loadFill)
        val cy = bounds.centerY()

        // Left clear side text
        labelPaint.color = cockpitColorWithAlpha(leftInk, 0.85f)
        labelPaint.textSize = sp(11f)
        labelPaint.textAlign = Paint.Align.LEFT
        canvas.drawText(context.getString(R.string.ride_cockpit_headroom).uppercase(), bounds.left + insetX, bounds.top + dp(24f), labelPaint)

        val headroomStr = livePermille?.let { "${(it / 10f).roundToInt()}%" } ?: context.getString(R.string.unavailable)
        valuePaint.color = leftInk
        valuePaint.textSize = sp(34f)
        valuePaint.textAlign = Paint.Align.LEFT
        val valBaseline = cy + dp(12f)
        canvas.drawText(headroomStr, bounds.left + insetX, valBaseline, valuePaint)

        // Right load side text
        val loadStr = livePermille?.let {
            val loadPct = ((1000 - it).coerceIn(0, 1000) / 10f).roundToInt()
            "${context.getString(R.string.ride_cockpit_load).uppercase()} $loadPct%"
        } ?: context.getString(R.string.ride_cockpit_standby).uppercase()

        labelPaint.color = rightInk
        labelPaint.textSize = sp(12f)
        labelPaint.textAlign = Paint.Align.RIGHT
        canvas.drawText(loadStr, bounds.right - insetX, bounds.top + dp(26f), labelPaint)

        val alarmPct = (alarmHeadroomPermille.toInt() + 5) / 10
        bodyPaint.color = cockpitColorWithAlpha(rightInk, 0.85f)
        bodyPaint.textSize = sp(11f)
        bodyPaint.textAlign = Paint.Align.RIGHT
        canvas.drawText(context.getString(R.string.ride_cockpit_alarm_at, alarmPct), bounds.right - insetX, bounds.bottom - dp(28f), bodyPaint)

        val trend = traceProjection?.trend ?: MobileHeadroomTrendDto.UNAVAILABLE
        bodyPaint.color = rightInk
        bodyPaint.textSize = sp(12f)
        canvas.drawText(cockpitHeadroomTrendLabel(context, trend), bounds.right - insetX, bounds.bottom - dp(12f), bodyPaint)
    }

    private fun drawMechanicalCounterFace(
        canvas: Canvas,
        bounds: RectF,
        stale: Boolean,
        livePermille: Int?,
        activeColor: Int,
    ) {
        val innerMargin = dp(6f)
        innerRect.set(
            bounds.left + innerMargin,
            bounds.top + innerMargin,
            bounds.right - innerMargin,
            bounds.bottom - innerMargin,
        )
        strokePaint.color = palette.stroke
        strokePaint.strokeWidth = dp(1f)
        canvas.drawRoundRect(innerRect, dp(3f), dp(3f), strokePaint)

        val alarm = alarmHeadroomPermille.toInt()
        val stateText = when {
            stale -> context.getString(R.string.ride_cockpit_telemetry_lost)
            livePermille == null -> context.getString(R.string.ride_cockpit_standby)
            warningActive || livePermille <= alarm -> context.getString(R.string.ride_cockpit_near_limit)
            else -> context.getString(R.string.ride_cockpit_nominal)
        }
        val stateColor = when {
            stale -> palette.caution
            livePermille == null -> palette.muted
            warningActive || livePermille <= alarm -> palette.alert
            else -> palette.safe
        }

        // Left status block with geometric glyph
        val leftX = innerRect.left + dp(14f)
        val cy = innerRect.centerY()
        drawMechanicalGlyph(canvas, leftX + dp(12f), cy - dp(10f), dp(10f), stateColor, stale, livePermille != null && (warningActive || livePermille <= alarm))

        labelPaint.color = palette.muted
        labelPaint.textSize = sp(10.5f)
        labelPaint.textAlign = Paint.Align.LEFT
        canvas.drawText(context.getString(R.string.ride_cockpit_headroom).uppercase(), leftX + dp(32f), cy - dp(12f), labelPaint)

        bodyPaint.color = stateColor
        bodyPaint.textSize = sp(16f)
        bodyPaint.typeface = sansBoldTypeface
        bodyPaint.textAlign = Paint.Align.LEFT
        canvas.drawText(stateText, leftX + dp(32f), cy + dp(10f), bodyPaint)

        // Right recessed rectangular counter window
        val winW = dp(112f).coerceAtMost(innerRect.width() * 0.42f)
        val winH = (innerRect.height() - dp(18f)).coerceAtLeast(dp(44f))
        segRect.set(
            innerRect.right - dp(12f) - winW,
            cy - winH / 2f,
            innerRect.right - dp(12f),
            cy + winH / 2f,
        )
        fillPaint.color = palette.canvas
        canvas.drawRoundRect(segRect, dp(4f), dp(4f), fillPaint)
        strokePaint.color = stateColor
        strokePaint.strokeWidth = dp(1.5f)
        canvas.drawRoundRect(segRect, dp(4f), dp(4f), strokePaint)

        val numText = if (stale || livePermille == null) context.getString(R.string.unavailable) else "${(livePermille / 10f).roundToInt()}%"
        valuePaint.color = if (stale || livePermille == null) palette.muted else palette.ink
        valuePaint.textSize = sp(28f)
        valuePaint.textAlign = Paint.Align.CENTER
        val baseline = segRect.centerY() - (valuePaint.fontMetrics.ascent + valuePaint.fontMetrics.descent) / 2f
        canvas.drawText(numText, segRect.centerX(), baseline, valuePaint)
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
        left.addView(labelView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ui.dp(8) })
        left.addView(percentView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        left.addView(percentUnitView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = ui.dp(2) })
        topRow.addView(left, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        topRow.addView(spreadView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ui.dp(8) })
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
                text = context.getString(titleRes)
                textSize = 10f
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

        val nextValues = listOf(rideDistanceText, maxSpeedText, peakPwmText, usedText)
        labels.forEach { it.setTextColor(palette.muted) }
        values.forEachIndexed { idx, view ->
            view.setTextColor(palette.ink)
            view.text = nextValues[idx]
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
