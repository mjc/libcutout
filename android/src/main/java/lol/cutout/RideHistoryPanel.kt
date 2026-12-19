package lol.cutout

import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.ClipData
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.RippleDrawable
import android.net.Uri
import android.os.Bundle
import android.text.Editable
import android.text.TextUtils
import android.text.TextWatcher
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.CheckBox
import android.widget.EditText
import android.widget.ImageView
import android.widget.SeekBar
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ProgressBar
import android.widget.Spinner
import android.widget.ScrollView
import android.widget.TextView
import java.text.DateFormat
import java.text.SimpleDateFormat
import java.io.File
import java.util.Date
import java.util.Locale
import java.util.UUID
import java.util.concurrent.CancellationException
import uniffi.cutout_mobile_ffi.MobileRideDetailListeningEventInputDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineHandle
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryPeriodDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryRecordCandidateDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryRollupDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryVehicleOptionDto
import uniffi.cutout_mobile_ffi.MobileRideMapRoutePresenceDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionDto
import uniffi.cutout_mobile_ffi.MobileRideMovingTimeDto
import uniffi.cutout_mobile_ffi.MobileRideRecordDto
import uniffi.cutout_mobile_ffi.MobileRideSpeedIntensityTierDto
import uniffi.cutout_mobile_ffi.MobileRouteThumbnailInputPointDto
import uniffi.cutout_mobile_ffi.MobileRouteThumbnailPointDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryStatusDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryStateDto
import uniffi.cutout_mobile_ffi.MobileMusicRideEventKindDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderDto
import uniffi.cutout_mobile_ffi.mobileComputeRideDetailAggregates
import uniffi.cutout_mobile_ffi.mobileComputeWeeklyRideSeries
import uniffi.cutout_mobile_ffi.rideElevationDisplayForUnits
import uniffi.cutout_mobile_ffi.spotifyContentUrl
import kotlin.math.abs
import java.util.concurrent.atomic.AtomicBoolean

