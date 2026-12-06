package lol.cutout

import android.content.Context
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PointF
import android.graphics.RectF
import android.graphics.Typeface
import android.os.Bundle
import android.text.TextUtils
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileRideDetailAggregateSampleDto
import uniffi.cutout_mobile_ffi.MobileRideDetailCursorDto
import uniffi.cutout_mobile_ffi.MobileRideDetailListeningEventInputDto
import uniffi.cutout_mobile_ffi.MobileRideDetailPointDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTelemetryAggregatesDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineDto
import uniffi.cutout_mobile_ffi.mobileComputeRideDetailAggregates
import uniffi.cutout_mobile_ffi.mobileProjectRideDetailCursor
import uniffi.cutout_mobile_ffi.ridePermillePercentLabel
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.roundToLong

internal data class TimelineRenderGeometry(
    val speedSegments: List<List<PointF>>,
    val headroomSegments: List<List<PointF>>,
    val batterySegments: List<List<PointF>>,
    val gapRects: List<RectF>,
    val maxSpeedMmPerS: Float = 1_000f,
)

internal fun buildTimelineRenderGeometry(
    timeline: MobileRideDetailTimelineDto,
    left: Float,
    top: Float,
    right: Float,
    bottom: Float,
): TimelineRenderGeometry {
    val points = timeline.points
    if (points.isEmpty() || right <= left || bottom <= top) {
        return TimelineRenderGeometry(emptyList(), emptyList(), emptyList(), emptyList(), 1_000f)
    }
    val spanMs = timeline.totalDurationMs.coerceAtLeast(1uL).toDouble()
    val width = right - left
    val height = bottom - top

    fun xFor(elapsedMs: ULong): Float =
        left + ((elapsedMs.toDouble() / spanMs).coerceIn(0.0, 1.0) * width).toFloat()

    val speedValues = points.mapNotNull { it.speedMmPerS?.let { s -> abs(s.toLong()).toFloat() } }
    val maxSpeed = (speedValues.maxOrNull() ?: 1_000f).coerceAtLeast(1_000f)

    val gapRects = mutableListOf<RectF>()
    val gapThreshold = timeline.gapThresholdMs.coerceAtLeast(1uL)
    if (points.first().elapsedMs > gapThreshold) {
        gapRects += RectF(left, top, xFor(points.first().elapsedMs), bottom)
    }
    for (i in 1 until points.size) {
        val prev = points[i - 1]
        val curr = points[i]
        if (!curr.connectedToPrevious) {
            val x1 = xFor(prev.elapsedMs)
            val x2 = xFor(curr.elapsedMs)
            if (x2 > x1) gapRects += RectF(x1, top, x2, bottom)
        }
    }

    fun collectSegments(valueAt: (MobileRideDetailPointDto) -> Float?): List<List<PointF>> {
        val segments = mutableListOf<MutableList<PointF>>()
        var current: MutableList<PointF>? = null
        points.forEachIndexed { index, point ->
            val norm = valueAt(point)
            if (norm == null) {
                current = null
                return@forEachIndexed
            }
            if (index == 0 || !point.connectedToPrevious || current == null) {
                current = mutableListOf<PointF>().also { segments += it }
            }
            val y = bottom - norm.coerceIn(0f, 1f) * height
            current.add(PointF(xFor(point.elapsedMs), y))
        }
        return segments
    }

    val speedSegments = collectSegments { p ->
        p.speedMmPerS?.let { abs(it.toLong()).toFloat() / maxSpeed }
    }
    val headroomSegments = collectSegments { p ->
        p.headroomPermille?.let { it.toFloat() / 1_000f }
    }
    val batterySegments = collectSegments { p ->
        p.batteryPercent?.let { it.toFloat() / 100f }
    }
    return TimelineRenderGeometry(speedSegments, headroomSegments, batterySegments, gapRects, maxSpeed)
}

/**
 * Synced gap-preserving Ride Detail timeline chart, scrubber, and telemetry readout bar.
 * Continuity breaks and gap shading follow the Rust-projected timeline without interpolation.
 */
class RideDetailTimelineView(context: Context) : LinearLayout(context) {
    private data class LegendItem(val label: String, val color: Int)

    private val ui = CutoutUi(context)
    private var timeline: MobileRideDetailTimelineDto = MobileRideDetailTimelineDto(emptyList(), 0uL, 0u, 5_000uL)
    private var listeningEvents: List<MobileRideDetailListeningEventInputDto> = emptyList()
    private var currentCursor: MobileRideDetailCursorDto? = null
    private var updatingSeekBar = false

