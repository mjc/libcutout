package lol.cutout

import android.content.Context
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PointF
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.RippleDrawable
import android.os.Bundle
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeProvider
import android.widget.Button
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobileRideHistoryPersonalRecordsDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryRecordCandidateDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryWeeklyBucketDto
import uniffi.cutout_mobile_ffi.MobileRideSpeedIntensityTierDto
import uniffi.cutout_mobile_ffi.MobileRouteThumbnailInputPointDto
import uniffi.cutout_mobile_ffi.MobileRouteThumbnailPointDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.mobileBuildRouteThumbnailPolyline
import uniffi.cutout_mobile_ffi.mobileComputeRidePersonalRecords
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.roundToLong

internal fun analyticsPalette(ui: CutoutUi): RideCockpitPalette =
    RideCockpitPalette(
        canvas = HorizonTokens.CANVAS,
        card = 0xFF1C1725.toInt(),
        stroke = 0xFF241D2D.toInt(),
        ink = 0xFFFFF5E8.toInt(),
        muted = 0xFF9C8FA8.toInt(),
        accent = HorizonTokens.PEACH,
        safe = HorizonTokens.MINT,
        caution = HorizonTokens.AMBER,
        alert = HorizonTokens.CORAL,
        dark = true,
    )

internal fun speedTierColor(palette: RideCockpitPalette, tier: MobileRideSpeedIntensityTierDto): Int = when (tier) {
    MobileRideSpeedIntensityTierDto.CRUISE -> palette.safe
    MobileRideSpeedIntensityTierDto.FAST -> palette.caution
    MobileRideSpeedIntensityTierDto.SEND -> palette.alert
    MobileRideSpeedIntensityTierDto.UNKNOWN -> palette.muted
}

internal fun formatElevationFeet(millimetres: ULong): String {
    val feet = ((millimetres.toDouble() / 1_000.0) * 3.280839895).roundToLong()
    return "$feet ft"
}

/**
 * Custom Canvas 8-week mileage bar chart backed by `mobileComputeWeeklyRideSeries`.
 * Tapping a bar filters the ride history list to that 7-day window; tapping again clears it.
 */