/** Rust-backed ride history list and selected ride detail. */
class RideHistoryPanel(
    context: Context,
    private val controller: RideHistoryController,
    private val mapView: RideMapSurface,
    private val onOpenLiveMap: () -> Unit = {},
    private val onExport: (String) -> Unit,
) : ScrollView(context) {
    private data class ListRenderKey(
        val rideSignatures: List<String>,
        val hasNextCursor: Boolean,
        val loading: Boolean,
        val loadingMore: Boolean,
        val error: String?,
        val hasActiveFilters: Boolean,
        val fontScale: Float,
        val screenWidthDp: Int,
        val useMetricUnits: Boolean,
    )

    private val ui = CutoutUi(context)
    private val apricotFill = HorizonChromeColors.PEACH
    private val apricotInk = HorizonTokens.CANVAS
    private val apricotBorder = HorizonChromeColors.PEACH
    private val content = ui.column()
    private val listContainer = ui.column()
    private val detailContainer = ui.column().apply { visibility = View.GONE }
    private var selectedPeriod = MobileRideHistoryPeriodDto.LAST30_DAYS
    private val rollupSection = ui.column().apply { tag = "ride_history_rollup_section" }
    private val periodSelector = ui.row().apply { tag = "ride_history_period_selector" }
    private val periodButtons = linkedMapOf<MobileRideHistoryPeriodDto, Button>()
    private val rollupCard = ui.column().apply {
        tag = "ride_history_rollup_card"
        setPadding(0, ui.dp(8), 0, ui.dp(4))
        setBackgroundColor(android.graphics.Color.TRANSPARENT)
    }
    private val rollupCountView: TextView
    private val rollupDistanceView: TextView
    private val rollupTimeView: TextView
    private val rollupLongestView: TextView
    private val rollupPeakSpeedView: TextView
    private val rollupAvgSpeedView: TextView
    private val weeklyChartView = WeeklyRideChartView(context)
    private val prChipsView = PersonalRecordChipsView(context)
    private val filters = ui.row()
    private val dateFilter = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.ride_map_last_30_days), primary = false, minHeightDp = 48) { showDateMenu() }
    private val vehicleFilter = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.ride_map_all_vehicles), primary = false, minHeightDp = 48) { showVehicleMenu() }
    private val clearFilters = ui.action("×", false) {
        clearSearchAndFilters()
    }.apply {
        tag = "ride_map_clear_filters"
        textSize = 22f
        contentDescription = context.getString(R.string.ride_map_clear_filters)
    }
    private val search = EditText(context).apply {
        tag = "ride_map_search"
        hint = context.getString(R.string.ride_map_search)
        textSize = 16f
        setTextColor(HorizonChromeColors.INK)
        setHintTextColor(HorizonChromeColors.MUTED_INK)
        setSingleLine(true)
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 12f, 1f)
        setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
        minimumHeight = ui.dp(48)
        contentDescription = context.getString(R.string.ride_map_search)
    }
    private val emptyStateCard = ui.column().apply {
        tag = "ride_history_empty_state_card"
        background = ui.rounded(18, HorizonChromeColors.ELEVATED_SURFACE, outlined = true)
        setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
        visibility = View.GONE
    }
    private val rows = ui.column()
    private val message = ui.text("", 14f, false, HorizonChromeColors.MUTED_INK)
    private var searchRunnable: Runnable? = null
    private var suppressSearchWatcher = false
    private var useMetricUnits = false
    private var exportError: String? = null
    private var musicForgetError: String? = null
    private var fittedRouteRideIdentity: ByteArray? = null
    private var activeDetailRideId: ByteArray? = null
    private var photoSection: RidePhotoSection? = null
    private var lastSelectedRideKey: String? = null
    private var savedListScrollY = 0
    private var pendingRestoreScrollY: Int? = null
    private var pendingFocusRideKey: String? = null
    private var pendingRestoreSelectedRideKey: String? = null
    private var pendingRestoreRender = false
    private var rideVideoDialog: AlertDialog? = null
    private var shareDialog: AlertDialog? = null
    private var forgetMusicDialog: AlertDialog? = null
    private var rideVideoExportCancellation: AtomicBoolean? = null
    private var lastListKey: ListRenderKey? = null
    private val rideRowsByKey = mutableMapOf<String, View>()
    private var activeTimelineView: RideDetailTimelineView? = null
    private val listeningEventRows = mutableListOf<View>()
    private var highlightedListeningIndex: Int? = null

    init {
        isFillViewport = true
        clipToPadding = false
        setBackgroundColor(HorizonChromeColors.CANVAS)
        content.setPadding(0, 0, 0, ui.dp(12))
        addView(content, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(listContainer, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(detailContainer, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        periodSelector.background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.SEGMENTED_TRACK, radiusDp = 24f)
        periodSelector.setPadding(ui.dp(4), ui.dp(4), ui.dp(4), ui.dp(4))
        listOf(
            MobileRideHistoryPeriodDto.LAST7_DAYS to (R.string.ride_history_period_7d to "ride_history_period_7d"),
            MobileRideHistoryPeriodDto.LAST30_DAYS to (R.string.ride_history_period_30d to "ride_history_period_30d"),
            MobileRideHistoryPeriodDto.ALL_TIME to (R.string.ride_history_period_all to "ride_history_period_all"),
        ).forEachIndexed { index, (period, meta) ->
            val (labelRes, buttonTag) = meta
            val button = HorizonScreenChrome.buildActionButton(context, context.getString(labelRes), primary = false, tag = buttonTag, minHeightDp = 44) {
                selectedPeriod = period
                refreshPeriodButtons()
                renderRollup(controller.state)
            }.apply {
                textSize = 14f
                setPadding(0, 0, 0, 0)
            }
            periodButtons[period] = button
            periodSelector.addView(button, LinearLayout.LayoutParams(0, ui.dp(44), 1f).apply {
                if (index > 0) leftMargin = ui.dp(2)
            })
        }
        periodSelector.visibility = View.VISIBLE
        rollupSection.addView(periodSelector, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        rollupSection.addView(ui.text(context.getString(R.string.ride_history_weekly_title), 21f, true, HorizonChromeColors.INK).apply {
            isAccessibilityHeading = true
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = ui.dp(4)
        })

        val rollupRow1 = ui.row()
        val rollupRow2 = ui.row()
        rollupCountView = addRollupMetricCell(rollupRow1, R.string.ride_history_rollup_rides, "ride_history_rollup_count")
        rollupDistanceView = addRollupMetricCell(rollupRow1, R.string.ride_history_rollup_distance, "ride_history_rollup_distance")
        rollupTimeView = addRollupMetricCell(rollupRow1, R.string.ride_history_rollup_time, "ride_history_rollup_time")
        rollupLongestView = addRollupMetricCell(rollupRow2, R.string.ride_history_rollup_longest, "ride_history_rollup_longest")
        rollupPeakSpeedView = addRollupMetricCell(rollupRow2, R.string.ride_history_rollup_peak_speed, "ride_history_rollup_peak_speed")
        rollupAvgSpeedView = addRollupMetricCell(rollupRow2, R.string.ride_history_rollup_avg_speed, "ride_history_rollup_avg_speed")
        rollupRow1.removeAllViews()
        // Keep the established tagged values while presenting the compact three metric summary.
        val distanceCell = rollupDistanceView.parent as View
        val ridesCell = rollupCountView.parent as View
        val speedCell = rollupAvgSpeedView.parent as View
        (distanceCell.parent as? ViewGroup)?.removeView(distanceCell)
        (ridesCell.parent as? ViewGroup)?.removeView(ridesCell)
        (speedCell.parent as? ViewGroup)?.removeView(speedCell)
        rollupRow1.addView(distanceCell, LinearLayout.LayoutParams(0, -2, 1f))
        rollupRow1.addView(ridesCell, LinearLayout.LayoutParams(0, -2, 1f))
        rollupRow1.addView(speedCell, LinearLayout.LayoutParams(0, -2, 1f))
        rollupDistanceView.setTextColor(HorizonChromeColors.PEACH)
        rollupTimeView.visibility = View.GONE
        rollupRow2.visibility = View.GONE
        rollupCard.addView(rollupRow1, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        rollupCard.addView(rollupRow2, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        rollupSection.addView(rollupCard, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
        weeklyChartView.onWeekSelected = { bucket -> controller.toggleWeekFilter(bucket) }
        rollupSection.addView(weeklyChartView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
        listContainer.addView(rollupSection, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(4) })
        refreshPeriodButtons()

        listContainer.addView(search, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
        filters.setPadding(ui.dp(4), 0, ui.dp(4), 0)
        filters.background = ui.rounded(14, HorizonChromeColors.ELEVATED_SURFACE, false).also { it.setStroke(ui.dp(1), HorizonChromeColors.DIVIDER) }
        filters.addView(dateFilter, LinearLayout.LayoutParams(0, ui.dp(44), 1f))
        filters.addView(ui.divider(), LinearLayout.LayoutParams(ui.dp(1), ui.dp(20)))
        filters.addView(vehicleFilter, LinearLayout.LayoutParams(0, ui.dp(44), 1f))
        filters.addView(ui.divider(), LinearLayout.LayoutParams(ui.dp(1), ui.dp(20)))
        filters.addView(clearFilters, LinearLayout.LayoutParams(ui.dp(44), ui.dp(44)))
        filters.visibility = View.GONE
        listContainer.addView(filters, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
        prChipsView.onSelectRideId = { idKey -> openRideById(idKey) }
        prChipsView.visibility = View.GONE
        listContainer.addView(prChipsView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
        listContainer.addView(message, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(6) })
        listContainer.addView(emptyStateCard, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
        listContainer.addView(rows, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
        search.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                if (suppressSearchWatcher) return
                searchRunnable?.let(::removeCallbacks)
                val next = Runnable { controller.setSearch(s?.toString().orEmpty()) }
                searchRunnable = next
                postDelayed(next, 300)
            }
            override fun afterTextChanged(s: Editable?) = Unit
        })
        message.visibility = View.GONE
    }

    private fun clearSearchAndFilters() {
        searchRunnable?.let(::removeCallbacks)
        searchRunnable = null
        suppressSearchWatcher = true
        search.setText("")
        suppressSearchWatcher = false
        controller.clearFilters()
    }

    private fun openRide(ride: MobileRideRecordDto) {
        pendingRestoreSelectedRideKey = null
        pendingRestoreRender = false
        if (controller.state.selected == null) {
            savedListScrollY = scrollY
        }
        lastSelectedRideKey = rideIdKey(ride.id)
        controller.select(ride)
    }

    private fun openRideById(idKey: String) {
        pendingRestoreSelectedRideKey = null
        pendingRestoreRender = false
        if (controller.state.selected == null) {
            savedListScrollY = scrollY
        }
        lastSelectedRideKey = idKey
        controller.selectRideById(idKey)
    }

    fun setUseMetricUnits(enabled: Boolean, renderNow: Boolean = true) {
        if (useMetricUnits == enabled) return
        useMetricUnits = enabled
        if (renderNow) render()
    }

    fun openRideDetail(ride: MobileRideRecordDto) {
        openRide(ride)
    }

    fun saveUiState(): Bundle = Bundle().apply {
        putInt(STATE_VERSION_KEY, STATE_VERSION)
        putString(STATE_SEARCH_KEY, search.text?.toString().orEmpty())
        putString(STATE_PERIOD_KEY, selectedPeriod.name)
        putBoolean(STATE_LAST_30_DAYS_KEY, controller.last30Days)
        putBoolean(STATE_INCLUDE_SHORT_KEY, controller.includeShortRides)
        controller.vehicleIdentity?.let { putString(STATE_VEHICLE_KEY, it) }
        putInt(STATE_SCROLL_Y_KEY, if (controller.state.selected == null) scrollY else savedListScrollY)
        (pendingFocusRideKey ?: lastSelectedRideKey)?.let { putString(STATE_FOCUSED_RIDE_KEY, it) }
        (controller.state.selected?.let { rideIdKey(it.id) } ?: pendingRestoreSelectedRideKey)?.let {
            putString(STATE_SELECTED_RIDE_KEY, it)
        }
    }

    fun restoreUiState(saved: Bundle?, activateNow: Boolean = true) {
        if (saved == null || saved.getInt(STATE_VERSION_KEY, 0) != STATE_VERSION) return
        val restoredPeriod = saved.getString(STATE_PERIOD_KEY)?.let { name ->
            MobileRideHistoryPeriodDto.entries.firstOrNull { it.name == name }
        } ?: MobileRideHistoryPeriodDto.LAST30_DAYS
        selectedPeriod = restoredPeriod
        refreshPeriodButtons()

        val restoredSearch = saved.getString(STATE_SEARCH_KEY).orEmpty()
        searchRunnable?.let(::removeCallbacks)
        searchRunnable = null
        suppressSearchWatcher = true
        search.setText(restoredSearch)
        search.setSelection(restoredSearch.length)
        suppressSearchWatcher = false

        val restoredLast30 = saved.getBoolean(STATE_LAST_30_DAYS_KEY, true)
        val restoredShort = saved.getBoolean(STATE_INCLUDE_SHORT_KEY, false)
        val restoredVehicle = saved.getString(STATE_VEHICLE_KEY)
        savedListScrollY = saved.getInt(STATE_SCROLL_Y_KEY, 0).coerceAtLeast(0)
        pendingRestoreScrollY = savedListScrollY
        lastSelectedRideKey = saved.getString(STATE_FOCUSED_RIDE_KEY)
        pendingFocusRideKey = lastSelectedRideKey

        controller.setLast30Days(restoredLast30)
        controller.setIncludeShortRides(restoredShort)
        controller.setVehicle(restoredVehicle)
        controller.setSearch(restoredSearch)

        val selectedRideKey = saved.getString(STATE_SELECTED_RIDE_KEY)
        if (!selectedRideKey.isNullOrBlank()) {
            lastSelectedRideKey = selectedRideKey
            pendingFocusRideKey = selectedRideKey
            if (activateNow) {
                pendingRestoreSelectedRideKey = null
                controller.selectRideById(selectedRideKey)
            } else {
                pendingRestoreSelectedRideKey = selectedRideKey
            }
        } else {
            pendingRestoreSelectedRideKey = null
        }
        if (activateNow) {
            pendingRestoreRender = false
            render()
        } else {
            pendingRestoreRender = true
        }
    }

    internal fun applyPendingRestore() {
        val hadPendingRender = pendingRestoreRender
        pendingRestoreRender = false
        val selectedRideKey = pendingRestoreSelectedRideKey
        pendingRestoreSelectedRideKey = null
        if (!selectedRideKey.isNullOrBlank()) {
            controller.selectRideById(selectedRideKey)
        }
        if (hadPendingRender || !selectedRideKey.isNullOrBlank()) {
            render()
        }
    }

    private fun addRollupMetricCell(row: LinearLayout, labelRes: Int, valueTag: String): TextView {
        val cell = ui.column()
        cell.addView(ui.text(context.getString(labelRes), 12f, false, HorizonChromeColors.MUTED_INK).apply {
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        })
        val value = ui.text(context.getString(R.string.unavailable), 16f, true, HorizonChromeColors.INK).apply {
            tag = valueTag
            fontFeatureSettings = "tnum"
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        }
        cell.addView(value, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(2) })
        row.addView(cell, LinearLayout.LayoutParams(0, -2, 1f))
        return value
    }

    private fun refreshPeriodButtons() {
        periodButtons.forEach { (period, button) ->
            val selected = period == selectedPeriod
            button.isSelected = selected
            button.background = RippleDrawable(
                ColorStateList.valueOf(if (ui.dark) 0x22FFFFFF else 0x22000000),
                InsetDrawable(ui.rounded(9, if (selected) HorizonChromeColors.CANVAS else HorizonChromeColors.ELEVATED_SURFACE, false), 0, ui.dp(5), 0, ui.dp(5)),
                null,
            )
            button.setTextColor(if (selected) HorizonChromeColors.INK else HorizonChromeColors.MUTED_INK)
            button.setTypeface(null, if (selected) Typeface.BOLD else Typeface.NORMAL)
        }
    }

    private fun renderRollup(state: RideHistoryState) {
        val rollup = state.rollups[selectedPeriod] ?: MobileRideHistoryRollupDto(0u, 0uL, 0uL, null, null, null)
        val weeklySeries = state.weeklyBuckets.ifEmpty {
            mobileComputeWeeklyRideSeries(controller.currentWallClockMs(), state.rollupItems)
        }
        val unavailable = context.getString(R.string.unavailable)
        rollupCountView.text = rollup.rideCount.toString()
        rollupDistanceView.text = if (rollup.rideCount == 0u) unavailable
        else RideMetricFormatting.rideDistance(context, rollup.totalDistanceMm, useMetricUnits = useMetricUnits)
        rollupTimeView.text = if (rollup.rideCount == 0u) unavailable else RideMetricFormatting.duration(rollup.totalDurationMs)
        rollupLongestView.text = state.rollups[selectedPeriod]?.longestRideMm?.let {
            RideMetricFormatting.rideDistance(context, it, useMetricUnits = useMetricUnits)
        } ?: unavailable
        rollupPeakSpeedView.text = rollup.peakSpeedMmPerS?.let {
            "${RideMetricFormatting.rideSpeed(kotlin.math.abs(it.toLong()), useMetricUnits)} ${RideMetricFormatting.rideSpeedUnit(context, useMetricUnits)}"
        } ?: unavailable
        rollupAvgSpeedView.text = rollup.averageSpeedMmPerS?.let {
            "${RideMetricFormatting.rideSpeed(kotlin.math.abs(it.toLong()), useMetricUnits)} ${RideMetricFormatting.rideSpeedUnit(context, useMetricUnits)}"
        } ?: unavailable
        weeklyChartView.setSeries(weeklySeries, state.selectedWeek?.weekIndex, useMetricUnits)
    }

    private fun renderPersonalRecords(state: RideHistoryState) {
        if (state.personalRecords != null) {
            prChipsView.update(state.personalRecords, useMetricUnits)
            return
        }
        val sourceRides = state.rides
        if (sourceRides.isEmpty()) {
            prChipsView.visibility = View.GONE
            return
        }
        val allRidesHaveAggregates = sourceRides.all { state.knownRideAggregates.containsKey(rideIdKey(it.id)) }
        val candidates = sourceRides.map { ride ->
            val key = rideIdKey(ride.id)
            val agg = if (allRidesHaveAggregates) state.knownRideAggregates[key] else null
            MobileRideHistoryRecordCandidateDto(
                rideId = key,
                vehicleKind = ride.associatedVehicle?.let { state.vehicleKindsByPlatformId[it] },
                distanceMm = ride.summary.distanceMillimetres,
                maxSpeedMmPerS = agg?.maxSpeedMmPerS,
                elevationGainMm = agg?.elevationGainMm,
            )
        }
        prChipsView.updateFromCandidates(candidates, null, useMetricUnits)
    }

    fun render() {
        dateFilter.text = context.getString(if (controller.last30Days) R.string.ride_map_last_30_days else R.string.ride_map_all_time)
        vehicleFilter.text = controller.vehicleIdentity?.let { identity ->
            controller.state.vehicles.firstOrNull { it.platformIdentifier == identity }?.displayName?.takeIf(String::isNotBlank)
                ?: context.getString(R.string.ride_map_gps_only)
        } ?: context.getString(R.string.ride_map_all_vehicles)
        clearFilters.isEnabled = controller.hasActiveFilters
        clearFilters.alpha = if (controller.hasActiveFilters) 1f else .48f

        val state = controller.state
        val selected = state.selected
        if (selected != null) {
            if (activeDetailRideId == null) {
                savedListScrollY = scrollY
            }
            listContainer.visibility = View.GONE
            detailContainer.visibility = View.VISIBLE
            prChipsView.visibility = View.GONE
            renderDetail(selected, state)
        } else {
            cancelRideVideoExport()
            clearRidePhotos()
            val returningFromDetail = activeDetailRideId != null
            activeDetailRideId = null
            if (returningFromDetail) {
                exportError = null
                fittedRouteRideIdentity = null
                dismissDetailDialogs()
                pendingRestoreScrollY = savedListScrollY
                pendingFocusRideKey = lastSelectedRideKey
            }
            detailContainer.visibility = View.GONE
            detailContainer.removeAllViews()
            clearRidePhotos()
            listContainer.visibility = View.VISIBLE
            renderRollup(state)
            renderPersonalRecords(state)
            renderList(state)
        }
    }

    private fun clearRidePhotos() {
        photoSection?.dispose()
        photoSection = null
    }

    private fun dismissDetailDialogs() {
        shareDialog?.dismiss()
        shareDialog = null
        forgetMusicDialog?.dismiss()
        forgetMusicDialog = null
    }

    /** Consume system Back only while a ride detail is open. */
    fun handleBack(): Boolean {
        if (controller.state.selected == null) return false
        clearRidePhotos()
        cancelRideVideoExport()
        dismissDetailDialogs()
        exportError = null
        fittedRouteRideIdentity = null
        pendingRestoreScrollY = savedListScrollY
        pendingFocusRideKey = lastSelectedRideKey
        activeDetailRideId = null
        mapView.clearDetailCursorMarker()
        mapView.setLayerMode(RideMapLayerMode.STANDARD)
        controller.closeDetail()
        return true
    }

    fun dispose() {
        clearRidePhotos()
        cancelRideVideoExport()
        rideVideoDialog?.dismiss()
        rideVideoDialog = null
        dismissDetailDialogs()
        searchRunnable?.let(::removeCallbacks)
        searchRunnable = null
    }

    private fun renderList(state: RideHistoryState) {
        activeDetailRideId = null
        activeTimelineView = null
        listeningEventRows.clear()
        highlightedListeningIndex = null
        mapView.clearDetailCursorMarker()
        mapView.setLayerMode(RideMapLayerMode.STANDARD)
        state.listPreviewRoute?.let(mapView::show) ?: mapView.clearRoute()

        when {
            state.loading -> {
                emptyStateCard.visibility = View.GONE
                message.text = context.getString(R.string.ride_map_loading_history)
                message.visibility = View.VISIBLE
            }
            state.error != null -> {
                message.visibility = View.GONE
                renderEmptyOrErrorCard(
                    cardTag = "ride_history_error_card",
                    title = context.getString(R.string.ride_history_error_title),
                    body = state.error,
                    actionLabel = context.getString(R.string.ride_map_retry_detail),
                    actionTag = "ride_history_error_retry",
                ) { controller.refresh(preserveSelection = false) }
            }
            state.rides.isEmpty() && controller.hasActiveFilters -> {
                message.visibility = View.GONE
                renderEmptyOrErrorCard(
                    cardTag = "ride_history_no_matches_card",
                    title = context.getString(R.string.ride_history_no_matches_title),
                    body = context.getString(R.string.ride_history_no_matches_body),
                    actionLabel = context.getString(R.string.ride_history_clear_search),
                    actionTag = "ride_history_clear_search",
                ) { clearSearchAndFilters() }
            }
            state.rides.isEmpty() -> {
                message.visibility = View.GONE
                renderEmptyOrErrorCard(
                    cardTag = "ride_history_empty_card",
                    title = context.getString(R.string.ride_history_empty_title),
                    body = context.getString(R.string.ride_history_empty_body),
                    actionLabel = context.getString(R.string.ride_history_open_live_map),
                    actionTag = "ride_history_open_live_map",
                ) { onOpenLiveMap() }
            }
            else -> {
                emptyStateCard.visibility = View.GONE
                message.visibility = if (state.loadingMore) View.VISIBLE else View.GONE
                if (state.loadingMore) {
                    message.text = context.getString(R.string.ride_map_loading_history)
                }
            }
        }

        val currentKey = ListRenderKey(
            rideSignatures = state.rides.map { ride ->
                val key = rideIdKey(ride.id)
                "$key:${ride.summary.pointCount}:${state.projectedThumbnails[key]?.size ?: 0}:${state.contextThumbnailPoints[key]?.size ?: 0}"
            },
            hasNextCursor = state.nextCursor != null,
            loading = state.loading,
            loadingMore = state.loadingMore,
            error = state.error,
            hasActiveFilters = controller.hasActiveFilters,
            fontScale = resources.configuration.fontScale,
            screenWidthDp = resources.configuration.screenWidthDp,
            useMetricUnits = useMetricUnits,
        )

        if (lastListKey != currentKey) {
            lastListKey = currentKey
            rideRowsByKey.clear()
            rows.removeAllViews()
            if (state.rides.isNotEmpty()) {
                rows.addView(ui.text(context.getString(R.string.ride_map_recent), 20f, true),
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = ui.dp(10) })
                val monthKeyFmt = SimpleDateFormat("yyyy-MM", Locale.US)
                val monthTitleFmt = SimpleDateFormat("MMMM yyyy", Locale.getDefault())
                val monthGroups = linkedMapOf<String, Pair<String, MutableList<MobileRideRecordDto>>>()
                state.rides.forEach { ride ->
                    val (key, title) = if (ride.createdAtMilliseconds == 0uL) {
                        "untitled" to context.getString(R.string.ride_map_untitled)
                    } else {
                        val date = Date(ride.createdAtMilliseconds.toLong())
                        monthKeyFmt.format(date) to monthTitleFmt.format(date)
                    }
                    monthGroups.getOrPut(key) { title to mutableListOf() }.second.add(ride)
                }

                var groupIndex = 0
                monthGroups.forEach { (monthKey, group) ->
                    val (monthTitle, groupRides) = group
                    val totalDistMm = groupRides.sumOf { it.summary.distanceMillimetres }
                    val formattedTotal = RideMetricFormatting.rideDistance(context, totalDistMm, useMetricUnits = useMetricUnits)
                    val summaryRes = if (groupRides.size == 1) R.string.ride_history_month_summary_one else R.string.ride_history_month_summary_many
                    val summaryText = context.getString(summaryRes, groupRides.size, formattedTotal)

                    val headerRow = ui.row().apply {
                        tag = "ride_history_month_header_$monthKey"
                        setPadding(ui.dp(2), ui.dp(4), ui.dp(2), ui.dp(4))
                        contentDescription = "$monthTitle. $summaryText"
                    }
                    val titleView = ui.text(monthTitle, 15f, true, HorizonChromeColors.INK).apply {
                        isAccessibilityHeading = true
                    }
                    val totalsView = ui.text(summaryText, 13f, true, HorizonChromeColors.MUTED_INK).apply {
                        fontFeatureSettings = "tnum"
                        gravity = Gravity.END
                    }
                    if (resources.configuration.fontScale >= 1.3f) {
                        val stackedHeader = ui.column().apply {
                            tag = "ride_history_month_header_$monthKey"
                            contentDescription = "$monthTitle. $summaryText"
                            addView(titleView)
                            addView(totalsView.apply { gravity = Gravity.START }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(2) })
                        }
                        rows.addView(stackedHeader, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                            if (groupIndex > 0) topMargin = ui.dp(14)
                            bottomMargin = ui.dp(6)
                        })
                    } else {
                        headerRow.addView(titleView, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                        headerRow.addView(totalsView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = ui.dp(12) })
                        rows.addView(headerRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                            if (groupIndex > 0) topMargin = ui.dp(14)
                            bottomMargin = ui.dp(6)
                        })
                    }
                    groupIndex += 1

                    groupRides.forEach { ride ->
                        val key = rideIdKey(ride.id)
                        val projectedThumb = state.projectedThumbnails[key].orEmpty()
                        val thumbPoints = state.contextThumbnailPoints[key].orEmpty()
                        val row = rideRow(ride, thumbPoints, projectedThumb)
                        row.setOnClickListener { openRide(ride) }
                        rideRowsByKey[key] = row
                        rows.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                            topMargin = 0
                        })
                    }
                }
            }
            if (state.nextCursor != null) {
                val button = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.ride_map_load_more), primary = false, tag = "ride_map_load_more", minHeightDp = 48) { controller.loadMore() }.apply {
                    isEnabled = !state.loadingMore
                }
                rows.addView(button, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(48)).apply { topMargin = ui.dp(10) })
            }
        }

        val targetScrollY = pendingRestoreScrollY
        val focusKey = pendingFocusRideKey
        if ((targetScrollY != null || focusKey != null) && !state.loading) {
            if (state.rides.isNotEmpty() || state.error != null) {
                pendingRestoreScrollY = null
                pendingFocusRideKey = null
                val y = targetScrollY ?: 0
                scrollTo(0, y)
                post {
                    if (controller.state.selected == null) {
                        scrollTo(0, y)
                        focusKey?.let { rideRowsByKey[it]?.requestFocus() }
                    }
                }
            }
        }
    }

    private fun renderEmptyOrErrorCard(
        cardTag: String,
        title: String,
        body: String,
        actionLabel: String,
        actionTag: String,
        onAction: () -> Unit,
    ) {
        emptyStateCard.tag = cardTag
        emptyStateCard.removeAllViews()
        emptyStateCard.addView(ui.text(title, 20f, true).apply {
            isAccessibilityHeading = true
        })
        emptyStateCard.addView(
            ui.text(body, 14f, false, HorizonChromeColors.MUTED_INK),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(6) },
        )
        emptyStateCard.addView(
            ui.gloveButton(
                title = actionLabel,
                fill = apricotFill,
                textColor = apricotInk,
                borderColor = apricotBorder,
                minHeightDp = 56,
                onClick = onAction,
            ).apply { tag = actionTag },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(14) },
        )
        emptyStateCard.visibility = View.VISIBLE
    }

    private fun rideRow(
        ride: MobileRideRecordDto,
        thumbnailPoints: List<MobileRouteThumbnailInputPointDto> = emptyList(),
        projectedThumbnailPoints: List<MobileRouteThumbnailPointDto> = emptyList(),
    ): LinearLayout {
        val card = ui.column().apply {
            tag = "ride_history_${ride.id.bytes.contentHashCode()}"
            setPadding(ui.dp(6), ui.dp(8), ui.dp(6), ui.dp(8))
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            isClickable = true
            isFocusable = true
            minimumHeight = ui.dp(76)
            contentDescription = "${recordedAt(ride.createdAtMilliseconds)}. ${vehicleLabel(ride)}. " +
                "${distance(ride)}. ${elapsed(ride)}. ${moving(ride)}"
        }
        val identity = ui.column().apply {
            addView(ui.text(vehicleLabel(ride), 15f, true))
            addView(ui.text("${recordedAt(ride.createdAtMilliseconds)} · ${elapsed(ride)}", 13f, false, HorizonChromeColors.MUTED_INK),
                LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
        }
        val measurements = ui.column().apply {
            addView(ui.text(distance(ride), 15f, true).apply { gravity = Gravity.END })
        }
        val thumbnailView = when {
            projectedThumbnailPoints.isNotEmpty() -> RouteThumbnailView(context).apply {
                tag = "ride_history_thumbnail_${ride.id.bytes.contentHashCode()}"
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                setProjectedPoints(projectedThumbnailPoints)
            }
            thumbnailPoints.isNotEmpty() -> RouteThumbnailView(context).apply {
                tag = "ride_history_thumbnail_${ride.id.bytes.contentHashCode()}"
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                setPoints(thumbnailPoints, 28u)
            }
            else -> null
        }

        val chevron = android.widget.ImageView(context).apply {
            setImageDrawable(CutoutIcon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK))
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        if (resources.configuration.fontScale >= 1.3f || resources.configuration.screenWidthDp < 340) {
            val topStrip = ui.row()
            if (thumbnailView != null) {
                topStrip.addView(thumbnailView, LinearLayout.LayoutParams(ui.dp(48), ui.dp(48)).apply { marginEnd = ui.dp(10) })
            }
            topStrip.addView(identity, LinearLayout.LayoutParams(0, -2, 1f))
            topStrip.addView(chevron, LinearLayout.LayoutParams(ui.dp(16), ui.dp(20)).apply { marginStart = ui.dp(10) })
            card.addView(topStrip)
            for (index in 0 until measurements.childCount) (measurements.getChildAt(index) as TextView).gravity = Gravity.START
            card.addView(measurements, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
        } else {
            card.orientation = LinearLayout.HORIZONTAL
            card.gravity = Gravity.CENTER_VERTICAL
            if (thumbnailView != null) {
                card.addView(thumbnailView, LinearLayout.LayoutParams(ui.dp(48), ui.dp(48)).apply { marginEnd = ui.dp(10) })
            }
            card.addView(identity, LinearLayout.LayoutParams(0, -2, 1f))
            for (index in 0 until measurements.childCount) (measurements.getChildAt(index) as TextView).gravity = Gravity.END
            card.addView(measurements, LinearLayout.LayoutParams(-2, -2).apply { marginStart = ui.dp(10) })
            card.addView(chevron, LinearLayout.LayoutParams(ui.dp(16), ui.dp(20)).apply { marginStart = ui.dp(10) })
        }
        return card
    }

    private fun renderDetail(ride: MobileRideRecordDto, state: RideHistoryState) {
        val isNewDetail = activeDetailRideId?.contentEquals(ride.id.bytes) != true
        if (isNewDetail) {
            exportError = null
            musicForgetError = null
            dismissDetailDialogs()
            clearRidePhotos()
            cancelRideVideoExport()
        }
        val preservedCursorElapsedMs = if (!isNewDetail) {
            activeTimelineView?.currentCursor()?.cursorElapsedMs
        } else {
            null
        }
        activeDetailRideId = ride.id.bytes.copyOf()
        lastSelectedRideKey = rideIdKey(ride.id)
        detailContainer.removeAllViews()
        activeTimelineView = null
        listeningEventRows.clear()
        highlightedListeningIndex = null
        val routeMatchesRide = historyRouteMatchesRide(state.routeRideId?.bytes, ride.id.bytes)
        val route = state.route.takeIf { routeMatchesRide }
        val detailTimeline = state.detailTimeline.takeIf { routeMatchesRide }
        val detailAggregates = state.detailAggregates.takeIf { routeMatchesRide }
            ?: detailTimeline?.let { mobileComputeRideDetailAggregates(buildAggregateSamplesFromTimeline(it)) }
        val detailMeasurements = state.detailMeasurements.takeIf { routeMatchesRide }
        val back = ui.action(context.getString(R.string.ride_map_back_to_history)) {
            handleBack()
        }.apply { tag = "ride_detail_back_button" }
        val detailTopBar = ui.row().apply { gravity = Gravity.CENTER_VERTICAL }
        back.text = "‹"
        back.textSize = 28f
        back.setPadding(0, 0, 0, 0)
        detailTopBar.addView(back, LinearLayout.LayoutParams(ui.dp(42), ui.dp(44)))
        detailTopBar.addView(ui.text(vehicleLabel(ride), 18f, true).apply {
            isAccessibilityHeading = true
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        val videoExport = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.ride_video_export), primary = false, tag = "ride_video_export", minHeightDp = 48) {
            detailTimeline?.let { timeline -> showRideVideoExport(timeline, route?.takeIf { routeMatchesRide }) }
        }.apply {
            isEnabled = detailTimeline != null && detailTimeline.points.isNotEmpty() && detailTimeline.totalDurationMs > 0uL
        }
        detailTopBar.addView(videoExport, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ui.dp(44)))
        val importVideo = HorizonScreenChrome.buildActionButton(context, context.getString(R.string.ride_video_align_import), primary = false, tag = "ride_video_import_button", minHeightDp = 48) {
            detailTimeline?.let { timeline ->
                (context as? MainActivity)?.pickRideMedia("video/*") { uri ->
                    if (uri != null && activeDetailRideId?.contentEquals(ride.id.bytes) == true) {
                        showImportedRideVideo(timeline, uri)
                    }
                }
            }
        }.apply {
            isEnabled = detailTimeline != null && detailTimeline.points.isNotEmpty() && detailTimeline.totalDurationMs > 0uL
        }
        detailContainer.addView(detailTopBar, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        val summaryCard = ui.column().apply {
            tag = "ride_detail_summary_card"
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
            setPadding(0, ui.dp(10), 0, ui.dp(10))
        }
        val statsRow = ui.row()
        if (resources.configuration.fontScale >= 1.3f) statsRow.orientation = LinearLayout.VERTICAL
        val climbText = detailAggregates?.elevationGainMm?.let {
            rideElevationDisplayForUnits(it, useMetricUnits = useMetricUnits).let { d -> "${d.text} ${d.unitSymbol}" }
        } ?: context.getString(R.string.unavailable)
        listOf(
            R.string.live_map_distance to distance(ride),
            R.string.ride_history_rollup_time to elapsed(ride),
            R.string.live_map_climb to climbText,
        ).forEachIndexed { index, (labelRes, valueText) ->
            val cell = ui.column().apply {
                addView(ui.text(context.getString(labelRes), 12f, false, HorizonChromeColors.MUTED_INK))
                addView(ui.text(valueText, 19f, true).apply { fontFeatureSettings = "tnum" },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(2) })
            }
            val lp = if (statsRow.orientation == LinearLayout.VERTICAL) {
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    if (index > 0) topMargin = ui.dp(8)
                }
            } else {
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            statsRow.addView(cell, lp)
            if (index == 0) (cell.getChildAt(1) as TextView).setTextColor(HorizonChromeColors.PEACH)
        }
        summaryCard.addView(statsRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        summaryCard.addView(
            ui.text("${context.getString(R.string.ride_map_moving_time, moving(ride))} · ${context.getString(R.string.ride_map_average_speed)} ${averageSpeed(ride)}", 13f, false, HorizonChromeColors.MUTED_INK),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) },
        )
        detailContainer.addView(summaryCard, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })

        val photos = photoSection ?: RidePhotoSection(context, ride.id, controller::photoDatabase) { callback ->
            val activity = context as? MainActivity
            if (activity == null) callback(null) else activity.pickRideMedia("image/*", callback)
        }.also { photoSection = it }
        detailContainer.addView(photos, spaced())
        detailContainer.addView(importVideo, spaced())

        val layerSwitcher = RideMapLayerSwitcherView(context).apply {
            setSelectedMode(state.mapLayerMode)
            onModeSelected = { selectedLayer ->
                mapView.setLayerMode(selectedLayer)
                controller.setMapLayerMode(selectedLayer)
            }
        }
        layerSwitcher.visibility = View.GONE
        mapView.setLayerMode(state.mapLayerMode)
        detailContainer.addView(layerSwitcher, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })

        val timelineView = if (detailTimeline != null && detailTimeline.points.isNotEmpty()) {
            RideDetailTimelineView(context).also { view ->
                activeTimelineView = view
                view.onCursorChanged = { cursor ->
                    val latE7 = cursor.latitudeE7
                    val lonE7 = cursor.longitudeE7
                    if (latE7 != null && lonE7 != null) {
                        mapView.showDetailCursorMarker(latE7.toDouble() / 1e7, lonE7.toDouble() / 1e7)
                    } else {
                        mapView.clearDetailCursorMarker()
                    }
                    highlightListeningEvent(cursor.activeListeningEventIndex?.toInt())
                }
                detailContainer.addView(view, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })
            }
        } else {
            mapView.clearDetailCursorMarker()
            null
        }

        if (detailAggregates != null) {
            val aggregatesView = RideDetailAggregatesView(context).apply {
                setAggregates(detailAggregates, useMetricUnits)
            }
            detailContainer.addView(aggregatesView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })
        }

        if (detailMeasurements != null || detailAggregates != null) {
            val measurementsView = RideDetailMeasurementsView(context).apply {
                setMeasurements(detailMeasurements, useMetric = useMetricUnits)
            }
            detailContainer.addView(measurementsView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })
        }

        route?.let { projectedRoute ->
            when (projectedRoute.routePresence) {
                MobileRideMapRoutePresenceDto.VISIBLE -> {
                    if (projectedRoute.backgroundGapCount > 0uL) {
                        detailContainer.addView(
                            ui.text(context.getString(R.string.live_map_route_interrupted), 13f, false, HorizonChromeColors.PEACH),
                            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) },
                        )
                    }
                }
                MobileRideMapRoutePresenceDto.EMPTY_VIEWPORT, MobileRideMapRoutePresenceDto.EMPTY_RIDE -> {
                    detailContainer.addView(
                        ui.text(context.getString(R.string.ride_map_no_route), 14f, false, HorizonChromeColors.MUTED_INK),
                        LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) },
                    )
                }
            }
            val shouldFit = shouldFitHistoryRoute(fittedRouteRideIdentity, ride.id.bytes, explicitFit = false)
            val speedSegments = buildSpeedColoredRouteSegments(projectedRoute, detailTimeline)
            if (speedSegments.isNotEmpty()) {
                mapView.showSpeedColoredRoute(projectedRoute, speedSegments, fitCamera = shouldFit)
            } else {
                mapView.showRoute(projectedRoute, fitCamera = shouldFit)
            }
            if (shouldFit) fittedRouteRideIdentity = ride.id.bytes.copyOf()
        } ?: mapView.clearRoute()

        val detailListeningEvents = renderMusic(ride, state)
        if (timelineView != null && detailTimeline != null) {
            timelineView.setTimeline(
                detailTimeline,
                detailListeningEvents,
                initialElapsedMs = preservedCursorElapsedMs,
                useMetricUnits = useMetricUnits,
            )
        }
        state.error?.let { error ->
            detailContainer.addView(ui.text(error, 14f, false, ui.red),
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
            if (!state.loading) {
                detailContainer.addView(HorizonScreenChrome.buildActionButton(context, context.getString(R.string.ride_map_retry_detail), primary = false, minHeightDp = 48) {
                    controller.select(ride)
                }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(48)).apply { topMargin = ui.dp(8) })
            }
        }
        exportError?.let {
            detailContainer.addView(ui.text(it, 14f, false, ui.red),
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) })
        }
        if (state.loading) {
            detailContainer.addView(ui.text(context.getString(R.string.ride_map_loading), 14f, false, HorizonChromeColors.MUTED_INK),
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
        }
        detailContainer.addView(
            ui.gloveButton(
                title = context.getString(R.string.ride_map_share),
                fill = apricotFill,
                textColor = apricotInk,
                borderColor = apricotBorder,
                minHeightDp = 56,
            ) { showShareRideDialog(ride, detailAggregates, route?.takeIf { routeMatchesRide }) }.apply { tag = "ride_detail_share_button" },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) },
        )
        detailContainer.addView(
            ui.gloveButton(
                title = context.getString(R.string.ride_map_export_json),
                fill = HorizonChromeColors.ELEVATED_SURFACE,
                textColor = HorizonChromeColors.INK,
                borderColor = HorizonChromeColors.DIVIDER,
                minHeightDp = 56,
            ) { export(ride) }.apply { tag = "ride_detail_export_button" },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(10) },
        )
        if (isNewDetail) {
            scrollTo(0, 0)
            post { if (controller.state.selected != null) scrollTo(0, 0) }
        }
    }

    private fun showRideVideoExport(
        timeline: uniffi.cutout_mobile_ffi.MobileRideDetailTimelineDto,
        route: MobileRideMapRouteProjectionDto?,
    ) {
        val speed = CheckBox(context).apply { text = context.getString(R.string.ride_video_speed); isChecked = true }
        val headroom = CheckBox(context).apply { text = context.getString(R.string.ride_video_headroom); isChecked = true }
        val battery = CheckBox(context).apply { text = context.getString(R.string.ride_video_battery); isChecked = true }
        val includeRoute = CheckBox(context).apply {
            text = context.getString(R.string.ride_video_route)
            isChecked = false
            isEnabled = route?.hasCompleteRouteScope() == true
            tag = "ride_video_include_route"
        }
        val routePreferences = RideRoutePrivacyPreferences(context)
        val routePoints = route?.shareRoutePoints().orEmpty()
        val radiusPicker = Spinner(context).apply {
            tag = "ride_video_route_radius"
            adapter = android.widget.ArrayAdapter(
                context,
                android.R.layout.simple_spinner_dropdown_item,
                routePreferences.radiiMeters.map { context.getString(R.string.ride_share_privacy_radius, it) },
            )
            setSelection(routePreferences.radiiMeters.indexOf(routePreferences.defaultRadiusMeters).coerceAtLeast(0))
            visibility = View.GONE
        }
        val routePreview = RideRoutePreviewView(context).apply { tag = "ride_video_route_preview"; visibility = View.GONE }
        val routePreviewStatus = ui.text("", 13f, false, HorizonChromeColors.MUTED_INK).apply {
            tag = "ride_video_route_preview_status"
            visibility = View.GONE
        }
        var trimmedRoute: uniffi.cutout_mobile_ffi.MobileSharedRideRouteDto? = null
        fun updateRoutePreview() {
            val routeCanBeShared = route?.hasCompleteRouteScope() == true
            radiusPicker.visibility = if (includeRoute.isChecked && routeCanBeShared) View.VISIBLE else View.GONE
            routePreview.visibility = if (includeRoute.isChecked && routeCanBeShared) View.VISIBLE else View.GONE
            routePreviewStatus.visibility = if (includeRoute.isChecked) View.VISIBLE else View.GONE
            if (!includeRoute.isChecked) {
                trimmedRoute = null
                return
            }
            if (!routeCanBeShared || routePoints.isEmpty()) {
                trimmedRoute = null
                routePreview.setRoute(emptyList())
                routePreviewStatus.text = context.getString(R.string.ride_share_route_missing)
                return
            }
            val radius = routePreferences.radiiMeters.getOrNull(radiusPicker.selectedItemPosition)
                ?: routePreferences.defaultRadiusMeters
            trimmedRoute = try {
                trimShareRoute(routePoints, radius)
            } catch (error: Exception) {
                logRideHistoryFailure("trim share route", error)
                null
            }
            routePreview.visibility = if (trimmedRoute?.geoJson != null) View.VISIBLE else View.GONE
            routePreview.setRoute(trimmedRoute?.points.orEmpty())
            routePreviewStatus.text = if (trimmedRoute?.geoJson == null) {
                context.getString(R.string.ride_share_route_unavailable)
            } else if (route?.isSimplifiedRoutePreview() == true) {
                context.getString(R.string.ride_share_simplified_preview_points, trimmedRoute?.points?.size ?: 0)
            } else {
                context.getString(R.string.ride_share_route_preview_points, trimmedRoute?.points?.size ?: 0)
            }
        }
        includeRoute.setOnCheckedChangeListener { _, _ -> updateRoutePreview() }
        radiusPicker.onItemSelectedListener = object : android.widget.AdapterView.OnItemSelectedListener {
            override fun onItemSelected(parent: android.widget.AdapterView<*>?, view: View?, position: Int, id: Long) = updateRoutePreview()
            override fun onNothingSelected(parent: android.widget.AdapterView<*>?) = updateRoutePreview()
        }
        val options = ui.column().apply {
            setPadding(ui.dp(20), ui.dp(4), ui.dp(20), 0)
            addView(speed)
            addView(headroom)
            addView(battery)
            addView(includeRoute)
            addView(radiusPicker, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(52)))
            addView(routePreview, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(144)))
            addView(routePreviewStatus, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(ui.text(context.getString(R.string.ride_video_duration_note), 13f, false, HorizonChromeColors.MUTED_INK))
            addView(ui.text(context.getString(R.string.ride_video_route_privacy), 13f, false, HorizonChromeColors.MUTED_INK))
        }
        AlertDialog.Builder(context)
            .setTitle(R.string.ride_video_export)
            .setView(ScrollView(context).apply { addView(options) })
            .setNegativeButton(R.string.cancel, null)
            .setPositiveButton(R.string.ride_video_generate, null)
            .create().also { dialog ->
                rideVideoDialog = dialog
                dialog.setOnDismissListener { if (rideVideoDialog === dialog) rideVideoDialog = null }
                dialog.setOnShowListener {
                    dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                        val gauges = RideVideoGauges(speed.isChecked, headroom.isChecked, battery.isChecked, includeRoute.isChecked)
                        if (!gauges.hasTelemetry) {
                            speed.error = context.getString(R.string.ride_video_choose_gauge)
                            return@setOnClickListener
                        }
                        val sharedRoute = trimmedRoute?.takeIf { it.geoJson != null }?.points.orEmpty()
                        if (gauges.route && sharedRoute.isEmpty()) {
                            routePreviewStatus.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
                            routePreviewStatus.text = context.getString(R.string.ride_share_route_unavailable)
                            return@setOnClickListener
                        }
                        dialog.dismiss()
                        generateRideVideo(timeline, gauges, sharedRoute = sharedRoute)
                    }
                }
                dialog.show()
                HorizonScreenChrome.styleDialog(context, dialog)
            }
    }

    private fun showImportedRideVideo(
        timeline: uniffi.cutout_mobile_ffi.MobileRideDetailTimelineDto,
        uri: Uri,
    ) {
        val offset = EditText(context).apply {
            inputType = android.text.InputType.TYPE_CLASS_NUMBER or android.text.InputType.TYPE_NUMBER_FLAG_SIGNED
            setText("0")
            hint = context.getString(R.string.ride_video_offset_hint)
            contentDescription = context.getString(R.string.ride_video_offset_label)
            setTextColor(HorizonChromeColors.INK)
            setHintTextColor(0xFF9B8FA3.toInt())
            setPadding(ui.dp(14), ui.dp(10), ui.dp(14), ui.dp(10))
            minimumHeight = ui.dp(48)
            background = HorizonScreenChrome.roundedDrawable(
                context,
                HorizonChromeColors.INPUT_FILL,
                HorizonChromeColors.INPUT_BORDER,
                radiusDp = 12f,
                strokeDp = 1f,
            )
        }
        val preview = ImageView(context).apply {
            contentDescription = context.getString(R.string.ride_video_preview)
            scaleType = ImageView.ScaleType.FIT_CENTER
            background = android.graphics.drawable.ColorDrawable(0xFF101820.toInt())
        }
        val samplePosition = SeekBar(context).apply { max = 1000; contentDescription = context.getString(R.string.ride_video_sample_position) }
        val previewHandle = MobileRideDetailTimelineHandle(timeline, emptyList())
        val previewGauges = RideVideoGauges(speed = true, headroom = true, battery = true, route = false)
        var previewRunning = false
        var refreshRequested = false
        var dismissed = false
        val mainHandler = android.os.Handler(android.os.Looper.getMainLooper())
        val content = ui.column().apply {
            setPadding(ui.dp(20), ui.dp(8), ui.dp(20), ui.dp(8))
            addView(ui.text(context.getString(R.string.ride_video_alignment_note), 14f, false, HorizonChromeColors.MUTED_INK))
            addView(ui.text(context.getString(R.string.ride_video_offset_label), 14f, true))
            addView(offset)
            addView(samplePosition)
            addView(preview, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(250)))
        }
        val dialog = AlertDialog.Builder(context)
            .setTitle(R.string.ride_video_align_import)
            .setView(ScrollView(context).apply { addView(content) })
            .setNegativeButton(R.string.cancel, null)
            .setNeutralButton(R.string.ride_video_preview, null)
            .setPositiveButton(R.string.ride_video_generate, null)
            .create()
        rideVideoDialog = dialog
        dialog.setOnDismissListener {
            dismissed = true
            if (!previewRunning) previewHandle.close()
            if (rideVideoDialog === dialog) rideVideoDialog = null
        }
        dialog.setOnShowListener {
            fun selectedOffset(): Long? {
                val text = offset.text.toString().trim()
                val value = text.toLongOrNull()
                if (value == null) offset.error = context.getString(R.string.ride_video_offset_invalid)
                return value
            }
            fun previewFrame() {
                if (dismissed || !dialog.isShowing) return
                val offsetMs = selectedOffset() ?: return
                if (previewRunning) {
                    refreshRequested = true
                    return
                }
                previewRunning = true
                val position = samplePosition.progress
                val metricUnits = useMetricUnits
                Thread({
                    val bitmap = try {
                        RideVideoExport(context).previewAligned(
                            uri,
                            position,
                            offsetMs,
                            previewHandle,
                            previewGauges,
                            useMetricUnits = metricUnits,
                        )
                    } catch (error: Exception) {
                        logRideHistoryFailure("render ride video preview", error)
                        null
                    }
                    mainHandler.post {
                        previewRunning = false
                        if (dismissed) {
                            bitmap?.recycle()
                            previewHandle.close()
                        } else if (refreshRequested) {
                            refreshRequested = false
                            bitmap?.recycle()
                            previewFrame()
                        } else if (dialog.isShowing && position == samplePosition.progress &&
                            offsetMs == offset.text.toString().trim().toLongOrNull()
                        ) {
                            preview.setImageBitmap(bitmap)
                            if (bitmap == null) {
                                android.widget.Toast.makeText(context, R.string.ride_video_failed, android.widget.Toast.LENGTH_LONG).show()
                            }
                        } else {
                            bitmap?.recycle()
                        }
                    }
                }, "ride-video-preview").apply { isDaemon = true }.start()
            }
            offset.addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                    preview.setImageDrawable(null)
                }
                override fun afterTextChanged(s: Editable?) = Unit
            })
            dialog.getButton(AlertDialog.BUTTON_NEUTRAL).setOnClickListener { previewFrame() }
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val offsetMs = selectedOffset() ?: return@setOnClickListener
                dialog.dismiss()
                generateRideVideo(timeline, previewGauges, uri, offsetMs)
            }
            samplePosition.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) = Unit
                override fun onStartTrackingTouch(seekBar: SeekBar?) { preview.setImageDrawable(null) }
                override fun onStopTrackingTouch(seekBar: SeekBar?) { previewFrame() }
            })
            previewFrame()
        }
        dialog.show()
        HorizonScreenChrome.styleDialog(context, dialog)
    }

    private fun generateRideVideo(
        timeline: uniffi.cutout_mobile_ffi.MobileRideDetailTimelineDto,
        gauges: RideVideoGauges,
        sourceUri: Uri? = null,
        offsetMs: Long = 0,
        sharedRoute: List<uniffi.cutout_mobile_ffi.MobileShareRoutePointDto> = emptyList(),
    ) {
        cancelRideVideoExport()
        val handle = MobileRideDetailTimelineHandle(timeline, emptyList())
        val canceled = AtomicBoolean(false)
        rideVideoExportCancellation = canceled
        val progress = ProgressBar(context, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100
            setPadding(ui.dp(24), ui.dp(12), ui.dp(24), ui.dp(12))
        }
        rideVideoDialog = HorizonScreenChrome.showStyledDialog(
            context,
            AlertDialog.Builder(context)
                .setTitle(R.string.ride_video_generating)
                .setView(progress)
                .setCancelable(false)
                .setNegativeButton(R.string.cancel) { _, _ ->
                    if (rideVideoExportCancellation === canceled) cancelRideVideoExport()
                },
        )
        val exporter = RideVideoExport(context)
        val onProgress: (Int) -> Unit = { value ->
            if (rideVideoExportCancellation === canceled) progress.progress = value
        }
        val onComplete: (File?) -> Unit = completion@{ file ->
            handle.close()
            if (rideVideoExportCancellation !== canceled) {
                file?.delete()
                return@completion
            }
            rideVideoExportCancellation = null
            rideVideoDialog?.dismiss()
            rideVideoDialog = null
            if (file == null) {
                if (!canceled.get()) android.widget.Toast.makeText(context, R.string.ride_video_failed, android.widget.Toast.LENGTH_LONG).show()
                return@completion
            }
            try {
                RideVideoExport(context).share(file)
            } catch (error: Exception) {
                logRideHistoryFailure("share ride video", error)
                file.delete()
                android.widget.Toast.makeText(context, R.string.ride_video_share_failed, android.widget.Toast.LENGTH_LONG).show()
            }
        }
        try {
            if (sourceUri == null) {
                exporter.generate(
                    handle,
                    timeline,
                    gauges,
                    canceled,
                    onProgress,
                    sharedRoute,
                    useMetricUnits = useMetricUnits,
                    onComplete = onComplete,
                )
            } else {
                exporter.generateImported(
                    sourceUri,
                    offsetMs,
                    handle,
                    timeline,
                    gauges,
                    canceled,
                    onProgress,
                    sharedRoute,
                    useMetricUnits = useMetricUnits,
                    onComplete = onComplete,
                )
            }
        } catch (error: Exception) {
            logRideHistoryFailure("start ride video export", error)
            onComplete(null)
        }
    }

    private fun cancelRideVideoExport() {
        rideVideoExportCancellation?.set(true)
        rideVideoExportCancellation = null
        rideVideoDialog?.dismiss()
        rideVideoDialog = null
    }

    private fun showShareRideDialog(
        ride: MobileRideRecordDto,
        aggregates: uniffi.cutout_mobile_ffi.MobileRideDetailTelemetryAggregatesDto?,
        route: MobileRideMapRouteProjectionDto?,
    ) {
        val body = ui.column().apply {
            setPadding(ui.dp(20), ui.dp(16), ui.dp(20), ui.dp(8))
        }
        body.addView(ui.text(context.getString(R.string.ride_map_share), 22f, true).apply {
            isAccessibilityHeading = true
        })
        body.addView(
            ui.text(context.getString(R.string.ride_detail_share_subtitle), 13f, false, HorizonChromeColors.MUTED_INK),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(4) },
        )
        val metricsRow = ui.row()
        val distCell = ui.column().apply {
            addView(ui.text(context.getString(R.string.live_map_distance), 12f, false, HorizonChromeColors.MUTED_INK))
            addView(ui.text(distance(ride), 19f, true).apply { fontFeatureSettings = "tnum" })
        }
        val timeCell = ui.column().apply {
            addView(ui.text(context.getString(R.string.ride_history_rollup_time), 12f, false, HorizonChromeColors.MUTED_INK))
            addView(ui.text(elapsed(ride), 19f, true).apply { fontFeatureSettings = "tnum" })
        }
        metricsRow.addView(distCell, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        metricsRow.addView(timeCell, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        body.addView(metricsRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })

        val includeRouteSwitch = HorizonScreenChrome.buildSwitch(
            context,
            label = context.getString(R.string.ride_detail_share_include_route),
            tag = "ride_detail_share_include_route",
            checked = false,
        ).apply {
            textSize = 16f
            isEnabled = route?.hasCompleteRouteScope() == true
        }
        body.addView(includeRouteSwitch, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(12) })

        val routePrivacy = RideRoutePrivacyPreferences(context)
        val routePoints = route?.shareRoutePoints().orEmpty()
        val radiusPicker = Spinner(context).apply {
            tag = "ride_detail_share_radius"
            val radii = routePrivacy.radiiMeters
            adapter = android.widget.ArrayAdapter(
                context,
                android.R.layout.simple_spinner_dropdown_item,
                radii.map { context.getString(R.string.ride_share_privacy_radius, it) },
            )
            setSelection(radii.indexOf(routePrivacy.defaultRadiusMeters).coerceAtLeast(0))
            visibility = View.GONE
        }
        body.addView(radiusPicker, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(52)).apply { topMargin = ui.dp(8) })

        val routePreview = RideRoutePreviewView(context).apply {
            tag = "ride_detail_share_route_preview"
            visibility = View.GONE
        }
        body.addView(routePreview, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(144)).apply { topMargin = ui.dp(8) })
        val routePreviewStatus = ui.text("", 13f, false, HorizonChromeColors.MUTED_INK).apply {
            tag = "ride_detail_share_route_preview_status"
            visibility = View.GONE
        }
        body.addView(routePreviewStatus, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(6) })

        var trimmedRoute: uniffi.cutout_mobile_ffi.MobileSharedRideRouteDto? = null
        fun updateRoutePreview() {
            val showing = includeRouteSwitch.isChecked
            val routeCanBeShared = route?.hasCompleteRouteScope() == true
            radiusPicker.visibility = if (showing && routeCanBeShared) View.VISIBLE else View.GONE
            routePreview.visibility = if (showing && routeCanBeShared) View.VISIBLE else View.GONE
            routePreviewStatus.visibility = if (showing) View.VISIBLE else View.GONE
            if (!showing) {
                trimmedRoute = null
                return
            }
            if (!routeCanBeShared || routePoints.isEmpty()) {
                trimmedRoute = null
                routePreview.setRoute(emptyList())
                routePreviewStatus.text = context.getString(R.string.ride_share_route_missing)
                return
            }
            val radius = routePrivacy.radiiMeters.getOrNull(radiusPicker.selectedItemPosition)
                ?: routePrivacy.defaultRadiusMeters
            trimmedRoute = try {
                trimShareRoute(routePoints, radius)
            } catch (error: Exception) {
                logRideHistoryFailure("trim share route", error)
                null
            }
            val points = trimmedRoute?.points.orEmpty()
            routePreview.visibility = if (trimmedRoute?.geoJson != null) View.VISIBLE else View.GONE
            routePreview.setRoute(points)
            routePreviewStatus.text = if (trimmedRoute?.geoJson == null) {
                context.getString(R.string.ride_share_route_unavailable)
            } else if (route?.isSimplifiedRoutePreview() == true) {
                context.getString(R.string.ride_share_simplified_preview_points, points.size)
            } else {
                context.getString(R.string.ride_share_route_preview_points, points.size)
            }
        }
        includeRouteSwitch.setOnCheckedChangeListener { _, _ -> updateRoutePreview() }
        radiusPicker.onItemSelectedListener = object : android.widget.AdapterView.OnItemSelectedListener {
            override fun onItemSelected(parent: android.widget.AdapterView<*>?, view: View?, position: Int, id: Long) = updateRoutePreview()
            override fun onNothingSelected(parent: android.widget.AdapterView<*>?) = updateRoutePreview()
        }

        val warningBox = ui.column().apply {
            background = ui.rounded(14, HorizonChromeColors.ELEVATED_SURFACE, outlined = true)
            setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
            addView(ui.text(context.getString(R.string.ride_detail_share_route_warning), 13f, false, HorizonChromeColors.MUTED_INK))
        }
        body.addView(warningBox, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })

        shareDialog?.dismiss()
        val dialog = AlertDialog.Builder(context)
            .setView(ScrollView(context).apply { addView(body) })
            .setPositiveButton(R.string.ride_map_share) { _, _ -> shareSummary(ride, aggregates) }
            .setNegativeButton(R.string.ride_detail_share_return, null)
            .create()
        shareDialog = dialog
        dialog.setOnDismissListener { if (shareDialog === dialog) shareDialog = null }
        dialog.setOnShowListener {
            HorizonScreenChrome.styleDialog(context, dialog, hideTitlePanel = true)
            dialog.getButton(AlertDialog.BUTTON_POSITIVE)?.apply {
                isAllCaps = false
                setBackgroundColor(apricotFill)
                setTextColor(apricotInk)
            }
            dialog.getButton(AlertDialog.BUTTON_NEGATIVE)?.apply {
                isAllCaps = false
                setTextColor(HorizonChromeColors.INK)
            }
            dialog.getButton(AlertDialog.BUTTON_POSITIVE)?.setOnClickListener {
                val preview = if (includeRouteSwitch.isChecked) trimmedRoute else null
                val geoJson = preview?.geoJson
                dialog.dismiss()
                if (preview != null && geoJson != null) {
                    shareTrimmedRoute(ride, aggregates, geoJson, route?.isSimplifiedRoutePreview() == true)
                } else {
                    shareSummary(ride, aggregates)
                }
            }
        }
        dialog.show()
    }

    private fun shareSummary(
        ride: MobileRideRecordDto,
        aggregates: uniffi.cutout_mobile_ffi.MobileRideDetailTelemetryAggregatesDto?,
    ) {
        val climbPart = aggregates?.elevationGainMm?.let {
            val climb = rideElevationDisplayForUnits(it, useMetricUnits = useMetricUnits)
            " · ${context.getString(R.string.live_map_climb)} ${climb.text} ${climb.unitSymbol}"
        }.orEmpty()
        val summary = context.getString(R.string.ride_map_detail) + "\n" + distance(ride) + " · " +
            context.getString(R.string.ride_map_elapsed_time, elapsed(ride)) + " · " +
            context.getString(R.string.ride_map_moving_time, moving(ride)) + climbPart
        try {
            context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).apply {
                type = "text/plain"
                putExtra(Intent.EXTRA_TEXT, summary)
            }, context.getString(R.string.ride_map_share)))
        } catch (error: ActivityNotFoundException) {
            logRideHistoryFailure("share ride summary", error)
            android.widget.Toast.makeText(context, R.string.ride_share_route_failed, android.widget.Toast.LENGTH_LONG).show()
        } catch (error: SecurityException) {
            logRideHistoryFailure("share ride summary", error)
            android.widget.Toast.makeText(context, R.string.ride_share_route_failed, android.widget.Toast.LENGTH_LONG).show()
        }
    }

    private fun shareTrimmedRoute(
        ride: MobileRideRecordDto,
        aggregates: uniffi.cutout_mobile_ffi.MobileRideDetailTelemetryAggregatesDto?,
        geoJson: String,
        simplified: Boolean,
    ) {
        try {
            val climbPart = aggregates?.elevationGainMm?.let {
                val climb = rideElevationDisplayForUnits(it, useMetricUnits = useMetricUnits)
                " · ${context.getString(R.string.live_map_climb)} ${climb.text} ${climb.unitSymbol}"
            }.orEmpty()
            val simplifiedLabel = if (simplified) "\n${context.getString(R.string.ride_share_simplified_notice)}" else ""
            val summary = context.getString(R.string.ride_map_detail) + "\n" + distance(ride) + " · " +
                context.getString(R.string.ride_map_elapsed_time, elapsed(ride)) + " · " +
                context.getString(R.string.ride_map_moving_time, moving(ride)) + climbPart + simplifiedLabel
            val directory = File(context.cacheDir, "ride-exports").apply { mkdirs() }.canonicalFile
            val file = File(directory, "route-${UUID.randomUUID()}.geojson").apply { writeText(geoJson) }.canonicalFile
            require(file.parentFile == directory && file.isFile)
            val uri = androidx.core.content.FileProvider.getUriForFile(context, "${context.packageName}.exports", file)
            val send = Intent(Intent.ACTION_SEND).setType("application/geo+json")
                .putExtra(Intent.EXTRA_STREAM, uri)
                .putExtra(Intent.EXTRA_TEXT, summary)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                .apply { clipData = ClipData.newRawUri(context.getString(R.string.ride_share_route_file), uri) }
            context.startActivity(Intent.createChooser(send, context.getString(R.string.ride_map_share)))
        } catch (error: Exception) {
            logRideHistoryFailure("share ride route", error)
            android.widget.Toast.makeText(context, R.string.ride_share_route_failed, android.widget.Toast.LENGTH_LONG).show()
        }
    }

    private fun logRideHistoryFailure(operation: String, error: Exception) {
        if (error !is CancellationException) Log.w("RideHistoryPanel", "$operation failed", error)
    }

    private fun renderMusic(ride: MobileRideRecordDto, state: RideHistoryState): List<MobileRideDetailListeningEventInputDto> {
        val history = state.musicHistory
        val retainedState = state.musicHistoryState
        val events = history?.events.orEmpty().filterNot {
            it.kind == MobileMusicRideEventKindDto.PROVIDER_DISCONNECTED ||
                (it.kind == MobileMusicRideEventKindDto.STOPPED && it.itemIdentifier == null && it.title == null)
        }
        val routeMatchesRide = historyRouteMatchesRide(state.routeRideId?.bytes, ride.id.bytes)
        val anchorWallMs = state.detailAnchorWallClockMs.takeIf { routeMatchesRide } ?: ride.createdAtMilliseconds
        val detailEvents = events.map { event ->
            val elapsedMs = if (anchorWallMs > 0uL && event.wallClockAtMs >= anchorWallMs) {
                event.wallClockAtMs - anchorWallMs
            } else 0uL
            MobileRideDetailListeningEventInputDto(
                elapsedMs = elapsedMs,
                trackTitle = event.title?.takeIf(String::isNotBlank)
                    ?: context.getString(R.string.ride_map_music_event_no_title),
                artist = event.artist.orEmpty(),
            )
        }
        val canForget = events.isNotEmpty() || retainedState == MobileMusicHistoryStateDto.REDACTED ||
            retainedState == MobileMusicHistoryStateDto.HUMAN_READABLE
        if (events.isEmpty() && !canForget && state.musicError == null && history?.status != MobileMusicHistoryStatusDto.UNAVAILABLE) {
            return detailEvents
        }
        detailContainer.addView(ui.text(context.getString(R.string.ride_map_music_timeline), 18f, true), spaced())
        when {
            state.musicError != null || history?.status == MobileMusicHistoryStatusDto.UNAVAILABLE ->
                detailContainer.addView(ui.text(context.getString(R.string.ride_map_music_unavailable), 14f, false, HorizonChromeColors.MUTED_INK), spaced())
            events.isEmpty() -> detailContainer.addView(ui.text(context.getString(musicStateString(retainedState)), 14f, false, HorizonChromeColors.MUTED_INK), spaced())
            else -> events.forEachIndexed { index, event ->
                val item = event.title?.takeIf(String::isNotBlank) ?: context.getString(R.string.ride_map_music_event_no_title)
                val artist = event.artist?.takeIf(String::isNotBlank)
                val provider = context.getString(musicProviderString(event.provider))
                val kind = context.getString(musicKindString(event.kind))
                val time = DateFormat.getTimeInstance(DateFormat.SHORT, Locale.getDefault()).format(Date(event.wallClockAtMs.toLong()))
                val label = ui.text(context.getString(R.string.ride_map_music_event,
                    time, provider, listOfNotNull(item, artist, kind).joinToString(" · ")), 14f, false).apply {
                    tag = "ride_map_music_event_label_$index"
                }
                val contentLink = if (event.provider == MobileMusicProviderDto.SPOTIFY)
                    event.itemIdentifier?.let(::validatedSpotifyContentUrl) else null
                val eventRow = ui.row().apply {
                    tag = "ride_map_music_event_$index"
                    isClickable = true
                    isFocusable = true
                    minimumHeight = ui.dp(44)
                    setPadding(ui.dp(10), ui.dp(8), ui.dp(10), ui.dp(8))
                    background = ui.rounded(12, HorizonChromeColors.ELEVATED_SURFACE, outlined = true)
                    setOnClickListener {
                        activeTimelineView?.seekToElapsedMs(detailEvents[index].elapsedMs)
                    }
                }
                eventRow.addView(label, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                if (contentLink != null) {
                    eventRow.addView(HorizonScreenChrome.buildActionButton(context, context.getString(R.string.ride_map_open_spotify), primary = false, minHeightDp = 44) {
                        openValidatedSpotifyLink(contentLink)
                    }.apply {
                        textSize = 13f
                        setPadding(ui.dp(8), ui.dp(8), ui.dp(8), ui.dp(8))
                    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ui.dp(44)).apply { marginStart = ui.dp(8) })
                }
                listeningEventRows += eventRow
                detailContainer.addView(eventRow, spaced())
            }
        }
        musicForgetError?.let { detailContainer.addView(ui.text(context.getString(R.string.ride_map_music_forget_failed), 14f, false, ui.red), spaced()) }
        if (canForget) detailContainer.addView(HorizonScreenChrome.buildActionButton(context, context.getString(R.string.ride_map_music_forget), primary = false, minHeightDp = 48) {
            forgetMusicDialog?.dismiss()
            forgetMusicDialog = HorizonScreenChrome.showStyledDialog(
                context,
                AlertDialog.Builder(context).setMessage(R.string.ride_map_music_forget_confirm)
                    .setNegativeButton(R.string.charging_cancel, null)
                    .setPositiveButton(R.string.ride_map_music_forget) { _, _ ->
                        musicForgetError = null
                        val targetRideBytes = ride.id.bytes.copyOf()
                        controller.forgetMusicHistory(ride) { result ->
                            if (controller.state.selected?.id?.bytes?.contentEquals(targetRideBytes) == true) {
                                result.onFailure { musicForgetError = it.message }
                                render()
                            }
                        }
                    },
                positiveColor = HorizonTokens.CORAL,
            ).also { dialog ->
                dialog.setOnDismissListener { if (forgetMusicDialog === dialog) forgetMusicDialog = null }
            }
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(48)).apply { topMargin = ui.dp(8) })
        return detailEvents
    }

    private fun validatedSpotifyContentUrl(identifier: String): String? {
        val url = try {
            spotifyContentUrl(identifier)
        } catch (_: Exception) {
            return null
        } ?: return null
        val parsed = try {
            Uri.parse(url)
        } catch (_: IllegalArgumentException) {
            return null
        }
        return url.takeIf { parsed.scheme == "https" && parsed.host == "open.spotify.com" }
    }

    private fun openValidatedSpotifyLink(value: String) {
        try {
            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(value)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (error: ActivityNotFoundException) {
            logRideHistoryFailure("open spotify link", error)
            android.widget.Toast.makeText(context, R.string.music_provider_unavailable, android.widget.Toast.LENGTH_LONG).show()
        } catch (error: SecurityException) {
            logRideHistoryFailure("open spotify link", error)
            android.widget.Toast.makeText(context, R.string.music_provider_unavailable, android.widget.Toast.LENGTH_LONG).show()
        }
    }

    private fun highlightListeningEvent(activeIndex: Int?) {
        highlightedListeningIndex = activeIndex
        listeningEventRows.forEachIndexed { index, row ->
            val selected = activeIndex == index
            row.isSelected = selected
            row.background = if (selected) {
                ui.rounded(12, HorizonChromeColors.CANVAS, outlined = false).apply {
                    setStroke(ui.dp(2).coerceAtLeast(1), HorizonChromeColors.PEACH)
                }
            } else {
                ui.rounded(12, HorizonChromeColors.ELEVATED_SURFACE, outlined = true)
            }
            row.findViewWithTag<TextView>("ride_map_music_event_label_$index")?.apply {
                setTypeface(null, if (selected) Typeface.BOLD else Typeface.NORMAL)
                setTextColor(if (selected) HorizonChromeColors.INK else HorizonChromeColors.MUTED_INK)
            }
        }
    }

    private fun musicStateString(value: MobileMusicHistoryStateDto?): Int = when (value) {
        MobileMusicHistoryStateDto.MISSING, null -> R.string.ride_map_music_state_missing
        MobileMusicHistoryStateDto.DISABLED -> R.string.ride_map_music_state_disabled
        MobileMusicHistoryStateDto.REDACTED -> R.string.ride_map_music_state_redacted
        MobileMusicHistoryStateDto.HUMAN_READABLE -> R.string.ride_map_music_state_human
        MobileMusicHistoryStateDto.DELETED -> R.string.ride_map_music_state_deleted
    }

    private fun musicProviderString(value: MobileMusicProviderDto): Int = when (value) {
        MobileMusicProviderDto.APPLE_MUSIC -> R.string.ride_map_music_provider_apple
        MobileMusicProviderDto.SPOTIFY -> R.string.ride_map_music_provider_spotify
        MobileMusicProviderDto.SOUND_CLOUD -> R.string.ride_map_music_provider_soundcloud
    }

    private fun musicKindString(value: MobileMusicRideEventKindDto): Int = when (value) {
        MobileMusicRideEventKindDto.PLAY -> R.string.ride_map_music_kind_play
        MobileMusicRideEventKindDto.PAUSE -> R.string.ride_map_music_kind_pause
        MobileMusicRideEventKindDto.SKIP -> R.string.ride_map_music_kind_skip
        MobileMusicRideEventKindDto.ITEM_CHANGED -> R.string.ride_map_music_kind_changed
        MobileMusicRideEventKindDto.STOPPED -> R.string.ride_map_music_kind_stopped
        MobileMusicRideEventKindDto.PROVIDER_DISCONNECTED -> R.string.ride_map_music_kind_stopped
    }

    private fun averageSpeed(ride: MobileRideRecordDto): String {
        val millimetres = ride.summary.averageSpeedMillimetresPerSecond ?: return "--"
        if (millimetres > Long.MAX_VALUE.toULong()) return "--"
        return "${RideMetricFormatting.rideSpeed(millimetres.toLong(), useMetricUnits)} ${RideMetricFormatting.rideSpeedUnit(context, useMetricUnits)}"
    }

    private companion object {
        const val STATE_VERSION = 1
        const val STATE_VERSION_KEY = "history_ui.v"
        const val STATE_SEARCH_KEY = "history_ui.search"
        const val STATE_PERIOD_KEY = "history_ui.period"
        const val STATE_LAST_30_DAYS_KEY = "history_ui.last_30_days"
        const val STATE_INCLUDE_SHORT_KEY = "history_ui.include_short"
        const val STATE_VEHICLE_KEY = "history_ui.vehicle"
        const val STATE_SCROLL_Y_KEY = "history_ui.scroll_y"
        const val STATE_FOCUSED_RIDE_KEY = "history_ui.focused_ride"
        const val STATE_SELECTED_RIDE_KEY = "history_ui.selected_ride"
    }

    private fun spaced() = LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) }

    private fun export(ride: MobileRideRecordDto) {
        exportError = null
        val filename = "ride-${UUID.randomUUID()}.json"
        val directory = File(context.cacheDir, "ride-exports")
        controller.exportRide(ride.id, File(directory, filename).absolutePath) { result ->
            result.fold(
                onSuccess = onExport,
                onFailure = { error ->
                    exportError = error.message ?: context.getString(R.string.ride_map_error_title)
                    render()
                },
            )
        }
    }

    private fun showDateMenu() {
        PopupMenu(context, dateFilter).apply {
            menu.add(context.getString(R.string.ride_map_last_30_days)).setOnMenuItemClickListener {
                controller.setLast30Days(true); true
            }
            menu.add(context.getString(R.string.ride_map_all_time)).setOnMenuItemClickListener {
                controller.setLast30Days(false); true
            }
            menu.add(context.getString(R.string.ride_map_short_rides)).apply {
                isCheckable = true
                isChecked = controller.includeShortRides
                setOnMenuItemClickListener {
                    controller.setIncludeShortRides(!controller.includeShortRides)
                    true
                }
            }
            show()
        }
    }

    private fun showVehicleMenu() {
        PopupMenu(context, vehicleFilter).apply {
            menu.add(context.getString(R.string.ride_map_all_vehicles)).setOnMenuItemClickListener {
                controller.setVehicle(null); true
            }
            controller.state.vehicles.forEach { option ->
                menu.add(vehicleOptionLabel(option)).setOnMenuItemClickListener {
                    controller.setVehicle(option.platformIdentifier); true
                }
            }
            show()
        }
    }

    private fun vehicleOptionLabel(option: MobileRideHistoryVehicleOptionDto): String =
        option.displayName?.takeIf(String::isNotBlank) ?: context.getString(R.string.ride_map_vehicle_name_unavailable)

    private fun vehicleLabel(ride: MobileRideRecordDto): String =
        ride.associatedVehicleName?.takeIf(String::isNotBlank)
            ?: ride.candidateVehicleName?.takeIf(String::isNotBlank)
            ?: if (ride.associatedVehicle != null || ride.candidateVehicle != null)
                context.getString(R.string.ride_map_vehicle_name_unavailable)
            else context.getString(R.string.ride_map_gps_only)

    private fun recordedAt(milliseconds: ULong): String =
        if (milliseconds == 0uL) context.getString(R.string.ride_map_untitled)
        else DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT, Locale.getDefault())
            .format(Date(milliseconds.toLong()))

    private fun distance(ride: MobileRideRecordDto): String =
        RideMetricFormatting.rideDistance(context, ride.summary.distanceMillimetres, useMetricUnits = useMetricUnits)

    private fun elapsed(ride: MobileRideRecordDto): String = when (val value = ride.summary.elapsedTime) {
        is MobileRideElapsedTimeDto.Complete -> duration(value.durationMilliseconds)
        is MobileRideElapsedTimeDto.Partial -> "≥ ${duration(value.durationMilliseconds)}"
        MobileRideElapsedTimeDto.Unavailable -> "--"
    }

    private fun moving(ride: MobileRideRecordDto): String = when (val value = ride.summary.movingTime) {
        is MobileRideMovingTimeDto.Complete -> duration(value.movingMilliseconds)
        is MobileRideMovingTimeDto.Partial -> "≥ ${duration(value.movingMilliseconds)}"
        MobileRideMovingTimeDto.Unavailable -> "--"
    }

    private fun duration(milliseconds: ULong): String = RideMetricFormatting.duration(milliseconds)

}
