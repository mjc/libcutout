package lol.cutout

import android.content.Context
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PointF
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.ArrayAdapter
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.Spinner
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileRideDetailAggregateSampleDto
import uniffi.cutout_mobile_ffi.MobileRideDetailCursorDto
import uniffi.cutout_mobile_ffi.MobileRideDetailListeningEventInputDto
import uniffi.cutout_mobile_ffi.MobileRideDetailPointDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTelemetryAggregatesDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineHandle
import uniffi.cutout_mobile_ffi.MobileRideMeasurementQualityDto
import uniffi.cutout_mobile_ffi.MobileRideMeasurementsDto
import uniffi.cutout_mobile_ffi.MobileRideReplayClockHandle
import uniffi.cutout_mobile_ffi.MobileRideReplayRateDto
import uniffi.cutout_mobile_ffi.MobileRideSpeedEvidenceDto
import uniffi.cutout_mobile_ffi.mobileClassifyRideMeasurementQuality
import uniffi.cutout_mobile_ffi.mobileComputeRideDetailAggregates
import uniffi.cutout_mobile_ffi.mobileSpeedEvidenceIsSpikeWarning
import uniffi.cutout_mobile_ffi.rideAccelGDisplay
import uniffi.cutout_mobile_ffi.rideAngleDisplay
import uniffi.cutout_mobile_ffi.rideCurrentDisplay
import uniffi.cutout_mobile_ffi.rideElevationDisplayForUnits
import uniffi.cutout_mobile_ffi.rideEnergyWhDisplay
import uniffi.cutout_mobile_ffi.ridePermillePercentLabel
import uniffi.cutout_mobile_ffi.rideSignedEnergyWhDisplay
import uniffi.cutout_mobile_ffi.rideTemperatureDisplay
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
    totalDurationMsOverride: ULong? = null,
): TimelineRenderGeometry {
    val points = timeline.points
    if (points.isEmpty() || right <= left || bottom <= top) {
        return TimelineRenderGeometry(emptyList(), emptyList(), emptyList(), emptyList(), 1_000f)
    }
    val spanMs = (totalDurationMsOverride ?: timeline.totalDurationMs).coerceAtLeast(1uL).toDouble()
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
    private var useMetricUnits: Boolean = false
    private var updatingSeekBar = false
    private var replayClock: MobileRideReplayClockHandle? = null
    private var timelineProjection: MobileRideDetailTimelineHandle? = null
    private val replayHandler = Handler(Looper.getMainLooper())
    private val replayToggle = ui.action(context.getString(R.string.ride_replay_play), false) { toggleReplay() }.apply {
        tag = "ride_replay_toggle"
        minHeight = ui.dp(48)
        contentDescription = context.getString(R.string.ride_replay_play)
    }
    private val replayRate = Spinner(context).apply {
        tag = "ride_replay_rate"
        contentDescription = context.getString(R.string.ride_replay_rate)
        adapter = ArrayAdapter(context, android.R.layout.simple_spinner_dropdown_item,
            listOf("0.5×", "1×", "2×", "4×"))
    }
    private var replayPlaying = false
    private val replayTick = object : Runnable {
        override fun run() {
            val clock = replayClock ?: return
            val state = clock.tick(SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong())
            projectCursorAt(state.elapsedMs, syncSeekBar = true)
            if (state.playing && isAttachedToWindow) replayHandler.postDelayed(this, replayFrameIntervalMs())
            else if (!state.playing) updateReplayButton(false)
        }
    }

    private val titleView = ui.text(context.getString(R.string.ride_detail_timeline_title), 18f, true)
    private val gapBadgeView = ui.text(context.getString(R.string.ride_detail_cursor_gap), 12f, true, HorizonChromeColors.PEACH).apply {
        tag = "ride_detail_cursor_gap"
        setPadding(ui.dp(8), ui.dp(3), ui.dp(8), ui.dp(3))
        background = ui.rounded(8, HorizonChromeColors.CANVAS, outlined = true).apply {
            setStroke(ui.dp(1).coerceAtLeast(1), HorizonChromeColors.PEACH)
        }
        visibility = View.GONE
    }
    private val readoutCard: LinearLayout
    private val metricLabelViews = mutableListOf<TextView>()
    private val elapsedValueView: TextView
    private val speedValueView: TextView
    private val headroomValueView: TextView
    private val batteryValueView: TextView
    private val legendRow = ui.row().apply { tag = "ride_detail_speed_legend" }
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
    private val dragHintView = ui.text(context.getString(R.string.ride_detail_drag_hint), 12f, false, HorizonChromeColors.MUTED_INK).apply {
        tag = "ride_detail_drag_hint"
    }

    var onCursorChanged: ((MobileRideDetailCursorDto) -> Unit)? = null

    init {
        tag = "ride_detail_timeline"
        orientation = VERTICAL
        setPadding(0, ui.dp(8), 0, ui.dp(8))
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 0f)

        val headerRow = ui.row()
        headerRow.addView(titleView, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        headerRow.addView(gapBadgeView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        titleView.textSize = 20f
        gapBadgeView.background = null
        gapBadgeView.setPadding(0, 0, 0, 0)
        gapBadgeView.setTextColor(HorizonChromeColors.PEACH)
        addView(headerRow, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        readoutCard = ui.column().apply {
            tag = "ride_detail_cursor_readout"
            setPadding(ui.dp(10), ui.dp(10), ui.dp(10), ui.dp(10))
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 12f)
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
        readoutCard.visibility = View.GONE

        addView(
            chartView,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(128)).apply { topMargin = ui.dp(8) },
        )
        addView(
            legendRow,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(6) },
        )
        gapBadgeView.visibility = View.VISIBLE
        seekBar.progressTintList = android.content.res.ColorStateList.valueOf(HorizonChromeColors.PEACH)
        seekBar.thumbTintList = android.content.res.ColorStateList.valueOf(HorizonChromeColors.PEACH)
        addView(
            seekBar,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) },
        )
        val replayControls = ui.row().apply { gravity = Gravity.CENTER_VERTICAL }
        replayControls.addView(replayToggle, LayoutParams(0, ui.dp(48), 1f))
        replayControls.addView(replayRate, LayoutParams(ui.dp(96), ui.dp(48)))
        addView(replayControls, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(4) })
        replayRate.onItemSelectedListener = object : android.widget.AdapterView.OnItemSelectedListener {
            override fun onNothingSelected(parent: android.widget.AdapterView<*>?) = Unit
            override fun onItemSelected(parent: android.widget.AdapterView<*>?, view: View?, position: Int, id: Long) {
                val clock = replayClock ?: return
                val state = clock.setRate(replayRateAt(position), SystemClock.elapsedRealtime().toULong())
                if (replayPlaying) {
                    projectCursorAt(state.elapsedMs, syncSeekBar = true)
                    updateReplayButton(state.playing)
                }
            }
        }
        addView(
            dragHintView,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(4) },
        )

        chartView.onScrub = { elapsedMs -> seekToElapsedMs(elapsedMs) }
        chartView.accessibilityDelegate = object : AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                val total = effectiveDurationMs()
                if ((timeline.points.isNotEmpty() || listeningEvents.isNotEmpty()) && total > 0uL) {
                    val elapsed = currentCursor?.cursorElapsedMs ?: 0uL
                    if (elapsed < total) {
                        info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD)
                    }
                    if (elapsed > 0uL) {
                        info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD)
                    }
                }
            }

            override fun performAccessibilityAction(host: View, action: Int, args: Bundle?): Boolean {
                val total = effectiveDurationMs()
                if ((timeline.points.isEmpty() && listeningEvents.isEmpty()) || total == 0uL) {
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
                val totalDuration = effectiveDurationMs()
                val clamped = progress.coerceAtLeast(0).toULong()
                val mapped = if (totalDuration > Int.MAX_VALUE.toULong()) {
                    ((clamped.toDouble() / seekBarMax()) * totalDuration.toDouble()).roundToLong().coerceAtLeast(0L).toULong()
                } else {
                    clamped.coerceAtMost(totalDuration)
                }
                seekToElapsedMs(mapped)
            }

            override fun onStartTrackingTouch(seekBar: SeekBar?) = Unit
            override fun onStopTrackingTouch(seekBar: SeekBar?) = Unit
        })
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
        readoutCard.background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 12f)
        titleView.setTextColor(HorizonChromeColors.INK)
        dragHintView.setTextColor(HorizonChromeColors.MUTED_INK)
        for (i in 0 until metricLabelViews.size) metricLabelViews[i].setTextColor(HorizonChromeColors.MUTED_INK)
        gapBadgeView.setTextColor(HorizonChromeColors.PEACH)
        gapBadgeView.background = null
        updateLegend(timeline)
        chartView.refreshPalette()
        currentCursor?.let { renderReadout(it, useMetricUnits) }
    }

    private fun addMetricCell(row: LinearLayout, labelRes: Int, valueTag: String): TextView {
        val cell = ui.column()
        val labelView = ui.text(context.getString(labelRes), 11.5f, false, HorizonChromeColors.MUTED_INK).apply {
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        metricLabelViews += labelView
        cell.addView(labelView)
        val value = ui.text(context.getString(R.string.unavailable), 15f, true, HorizonChromeColors.INK).apply {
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
        useMetricUnits: Boolean = this.useMetricUnits,
    ) {
        stopReplay()
        closeReplayHandles()
        timeline = nextTimeline
        listeningEvents = events
        currentCursor = null
        this.useMetricUnits = useMetricUnits
        createReplayHandles()
        chartView.updateTimeline(nextTimeline, effectiveDurationMs())
        updateLegend(nextTimeline)

        updatingSeekBar = true
        seekBar.max = seekBarMax()
        seekBar.isEnabled = nextTimeline.points.isNotEmpty() || events.isNotEmpty()
        updatingSeekBar = false

        val startMs = initialElapsedMs ?: nextTimeline.points.firstOrNull()?.elapsedMs ?: 0uL
        replayRate.setSelection(1)
        replayToggle.isEnabled = effectiveDurationMs() > 0uL
        replayRate.isEnabled = effectiveDurationMs() > 0uL
        seekToElapsedMs(startMs)
    }

    fun seekToElapsedMs(elapsedMs: ULong) {
        val maxDuration = effectiveDurationMs()
        val clamped = if (maxDuration == 0uL) 0uL else elapsedMs.coerceAtMost(maxDuration)
        val now = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        replayClock?.pause(now)
        replayClock?.seek(clamped, now)
        replayHandler.removeCallbacks(replayTick)
        updateReplayButton(false)
        projectCursorAt(clamped, syncSeekBar = true)
    }

    fun currentCursor(): MobileRideDetailCursorDto? = currentCursor

    fun currentTimeline(): MobileRideDetailTimelineDto = timeline

    private fun replayRateAt(position: Int): MobileRideReplayRateDto = when (position) {
        0 -> MobileRideReplayRateDto.HALF
        2 -> MobileRideReplayRateDto.DOUBLE
        3 -> MobileRideReplayRateDto.QUADRUPLE
        else -> MobileRideReplayRateDto.NORMAL
    }

    private fun toggleReplay() {
        val clock = replayClock ?: return
        if (effectiveDurationMs() == 0uL) return
        val now = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()
        if (replayPlaying) {
            stopReplay()
        } else {
            clock.setRate(replayRateAt(replayRate.selectedItemPosition), now)
            val playing = clock.play(now)
            updateReplayButton(playing.playing)
            projectCursorAt(playing.elapsedMs, syncSeekBar = true)
            if (!playing.playing) return
            replayHandler.removeCallbacks(replayTick)
            replayHandler.postDelayed(replayTick, replayFrameIntervalMs())
        }
    }

    private fun updateReplayButton(playing: Boolean) {
        replayPlaying = playing
        val label = context.getString(if (playing) R.string.ride_replay_pause else R.string.ride_replay_play)
        replayToggle.text = label
        replayToggle.contentDescription = label
    }

    private fun stopReplay() {
        replayHandler.removeCallbacks(replayTick)
        if (!replayPlaying) return
        val state = replayClock?.pause(SystemClock.elapsedRealtime().toULong())
        updateReplayButton(false)
        if (state != null) projectCursorAt(state.elapsedMs, syncSeekBar = true)
    }

    private fun closeReplayHandles() {
        timelineProjection?.close()
        timelineProjection = null
        replayClock?.close()
        replayClock = null
    }

    private fun createReplayHandles() {
        if (timelineProjection == null) timelineProjection = MobileRideDetailTimelineHandle(timeline, listeningEvents)
        if (replayClock == null) {
            replayClock = MobileRideReplayClockHandle(effectiveDurationMs()).also { clock ->
                currentCursor?.cursorElapsedMs?.let { clock.seek(it, SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()) }
            }
        }
    }

    private fun replayFrameIntervalMs(): Long {
        val motionEnabled = android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.O ||
            android.animation.ValueAnimator.areAnimatorsEnabled()
        return if (motionEnabled) 100L else 500L
    }

    override fun onDetachedFromWindow() {
        stopReplay()
        closeReplayHandles()
        super.onDetachedFromWindow()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (timeline.points.isNotEmpty() || listeningEvents.isNotEmpty()) createReplayHandles()
    }

    override fun onVisibilityAggregated(isVisible: Boolean) {
        super.onVisibilityAggregated(isVisible)
        if (!isVisible) stopReplay()
    }

    internal fun renderedGapRects(widthPx: Int = chartView.width, heightPx: Int = chartView.height): List<RectF> =
        chartView.computeGeometry(widthPx, heightPx).gapRects

    internal fun renderedSpeedSegments(widthPx: Int = chartView.width, heightPx: Int = chartView.height): List<List<PointF>> =
        chartView.computeGeometry(widthPx, heightPx).speedSegments

    private fun effectiveDurationMs(): ULong {
        val lastListeningMs = listeningEvents.maxOfOrNull { it.elapsedMs } ?: 0uL
        return maxOf(timeline.totalDurationMs, lastListeningMs)
    }

    private fun seekBarMax(): Int {
        val duration = effectiveDurationMs()
        if (duration == 0uL) return 1
        return if (duration > Int.MAX_VALUE.toULong()) 10_000 else duration.toInt().coerceAtLeast(1)
    }

    private fun projectCursorAt(elapsedMs: ULong, syncSeekBar: Boolean) {
        val projected = timelineProjection?.cursorAt(elapsedMs) ?: return
        currentCursor = projected
        chartView.cursor = projected
        chartView.invalidate()

        if (syncSeekBar) {
            val totalDuration = effectiveDurationMs()
            updatingSeekBar = true
            seekBar.progress = if (totalDuration > Int.MAX_VALUE.toULong() && totalDuration > 0uL) {
                ((elapsedMs.toDouble() / totalDuration.toDouble()) * seekBar.max).roundToLong().toInt()
            } else {
                elapsedMs.coerceAtMost(seekBar.max.toULong()).toInt()
            }
            updatingSeekBar = false
        }

        renderReadout(projected, useMetricUnits)
        onCursorChanged?.invoke(projected)
    }

    private fun renderReadout(
        cursor: MobileRideDetailCursorDto,
        useMetricUnits: Boolean = this.useMetricUnits,
    ) {
        val unavailable = context.getString(R.string.unavailable)
        val gapLabel = context.getString(R.string.ride_detail_cursor_gap)
        val elapsedText = RideMetricFormatting.duration(cursor.cursorElapsedMs)
        elapsedValueView.text = elapsedText
        elapsedValueView.setTextColor(HorizonChromeColors.INK)
        gapBadgeView.visibility = if (cursor.inGap) View.VISIBLE else View.GONE

        if (cursor.inGap) {
            speedValueView.text = gapLabel
            speedValueView.setTextColor(HorizonChromeColors.PEACH)
            titleView.text = gapLabel
            titleView.setTextColor(HorizonChromeColors.INK)
            gapBadgeView.text = elapsedText
            headroomValueView.text = unavailable
            headroomValueView.setTextColor(HorizonChromeColors.MUTED_INK)
            batteryValueView.text = unavailable
            batteryValueView.setTextColor(HorizonChromeColors.MUTED_INK)
            chartView.stateDescription = "$elapsedText, $gapLabel"
            return
        }

        val speedText = cursor.speedMmPerS?.let {
            "${RideMetricFormatting.rideSpeed(abs(it.toLong()), useMetricUnits)} ${RideMetricFormatting.rideSpeedUnit(context, useMetricUnits)}"
        } ?: unavailable
        speedValueView.text = speedText
        speedValueView.setTextColor(if (cursor.speedMmPerS != null) HorizonChromeColors.INK else HorizonChromeColors.MUTED_INK)
        titleView.text = speedText
        titleView.setTextColor(HorizonChromeColors.INK)
        gapBadgeView.text = elapsedText

        val headroomText = cursor.headroomPermille?.let {
            "${ridePermillePercentLabel(it.toLong()).text}%"
        } ?: unavailable
        headroomValueView.text = headroomText
        headroomValueView.setTextColor(if (cursor.headroomPermille != null) HorizonChromeColors.INK else HorizonChromeColors.MUTED_INK)

        val batteryText = cursor.batteryPercent?.let { "${it.toInt()}%" } ?: unavailable
        batteryValueView.text = batteryText
        batteryValueView.setTextColor(if (cursor.batteryPercent != null) HorizonChromeColors.INK else HorizonChromeColors.MUTED_INK)

        chartView.stateDescription = "$elapsedText, $speedText, $headroomText, $batteryText"
    }

    private fun updateLegend(timeline: MobileRideDetailTimelineDto) {
        legendRow.removeAllViews()
        val hasHeadroom = timeline.points.any { it.headroomPermille != null }
        val hasBattery = timeline.points.any { it.batteryPercent != null }
        val items = buildList {
            add(LegendItem(context.getString(R.string.ride_detail_cursor_speed), HorizonChromeColors.PEACH))
            if (hasHeadroom) add(LegendItem(context.getString(R.string.ride_detail_cursor_headroom), HorizonChromeColors.MINT))
            if (hasBattery) add(LegendItem(context.getString(R.string.ride_detail_cursor_battery), ui.cyan))
        }
        items.forEachIndexed { index, item ->
            val chip = ui.row()
            val dot = View(context).apply {
                background = ui.rounded(4, item.color, outlined = false)
            }
            chip.addView(dot, LayoutParams(ui.dp(8), ui.dp(8)))
            chip.addView(ui.text(item.label, 12f, false, HorizonChromeColors.MUTED_INK).apply {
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
        private var effectiveDuration: ULong = 0uL
        private var cachedGeometry: TimelineRenderGeometry = TimelineRenderGeometry(emptyList(), emptyList(), emptyList(), emptyList())
        private var cachedWidth = 0
        private var cachedHeight = 0
        private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
        private var downX = 0f
        private var downY = 0f
        private var isHorizontalScrub = false
        var cursor: MobileRideDetailCursorDto? = null
        var onScrub: ((ULong) -> Unit)? = null

        private val padX = ui.dp(8).toFloat()
        private val padY = ui.dp(10).toFloat()
        private val cornerRadius = ui.dp(12).toFloat()
        private val singlePointDotRadius = ui.dp(3).toFloat()
        private val cursorDotRadius = ui.dp(4).toFloat()
        private val seriesPath = Path()
        private val fillPath = Path()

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
        private val speedFillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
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
            bgPaint.color = HorizonChromeColors.CANVAS
            gridPaint.color = HorizonChromeColors.DIVIDER
            val caution = HorizonChromeColors.PEACH
            gapFillPaint.color = Color.argb(44, Color.red(caution), Color.green(caution), Color.blue(caution))
            gapBorderPaint.color = Color.argb(140, Color.red(caution), Color.green(caution), Color.blue(caution))
            speedPaint.color = HorizonChromeColors.PEACH
            headroomPaint.color = HorizonChromeColors.MINT
            batteryPaint.color = ui.cyan
            cursorLinePaint.color = HorizonChromeColors.INK
            updateSpeedFillShader(height)
            invalidate()
        }

        private fun updateSpeedFillShader(h: Int) {
            if (h <= 0) {
                speedFillPaint.shader = null
                return
            }
            val plotBottom = (h - padY).coerceAtLeast(padY + 1f)
            val topTint = Color.argb(88, 255, 150, 110)
            val bottomTint = Color.argb(0, 255, 150, 110)
            speedFillPaint.shader = LinearGradient(0f, padY, 0f, plotBottom, topTint, bottomTint, Shader.TileMode.CLAMP)
        }

        fun updateTimeline(nextTimeline: MobileRideDetailTimelineDto, totalDurationMs: ULong) {
            timeline = nextTimeline
            effectiveDuration = totalDurationMs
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
            updateSpeedFillShader(h)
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
            totalDurationMsOverride = effectiveDuration,
        )

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            if (width <= 0 || height <= 0) return

            if (cachedWidth != width || cachedHeight != height) {
                rebuildGeometryCache(width, height)
            }

            val plotLeft = padX
            val plotRight = (width - padX).coerceAtLeast(plotLeft + 1f)
            val plotTop = padY
            val plotBottom = (height - padY).coerceAtLeast(plotTop + 1f)

            val geometry = cachedGeometry
            val gapRects = geometry.gapRects
            for (i in 0 until gapRects.size) {
                val rect = gapRects[i]
                canvas.drawRect(rect, gapFillPaint)
                canvas.drawLine(rect.left, rect.top, rect.left, rect.bottom, gapBorderPaint)
                canvas.drawLine(rect.right, rect.top, rect.right, rect.bottom, gapBorderPaint)
            }

            drawSpeedFill(canvas, geometry.speedSegments, plotBottom)
            drawSeries(canvas, geometry.speedSegments, speedPaint)
            drawSeries(canvas, geometry.headroomSegments, headroomPaint)
            drawSeries(canvas, geometry.batterySegments, batteryPaint)

            val activeCursor = cursor ?: return
            if (timeline.points.isEmpty() && effectiveDuration == 0uL) return
            val span = effectiveDuration.coerceAtLeast(1uL).toDouble()
            val cursorX = plotLeft + ((activeCursor.cursorElapsedMs.toDouble() / span).coerceIn(0.0, 1.0) * (plotRight - plotLeft)).toFloat()
            cursorLinePaint.color = if (activeCursor.inGap) HorizonChromeColors.PEACH else HorizonChromeColors.INK
            canvas.drawLine(cursorX, plotTop, cursorX, plotBottom, cursorLinePaint)

            if (!activeCursor.inGap) {
                val sampleIdx = activeCursor.sampleIndex?.toInt()
                val point = sampleIdx?.let { timeline.points.getOrNull(it) }
                val speedMmPerS = point?.speedMmPerS
                if (point != null && speedMmPerS != null) {
                    val norm = (abs(speedMmPerS.toLong()).toFloat() / geometry.maxSpeedMmPerS).coerceIn(0f, 1f)
                    val dotY = plotBottom - norm * (plotBottom - plotTop)
                    dotPaint.color = HorizonChromeColors.PEACH
                    canvas.drawCircle(cursorX, dotY, cursorDotRadius, dotPaint)
                }
            }
        }

        private fun drawSpeedFill(canvas: Canvas, segments: List<List<PointF>>, plotBottom: Float) {
            if (speedFillPaint.shader == null) return
            for (s in 0 until segments.size) {
                val segment = segments[s]
                if (segment.size < 2) continue
                fillPath.reset()
                fillPath.moveTo(segment[0].x, plotBottom)
                for (i in 0 until segment.size) {
                    fillPath.lineTo(segment[i].x, segment[i].y)
                }
                fillPath.lineTo(segment[segment.size - 1].x, plotBottom)
                fillPath.close()
                canvas.drawPath(fillPath, speedFillPaint)
            }
        }

        private fun drawSeries(canvas: Canvas, segments: List<List<PointF>>, paint: Paint) {
            for (s in 0 until segments.size) {
                val segment = segments[s]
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

        private fun scrubToX(x: Float) {
            val plotWidth = (width - 2f * padX).coerceAtLeast(1f)
            val fraction = ((x - padX) / plotWidth).coerceIn(0f, 1f)
            val targetMs = (fraction * effectiveDuration.toDouble()).roundToLong().coerceAtLeast(0L).toULong()
            onScrub?.invoke(targetMs)
        }

        override fun onTouchEvent(event: MotionEvent): Boolean {
            if ((timeline.points.isEmpty() && effectiveDuration == 0uL) || width <= 0) return super.onTouchEvent(event)
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downX = event.x
                    downY = event.y
                    isHorizontalScrub = false
                    return true
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = abs(event.x - downX)
                    val dy = abs(event.y - downY)
                    if (!isHorizontalScrub) {
                        if (dy > touchSlop && dy > dx) {
                            parent?.requestDisallowInterceptTouchEvent(false)
                            return false
                        }
                        if (dx > touchSlop && dx >= dy) {
                            isHorizontalScrub = true
                            parent?.requestDisallowInterceptTouchEvent(true)
                        } else {
                            return true
                        }
                    }
                    scrubToX(event.x)
                    return true
                }
                MotionEvent.ACTION_UP -> {
                    parent?.requestDisallowInterceptTouchEvent(false)
                    if (!isHorizontalScrub) {
                        scrubToX(event.x)
                    }
                    isHorizontalScrub = false
                    performClick()
                    return true
                }
                MotionEvent.ACTION_CANCEL -> {
                    parent?.requestDisallowInterceptTouchEvent(false)
                    isHorizontalScrub = false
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
    private data class CellSpec(val labelRes: Int, val valueTag: String)

    private val ui = CutoutUi(context)
    private val palette get() = analyticsPalette(ui)
    private var current: MobileRideDetailTelemetryAggregatesDto? = null
    private var useMetricUnits: Boolean = false
    private val labelViews = mutableListOf<TextView>()
    private val hairlineViews = mutableListOf<View>()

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

        addView(titleView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        addView(intensityBar, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(12)).apply { topMargin = ui.dp(10) })
        addView(intensitySharesView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(6) })
        addView(gridContainer, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })

        val singleColumn = resources.configuration.fontScale >= 1.4f
        val cells = listOf(
            CellSpec(R.string.ride_detail_agg_max_speed, "ride_detail_agg_max_speed"),
            CellSpec(R.string.ride_detail_agg_avg_speed, "ride_detail_agg_avg_speed"),
            CellSpec(R.string.ride_detail_agg_peak_pwm, "ride_detail_agg_peak_pwm"),
            CellSpec(R.string.ride_detail_agg_climb_descent, "ride_detail_agg_climb_descent"),
            CellSpec(R.string.ride_detail_agg_max_temp, "ride_detail_agg_max_temp"),
            CellSpec(R.string.ride_detail_agg_battery, "ride_detail_agg_battery"),
            CellSpec(R.string.ride_detail_agg_max_pitch, "ride_detail_agg_max_pitch"),
            CellSpec(R.string.ride_detail_agg_max_g, "ride_detail_agg_max_g"),
        )

        val valueViews = linkedMapOf<String, TextView>()
        val chunkSize = if (singleColumn) 1 else 2
        val rows = cells.chunked(chunkSize)
        rows.forEachIndexed { rowIndex, rowItems ->
            if (rowIndex > 0) {
                gridContainer.addView(hairlineHorizontal())
            }
            val rowLayout = ui.row()
            rowItems.forEachIndexed { colIndex, cellSpec ->
                if (colIndex > 0) {
                    rowLayout.addView(hairlineVertical())
                }
                val cell = ui.column().apply {
                    setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
                }
                val labelView = ui.text(context.getString(cellSpec.labelRes), 11.5f, true, palette.muted)
                labelViews += labelView
                cell.addView(labelView)
                val value = ui.text(context.getString(R.string.unavailable), 15f, true, palette.ink).apply {
                    tag = cellSpec.valueTag
                    fontFeatureSettings = "tnum"
                }
                valueViews[cellSpec.valueTag] = value
                cell.addView(value, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(3) })
                rowLayout.addView(cell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            }
            gridContainer.addView(rowLayout, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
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

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        val activePalette = palette
        background = cockpitCardDrawable(context, activePalette.card, activePalette.stroke, radiusDp = 18f)
        gridContainer.background = cockpitCardDrawable(context, activePalette.canvas, activePalette.stroke, radiusDp = 12f)
        titleView.setTextColor(activePalette.ink)
        intensitySharesView.setTextColor(activePalette.muted)
        for (i in 0 until labelViews.size) labelViews[i].setTextColor(activePalette.muted)
        for (i in 0 until hairlineViews.size) hairlineViews[i].setBackgroundColor(activePalette.stroke)
        intensityBar.invalidate()
        current?.let { setAggregates(it, useMetricUnits) }
    }

    private fun hairlineHorizontal(): View = View(context).apply {
        setBackgroundColor(palette.stroke)
        layoutParams = LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(1).coerceAtLeast(1))
        hairlineViews += this
    }

    private fun hairlineVertical(): View = View(context).apply {
        setBackgroundColor(palette.stroke)
        layoutParams = LayoutParams(ui.dp(1).coerceAtLeast(1), ViewGroup.LayoutParams.MATCH_PARENT)
        hairlineViews += this
    }

    fun setSamples(
        samples: List<MobileRideDetailAggregateSampleDto>,
        useMetricUnits: Boolean = this.useMetricUnits,
    ) {
        setAggregates(mobileComputeRideDetailAggregates(samples), useMetricUnits)
    }

    fun setAggregates(
        aggregates: MobileRideDetailTelemetryAggregatesDto,
        useMetricUnits: Boolean = this.useMetricUnits,
    ) {
        current = aggregates
        this.useMetricUnits = useMetricUnits
        val unavailable = context.getString(R.string.unavailable)
        val speedUnit = RideMetricFormatting.rideSpeedUnit(context, useMetricUnits)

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
            aggregates.maxSpeedMmPerS?.let { "${RideMetricFormatting.rideSpeed(abs(it).toLong(), useMetricUnits)} $speedUnit" },
        )
        bind(
            avgSpeedValueView,
            aggregates.averageSpeedMmPerS?.let { "${RideMetricFormatting.rideSpeed(abs(it).toLong(), useMetricUnits)} $speedUnit" },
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
                val gain = rideElevationDisplayForUnits(gainMm, useMetricUnits = useMetricUnits)
                val loss = rideElevationDisplayForUnits(lossMm, useMetricUnits = useMetricUnits)
                "+${gain.text} ${gain.unitSymbol} / -${loss.text} ${loss.unitSymbol}"
            } else null,
        )
        bind(
            maxTempValueView,
            aggregates.maxTemperatureMc?.let {
                rideTemperatureDisplay(it).let { d -> "${d.text} ${d.unitSymbol}" }
            },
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
            aggregates.maxPitchMillidegrees?.let {
                rideAngleDisplay(abs(it)).let { d -> "${d.text}${d.unitSymbol}" }
            },
        )
        bind(
            maxGValueView,
            aggregates.maxAccelMilliG?.let {
                rideAccelGDisplay(it.coerceAtMost(Int.MAX_VALUE.toUInt()).toInt())
                    .let { d -> "${d.text} ${d.unitSymbol}" }
            },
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
                val activePalette = palette
                val cruise = data.cruiseSharePermille.toInt()
                val fast = data.fastSharePermille.toInt()
                val send = data.sendSharePermille.toInt()
                val unknown = data.unknownSharePermille.toInt()
                val total = (cruise + fast + send + unknown).toFloat()
                if (total > 0f) {
                    val lastActive = when {
                        unknown > 0 -> 3
                        send > 0 -> 2
                        fast > 0 -> 1
                        cruise > 0 -> 0
                        else -> -1
                    }
                    var x = 0f
                    x = drawSlice(canvas, x, w, h, total, 0, lastActive, cruise, activePalette.safe)
                    x = drawSlice(canvas, x, w, h, total, 1, lastActive, fast, activePalette.caution)
                    x = drawSlice(canvas, x, w, h, total, 2, lastActive, send, activePalette.alert)
                    drawSlice(canvas, x, w, h, total, 3, lastActive, unknown, cockpitColorWithAlpha(activePalette.muted, 0.4f))
                }
            }
            canvas.restoreToCount(save)
        }

        private fun drawSlice(
            canvas: Canvas,
            startX: Float,
            totalWidth: Float,
            height: Float,
            total: Float,
            index: Int,
            lastActive: Int,
            share: Int,
            color: Int,
        ): Float {
            if (share <= 0) return startX
            val segW = if (index == lastActive) (totalWidth - startX) else (share / total) * totalWidth
            segRect.set(startX, 0f, (startX + segW).coerceAtMost(totalWidth), height)
            paint.color = color
            canvas.drawRect(segRect, paint)
            return startX + segW
        }
    }
}

internal data class RideDetailMeasurementCellData(
    val id: String,
    val label: String,
    val value: String,
    val detail: String? = null,
    val isAvailable: Boolean,
    val isSpikeWarning: Boolean = false,
)

internal data class RideDetailRechargeStopRowData(
    val windowText: String,
    val energyText: String,
    val isAvailable: Boolean,
)

internal data class RideDetailMeasurementPresentationData(
    val energyCells: List<RideDetailMeasurementCellData>,
    val peakCells: List<RideDetailMeasurementCellData>,
    val qualityNote: String,
    val rechargeStops: List<RideDetailRechargeStopRowData>,
)

internal object RideDetailMeasurementsFormatter {
    fun wattHoursText(microwattHours: ULong): String =
        rideEnergyWhDisplay(microwattHours).let { "${it.text} ${it.unitSymbol}" }

    fun signedWattHoursText(microwattHours: Long): String =
        rideSignedEnergyWhDisplay(microwattHours).let { "${it.text} ${it.unitSymbol}" }

    fun present(
        context: Context,
        measurements: MobileRideMeasurementsDto?,
        useMetricUnits: Boolean = false,
    ): RideDetailMeasurementPresentationData {
        val unavailable = context.getString(R.string.unavailable)
        val speedUnit = RideMetricFormatting.rideSpeedUnit(context, useMetricUnits)
        val energy = measurements?.energy
        val energyCells = listOf(
            RideDetailMeasurementCellData(
                id = "used",
                label = context.getString(R.string.ride_detail_meas_used),
                value = energy?.let { wattHoursText(it.usedUwh) } ?: unavailable,
                isAvailable = energy != null,
            ),
            RideDetailMeasurementCellData(
                id = "regenerated",
                label = context.getString(R.string.ride_detail_meas_regen),
                value = energy?.let { wattHoursText(it.regeneratedUwh) } ?: unavailable,
                isAvailable = energy != null,
            ),
            RideDetailMeasurementCellData(
                id = "recharged",
                label = context.getString(R.string.ride_detail_meas_recharged),
                value = energy?.let { wattHoursText(it.rechargedUwh) } ?: unavailable,
                isAvailable = energy != null,
            ),
            RideDetailMeasurementCellData(
                id = "net_change",
                label = context.getString(R.string.ride_detail_meas_net_change),
                value = energy?.let { signedWattHoursText(it.netChangeUwh) } ?: unavailable,
                isAvailable = energy != null,
            ),
        )

        val rawEvidenceDetail = measurements?.rawSpeedMmPerS?.let { raw ->
            val ts = "@ ${RideMetricFormatting.duration(raw.atMs)}"
            when (measurements.rawSpeedEvidence) {
                MobileRideSpeedEvidenceDto.GPS_CORROBORATED ->
                    "$ts · ${context.getString(R.string.ride_detail_meas_evidence_corroborated)}"
                MobileRideSpeedEvidenceDto.WHEEL_SPIN ->
                    "$ts · ${context.getString(R.string.ride_detail_meas_evidence_wheel_spin)}"
                MobileRideSpeedEvidenceDto.GPS_DISAGREEMENT ->
                    "$ts · ${context.getString(R.string.ride_detail_meas_evidence_disagreement)}"
                MobileRideSpeedEvidenceDto.GPS_MISSING ->
                    "$ts · ${context.getString(R.string.ride_detail_meas_evidence_gps_missing)}"
                MobileRideSpeedEvidenceDto.NO_SPEED -> ts
            }
        }

        val peakCells = buildList {
            add(
                RideDetailMeasurementCellData(
                    id = "phase_peak",
                    label = context.getString(R.string.ride_detail_meas_phase_peak),
                    value = measurements?.phaseCurrentPeakMa?.let {
                        rideCurrentDisplay(it.value.coerceAtMost(Int.MAX_VALUE.toUInt()).toInt())
                            .let { d -> "${d.text} ${d.unitSymbol}" }
                    } ?: unavailable,
                    detail = measurements?.phaseCurrentPeakMa?.let {
                        "@ ${RideMetricFormatting.duration(it.atMs)}"
                    },
                    isAvailable = measurements?.phaseCurrentPeakMa != null,
                ),
            )
            add(
                RideDetailMeasurementCellData(
                    id = "pwm_peak",
                    label = context.getString(R.string.ride_detail_meas_pwm_peak),
                    value = measurements?.instantaneousPwmPermille?.let {
                        "${ridePermillePercentLabel(it.value.toLong()).text}%"
                    } ?: unavailable,
                    detail = measurements?.instantaneousPwmPermille?.let {
                        "@ ${RideMetricFormatting.duration(it.atMs)}"
                    },
                    isAvailable = measurements?.instantaneousPwmPermille != null,
                ),
            )
            add(
                RideDetailMeasurementCellData(
                    id = "sustained_duty",
                    label = context.getString(R.string.ride_detail_meas_sustained_duty),
                    value = measurements?.sustainedDuty?.let {
                        "${ridePermillePercentLabel(it.averagePwmPermille.toLong()).text}%"
                    } ?: unavailable,
                    detail = measurements?.sustainedDuty?.let {
                        "${RideMetricFormatting.duration(it.startMs)}–${RideMetricFormatting.duration(it.endMs)}"
                    },
                    isAvailable = measurements?.sustainedDuty != null,
                ),
            )
            add(
                RideDetailMeasurementCellData(
                    id = "verified_speed",
                    label = context.getString(R.string.ride_detail_meas_verified_speed),
                    value = measurements?.corroboratedSpeedMmPerS?.let {
                        "${RideMetricFormatting.rideSpeed(it.value.toLong(), useMetricUnits)} $speedUnit"
                    } ?: unavailable,
                    detail = measurements?.corroboratedSpeedMmPerS?.let {
                        "@ ${RideMetricFormatting.duration(it.atMs)}"
                    },
                    isAvailable = measurements?.corroboratedSpeedMmPerS != null,
                ),
            )
            measurements?.rawSpeedMmPerS?.let { raw ->
                val isSpike = mobileSpeedEvidenceIsSpikeWarning(measurements.rawSpeedEvidence)
                add(
                    RideDetailMeasurementCellData(
                        id = "raw_speed",
                        label = context.getString(R.string.ride_detail_meas_raw_speed),
                        value = "${RideMetricFormatting.rideSpeed(raw.value.toLong(), useMetricUnits)} $speedUnit",
                        detail = rawEvidenceDetail,
                        isAvailable = true,
                        isSpikeWarning = isSpike,
                    ),
                )
            }
        }

        val qualityNote = when (
            val quality = measurements?.let(::mobileClassifyRideMeasurementQuality)
                ?: MobileRideMeasurementQualityDto.Unavailable
        ) {
            is MobileRideMeasurementQualityDto.Mixed -> context.getString(
                R.string.ride_detail_meas_quality_mixed,
                quality.qualifiedIntervals.toLong(),
                quality.excludedIntervals.toLong(),
            )
            is MobileRideMeasurementQualityDto.Clean -> context.getString(
                R.string.ride_detail_meas_quality_clean,
                quality.qualifiedIntervals.toLong(),
            )
            is MobileRideMeasurementQualityDto.NoQualified -> context.getString(
                R.string.ride_detail_meas_quality_no_qualified,
                quality.excludedIntervals.toLong(),
            )
            MobileRideMeasurementQualityDto.Unavailable ->
                context.getString(R.string.ride_detail_meas_quality_unavailable)
        }

        val rechargeStops = (measurements?.rechargeStops ?: emptyList()).map { stop ->
            val uwh = stop.rechargedUwh
            val energyText = when {
                uwh == null -> unavailable
                uwh > 0uL -> "+${wattHoursText(uwh)}"
                else -> wattHoursText(0uL)
            }
            RideDetailRechargeStopRowData(
                windowText = "${RideMetricFormatting.duration(stop.startMs)}–${RideMetricFormatting.duration(stop.endMs)}",
                energyText = energyText,
                isAvailable = uwh != null,
            )
        }

        return RideDetailMeasurementPresentationData(
            energyCells = energyCells,
            peakCells = peakCells,
            qualityNote = qualityNote,
            rechargeStops = rechargeStops,
        )
    }
}

/**
 * Separated ride energy used/regenerated/recharged totals, plug-in recharge stops,
 * sustained 1s duty window, and verified vs. raw wheel speed peaks backed by `MobileRideMeasurementsDto`.
 */
class RideDetailMeasurementsView(context: Context) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private val palette get() = analyticsPalette(ui)
    private var current: MobileRideMeasurementsDto? = null
    private var useMetricUnits: Boolean = false

    private val titleView = ui.text(
        context.getString(R.string.ride_detail_measurements_title),
        17f,
        true,
        palette.ink,
    ).apply {
        isAccessibilityHeading = true
    }
    private val qualityView = ui.text("", 12f, true, palette.muted).apply {
        tag = "ride_detail_meas_quality"
    }
    private val energyGridContainer = ui.column().apply {
        tag = "ride_detail_meas_energy_grid"
    }
    private val stopsCard = ui.column().apply {
        tag = "ride_detail_meas_stops_card"
        visibility = View.GONE
    }
    private val peaksGridContainer = ui.column().apply {
        tag = "ride_detail_meas_peaks_grid"
    }

    init {
        tag = "ride_detail_measurements"
        orientation = VERTICAL
        setPadding(ui.dp(14), ui.dp(14), ui.dp(14), ui.dp(14))
        background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 18f)

        addView(titleView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        addView(qualityView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(6) })
        addView(energyGridContainer, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
        addView(stopsCard, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
        addView(peaksGridContainer, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
        setMeasurements(null)
    }

    fun setMeasurements(measurements: MobileRideMeasurementsDto?, useMetric: Boolean = false) {
        current = measurements
        useMetricUnits = useMetric
        val activePalette = palette
        background = cockpitCardDrawable(context, activePalette.card, activePalette.stroke, radiusDp = 18f)
        titleView.setTextColor(activePalette.ink)
        qualityView.setTextColor(activePalette.muted)

        val presentation = RideDetailMeasurementsFormatter.present(context, measurements, useMetric)
        qualityView.text = presentation.qualityNote
        renderGrid(energyGridContainer, presentation.energyCells, activePalette)
        renderStops(presentation.rechargeStops, activePalette)
        renderGrid(peaksGridContainer, presentation.peakCells, activePalette)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        setMeasurements(current, useMetricUnits)
    }

    private fun renderStops(stops: List<RideDetailRechargeStopRowData>, activePalette: RideCockpitPalette) {
        stopsCard.removeAllViews()
        if (stops.isEmpty()) {
            stopsCard.visibility = View.GONE
            return
        }
        stopsCard.visibility = View.VISIBLE
        stopsCard.background = cockpitCardDrawable(context, activePalette.canvas, activePalette.stroke, radiusDp = 12f)
        stopsCard.setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
        stopsCard.addView(
            ui.text(context.getString(R.string.ride_detail_meas_recharge_stops), 11.5f, true, activePalette.muted),
        )
        stops.forEachIndexed { index, stop ->
            val row = ui.row().apply {
                gravity = Gravity.CENTER_VERTICAL
                tag = "ride_detail_meas_stop_$index"
                contentDescription = "${stop.windowText}: ${stop.energyText}"
            }
            row.addView(
                ui.text(stop.windowText, 13f, false, activePalette.ink).apply {
                    fontFeatureSettings = "tnum"
                },
                LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            row.addView(
                ui.text(
                    stop.energyText,
                    13.5f,
                    true,
                    if (stop.isAvailable) activePalette.safe else activePalette.muted,
                ).apply { fontFeatureSettings = "tnum" },
            )
            stopsCard.addView(
                row,
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(6)
                },
            )
        }
    }

    private fun renderGrid(
        container: LinearLayout,
        cells: List<RideDetailMeasurementCellData>,
        activePalette: RideCockpitPalette,
    ) {
        container.removeAllViews()
        container.background = cockpitCardDrawable(context, activePalette.canvas, activePalette.stroke, radiusDp = 12f)
        val chunkSize = if (resources.configuration.fontScale >= 1.4f) 1 else 2
        val rows = cells.chunked(chunkSize)
        rows.forEachIndexed { rowIndex, rowItems ->
            if (rowIndex > 0) {
                container.addView(
                    View(context).apply {
                        setBackgroundColor(activePalette.stroke)
                        layoutParams = LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(1).coerceAtLeast(1))
                    },
                )
            }
            val rowLayout = ui.row()
            rowItems.forEachIndexed { colIndex, item ->
                if (colIndex > 0) {
                    rowLayout.addView(
                        View(context).apply {
                            setBackgroundColor(activePalette.stroke)
                            layoutParams = LayoutParams(ui.dp(1).coerceAtLeast(1), ViewGroup.LayoutParams.MATCH_PARENT)
                        },
                    )
                }
                val valueColor = when {
                    item.isSpikeWarning -> activePalette.caution
                    item.isAvailable -> activePalette.ink
                    else -> activePalette.muted
                }
                val cell = ui.column().apply {
                    setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
                }
                cell.addView(ui.text(item.label, 11.5f, true, activePalette.muted))
                val valueView = ui.text(item.value, 15f, true, valueColor).apply {
                    tag = "ride_detail_meas_${item.id}"
                    fontFeatureSettings = "tnum"
                    contentDescription = if (item.detail != null) {
                        "${item.label}: ${item.value}, ${item.detail}"
                    } else {
                        "${item.label}: ${item.value}"
                    }
                }
                cell.addView(
                    valueView,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(3)
                    },
                )
                item.detail?.let { detailText ->
                    cell.addView(
                        ui.text(detailText, 11f, false, if (item.isSpikeWarning) activePalette.caution else activePalette.muted).apply {
                            tag = "ride_detail_meas_${item.id}_detail"
                            fontFeatureSettings = "tnum"
                        },
                        LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                            topMargin = ui.dp(2)
                        },
                    )
                }
                rowLayout.addView(cell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            }
            if (rowItems.size < chunkSize) {
                rowLayout.addView(View(context), LayoutParams(0, 0, 1f))
            }
            container.addView(rowLayout, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
    }
}