    private val titleView = ui.text(context.getString(R.string.ride_detail_timeline_title), 18f, true)
    private val gapBadgeView = ui.text(context.getString(R.string.ride_detail_cursor_gap), 12f, true, ui.highContrastCaution).apply {
        tag = "ride_detail_cursor_gap"
        setPadding(ui.dp(8), ui.dp(3), ui.dp(8), ui.dp(3))
        background = ui.rounded(8, ui.background, outlined = true).apply {
            setStroke(ui.dp(1).coerceAtLeast(1), ui.highContrastCaution)
        }
        visibility = View.GONE
    }
    private val readoutCard: LinearLayout
    private val elapsedValueView: TextView
    private val speedValueView: TextView
    private val headroomValueView: TextView
    private val batteryValueView: TextView
    private val legendRow = ui.row()
    private val chartView = TimelineChartCanvasView(context).apply {
        tag = "ride_detail_timeline_canvas"
        contentDescription = context.getString(R.string.ride_detail_timeline_scrubber)
        isFocusable = true
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
    }
    private val seekBar = SeekBar(context).apply {
        tag = "ride_detail_timeline_seekbar"
        contentDescription = context.getString(R.string.ride_detail_timeline_scrubber)
        min = 0
        max = 1
    }

    var onCursorChanged: ((MobileRideDetailCursorDto) -> Unit)? = null