class WeeklyRideChartView(context: Context) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private val palette get() = analyticsPalette(ui)
    private var buckets: List<MobileRideHistoryWeeklyBucketDto> = emptyList()
    private var selectedWeekIndex: UByte? = null

    private val titleView = ui.text(context.getString(R.string.ride_history_weekly_title), 15f, true, palette.ink).apply {
        isAccessibilityHeading = true
    }
    private val activeLabelView = ui.text("", 12f, true, palette.accent).apply {
        tag = "ride_history_weekly_active_label"
        visibility = View.GONE
    }
    private val clearButton = Button(context).apply {
        tag = "ride_history_weekly_clear"
        text = context.getString(R.string.ride_history_weekly_clear)
        textSize = 12f
        isAllCaps = false
        includeFontPadding = false
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        setTextColor(palette.ink)
        minHeight = ui.dp(44)
        minimumHeight = ui.dp(44)
        minWidth = 0
        minimumWidth = 0
        setPadding(ui.dp(10), ui.dp(6), ui.dp(10), ui.dp(6))
        elevation = 0f
        stateListAnimator = null
        background = RippleDrawable(
            ColorStateList.valueOf(if (palette.dark) 0x33FFFFFF else 0x22000000),
            cockpitCardDrawable(context, palette.canvas, palette.stroke, radiusDp = 10f),
            null,
        )
        visibility = View.GONE
        setOnClickListener {
            if (selectedWeekIndex != null) {
                selectedWeekIndex = null
                syncHeaderAndCanvas()
                onWeekSelected?.invoke(null)
            }
        }
    }
    private val canvasView = WeeklyBarsCanvasView(context).apply {
        tag = "ride_history_weekly_canvas"
    }

    var onWeekSelected: ((MobileRideHistoryWeeklyBucketDto?) -> Unit)? = null

    init {
        tag = "ride_history_weekly_chart"
        orientation = VERTICAL
        setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
        background = cockpitCardDrawable(context, palette.card, palette.stroke, radiusDp = 18f)

        val headerRow = ui.row()
        headerRow.addView(titleView, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        headerRow.addView(activeLabelView, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ui.dp(8) })
        headerRow.addView(clearButton, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        addView(headerRow, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        addView(canvasView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(112)).apply { topMargin = ui.dp(8) })

        contentDescription = context.getString(R.string.ride_history_weekly_accessibility)
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        val activePalette = palette
        background = cockpitCardDrawable(context, activePalette.card, activePalette.stroke, radiusDp = 18f)
        titleView.setTextColor(activePalette.ink)
        activeLabelView.setTextColor(activePalette.accent)
        clearButton.setTextColor(activePalette.ink)
        clearButton.background = RippleDrawable(
            ColorStateList.valueOf(if (activePalette.dark) 0x33FFFFFF else 0x22000000),
            cockpitCardDrawable(context, activePalette.canvas, activePalette.stroke, radiusDp = 10f),
            null,
        )
        canvasView.invalidate()
    }

    fun setSeries(
        nextBuckets: List<MobileRideHistoryWeeklyBucketDto>,
        selectedIndex: UByte? = selectedWeekIndex,
    ) {
        buckets = nextBuckets
        selectedWeekIndex = selectedIndex?.takeIf { idx -> nextBuckets.any { it.weekIndex == idx } }
        syncHeaderAndCanvas()
    }

    fun tapBar(index: Int) {
        val bucket = buckets.getOrNull(index) ?: return
        val next = if (selectedWeekIndex == bucket.weekIndex) null else bucket
        selectedWeekIndex = next?.weekIndex
        syncHeaderAndCanvas()
        onWeekSelected?.invoke(next)
    }

    fun selectWeek(weekIndex: UByte?) {
        val next = weekIndex?.let { idx -> buckets.firstOrNull { it.weekIndex == idx } }
        selectedWeekIndex = next?.weekIndex
        syncHeaderAndCanvas()
        onWeekSelected?.invoke(next)
    }

    internal fun selectedBucket(): MobileRideHistoryWeeklyBucketDto? =
        selectedWeekIndex?.let { idx -> buckets.firstOrNull { it.weekIndex == idx } }

    internal fun currentBuckets(): List<MobileRideHistoryWeeklyBucketDto> = buckets

    internal fun accessibilityDescriptionForBar(index: Int, bucket: MobileRideHistoryWeeklyBucketDto): String {
        val count = bucket.rideCount.toInt()
        val countText = resources.getQuantityString(R.plurals.ride_history_weekly_rides_count, count, count)
        val dist = RideMetricFormatting.distance(context, bucket.totalDistanceMm.toDouble() / 1_000.0)
        return context.getString(
            R.string.ride_history_weekly_bar_accessibility,
            index + 1,
            countText,
            dist,
        )
    }

    internal fun barBounds(index: Int): RectF? = canvasView.barBounds(index)

    internal fun accessibilityNodeProviderForTest(): AccessibilityNodeProvider = canvasView.accessibilityNodeProvider

    internal fun focusedBarIndexForTest(): Int = canvasView.focusedBarIndex

    internal fun canvasViewForTest(): View = canvasView

    private fun syncHeaderAndCanvas() {
        val selected = selectedBucket()
        if (selected != null) {
            val distance = RideMetricFormatting.distance(context, selected.totalDistanceMm.toDouble() / 1_000.0)
            activeLabelView.text = context.getString(
                R.string.ride_history_weekly_filter_active,
                selected.rideCount.toInt(),
                distance,
            )
            activeLabelView.visibility = View.VISIBLE
            clearButton.visibility = View.VISIBLE
        } else {
            activeLabelView.visibility = View.GONE
            clearButton.visibility = View.GONE
        }

        contentDescription = buildString {
            append(context.getString(R.string.ride_history_weekly_accessibility))
            if (selected != null) {
                append(". ")
                append(accessibilityDescriptionForBar(selected.weekIndex.toInt(), selected))
            }
        }
        canvasView.update(buckets, selectedWeekIndex)
    }

    private inner class WeeklyBarsCanvasView(context: Context) : View(context) {
        private var items: List<MobileRideHistoryWeeklyBucketDto> = emptyList()
        private var activeWeekIndex: UByte? = null
        private val barRects = ArrayList<RectF>(8)
        private val columnRects = ArrayList<RectF>(8)
        private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
        private var downX = 0f
        private var downY = 0f
        private var downIndex: Int? = null
        private var focusedVirtualViewId: Int = AccessibilityNodeProvider.HOST_VIEW_ID
        private var hoveredVirtualViewId: Int = AccessibilityNodeProvider.HOST_VIEW_ID
        internal var focusedBarIndex: Int = -1
            private set

        private val virtualNodeProvider = object : AccessibilityNodeProvider() {
            override fun createAccessibilityNodeInfo(virtualViewId: Int): AccessibilityNodeInfo? {
                if (virtualViewId == HOST_VIEW_ID) {
                    val info = AccessibilityNodeInfo(this@WeeklyBarsCanvasView)
                    onInitializeAccessibilityNodeInfo(info)
                    info.className = WeeklyBarsCanvasView::class.java.name
                    info.contentDescription = context.getString(R.string.ride_history_weekly_accessibility)
                    for (index in items.indices) {
                        info.addChild(this@WeeklyBarsCanvasView, index)
                    }
                    return info
                }
                val bucket = items.getOrNull(virtualViewId) ?: return null
                if (columnRects.isEmpty() && width > 0 && height > 0) {
                    recomputeRects(width, height)
                }
                val boundsF = columnRects.getOrNull(virtualViewId) ?: barBounds(virtualViewId) ?: return null
                val parentRect = Rect(
                    boundsF.left.roundToInt(),
                    boundsF.top.roundToInt(),
                    boundsF.right.roundToInt(),
                    boundsF.bottom.roundToInt(),
                )
                val location = IntArray(2)
                getLocationOnScreen(location)
                val screenRect = Rect(
                    parentRect.left + location[0],
                    parentRect.top + location[1],
                    parentRect.right + location[0],
                    parentRect.bottom + location[1],
                )
                val selected = activeWeekIndex == bucket.weekIndex
                return AccessibilityNodeInfo().apply {
                    setSource(this@WeeklyBarsCanvasView, virtualViewId)
                    setParent(this@WeeklyBarsCanvasView)
                    packageName = context.packageName
                    className = Button::class.java.name
                    contentDescription = accessibilityDescriptionForBar(virtualViewId, bucket)
                    isClickable = true
                    isEnabled = true
                    isSelected = selected
                    isFocusable = true
                    isFocused = this@WeeklyBarsCanvasView.isFocused && focusedBarIndex == virtualViewId
                    isAccessibilityFocused = focusedVirtualViewId == virtualViewId
                    isVisibleToUser = parentRect.width() > 0 && parentRect.height() > 0
                    @Suppress("DEPRECATION")
                    setBoundsInParent(parentRect)
                    setBoundsInScreen(screenRect)
                    addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK)
                    if (focusedVirtualViewId == virtualViewId) {
                        addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLEAR_ACCESSIBILITY_FOCUS)
                    } else {
                        addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_ACCESSIBILITY_FOCUS)
                    }
                }
            }

            override fun performAction(virtualViewId: Int, action: Int, arguments: Bundle?): Boolean {
                if (virtualViewId == HOST_VIEW_ID) {
                    return performAccessibilityAction(action, arguments)
                }
                if (virtualViewId !in items.indices) return false
                return when (action) {
                    AccessibilityNodeInfo.ACTION_CLICK -> {
                        tapBar(virtualViewId)
                        sendVirtualEvent(virtualViewId, AccessibilityEvent.TYPE_VIEW_CLICKED)
                        true
                    }
                    AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS -> {
                        focusedVirtualViewId = virtualViewId
                        invalidate()
                        sendVirtualEvent(virtualViewId, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED)
                        true
                    }
                    AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS -> {
                        if (focusedVirtualViewId == virtualViewId) {
                            focusedVirtualViewId = HOST_VIEW_ID
                            invalidate()
                        }
                        sendVirtualEvent(virtualViewId, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED)
                        true
                    }
                    else -> false
                }
            }

            override fun findFocus(focus: Int): AccessibilityNodeInfo? = when (focus) {
                AccessibilityNodeInfo.FOCUS_ACCESSIBILITY ->
                    if (focusedVirtualViewId != HOST_VIEW_ID) createAccessibilityNodeInfo(focusedVirtualViewId) else null
                AccessibilityNodeInfo.FOCUS_INPUT ->
                    if (this@WeeklyBarsCanvasView.isFocused && focusedBarIndex in items.indices) {
                        createAccessibilityNodeInfo(focusedBarIndex)
                    } else null
                else -> null
            }
        }

        init {
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
            isFocusable = true
            isFocusableInTouchMode = false
        }

        private fun defaultKeyboardBarIndex(): Int {
            if (items.isEmpty()) return -1
            activeWeekIndex?.let { sel ->
                val activeIdx = items.indexOfFirst { it.weekIndex == sel }
                if (activeIdx >= 0) return activeIdx
            }
            val latestPopulated = items.indexOfLast { it.rideCount > 0u }
            return if (latestPopulated >= 0) latestPopulated else items.lastIndex
        }

        override fun onFocusChanged(gainFocus: Boolean, direction: Int, previouslyFocusedRect: Rect?) {
            super.onFocusChanged(gainFocus, direction, previouslyFocusedRect)
            if (gainFocus) {
                focusedBarIndex = defaultKeyboardBarIndex()
                if (focusedBarIndex in items.indices) {
                    sendVirtualEvent(focusedBarIndex, AccessibilityEvent.TYPE_VIEW_FOCUSED)
                }
            } else {
                focusedBarIndex = -1
            }
            invalidate()
        }

        override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
            if (items.isEmpty()) return super.onKeyDown(keyCode, event)
            return when (keyCode) {
                KeyEvent.KEYCODE_DPAD_LEFT -> {
                    val current = if (focusedBarIndex in items.indices) focusedBarIndex else defaultKeyboardBarIndex()
                    if (current <= 0) {
                        false
                    } else {
                        focusedBarIndex = current - 1
                        invalidate()
                        sendVirtualEvent(focusedBarIndex, AccessibilityEvent.TYPE_VIEW_FOCUSED)
                        true
                    }
                }
                KeyEvent.KEYCODE_DPAD_RIGHT -> {
                    val current = if (focusedBarIndex in items.indices) focusedBarIndex else defaultKeyboardBarIndex()
                    if (current >= items.lastIndex) {
                        false
                    } else {
                        focusedBarIndex = current + 1
                        invalidate()
                        sendVirtualEvent(focusedBarIndex, AccessibilityEvent.TYPE_VIEW_FOCUSED)
                        true
                    }
                }
                KeyEvent.KEYCODE_ENTER,
                KeyEvent.KEYCODE_DPAD_CENTER,
                KeyEvent.KEYCODE_SPACE,
                KeyEvent.KEYCODE_NUMPAD_ENTER -> {
                    if ((event?.repeatCount ?: 0) > 0) return true
                    val target = if (focusedBarIndex in items.indices) focusedBarIndex else defaultKeyboardBarIndex()
                    if (target in items.indices) {
                        focusedBarIndex = target
                        tapBar(target)
                        performClick()
                        true
                    } else {
                        false
                    }
                }
                else -> super.onKeyDown(keyCode, event)
            }
        }

        private fun sendVirtualEvent(virtualViewId: Int, eventType: Int) {
            val manager = context.getSystemService(AccessibilityManager::class.java)
            if (manager == null || !manager.isEnabled) return
            val parent = parent ?: return
            val event = AccessibilityEvent(eventType).apply {
                packageName = context.packageName
                className = Button::class.java.name
                setSource(this@WeeklyBarsCanvasView, virtualViewId)
                items.getOrNull(virtualViewId)?.let { bucket ->
                    contentDescription = accessibilityDescriptionForBar(virtualViewId, bucket)
                }
            }
            parent.requestSendAccessibilityEvent(this, event)
        }

        override fun getAccessibilityNodeProvider(): AccessibilityNodeProvider = virtualNodeProvider

        private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        private val gridPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = ui.dp(1).coerceAtLeast(1).toFloat()
            color = palette.stroke
        }
        private val barPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        private val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = ui.dp(2).coerceAtLeast(1).toFloat()
        }
        private val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            textAlign = Paint.Align.CENTER
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            fontFeatureSettings = "tnum"
        }

        private val dateFormat = SimpleDateFormat("M/d", Locale.getDefault())
        private val scratchDate = Date()
        private val weekLabels = Array(8) { "" }

        private fun sp(v: Float): Float =
            TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, v, resources.displayMetrics)

        fun update(buckets: List<MobileRideHistoryWeeklyBucketDto>, selected: UByte?) {
            items = buckets
            activeWeekIndex = selected
            val nowLabel = context.getString(R.string.ride_history_weekly_now)
            for (i in 0 until 8) {
                val bucket = buckets.getOrNull(i)
                weekLabels[i] = when {
                    i == 7 -> nowLabel
                    bucket != null && (i % 2 == 0) -> {
                        scratchDate.time = bucket.weekStartMs.toLong()
                        dateFormat.format(scratchDate)
                    }
                    else -> ""
                }
            }
            focusedBarIndex = if (isFocused) {
                if (focusedBarIndex in items.indices) focusedBarIndex else defaultKeyboardBarIndex()
            } else {
                -1
            }
            recomputeRects(width, height)
            invalidate()
        }

        fun barBounds(index: Int): RectF? {
            if (barRects.isEmpty() && width > 0 && height > 0) {
                recomputeRects(width, height)
            }
            return barRects.getOrNull(index)
        }

        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val w = resolveSize(ui.dp(300), widthMeasureSpec)
            val h = resolveSize(ui.dp(112), heightMeasureSpec)
            setMeasuredDimension(w, h)
        }

        override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
            super.onSizeChanged(w, h, oldw, oldh)
            recomputeRects(w, h)
        }

        private fun recomputeRects(w: Int, h: Int) {
            barRects.clear()
            columnRects.clear()
            if (w <= 0 || h <= 0) return
            val count = 8
            val padX = ui.dp(8).toFloat()
            val topPad = ui.dp(10).toFloat()
            val bottomLabelH = ui.dp(20).toFloat()
            val plotLeft = padX
            val plotRight = (w - padX).coerceAtLeast(plotLeft + 8f)
            val plotBottom = (h - bottomLabelH).coerceAtLeast(topPad + 16f)
            val slotW = (plotRight - plotLeft) / count
            val barInset = (slotW * 0.18f).coerceAtLeast(ui.dp(3).toFloat())

            val maxDistance = items.maxOfOrNull { it.totalDistanceMm }?.coerceAtLeast(1uL) ?: 1uL
            val plotH = (plotBottom - topPad).coerceAtLeast(1f)
            val minNub = ui.dp(5).toFloat().coerceAtMost(plotH)
            val zeroHeight = ui.dp(2).toFloat().coerceAtMost(plotH)

            for (i in 0 until count) {
                val bucket = items.getOrNull(i)
                val colLeft = plotLeft + i * slotW
                val colRight = colLeft + slotW
                val x1 = colLeft + barInset
                val x2 = (colRight - barInset).coerceAtLeast(x1 + ui.dp(4))
                val barH = when {
                    bucket == null || bucket.rideCount == 0u -> zeroHeight
                    bucket.totalDistanceMm == 0uL -> minNub
                    else -> ((bucket.totalDistanceMm.toDouble() / maxDistance.toDouble()) * plotH)
                        .toFloat()
                        .coerceAtLeast(minNub)
                }
                columnRects += RectF(colLeft, topPad, colRight, plotBottom)
                barRects += RectF(x1, (plotBottom - barH).coerceAtLeast(topPad), x2, plotBottom)
            }
        }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            if (width <= 0 || height <= 0) return
            if (barRects.isEmpty()) recomputeRects(width, height)

            val padX = ui.dp(8).toFloat()
            val topPad = ui.dp(10).toFloat()
            val bottomLabelH = ui.dp(20).toFloat()
            val plotLeft = padX
            val plotRight = (width - padX).coerceAtLeast(plotLeft + 8f)
            val plotBottom = (height - bottomLabelH).coerceAtLeast(topPad + 16f)
            val slotW = (plotRight - plotLeft) / 8f

            bgPaint.color = palette.canvas
            canvas.drawRoundRect(0f, 0f, width.toFloat(), height.toFloat(), ui.dp(12).toFloat(), ui.dp(12).toFloat(), bgPaint)

            val midY = (topPad + plotBottom) / 2f
            gridPaint.color = cockpitColorWithAlpha(palette.stroke, 0.45f)
            canvas.drawLine(plotLeft, midY, plotRight, midY, gridPaint)
            gridPaint.color = palette.stroke
            canvas.drawLine(plotLeft, plotBottom, plotRight, plotBottom, gridPaint)

            val radius = ui.dp(5).toFloat()

            for (i in 0 until 8) {
                val rect = barRects.getOrNull(i) ?: continue
                val bucket = items.getOrNull(i)
                val selected = bucket != null && activeWeekIndex == bucket.weekIndex
                if (selected) {
                    bgPaint.color = cockpitColorWithAlpha(palette.accent, 0.14f)
                    val colLeft = plotLeft + i * slotW
                    canvas.drawRoundRect(colLeft, ui.dp(2).toFloat(), colLeft + slotW, plotBottom, ui.dp(6).toFloat(), ui.dp(6).toFloat(), bgPaint)
                }

                barPaint.color = when {
                    selected -> palette.accent
                    bucket != null && bucket.rideCount > 0u -> palette.safe
                    else -> cockpitColorWithAlpha(palette.stroke, 0.7f)
                }
                canvas.drawRoundRect(rect, radius, radius, barPaint)

                if (selected) {
                    borderPaint.color = palette.ink
                    canvas.drawRoundRect(rect, radius, radius, borderPaint)
                }

                val keyboardFocused = isFocused && focusedBarIndex == i
                if (keyboardFocused) {
                    borderPaint.color = palette.accent
                    val colLeft = plotLeft + i * slotW
                    val focusInset = ui.dp(1).coerceAtLeast(1).toFloat()
                    canvas.drawRoundRect(
                        colLeft + focusInset,
                        ui.dp(2).toFloat(),
                        colLeft + slotW - focusInset,
                        plotBottom,
                        ui.dp(6).toFloat(),
                        ui.dp(6).toFloat(),
                        borderPaint,
                    )
                }

                val label = weekLabels[i]
                if (label.isNotEmpty()) {
                    labelPaint.textSize = sp(10.5f)
                    labelPaint.color = if (selected) palette.ink else palette.muted
                    val cx = (rect.left + rect.right) / 2f
                    canvas.drawText(label, cx, height - ui.dp(5).toFloat(), labelPaint)
                }
            }
        }

        private fun columnAt(x: Float): Int {
            val padX = ui.dp(8).toFloat()
            val plotW = (width - 2f * padX).coerceAtLeast(1f)
            return (((x - padX) / plotW) * 8f).toInt().coerceIn(0, 7)
        }

        private fun updateHoveredVirtualView(nextId: Int) {
            if (hoveredVirtualViewId == nextId) return
            val oldId = hoveredVirtualViewId
            hoveredVirtualViewId = nextId
            if (nextId != AccessibilityNodeProvider.HOST_VIEW_ID) {
                sendVirtualEvent(nextId, AccessibilityEvent.TYPE_VIEW_HOVER_ENTER)
            }
            if (oldId != AccessibilityNodeProvider.HOST_VIEW_ID) {
                sendVirtualEvent(oldId, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT)
            }
        }

        override fun dispatchHoverEvent(event: MotionEvent): Boolean {
            val manager = context.getSystemService(AccessibilityManager::class.java)
            if (manager == null || !manager.isTouchExplorationEnabled || items.isEmpty() || width <= 0) {
                return super.dispatchHoverEvent(event)
            }
            return when (event.actionMasked) {
                MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE -> {
                    val col = columnAt(event.x)
                    updateHoveredVirtualView(if (col in items.indices) col else AccessibilityNodeProvider.HOST_VIEW_ID)
                    true
                }
                MotionEvent.ACTION_HOVER_EXIT -> {
                    updateHoveredVirtualView(AccessibilityNodeProvider.HOST_VIEW_ID)
                    true
                }
                else -> super.dispatchHoverEvent(event)
            }
        }

        override fun onTouchEvent(event: MotionEvent): Boolean {
            if (items.isEmpty() || width <= 0) return super.onTouchEvent(event)

            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downX = event.x
                    downY = event.y
                    downIndex = columnAt(event.x)
                    return true
                }
                MotionEvent.ACTION_UP -> {
                    val startIdx = downIndex
                    downIndex = null
                    val moved = abs(event.x - downX) > touchSlop || abs(event.y - downY) > touchSlop
                    val upIdx = columnAt(event.x)
                    if (!moved && startIdx != null && upIdx == startIdx) {
                        tapBar(upIdx)
                        performClick()
                        return true
                    }
                    return true
                }
                MotionEvent.ACTION_CANCEL -> {
                    downIndex = null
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

/**
 * Horizontal row of personal record chips (`Longest`, `Fastest`, `Most climb`) backed by
 * `mobileComputeRidePersonalRecords`. Null records are omitted rather than guessed.
 */
class PersonalRecordChipsView(context: Context) : HorizontalScrollView(context) {
    private val ui = CutoutUi(context)
    private val palette get() = analyticsPalette(ui)
    private var lastRecords: MobileRideHistoryPersonalRecordsDto? = null
    private val row = ui.row()

    var onSelectRideId: ((String) -> Unit)? = null

    init {
        tag = "ride_history_pr_chips"
        isHorizontalScrollBarEnabled = false
        addView(row, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        visibility = View.GONE
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        lastRecords?.let(::update)
    }

    fun updateFromCandidates(
        candidates: List<MobileRideHistoryRecordCandidateDto>,
        vehicleKindFilter: MobileVehicleKindDto? = null,
    ) {
        update(mobileComputeRidePersonalRecords(candidates, vehicleKindFilter))
    }

    fun update(records: MobileRideHistoryPersonalRecordsDto) {
        lastRecords = records
        row.removeAllViews()
        val chips = buildList {
            val longestId = records.longestRideId
            val longestMm = records.longestRideMm
            if (longestId != null && longestMm != null) {
                add(
                    ChipSpec(
                        tag = "ride_history_pr_longest",
                        label = context.getString(R.string.ride_history_pr_longest),
                        value = RideMetricFormatting.distance(context, longestMm.toDouble() / 1_000.0),
                        rideId = longestId,
                        accentColor = palette.safe,
                    ),
                )
            }
            val fastestId = records.fastestRideId
            val fastestSpeed = records.fastestSpeedMmPerS
            if (fastestId != null && fastestSpeed != null) {
                add(
                    ChipSpec(
                        tag = "ride_history_pr_fastest",
                        label = context.getString(R.string.ride_history_pr_fastest),
                        value = "${RideMetricFormatting.speed(abs(fastestSpeed).toLong())} ${RideMetricFormatting.speedUnit(context)}",
                        rideId = fastestId,
                        accentColor = palette.caution,
                    ),
                )
            }
            val climbId = records.mostClimbRideId
            val climbMm = records.mostClimbMm
            if (climbId != null && climbMm != null) {
                add(
                    ChipSpec(
                        tag = "ride_history_pr_most_climb",
                        label = context.getString(R.string.ride_history_pr_most_climb),
                        value = formatElevationFeet(climbMm),
                        rideId = climbId,
                        accentColor = palette.accent,
                    ),
                )
            }
        }

        if (chips.isEmpty()) {
            visibility = View.GONE
            return
        }
        visibility = View.VISIBLE
        chips.forEachIndexed { index, spec ->
            val button = Button(context).apply {
                tag = spec.tag
                text = "${spec.label} · ${spec.value}"
                contentDescription = context.getString(R.string.ride_history_pr_chip_accessibility, spec.label, spec.value)
                textSize = 13f
                isAllCaps = false
                includeFontPadding = false
                typeface = Typeface.create("sans-serif", Typeface.BOLD)
                setTextColor(palette.ink)
                minHeight = ui.dp(44)
                minimumHeight = ui.dp(44)
                minWidth = 0
                minimumWidth = 0
                setPadding(ui.dp(12), ui.dp(8), ui.dp(12), ui.dp(8))
                elevation = 0f
                stateListAnimator = null
                background = RippleDrawable(
                    ColorStateList.valueOf(if (palette.dark) 0x33FFFFFF else 0x22000000),
                    cockpitCardDrawable(context, palette.card, spec.accentColor, radiusDp = 14f, strokeDp = 1.2f),
                    null,
                )
                setOnClickListener { onSelectRideId?.invoke(spec.rideId) }
            }
            row.addView(button, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                if (index > 0) marginStart = ui.dp(8)
            })
        }
    }

    private data class ChipSpec(
        val tag: String,
        val label: String,
        val value: String,
        val rideId: String,
        val accentColor: Int,
    )
}

/**
 * Compact speed-colored route thumbnail backed by `mobileBuildRouteThumbnailPolyline`.
 * Preserves segment breaks when `connectedToPrevious` is false.
 */
class RouteThumbnailView(context: Context) : View(context) {
    private val ui = CutoutUi(context)
    private val palette get() = analyticsPalette(ui)
    private var projected: List<MobileRouteThumbnailPointDto> = emptyList()

    private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = ui.dp(1).coerceAtLeast(1).toFloat()
    }
    private val linePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
        strokeWidth = (2.4f * resources.displayMetrics.density).coerceAtLeast(2f)
    }
    private val dotPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }

    init {
        contentDescription = context.getString(R.string.ride_history_route_thumbnail)
    }

    fun setPoints(points: List<MobileRouteThumbnailInputPointDto>, maxPoints: UInt = 32u) {
        projected = if (points.isEmpty()) emptyList() else mobileBuildRouteThumbnailPolyline(points, maxPoints)
        invalidate()
    }

    fun setProjectedPoints(points: List<MobileRouteThumbnailPointDto>) {
        projected = points
        invalidate()
    }

    internal fun projectedPoints(): List<MobileRouteThumbnailPointDto> = projected

    internal fun tierColor(tier: MobileRideSpeedIntensityTierDto): Int = speedTierColor(palette, tier)

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        setMeasuredDimension(
            resolveSize(ui.dp(56), widthMeasureSpec),
            resolveSize(ui.dp(44), heightMeasureSpec),
        )
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return

        val radius = ui.dp(10).toFloat()
        bgPaint.color = palette.canvas
        canvas.drawRoundRect(0f, 0f, w, h, radius, radius, bgPaint)
        borderPaint.color = palette.stroke
        canvas.drawRoundRect(0.5f, 0.5f, w - 0.5f, h - 0.5f, radius, radius, borderPaint)

        if (projected.isEmpty()) return

        val pad = ui.dp(4).toFloat()
        val innerW = (w - 2f * pad).coerceAtLeast(1f)
        val innerH = (h - 2f * pad).coerceAtLeast(1f)

        if (projected.size == 1) {
            val p = projected[0]
            dotPaint.color = tierColor(p.intensity)
            canvas.drawCircle(
                pad + (p.xPermille.toFloat() / 1_000f) * innerW,
                pad + (p.yPermille.toFloat() / 1_000f) * innerH,
                ui.dp(3).toFloat(),
                dotPaint,
            )
            return
        }

        for (i in 1 until projected.size) {
            val prev = projected[i - 1]
            val curr = projected[i]
            val prevX = pad + (prev.xPermille.toFloat() / 1_000f) * innerW
            val prevY = pad + (prev.yPermille.toFloat() / 1_000f) * innerH
            val currX = pad + (curr.xPermille.toFloat() / 1_000f) * innerW
            val currY = pad + (curr.yPermille.toFloat() / 1_000f) * innerH
            if (curr.connectedToPrevious) {
                linePaint.color = tierColor(curr.intensity)
                canvas.drawLine(prevX, prevY, currX, currY, linePaint)
            } else {
                val prevIsolated = i == 1 || !projected[i - 1].connectedToPrevious
                if (prevIsolated) {
                    dotPaint.color = tierColor(prev.intensity)
                    canvas.drawCircle(prevX, prevY, ui.dp(2).toFloat(), dotPaint)
                }
                val currIsolated = i == projected.lastIndex || !projected[i + 1].connectedToPrevious
                if (currIsolated) {
                    dotPaint.color = tierColor(curr.intensity)
                    canvas.drawCircle(currX, currY, ui.dp(2).toFloat(), dotPaint)
                }
            }
        }
    }
}

