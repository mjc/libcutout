package lol.cutout

import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.RippleDrawable
import android.net.Uri
import android.text.Editable
import android.text.TextUtils
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ScrollView
import android.widget.TextView
import java.text.DateFormat
import java.text.SimpleDateFormat
import java.io.File
import java.util.Date
import java.util.Locale
import java.util.UUID
import uniffi.cutout_mobile_ffi.MobileRideDetailListeningEventInputDto
import uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryPeriodDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryRecordCandidateDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryRollupDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryVehicleOptionDto
import uniffi.cutout_mobile_ffi.MobileRideMapRoutePresenceDto
import uniffi.cutout_mobile_ffi.MobileRideMovingTimeDto
import uniffi.cutout_mobile_ffi.MobileRideRecordDto
import uniffi.cutout_mobile_ffi.MobileRideSpeedIntensityTierDto
import uniffi.cutout_mobile_ffi.MobileRouteThumbnailInputPointDto
import uniffi.cutout_mobile_ffi.MobileRouteThumbnailPointDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryStatusDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryStateDto
import uniffi.cutout_mobile_ffi.MobileMusicRideEventKindDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderDto
import uniffi.cutout_mobile_ffi.MobileRideSegmentStartReasonDto
import uniffi.cutout_mobile_ffi.mobileComputeRideDetailAggregates
import uniffi.cutout_mobile_ffi.mobileComputeRideHistoryRollup
import uniffi.cutout_mobile_ffi.mobileComputeWeeklyRideSeries
import uniffi.cutout_mobile_ffi.spotifyContentUrl
import kotlin.math.abs