    init {
        tag = "ride_detail_timeline"
        orientation = VERTICAL
        setPadding(ui.dp(14), ui.dp(14), ui.dp(14), ui.dp(14))
        background = ui.rounded(18, ui.card, outlined = true)

        val headerRow = ui.row()
        headerRow.addView(titleView, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        headerRow.addView(gapBadgeView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        addView(headerRow, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        readoutCard = ui.column().apply {
            tag = "ride_detail_cursor_readout"
            setPadding(ui.dp(10), ui.dp(10), ui.dp(10), ui.dp(10))
            background = ui.rounded(12, ui.background, outlined = true)
        }
        val metricRow1 = ui.row()
        val metricRow2 = ui.row()
        elapsedValueView = addMetricCell(metricRow1, R.string.ride_detail_cursor_elapsed, "ride_detail_cursor_elapsed")
        speedValueView = addMetricCell(metricRow1, R.string.ride_detail_cursor_speed, "ride_detail_cursor_speed")
        headroomValueView = addMetricCell(metricRow2, R.string.ride_detail_cursor_headroom, "ride_detail_cursor_headroom")
        batteryValueView = addMetricCell(metricRow2, R.string.ride_detail_cursor_battery, "ride_detail_cursor_battery")
        readoutCard.addView(metricRow1, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        readoutCard.addView(
            metricRow2,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) },
        )
        addView(
            readoutCard,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) },
        )

        addView(
            chartView,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(152)).apply { topMargin = ui.dp(10) },
        )
        addView(
            legendRow,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(6) },
        )
        addView(
            seekBar,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) },
        )

        chartView.onScrub = { elapsedMs -> seekToElapsedMs(elapsedMs) }
        chartView.accessibilityDelegate = object : AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                if (timeline.points.isNotEmpty() && timeline.totalDurationMs > 0uL) {
                    val elapsed = currentCursor?.cursorElapsedMs ?: 0uL
                    if (elapsed < timeline.totalDurationMs) {
                        info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD)
                    }
                    if (elapsed > 0uL) {
                        info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD)
                    }
                }
            }

            override fun performAccessibilityAction(host: View, action: Int, args: Bundle?): Boolean {
                val total = timeline.totalDurationMs
                if (timeline.points.isEmpty() || total == 0uL) {
                    return super.performAccessibilityAction(host, action, args)
                }
                val step = (total / 20uL).coerceAtLeast(1_000uL)
                val current = currentCursor?.cursorElapsedMs ?: 0uL
                return when (action) {
                    AccessibilityNodeInfo.ACTION_SCROLL_FORWARD -> {
                        seekToElapsedMs(if (current + step > total) total else current + step)
                        true
                    }
                    AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD -> {
                        seekToElapsedMs(if (current > step) current - step else 0uL)
                        true
                    }
                    else -> super.performAccessibilityAction(host, action, args)
                }
            }
        }

        seekBar.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                if (updatingSeekBar) return
                val clamped = progress.coerceAtLeast(0).toULong()
                val mapped = if (timeline.totalDurationMs > Int.MAX_VALUE.toULong()) {
                    ((clamped.toDouble() / seekBarMax()) * timeline.totalDurationMs.toDouble()).roundToLong().coerceAtLeast(0L).toULong()
                } else {
                    clamped.coerceAtMost(timeline.totalDurationMs)
                }
                projectCursorAt(mapped, syncSeekBar = false)
            }

            override fun onStartTrackingTouch(seekBar: SeekBar?) = Unit
            override fun onStopTrackingTouch(seekBar: SeekBar?) = Unit
        })
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        background = ui.rounded(18, ui.card, outlined = true)
        readoutCard.background = ui.rounded(12, ui.background, outlined = true)
        titleView.setTextColor(ui.foreground)
        gapBadgeView.setTextColor(ui.highContrastCaution)
        gapBadgeView.background = ui.rounded(8, ui.background, outlined = true).apply {
            setStroke(ui.dp(1).coerceAtLeast(1), ui.highContrastCaution)
        }
        updateLegend(timeline)
        chartView.refreshPalette()
        currentCursor?.let(::renderReadout)
    }

    private fun addMetricCell(row: LinearLayout, labelRes: Int, valueTag: String): TextView {
        val cell = ui.column()
        cell.addView(ui.text(context.getString(labelRes), 11.5f, false, ui.muted).apply {
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        })
        val value = ui.text(context.getString(R.string.unavailable), 15f, true, ui.foreground).apply {
            tag = valueTag
            fontFeatureSettings = "tnum"
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        cell.addView(
            value,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(2) },
        )
        row.addView(cell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        return value
    }

    fun setTimeline(
        nextTimeline: MobileRideDetailTimelineDto,
        events: List<MobileRideDetailListeningEventInputDto> = emptyList(),
        initialElapsedMs: ULong? = null,
    ) {
        timeline = nextTimeline
        listeningEvents = events
        chartView.updateTimeline(nextTimeline)
        updateLegend(nextTimeline)

        updatingSeekBar = true
        seekBar.max = seekBarMax()
        seekBar.isEnabled = nextTimeline.points.isNotEmpty()
        updatingSeekBar = false

        val startMs = initialElapsedMs ?: nextTimeline.points.firstOrNull()?.elapsedMs ?: 0uL
        seekToElapsedMs(startMs)
    }

    fun seekToElapsedMs(elapsedMs: ULong) {
        val maxDuration = timeline.totalDurationMs
        val clamped = if (maxDuration == 0uL) 0uL else elapsedMs.coerceAtMost(maxDuration)
        projectCursorAt(clamped, syncSeekBar = true)
    }

    fun currentCursor(): MobileRideDetailCursorDto? = currentCursor

    fun currentTimeline(): MobileRideDetailTimelineDto = timeline

    internal fun renderedGapRects(widthPx: Int = chartView.width, heightPx: Int = chartView.height): List<RectF> =
        chartView.computeGeometry(widthPx, heightPx).gapRects

    internal fun renderedSpeedSegments(widthPx: Int = chartView.width, heightPx: Int = chartView.height): List<List<PointF>> =
        chartView.computeGeometry(widthPx, heightPx).speedSegments

    private fun seekBarMax(): Int {
        val duration = timeline.totalDurationMs
        if (duration == 0uL) return 1
        return if (duration > Int.MAX_VALUE.toULong()) 10_000 else duration.toInt().coerceAtLeast(1)
    }

    private fun projectCursorAt(elapsedMs: ULong, syncSeekBar: Boolean) {
        val projected = mobileProjectRideDetailCursor(timeline, listeningEvents, elapsedMs)
        currentCursor = projected
        chartView.cursor = projected
        chartView.invalidate()

        if (syncSeekBar) {
            updatingSeekBar = true
            seekBar.progress = if (timeline.totalDurationMs > Int.MAX_VALUE.toULong() && timeline.totalDurationMs > 0uL) {
                ((elapsedMs.toDouble() / timeline.totalDurationMs.toDouble()) * seekBar.max).roundToLong().toInt()
            } else {
                elapsedMs.coerceAtMost(seekBar.max.toULong()).toInt()
            }
            updatingSeekBar = false
        }

        renderReadout(projected)
        onCursorChanged?.invoke(projected)
    }

    private fun renderReadout(cursor: MobileRideDetailCursorDto) {
        val unavailable = context.getString(R.string.unavailable)
        val gapLabel = context.getString(R.string.ride_detail_cursor_gap)
        val elapsedText = RideMetricFormatting.duration(cursor.cursorElapsedMs)
        elapsedValueView.text = elapsedText
        elapsedValueView.setTextColor(ui.foreground)
        gapBadgeView.visibility = if (cursor.inGap) View.VISIBLE else View.GONE

        if (cursor.inGap) {
            speedValueView.text = gapLabel
            speedValueView.setTextColor(ui.highContrastCaution)
            headroomValueView.text = unavailable
            headroomValueView.setTextColor(ui.muted)
            batteryValueView.text = unavailable
            batteryValueView.setTextColor(ui.muted)
            chartView.stateDescription = "$elapsedText, $gapLabel"
            return
        }

        val speedText = cursor.speedMmPerS?.let {
            "${RideMetricFormatting.speed(abs(it.toLong()))} ${RideMetricFormatting.speedUnit(context)}"
        } ?: unavailable
        speedValueView.text = speedText
        speedValueView.setTextColor(if (cursor.speedMmPerS != null) ui.foreground else ui.muted)

        val headroomText = cursor.headroomPermille?.let {
            "${ridePermillePercentLabel(it.toLong()).text}%"
        } ?: unavailable
        headroomValueView.text = headroomText
        headroomValueView.setTextColor(if (cursor.headroomPermille != null) ui.foreground else ui.muted)

        val batteryText = cursor.batteryPercent?.let { "${it.toInt()}%" } ?: unavailable
        batteryValueView.text = batteryText
        batteryValueView.setTextColor(if (cursor.batteryPercent != null) ui.foreground else ui.muted)

        chartView.stateDescription = "$elapsedText, $speedText, $headroomText, $batteryText"
    }

    private fun updateLegend(timeline: MobileRideDetailTimelineDto) {
        legendRow.removeAllViews()
        val hasHeadroom = timeline.points.any { it.headroomPermille != null }
        val hasBattery = timeline.points.any { it.batteryPercent != null }
        val items = buildList {
            add(LegendItem(context.getString(R.string.ride_detail_cursor_speed), ui.brand))
            if (hasHeadroom) add(LegendItem(context.getString(R.string.ride_detail_cursor_headroom), ui.highContrastGreen))
            if (hasBattery) add(LegendItem(context.getString(R.string.ride_detail_cursor_battery), ui.cyan))
        }
        items.forEachIndexed { index, item ->
            val chip = ui.row()
            val dot = View(context).apply {
                background = ui.rounded(4, item.color, outlined = false)
            }
            chip.addView(dot, LayoutParams(ui.dp(8), ui.dp(8)))
            chip.addView(ui.text(item.label, 12f, false, ui.muted).apply {
                setPadding(ui.dp(5), 0, 0, 0)
            })
            legendRow.addView(
                chip,
                LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    if (index > 0) marginStart = ui.dp(14)
                },
            )
        }
        legendRow.visibility = if (timeline.points.isEmpty()) View.GONE else View.VISIBLE
    }

    private inner class TimelineChartCanvasView(context: Context) : View(context) {
        private var timeline: MobileRideDetailTimelineDto = MobileRideDetailTimelineDto(emptyList(), 0uL, 0u, 5_000uL)
        private var cachedGeometry: TimelineRenderGeometry = TimelineRenderGeometry(emptyList(), emptyList(), emptyList(), emptyList())
        private var cachedWidth = 0
        private var cachedHeight = 0
        var cursor: MobileRideDetailCursorDto? = null
        var onScrub: ((ULong) -> Unit)? = null

        private val padX = ui.dp(8).toFloat()
        private val padY = ui.dp(10).toFloat()
        private val cornerRadius = ui.dp(12).toFloat()
        private val singlePointDotRadius = ui.dp(3).toFloat()
        private val cursorDotRadius = ui.dp(4).toFloat()
        private val seriesPath = Path()

        private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        private val gridPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = ui.dp(1).coerceAtLeast(1).toFloat()
        }
        private val gapFillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        private val gapBorderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = ui.dp(1).coerceAtLeast(1).toFloat()
            pathEffect = DashPathEffect(floatArrayOf(ui.dp(4).toFloat(), ui.dp(4).toFloat()), 0f)
        }
        private val speedPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
            strokeWidth = ui.dp(2).coerceAtLeast(2).toFloat()
        }
        private val headroomPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
            strokeWidth = ui.dp(2).coerceAtLeast(2).toFloat()
        }
        private val batteryPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
            strokeWidth = ui.dp(2).coerceAtLeast(2).toFloat()
        }
        private val dotPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        private val cursorLinePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = ui.dp(2).coerceAtLeast(2).toFloat()
        }

        init {
            refreshPalette()
        }

        fun refreshPalette() {
            bgPaint.color = ui.background
            gridPaint.color = ui.stroke
            val caution = ui.highContrastCaution
            gapFillPaint.color = Color.argb(44, Color.red(caution), Color.green(caution), Color.blue(caution))
            gapBorderPaint.color = Color.argb(140, Color.red(caution), Color.green(caution), Color.blue(caution))
            speedPaint.color = ui.brand
            headroomPaint.color = ui.highContrastGreen
            batteryPaint.color = ui.cyan
            cursorLinePaint.color = ui.foreground
            invalidate()
        }

        fun updateTimeline(nextTimeline: MobileRideDetailTimelineDto) {
            timeline = nextTimeline
            rebuildGeometryCache(width, height)
            invalidate()
        }

        override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
            super.onSizeChanged(w, h, oldw, oldh)
            rebuildGeometryCache(w, h)
        }

        private fun rebuildGeometryCache(w: Int, h: Int) {
            cachedWidth = w
            cachedHeight = h
            cachedGeometry = if (w > 0 && h > 0) {
                computeGeometry(w, h)
            } else {
                TimelineRenderGeometry(emptyList(), emptyList(), emptyList(), emptyList())
            }
        }

        fun computeGeometry(w: Int, h: Int): TimelineRenderGeometry = buildTimelineRenderGeometry(
            timeline = timeline,
            left = padX,
            top = padY,
            right = (w - padX).coerceAtLeast(padX + 1f),
            bottom = (h - padY).coerceAtLeast(padY + 1f),
        )

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            if (width <= 0 || height <= 0) return

            if (cachedWidth != width || cachedHeight != height) {
                rebuildGeometryCache(width, height)
            }

            canvas.drawRoundRect(0f, 0f, width.toFloat(), height.toFloat(), cornerRadius, cornerRadius, bgPaint)

            val plotLeft = padX
            val plotRight = (width - padX).coerceAtLeast(plotLeft + 1f)
            val plotTop = padY
            val plotBottom = (height - padY).coerceAtLeast(plotTop + 1f)

            val midY = (plotTop + plotBottom) / 2f
            canvas.drawLine(plotLeft, plotBottom, plotRight, plotBottom, gridPaint)
            canvas.drawLine(plotLeft, midY, plotRight, midY, gridPaint)

            val geometry = cachedGeometry
            for (rect in geometry.gapRects) {
                canvas.drawRect(rect, gapFillPaint)
                canvas.drawLine(rect.left, rect.top, rect.left, rect.bottom, gapBorderPaint)
                canvas.drawLine(rect.right, rect.top, rect.right, rect.bottom, gapBorderPaint)
            }

            drawSeries(canvas, geometry.batterySegments, batteryPaint)
            drawSeries(canvas, geometry.headroomSegments, headroomPaint)
            drawSeries(canvas, geometry.speedSegments, speedPaint)

            val activeCursor = cursor ?: return
            if (timeline.points.isEmpty()) return
            val span = timeline.totalDurationMs.coerceAtLeast(1uL).toDouble()
            val cursorX = plotLeft + ((activeCursor.cursorElapsedMs.toDouble() / span).coerceIn(0.0, 1.0) * (plotRight - plotLeft)).toFloat()
            cursorLinePaint.color = if (activeCursor.inGap) ui.highContrastCaution else ui.foreground
            canvas.drawLine(cursorX, plotTop, cursorX, plotBottom, cursorLinePaint)

            if (!activeCursor.inGap) {
                val sampleIdx = activeCursor.sampleIndex?.toInt()
                val point = sampleIdx?.let { timeline.points.getOrNull(it) }
                val speedMmPerS = point?.speedMmPerS
                if (point != null && speedMmPerS != null) {
                    val norm = (abs(speedMmPerS.toLong()).toFloat() / geometry.maxSpeedMmPerS).coerceIn(0f, 1f)
                    val dotY = plotBottom - norm * (plotBottom - plotTop)
                    dotPaint.color = ui.brand
                    canvas.drawCircle(cursorX, dotY, cursorDotRadius, dotPaint)
                }
            }
        }

        private fun drawSeries(canvas: Canvas, segments: List<List<PointF>>, paint: Paint) {
            for (segment in segments) {
                if (segment.isEmpty()) continue
                if (segment.size == 1) {
                    dotPaint.color = paint.color
                    canvas.drawCircle(segment[0].x, segment[0].y, singlePointDotRadius, dotPaint)
                    continue
                }
                seriesPath.reset()
                seriesPath.moveTo(segment[0].x, segment[0].y)
                for (i in 1 until segment.size) {
                    seriesPath.lineTo(segment[i].x, segment[i].y)
                }
                canvas.drawPath(seriesPath, paint)
            }
        }

        override fun onTouchEvent(event: MotionEvent): Boolean {
            if (timeline.points.isEmpty() || width <= 0) return super.onTouchEvent(event)
            val plotWidth = (width - 2f * padX).coerceAtLeast(1f)
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN, MotionEvent.ACTION_MOVE -> {
                    parent?.requestDisallowInterceptTouchEvent(true)
                    val fraction = ((event.x - padX) / plotWidth).coerceIn(0f, 1f)
                    val targetMs = (fraction * timeline.totalDurationMs.toDouble()).roundToLong().coerceAtLeast(0L).toULong()
                    onScrub?.invoke(targetMs)
                    return true
                }
                MotionEvent.ACTION_UP -> {
                    parent?.requestDisallowInterceptTouchEvent(false)
                    performClick()
                    return true
                }
                MotionEvent.ACTION_CANCEL -> {
                    parent?.requestDisallowInterceptTouchEvent(false)
                    return true
                }
            }
            return super.onTouchEvent(event)
        }

        override fun performClick(): Boolean {
            super.performClick()
            return true
        }
    }
}