/** Crisp Cruise / Fast / Send legend strip for speed-colored route traces. */
class RideIntensityLegendView(context: Context) : LinearLayout(context) {
    private data class LegendEntry(val labelRes: Int, val color: Int)

    private val ui = CutoutUi(context)
    private val palette get() = analyticsPalette(ui)

    init {
        tag = "ride_detail_speed_legend"
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        rebuild()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        rebuild()
    }

    private fun rebuild() {
        removeAllViews()
        val activePalette = palette
        val items = listOf(
            LegendEntry(R.string.ride_detail_speed_cruise, activePalette.safe),
            LegendEntry(R.string.ride_detail_speed_fast, activePalette.caution),
            LegendEntry(R.string.ride_detail_speed_send, activePalette.alert),
        )
        items.forEachIndexed { index, entry ->
            val chip = ui.row()
            val dot = View(context).apply {
                background = ui.rounded(4, entry.color, outlined = false)
            }
            chip.addView(dot, LayoutParams(ui.dp(8), ui.dp(8)))
            chip.addView(ui.text(context.getString(entry.labelRes), 12f, true, activePalette.muted).apply {
                setPadding(ui.dp(5), 0, 0, 0)
            })
            addView(chip, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                if (index > 0) marginStart = ui.dp(14)
            })
        }
        contentDescription = items.joinToString(", ") { context.getString(it.labelRes) }
    }
}