/** Rust-backed ride history list and selected ride detail. */
class RideHistoryPanel(
    context: Context,
    private val controller: RideHistoryController,
    private val mapView: RideMapSurface,
    private val onExport: (String) -> Unit,
) : ScrollView(context) {
    private val ui = CutoutUi(context)
    private val content = ui.column()
    private var selectedPeriod = MobileRideHistoryPeriodDto.LAST30_DAYS
    private val rollupSection = ui.column().apply { tag = "ride_history_rollup_section" }
    private val periodSelector = ui.row().apply { tag = "ride_history_period_selector" }
    private val periodButtons = linkedMapOf<MobileRideHistoryPeriodDto, Button>()
    private val rollupCard = ui.column().apply {
        tag = "ride_history_rollup_card"
        setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
        background = ui.rounded(18, ui.card, outlined = true)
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
    private val dateFilter = ui.action(context.getString(R.string.ride_map_last_30_days)) { showDateMenu() }
    private val vehicleFilter = ui.action(context.getString(R.string.ride_map_all_vehicles)) { showVehicleMenu() }
    private val clearFilters = ui.action("×", false) {
        search.setText("")
        controller.clearFilters()
    }.apply {
        tag = "ride_map_clear_filters"
        textSize = 22f
        contentDescription = context.getString(R.string.ride_map_clear_filters)
    }
    private val search = EditText(context).apply {
        tag = "ride_map_search"
        hint = context.getString(R.string.ride_map_search)
        textSize = 16f
        setTextColor(ui.foreground)
        setHintTextColor(ui.muted)
        setSingleLine(true)
        background = ui.rounded(14)
        setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
        minimumHeight = ui.dp(48)
        contentDescription = context.getString(R.string.ride_map_search)
    }
    private val rows = ui.column()
    private val message = ui.text("", 14f, false, ui.muted)
    private var searchRunnable: Runnable? = null
    private var exportError: String? = null
    private var musicForgetError: String? = null
    private var fittedRouteRideIdentity: ByteArray? = null
    private var activeDetailRideId: ByteArray? = null
    private var explicitRouteFitRequested = false
    private var activeTimelineView: RideDetailTimelineView? = null
    private val listeningEventRows = mutableListOf<View>()
    private var highlightedListeningIndex: Int? = null

    init {
        isFillViewport = true
        clipToPadding = false
        content.setPadding(0, 0, 0, ui.dp(12))
        addView(content, LayoutParams(-1, -2))

        periodSelector.background = ui.rounded(12, ui.card, false).also { it.setStroke(ui.dp(1), ui.stroke) }
        periodSelector.setPadding(ui.dp(3), 0, ui.dp(3), 0)
        listOf(
            MobileRideHistoryPeriodDto.LAST7_DAYS to (R.string.ride_history_period_7d to "ride_history_period_7d"),
            MobileRideHistoryPeriodDto.LAST30_DAYS to (R.string.ride_history_period_30d to "ride_history_period_30d"),
            MobileRideHistoryPeriodDto.ALL_TIME to (R.string.ride_history_period_all to "ride_history_period_all"),
        ).forEachIndexed { index, (period, meta) ->
            val (labelRes, buttonTag) = meta
            val button = ui.action(context.getString(labelRes), false) {
                selectedPeriod = period
                refreshPeriodButtons()
                renderRollup(controller.state)
            }.apply {
                tag = buttonTag
                textSize = 14f
                setPadding(0, 0, 0, 0)
                minimumHeight = ui.dp(44)
                minHeight = ui.dp(44)
            }
            periodButtons[period] = button
            periodSelector.addView(button, LinearLayout.LayoutParams(0, ui.dp(44), 1f).apply {
                if (index > 0) leftMargin = ui.dp(2)
            })
        }
        rollupSection.addView(periodSelector, LinearLayout.LayoutParams(-1, -2))

        val rollupRow1 = ui.row()
        val rollupRow2 = ui.row()
        rollupCountView = addRollupMetricCell(rollupRow1, R.string.ride_history_rollup_rides, "ride_history_rollup_count")
        rollupDistanceView = addRollupMetricCell(rollupRow1, R.string.ride_history_rollup_distance, "ride_history_rollup_distance")
        rollupTimeView = addRollupMetricCell(rollupRow1, R.string.ride_history_rollup_time, "ride_history_rollup_time")
        rollupLongestView = addRollupMetricCell(rollupRow2, R.string.ride_history_rollup_longest, "ride_history_rollup_longest")
        rollupPeakSpeedView = addRollupMetricCell(rollupRow2, R.string.ride_history_rollup_peak_speed, "ride_history_rollup_peak_speed")
        rollupAvgSpeedView = addRollupMetricCell(rollupRow2, R.string.ride_history_rollup_avg_speed, "ride_history_rollup_avg_speed")
        rollupCard.addView(rollupRow1, LinearLayout.LayoutParams(-1, -2))
        rollupCard.addView(rollupRow2, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
        rollupSection.addView(rollupCard, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) })
        weeklyChartView.onWeekSelected = { bucket -> controller.toggleWeekFilter(bucket) }
        rollupSection.addView(weeklyChartView, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
        content.addView(rollupSection, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(4) })
        refreshPeriodButtons()

        content.addView(search, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
        filters.setPadding(ui.dp(4), 0, ui.dp(4), 0)
        filters.background = ui.rounded(14, ui.card, false).also { it.setStroke(ui.dp(1), ui.stroke) }
        filters.addView(dateFilter, LinearLayout.LayoutParams(0, ui.dp(44), 1f))
        filters.addView(ui.divider(), LinearLayout.LayoutParams(ui.dp(1), ui.dp(20)))
        filters.addView(vehicleFilter, LinearLayout.LayoutParams(0, ui.dp(44), 1f))
        filters.addView(ui.divider(), LinearLayout.LayoutParams(ui.dp(1), ui.dp(20)))
        filters.addView(clearFilters, LinearLayout.LayoutParams(ui.dp(44), ui.dp(44)))
        content.addView(filters, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) })
        prChipsView.onSelectRideId = { idKey -> controller.selectRideById(idKey) }
        content.addView(prChipsView, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
        content.addView(message, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(4) })
        content.addView(rows, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) })
        search.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                searchRunnable?.let(::removeCallbacks)
                val next = Runnable { controller.setSearch(s?.toString().orEmpty()) }
                searchRunnable = next
                postDelayed(next, 300)
            }
            override fun afterTextChanged(s: Editable?) = Unit
        })
        message.visibility = View.GONE
    }

    private fun addRollupMetricCell(row: LinearLayout, labelRes: Int, valueTag: String): TextView {
        val cell = ui.column()
        cell.addView(ui.text(context.getString(labelRes), 12f, false, ui.muted).apply {
            maxLines = 1
            setSingleLine(true)
            ellipsize = TextUtils.TruncateAt.END
        })
        val value = ui.text(context.getString(R.string.unavailable), 16f, true, ui.foreground).apply {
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
                InsetDrawable(ui.rounded(9, if (selected) ui.background else ui.card, false), 0, ui.dp(5), 0, ui.dp(5)),
                null,
            )
            button.setTextColor(if (selected) ui.foreground else ui.muted)
            button.setTypeface(null, if (selected) Typeface.BOLD else Typeface.NORMAL)
        }
    }

    private fun renderRollup(state: RideHistoryState) {
        val rollup = state.rollups[selectedPeriod] ?: MobileRideHistoryRollupDto(0u, 0uL, 0uL, null, null, null)
        val unavailable = context.getString(R.string.unavailable)
        rollupCountView.text = rollup.rideCount.toString()
        rollupDistanceView.text = if (rollup.rideCount == 0u) unavailable
        else RideMetricFormatting.distance(context, rollup.totalDistanceMm.toDouble() / 1_000.0)
        rollupTimeView.text = if (rollup.rideCount == 0u) unavailable
        else RideMetricFormatting.duration(rollup.totalDurationMs)
        rollupLongestView.text = rollup.longestRideMm?.let {
            RideMetricFormatting.distance(context, it.toDouble() / 1_000.0)
        } ?: unavailable
        rollupPeakSpeedView.text = rollup.peakSpeedMmPerS?.let {
            "${RideMetricFormatting.speed(abs(it.toLong()))} ${RideMetricFormatting.speedUnit(context)}"
        } ?: unavailable
        rollupAvgSpeedView.text = rollup.averageSpeedMmPerS?.let {
            "${RideMetricFormatting.speed(abs(it.toLong()))} ${RideMetricFormatting.speedUnit(context)}"
        } ?: unavailable

        val weeklySeries = state.weeklyBuckets.ifEmpty {
            mobileComputeWeeklyRideSeries(controller.currentWallClockMs(), state.rollupItems)
        }
        weeklyChartView.setSeries(weeklySeries, state.selectedWeek?.weekIndex)
    }

    private fun renderPersonalRecords(state: RideHistoryState) {
        if (state.selectedWeek == null && state.personalRecords != null) {
            prChipsView.update(state.personalRecords)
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
        prChipsView.updateFromCandidates(candidates, null)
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
        val showListControls = selected == null
        rollupSection.visibility = if (showListControls) View.VISIBLE else View.GONE
        search.visibility = if (showListControls) View.VISIBLE else View.GONE
        filters.visibility = if (showListControls) View.VISIBLE else View.GONE
        if (selected != null) {
            prChipsView.visibility = View.GONE
            renderDetail(selected, state)
        } else {
            renderRollup(state)
            renderPersonalRecords(state)
            renderList(state)
        }
    }

    /** Consume system Back only while a ride detail is open. */
    fun handleBack(): Boolean {
        if (controller.state.selected == null) return false
        activeDetailRideId = null
        mapView.clearDetailCursorMarker()
        mapView.setLayerMode(RideMapLayerMode.STANDARD)
        controller.closeDetail()
        return true
    }

    fun dispose() {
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
        rows.removeAllViews()
        if (state.loading) {
            message.text = context.getString(R.string.ride_map_loading_history)
            message.visibility = View.VISIBLE
        } else if (state.error != null) {
            message.text = state.error
            message.visibility = View.VISIBLE
        } else if (state.rides.isEmpty()) {
            message.text = context.getString(R.string.ride_map_empty_history)
            message.visibility = View.VISIBLE
        } else {
            message.visibility = View.GONE
        }
        if (state.rides.isNotEmpty()) {
            rows.addView(ui.text(context.getString(R.string.ride_map_recent), 20f, true),
                LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = ui.dp(10) })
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
                val formattedTotal = RideMetricFormatting.distance(context, totalDistMm.toDouble() / 1_000.0)
                val summaryRes = if (groupRides.size == 1) R.string.ride_history_month_summary_one else R.string.ride_history_month_summary_many
                val summaryText = context.getString(summaryRes, groupRides.size, formattedTotal)

                val headerRow = ui.row().apply {
                    tag = "ride_history_month_header_$monthKey"
                    setPadding(ui.dp(2), ui.dp(4), ui.dp(2), ui.dp(4))
                    contentDescription = "$monthTitle. $summaryText"
                }
                val titleView = ui.text(monthTitle, 15f, true, ui.foreground).apply {
                    isAccessibilityHeading = true
                }
                val totalsView = ui.text(summaryText, 13f, true, ui.muted).apply {
                    fontFeatureSettings = "tnum"
                    gravity = Gravity.END
                }
                if (resources.configuration.fontScale >= 1.3f) {
                    val stackedHeader = ui.column().apply {
                        tag = "ride_history_month_header_$monthKey"
                        contentDescription = "$monthTitle. $summaryText"
                        addView(titleView)
                        addView(totalsView.apply { gravity = Gravity.START }, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(2) })
                    }
                    rows.addView(stackedHeader, LinearLayout.LayoutParams(-1, -2).apply {
                        if (groupIndex > 0) topMargin = ui.dp(14)
                        bottomMargin = ui.dp(6)
                    })
                } else {
                    headerRow.addView(titleView, LinearLayout.LayoutParams(0, -2, 1f))
                    headerRow.addView(totalsView, LinearLayout.LayoutParams(-2, -2).apply { marginStart = ui.dp(12) })
                    rows.addView(headerRow, LinearLayout.LayoutParams(-1, -2).apply {
                        if (groupIndex > 0) topMargin = ui.dp(14)
                        bottomMargin = ui.dp(6)
                    })
                }
                groupIndex += 1

                groupRides.forEachIndexed { index, ride ->
                    val key = rideIdKey(ride.id)
                    val projectedThumb = state.projectedThumbnails[key].orEmpty()
                    val thumbPoints = state.contextThumbnailPoints[key].orEmpty()
                    val row = rideRow(ride, thumbPoints, projectedThumb)
                    row.setOnClickListener { controller.select(ride) }
                    rows.addView(row, LinearLayout.LayoutParams(-1, -2).apply {
                        if (index > 0) topMargin = ui.dp(8)
                    })
                }
            }
        }
        if (state.nextCursor != null) {
            val button = ui.action(context.getString(R.string.ride_map_load_more)) { controller.loadMore() }.apply {
                tag = "ride_map_load_more"
                isEnabled = !state.loadingMore
            }
            rows.addView(button, LinearLayout.LayoutParams(-1, ui.dp(48)).apply { topMargin = ui.dp(10) })
        }
        if (state.loadingMore) {
            message.text = context.getString(R.string.ride_map_loading_history)
            message.visibility = View.VISIBLE
        }
    }

    private fun rideRow(
        ride: MobileRideRecordDto,
        thumbnailPoints: List<MobileRouteThumbnailInputPointDto> = emptyList(),
        projectedThumbnailPoints: List<MobileRouteThumbnailPointDto> = emptyList(),
    ): LinearLayout {
        val card = ui.column().apply {
            tag = "ride_history_${ride.id.bytes.contentHashCode()}"
            setPadding(ui.dp(14), ui.dp(12), ui.dp(14), ui.dp(12))
            background = ui.rounded(14)
            isClickable = true
            isFocusable = true
            minimumHeight = ui.dp(76)
            contentDescription = "${recordedAt(ride.createdAtMilliseconds)}. ${vehicleLabel(ride)}. " +
                "${distance(ride)}. ${elapsed(ride)}. ${moving(ride)}"
        }
        val identity = ui.column().apply {
            addView(ui.text(recordedAt(ride.createdAtMilliseconds), 17f, true))
            addView(ui.text(vehicleLabel(ride), 14f, false, ui.muted),
                LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
        }
        val measurements = ui.column().apply {
            addView(ui.text(distance(ride), 14f, true))
            addView(ui.text(context.getString(R.string.ride_map_elapsed_time, elapsed(ride)), 12f, color = ui.muted),
                LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
            addView(ui.text(context.getString(R.string.ride_map_moving_time, moving(ride)), 12f, color = ui.muted),
                LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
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

        if (resources.configuration.fontScale >= 1.3f || resources.configuration.screenWidthDp < 340) {
            if (thumbnailView != null) {
                val topStrip = ui.row()
                topStrip.addView(thumbnailView, LinearLayout.LayoutParams(ui.dp(56), ui.dp(44)).apply { marginEnd = ui.dp(10) })
                topStrip.addView(identity, LinearLayout.LayoutParams(0, -2, 1f))
                card.addView(topStrip)
            } else {
                card.addView(identity)
            }
            card.addView(measurements, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
        } else {
            card.orientation = LinearLayout.HORIZONTAL
            card.gravity = Gravity.CENTER_VERTICAL
            if (thumbnailView != null) {
                card.addView(thumbnailView, LinearLayout.LayoutParams(ui.dp(56), ui.dp(44)).apply { marginEnd = ui.dp(10) })
            }
            card.addView(identity, LinearLayout.LayoutParams(0, -2, 1f))
            for (index in 0 until measurements.childCount) (measurements.getChildAt(index) as TextView).gravity = Gravity.END
            card.addView(measurements, LinearLayout.LayoutParams(-2, -2).apply { marginStart = ui.dp(10) })
        }
        card.addView(android.widget.ImageView(context).apply {
            setImageDrawable(CutoutIcon(CutoutSymbol.CHEVRON, ui.muted))
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }, LinearLayout.LayoutParams(ui.dp(16), ui.dp(20)).apply { marginStart = ui.dp(10) })
        return card
    }

    private fun renderDetail(ride: MobileRideRecordDto, state: RideHistoryState) {
        val preservedCursorElapsedMs = if (activeDetailRideId?.contentEquals(ride.id.bytes) == true) {
            activeTimelineView?.currentCursor()?.cursorElapsedMs
        } else {
            null
        }
        activeDetailRideId = ride.id.bytes.copyOf()
        rows.removeAllViews()
        activeTimelineView = null
        listeningEventRows.clear()
        highlightedListeningIndex = null
        val routeMatchesRide = historyRouteMatchesRide(state.routeRideId?.bytes, ride.id.bytes)
        val route = state.route.takeIf { routeMatchesRide }
        val detailTimeline = state.detailTimeline.takeIf { routeMatchesRide }
        val detailAggregates = state.detailAggregates.takeIf { routeMatchesRide }
            ?: detailTimeline?.let { mobileComputeRideDetailAggregates(buildAggregateSamplesFromTimeline(it)) }
        val back = ui.action(context.getString(R.string.ride_map_back_to_history)) {
            activeDetailRideId = null
            mapView.clearDetailCursorMarker()
            mapView.setLayerMode(RideMapLayerMode.STANDARD)
            controller.closeDetail()
        }
        rows.addView(back, LinearLayout.LayoutParams(-1, ui.dp(48)))
        rows.addView(ui.text(context.getString(R.string.ride_map_detail), 22f, true),
            LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(14) })
        rows.addView(ui.text(recordedAt(ride.createdAtMilliseconds), 15f, false, ui.muted),
            LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(6) })
        rows.addView(ui.text(vehicleLabel(ride), 16f, true),
            LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) })
        rows.addView(ui.text("${distance(ride)} · ${context.getString(R.string.ride_map_elapsed_time, elapsed(ride))} · " +
            context.getString(R.string.ride_map_moving_time, moving(ride)), 14f, false, ui.muted),
            LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) })
        rows.addView(ui.text("${context.getString(R.string.ride_map_average_speed)} · ${averageSpeed(ride)}", 14f, false, ui.muted),
            LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) })

        val layerSwitcher = RideMapLayerSwitcherView(context).apply {
            setSelectedMode(state.mapLayerMode)
            onModeSelected = { selectedLayer ->
                mapView.setLayerMode(selectedLayer)
                controller.setMapLayerMode(selectedLayer)
            }
        }
        mapView.setLayerMode(state.mapLayerMode)
        rows.addView(layerSwitcher, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(12) })

        val hasSpeedColoredRoute = route?.routePresence == MobileRideMapRoutePresenceDto.VISIBLE &&
            (route.points.any { it.speedIntensity != MobileRideSpeedIntensityTierDto.UNKNOWN } ||
                detailTimeline?.points?.isNotEmpty() == true)
        if (hasSpeedColoredRoute) {
            rows.addView(RideIntensityLegendView(context), LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
        }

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
                rows.addView(view, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(12) })
            }
        } else {
            mapView.clearDetailCursorMarker()
            null
        }

        if (detailAggregates != null) {
            val aggregatesView = RideDetailAggregatesView(context).apply {
                setAggregates(detailAggregates)
            }
            rows.addView(aggregatesView, LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(12) })
        }

        route?.let { route ->
            val routeText = when (route.routePresence) {
                MobileRideMapRoutePresenceDto.VISIBLE -> context.getString(R.string.ride_map_recorded_points_detail,
                    ride.summary.pointCount.toInt())
                MobileRideMapRoutePresenceDto.EMPTY_VIEWPORT -> context.getString(R.string.ride_map_no_route)
                MobileRideMapRoutePresenceDto.EMPTY_RIDE -> context.getString(R.string.ride_map_no_route)
            }
            rows.addView(ui.text(routeText, 14f, false, ui.muted),
                LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
            if (route.routePresence == MobileRideMapRoutePresenceDto.VISIBLE) {
                rows.addView(ui.text(context.getString(R.string.ride_map_projected_points, route.points.size), 13f, false, ui.muted), spaced())
                if (route.sourcePointCount > route.points.size.toULong()) {
                    rows.addView(ui.text(context.getString(R.string.ride_map_points_truncated), 13f, false, ui.muted), spaced())
                    rows.addView(ui.action(context.getString(R.string.ride_map_route_preview)) {
                        explicitRouteFitRequested = true
                        controller.select(ride)
                    }, LinearLayout.LayoutParams(-1, ui.dp(48)).apply { topMargin = ui.dp(6) })
                }
                rows.addView(ui.text(context.getString(R.string.ride_map_segments_detail, route.sourceSegmentCount.toInt()), 13f, false, ui.muted), spaced())
                if (route.candidateSegmentCount > route.displayedSegmentCount) {
                    rows.addView(ui.text(context.getString(R.string.ride_map_segments_omitted), 13f, false, ui.muted), spaced())
                }
                route.segments.forEachIndexed { index, segment ->
                    rows.addView(ui.text(context.getString(R.string.ride_map_segment_points,
                        index + 1, segment.visiblePointCount.toInt()) + " · " + segmentReason(segment.startReason),
                        13f, false, ui.muted), spaced())
                }
                if (route.backgroundGapCount > 0uL) rows.addView(ui.text(
                    context.getString(R.string.ride_map_background_gaps, route.backgroundGapCount.toInt()),
                    13f, false, ui.muted), spaced())
            }
            val shouldFit = shouldFitHistoryRoute(fittedRouteRideIdentity, ride.id.bytes, explicitRouteFitRequested)
            val speedSegments = buildSpeedColoredRouteSegments(route, detailTimeline)
            if (speedSegments.isNotEmpty()) {
                mapView.showSpeedColoredRoute(route, speedSegments, fitCamera = shouldFit)
            } else {
                mapView.showRoute(route, fitCamera = shouldFit)
            }
            if (shouldFit) fittedRouteRideIdentity = ride.id.bytes.copyOf()
            explicitRouteFitRequested = false
        } ?: mapView.clearRoute()
        val detailListeningEvents = renderMusic(ride, state)
        if (timelineView != null && detailTimeline != null) {
            timelineView.setTimeline(detailTimeline, detailListeningEvents, initialElapsedMs = preservedCursorElapsedMs)
        }
        state.error?.let { error ->
            rows.addView(ui.text(error, 14f, false, ui.red),
                LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
            if (!state.loading) {
                rows.addView(ui.action(context.getString(R.string.ride_map_retry_detail)) {
                    explicitRouteFitRequested = true
                    controller.select(ride)
                }, LinearLayout.LayoutParams(-1, ui.dp(48)).apply { topMargin = ui.dp(8) })
            }
        }
        exportError?.let {
            rows.addView(ui.text(it, 14f, false, ui.red),
                LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(10) })
        }
        if (state.loading) rows.addView(ui.text(context.getString(R.string.ride_map_loading), 14f, false, ui.muted),
            LinearLayout.LayoutParams(-1, -2).apply { topMargin = ui.dp(8) })
        rows.addView(ui.action(context.getString(R.string.ride_map_export_json)) { export(ride) },
            LinearLayout.LayoutParams(-1, ui.dp(48)).apply { topMargin = ui.dp(12) })
        rows.addView(ui.action(context.getString(R.string.ride_map_share)) { shareSummary(ride) },
            LinearLayout.LayoutParams(-1, ui.dp(48)).apply { topMargin = ui.dp(8) })
    }

    private fun shareSummary(ride: MobileRideRecordDto) {
        val summary = context.getString(R.string.ride_map_detail) + "\n" + distance(ride) + " · " +
            context.getString(R.string.ride_map_elapsed_time, elapsed(ride)) + " · " +
            context.getString(R.string.ride_map_moving_time, moving(ride))
        context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_TEXT, summary)
        }, context.getString(R.string.ride_map_share)))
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
        rows.addView(ui.text(context.getString(R.string.ride_map_music_timeline), 18f, true), spaced())
        when {
            state.musicError != null || history?.status == MobileMusicHistoryStatusDto.UNAVAILABLE ->
                rows.addView(ui.text(context.getString(R.string.ride_map_music_unavailable), 14f, false, ui.muted), spaced())
            events.isEmpty() -> rows.addView(ui.text(context.getString(musicStateString(retainedState)), 14f, false, ui.muted), spaced())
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
                    event.itemIdentifier?.let(::spotifyContentUrl) else null
                val eventRow = ui.row().apply {
                    tag = "ride_map_music_event_$index"
                    isClickable = true
                    isFocusable = true
                    minimumHeight = ui.dp(44)
                    setPadding(ui.dp(10), ui.dp(8), ui.dp(10), ui.dp(8))
                    background = ui.rounded(12, ui.card, outlined = true)
                    setOnClickListener {
                        activeTimelineView?.seekToElapsedMs(detailEvents[index].elapsedMs)
                    }
                }
                eventRow.addView(label, LinearLayout.LayoutParams(0, -2, 1f))
                if (contentLink != null) {
                    eventRow.addView(ui.action(context.getString(R.string.ride_map_open_spotify), false) {
                        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(contentLink)))
                    }.apply {
                        textSize = 13f
                        setPadding(ui.dp(8), ui.dp(8), ui.dp(8), ui.dp(8))
                        minimumHeight = ui.dp(44)
                    }, LinearLayout.LayoutParams(-2, ui.dp(44)).apply { marginStart = ui.dp(8) })
                }
                listeningEventRows += eventRow
                rows.addView(eventRow, spaced())
            }
        }
        musicForgetError?.let { rows.addView(ui.text(context.getString(R.string.ride_map_music_forget_failed), 14f, false, ui.red), spaced()) }
        if (canForget) rows.addView(ui.action(context.getString(R.string.ride_map_music_forget)) {
            AlertDialog.Builder(context).setMessage(R.string.ride_map_music_forget_confirm)
                .setNegativeButton(R.string.charging_cancel, null)
                .setPositiveButton(R.string.ride_map_music_forget) { _, _ ->
                    musicForgetError = null
                    controller.forgetMusicHistory(ride) { result ->
                        result.onFailure { musicForgetError = it.message }
                        render()
                    }
                }.show()
        }, LinearLayout.LayoutParams(-1, ui.dp(48)).apply { topMargin = ui.dp(8) })
        return detailEvents
    }

    private fun highlightListeningEvent(activeIndex: Int?) {
        highlightedListeningIndex = activeIndex
        listeningEventRows.forEachIndexed { index, row ->
            val selected = activeIndex == index
            row.isSelected = selected
            row.background = if (selected) {
                ui.rounded(12, ui.background, outlined = false).apply {
                    setStroke(ui.dp(2).coerceAtLeast(1), ui.brand)
                }
            } else {
                ui.rounded(12, ui.card, outlined = true)
            }
            row.findViewWithTag<TextView>("ride_map_music_event_label_$index")?.apply {
                setTypeface(null, if (selected) Typeface.BOLD else Typeface.NORMAL)
                setTextColor(if (selected) ui.foreground else ui.muted)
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

    private fun segmentReason(value: MobileRideSegmentStartReasonDto): String = context.getString(when (value) {
        MobileRideSegmentStartReasonDto.INITIAL -> R.string.ride_map_segment_reason_initial
        MobileRideSegmentStartReasonDto.RESUME -> R.string.ride_map_segment_reason_resume
        MobileRideSegmentStartReasonDto.BACKGROUND_GAP -> R.string.ride_map_segment_reason_gap
        MobileRideSegmentStartReasonDto.IMPORT_BOUNDARY -> R.string.ride_map_segment_reason_import
        MobileRideSegmentStartReasonDto.STATIONARY -> R.string.ride_map_segment_reason_stationary
    })

    private fun averageSpeed(ride: MobileRideRecordDto): String {
        val millimetres = ride.summary.averageSpeedMillimetresPerSecond ?: return "--"
        if (millimetres > Long.MAX_VALUE.toULong()) return "--"
        return "${RideMetricFormatting.speed(millimetres.toLong())} ${RideMetricFormatting.speedUnit(context)}"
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
        RideMetricFormatting.distance(context, ride.summary.distanceMillimetres.toDouble() / 1000.0)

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