internal fun buildAggregateSamplesFromTimeline(
    timeline: MobileRideDetailTimelineDto,
): List<MobileRideDetailAggregateSampleDto> = timeline.points.map { point ->
    MobileRideDetailAggregateSampleDto(
        elapsedMs = point.elapsedMs,
        speedMmPerS = point.speedMmPerS,
        pwmPermille = point.headroomPermille?.let { headroom ->
            (1_000 - headroom.toInt().coerceIn(0, 1_000)).toUShort()
        },
        altitudeMm = null,
        temperatureMc = null,
        batteryPercent = point.batteryPercent,
        pitchMillidegrees = null,
        accelMilliG = null,
        segmentId = point.segmentId,
    )
}

/**
 * Proportional Cruise / Fast / Send speed intensity bar and hairline peak-telemetry grid
 * backed by `mobileComputeRideDetailAggregates`. Missing fields stay truthfully unavailable (`—`).
 */
class RideDetailAggregatesView(context: Context) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private val palette = analyticsPalette(ui)
    private var current: MobileRideDetailTelemetryAggregatesDto? = null

    private val titleView = ui.text(context.getString(R.string.ride_detail_aggregates_title), 17f, true, palette.ink).apply {
        isAccessibilityHeading = true
    }
    private val intensityBar = IntensityShareBarView(context).apply {
        tag = "ride_detail_intensity_bar"
    }
    private val intensitySharesView = ui.text("", 12f, true, palette.muted).apply {
        tag = "ride_detail_intensity_shares"
    }
    private val gridContainer = ui.column().apply {
        tag = "ride_detail_peak_grid"
        background = cockpitCardDrawable(context, palette.canvas, palette.stroke, radiusDp = 12f)
    }
    private val maxSpeedValueView: TextView
    private val avgSpeedValueView: TextView
    private val peakPwmValueView: TextView
    private val climbDescentValueView: TextView
    private val maxTempValueView: TextView
    private val batteryValueView: TextView
    private val maxPitchValueView: TextView
    private val maxGValueView: TextView

    init {
        tag = "ride_detail_aggregates"
        orientation = VERTICAL
        setPadding(ui.dp(14), ui.dp(14), ui.dp(14), ui.dp(14))
        background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 18f)

        addView(titleView, LayoutParams(-1, -2))
        addView(intensityBar, LayoutParams(-1, ui.dp(12)).apply { topMargin = ui.dp(10) })
        addView(intensitySharesView, LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
        addView(gridContainer, LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })

        val singleColumn = resources.configuration.fontScale >= 1.4f
        val cells = mutableListOf<Pair<Int, String>>()
        cells += R.string.ride_detail_agg_max_speed to "ride_detail_agg_max_speed"
        cells += R.string.ride_detail_agg_avg_speed to "ride_detail_agg_avg_speed"
        cells += R.string.ride_detail_agg_peak_pwm to "ride_detail_agg_peak_pwm"
        cells += R.string.ride_detail_agg_climb_descent to "ride_detail_agg_climb_descent"
        cells += R.string.ride_detail_agg_max_temp to "ride_detail_agg_max_temp"
        cells += R.string.ride_detail_agg_battery to "ride_detail_agg_battery"
        cells += R.string.ride_detail_agg_max_pitch to "ride_detail_agg_max_pitch"
        cells += R.string.ride_detail_agg_max_g to "ride_detail_agg_max_g"

        val valueViews = linkedMapOf<String, TextView>()
        val chunkSize = if (singleColumn) 1 else 2
        val rows = cells.chunked(chunkSize)
        rows.forEachIndexed { rowIndex, rowItems ->
            if (rowIndex > 0) {
                gridContainer.addView(hairlineHorizontal())
            }
            val rowLayout = ui.row()
            rowItems.forEachIndexed { colIndex, (labelRes, valueTag) ->
                if (colIndex > 0) {
                    rowLayout.addView(hairlineVertical())
                }
                val cell = ui.column().apply {
                    setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
                }
                cell.addView(ui.text(context.getString(labelRes), 11.5f, true, palette.muted))
                val value = ui.text(context.getString(R.string.unavailable), 15f, true, palette.ink).apply {
                    tag = valueTag
                    fontFeatureSettings = "tnum"
                }
                valueViews[valueTag] = value
                cell.addView(value, LayoutParams(-1, -2).apply { topMargin = ui.dp(3) })
                rowLayout.addView(cell, LayoutParams(0, -2, 1f))
            }
            gridContainer.addView(rowLayout, LayoutParams(-1, -2))
        }

        maxSpeedValueView = valueViews.getValue("ride_detail_agg_max_speed")
        avgSpeedValueView = valueViews.getValue("ride_detail_agg_avg_speed")
        peakPwmValueView = valueViews.getValue("ride_detail_agg_peak_pwm")
        climbDescentValueView = valueViews.getValue("ride_detail_agg_climb_descent")
        maxTempValueView = valueViews.getValue("ride_detail_agg_max_temp")
        batteryValueView = valueViews.getValue("ride_detail_agg_battery")
        maxPitchValueView = valueViews.getValue("ride_detail_agg_max_pitch")
        maxGValueView = valueViews.getValue("ride_detail_agg_max_g")
    }

    private fun hairlineHorizontal(): View = View(context).apply {
        setBackgroundColor(palette.stroke)
        layoutParams = LayoutParams(-1, ui.dp(1).coerceAtLeast(1))
    }

    private fun hairlineVertical(): View = View(context).apply {
        setBackgroundColor(palette.stroke)
        layoutParams = LayoutParams(ui.dp(1).coerceAtLeast(1), -1)
    }

    fun setSamples(samples: List<MobileRideDetailAggregateSampleDto>) {
        setAggregates(mobileComputeRideDetailAggregates(samples))
    }

    fun setAggregates(aggregates: MobileRideDetailTelemetryAggregatesDto) {
        current = aggregates
        val unavailable = context.getString(R.string.unavailable)
        val speedUnit = RideMetricFormatting.speedUnit(context)

        intensityBar.update(aggregates)
        val totalShares = aggregates.cruiseSharePermille.toInt() +
            aggregates.fastSharePermille.toInt() +
            aggregates.sendSharePermille.toInt() +
            aggregates.unknownSharePermille.toInt()
        if (totalShares == 0) {
            intensitySharesView.text = unavailable
            intensitySharesView.setTextColor(palette.muted)
        } else {
            val parts = buildList {
                if (aggregates.cruiseSharePermille > 0u) {
                    add("${context.getString(R.string.ride_detail_speed_cruise)} ${(aggregates.cruiseSharePermille.toInt() / 10f).roundToInt()}%")
                }
                if (aggregates.fastSharePermille > 0u) {
                    add("${context.getString(R.string.ride_detail_speed_fast)} ${(aggregates.fastSharePermille.toInt() / 10f).roundToInt()}%")
                }
                if (aggregates.sendSharePermille > 0u) {
                    add("${context.getString(R.string.ride_detail_speed_send)} ${(aggregates.sendSharePermille.toInt() / 10f).roundToInt()}%")
                }
                if (aggregates.unknownSharePermille > 0u) {
                    add("${context.getString(R.string.ride_detail_intensity_unknown)} ${(aggregates.unknownSharePermille.toInt() / 10f).roundToInt()}%")
                }
            }
            intensitySharesView.text = parts.joinToString(" · ")
            intensitySharesView.setTextColor(palette.muted)
        }

        fun bind(view: TextView, text: String?) {
            view.text = text ?: unavailable
            view.setTextColor(if (text != null) palette.ink else palette.muted)
        }

        bind(
            maxSpeedValueView,
            aggregates.maxSpeedMmPerS?.let { "${RideMetricFormatting.speed(abs(it).toLong())} $speedUnit" },
        )
        bind(
            avgSpeedValueView,
            aggregates.averageSpeedMmPerS?.let { "${RideMetricFormatting.speed(abs(it).toLong())} $speedUnit" },
        )
        bind(
            peakPwmValueView,
            aggregates.maxPwmPermille?.let { pwm ->
                val pct = "${ridePermillePercentLabel(pwm.toLong()).text}%"
                val held = aggregates.peakPwmHeldMs
                if (held != null && held > 0uL) {
                    context.getString(R.string.ride_detail_agg_pwm_held, pct, RideMetricFormatting.duration(held))
                } else {
                    pct
                }
            },
        )
        val gainMm = aggregates.elevationGainMm
        val lossMm = aggregates.elevationLossMm
        bind(
            climbDescentValueView,
            if (gainMm != null && lossMm != null) {
                "+${formatElevationFeet(gainMm)} / -${formatElevationFeet(lossMm)}"
            } else null,
        )
        bind(
            maxTempValueView,
            aggregates.maxTemperatureMc?.let { String.format(Locale.getDefault(), "%.0f °C", it.toDouble() / 1_000.0) },
        )
        val startBattery = aggregates.batteryStartPercent
        val endBattery = aggregates.batteryEndPercent
        bind(
            batteryValueView,
            if (startBattery != null && endBattery != null) {
                val base = "${startBattery.toInt()}% → ${endBattery.toInt()}%"
                val used = aggregates.batteryUsedPercent
                if (used != null && used > 0u) "$base (-${used.toInt()}%)" else base
            } else null,
        )
        bind(
            maxPitchValueView,
            aggregates.maxPitchMillidegrees?.let { String.format(Locale.getDefault(), "%.1f°", abs(it).toDouble() / 1_000.0) },
        )
        bind(
            maxGValueView,
            aggregates.maxAccelMilliG?.let { String.format(Locale.getDefault(), "%.2f g", it.toDouble() / 1_000.0) },
        )
    }

    internal fun currentAggregates(): MobileRideDetailTelemetryAggregatesDto? = current

    private inner class IntensityShareBarView(context: Context) : View(context) {
        private var agg: MobileRideDetailTelemetryAggregatesDto? = null
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        private val clipPath = Path()
        private val bounds = RectF()
        private val segRect = RectF()

        fun update(aggregates: MobileRideDetailTelemetryAggregatesDto) {
            agg = aggregates
            invalidate()
        }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val w = width.toFloat()
            val h = height.toFloat()
            if (w <= 0f || h <= 0f) return
            val radius = h / 2f
            bounds.set(0f, 0f, w, h)

            clipPath.reset()
            clipPath.addRoundRect(bounds, radius, radius, Path.Direction.CW)
            val save = canvas.save()
            canvas.clipPath(clipPath)

            paint.color = cockpitColorWithAlpha(palette.stroke, 0.5f)
            canvas.drawRect(bounds, paint)

            val data = agg
            if (data != null) {
                val slices = listOf(
                    data.cruiseSharePermille.toInt() to palette.safe,
                    data.fastSharePermille.toInt() to palette.caution,
                    data.sendSharePermille.toInt() to palette.alert,
                    data.unknownSharePermille.toInt() to cockpitColorWithAlpha(palette.muted, 0.4f),
                ).filter { it.first > 0 }
                val total = slices.sumOf { it.first }.toFloat()
                if (total > 0f) {
                    var x = 0f
                    slices.forEachIndexed { idx, (share, color) ->
                        val segW = if (idx == slices.lastIndex) (w - x) else (share / total) * w
                        segRect.set(x, 0f, (x + segW).coerceAtMost(w), h)
                        paint.color = color
                        canvas.drawRect(segRect, paint)
                        x += segW
                    }
                }
            }
            canvas.restoreToCount(save)
        }
    }
}