/** Accessible 3-way segmented control for Standard, Satellite, and Hybrid map layers. */
class RideMapLayerSwitcherView(context: Context) : LinearLayout(context) {
    private data class LayerEntry(val mode: RideMapLayerMode, val labelRes: Int, val tag: String)

    private val ui = CutoutUi(context)
    private val palette get() = analyticsPalette(ui)
    private val buttons = linkedMapOf<RideMapLayerMode, Button>()
    private var selectedMode = RideMapLayerMode.STANDARD

    var onModeSelected: ((RideMapLayerMode) -> Unit)? = null

    init {
        tag = "ride_detail_map_layer_switcher"
        orientation = HORIZONTAL
        setPadding(ui.dp(3), 0, ui.dp(3), 0)
        contentDescription = context.getString(R.string.ride_detail_map_layer_label)

        val entries = listOf(
            LayerEntry(RideMapLayerMode.STANDARD, R.string.ride_detail_layer_standard, "ride_detail_layer_standard"),
            LayerEntry(RideMapLayerMode.SATELLITE, R.string.ride_detail_layer_satellite, "ride_detail_layer_satellite"),
            LayerEntry(RideMapLayerMode.HYBRID, R.string.ride_detail_layer_hybrid, "ride_detail_layer_hybrid"),
        )
        entries.forEachIndexed { index, entry ->
            val label = context.getString(entry.labelRes)
            val button = Button(context).apply {
                tag = entry.tag
                text = label
                textSize = 13f
                isAllCaps = false
                includeFontPadding = false
                maxLines = 1
                setSingleLine(true)
                ellipsize = TextUtils.TruncateAt.END
                elevation = 0f
                stateListAnimator = null
                minHeight = ui.dp(44)
                minimumHeight = ui.dp(44)
                minWidth = 0
                minimumWidth = 0
                setPadding(ui.dp(8), 0, ui.dp(8), 0)
                contentDescription = "${context.getString(R.string.ride_detail_map_layer_label)}: $label"
                accessibilityDelegate = object : AccessibilityDelegate() {
                    override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                        super.onInitializeAccessibilityNodeInfo(host, info)
                        info.isSelected = host.isSelected
                    }
                }
                setOnClickListener {
                    setSelectedMode(entry.mode)
                    onModeSelected?.invoke(entry.mode)
                }
            }
            buttons[entry.mode] = button
            addView(button, LayoutParams(0, ui.dp(44), 1f).apply {
                if (index > 0) leftMargin = ui.dp(2)
            })
        }
        refreshStyles()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        refreshStyles()
    }

    fun setSelectedMode(mode: RideMapLayerMode) {
        selectedMode = mode
        refreshStyles()
    }

    fun currentMode(): RideMapLayerMode = selectedMode

    private fun refreshStyles() {
        val activePalette = palette
        background = ui.rounded(12, activePalette.card, false).also { it.setStroke(ui.dp(1).coerceAtLeast(1), activePalette.stroke) }
        buttons.forEach { (mode, button) ->
            val selected = mode == selectedMode
            button.isSelected = selected
            button.background = RippleDrawable(
                ColorStateList.valueOf(if (activePalette.dark) 0x22FFFFFF else 0x22000000),
                InsetDrawable(ui.rounded(9, if (selected) activePalette.canvas else activePalette.card, false), 0, ui.dp(5), 0, ui.dp(5)),
                null,
            )
            button.setTextColor(if (selected) activePalette.ink else activePalette.muted)
            button.setTypeface(null, if (selected) Typeface.BOLD else Typeface.NORMAL)
        }
    }
}
