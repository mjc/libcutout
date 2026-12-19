package lol.cutout

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.widget.EditText
import android.widget.Button
import android.widget.GridLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import uniffi.cutout_mobile_ffi.BatteryCurrent
import uniffi.cutout_mobile_ffi.MobileBmsAlertLevelDto
import uniffi.cutout_mobile_ffi.MobileBmsGroupSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBmsSnapshotDto
import uniffi.cutout_mobile_ffi.MobileBmsTopologyConfidenceDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileReadbackAvailabilityDto
import uniffi.cutout_mobile_ffi.MobileRiderDashboardMetricDescriptorDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.displayedPackCurrents
import uniffi.cutout_mobile_ffi.mobileRiderDashboardProjection
import uniffi.cutout_mobile_ffi.rideTemperatureDisplay
import uniffi.cutout_mobile_ffi.rideVoltageDisplay
import java.util.Locale

/** Rust-projected pack/BMS readings with Horizon overview, cell map, and group-detail flow. */
class PackPanel(
    context: Context,
    private val onReturnToRide: () -> Unit = {},
) : ScrollView(context) {
    private val ui = CutoutUi(context)
    private val page = ui.column()
    private val body = ui.column()
    private var headerView: HorizonScreenHeaderView? = null
    private var lastTopInset = 0
    private val bindings = mutableListOf<() -> Unit>()
    private val groupListBindings = mutableListOf<() -> Unit>()
    private var groupListHolder: LinearLayout? = null
    private var latest = BlePresentation()
    private var selectedGroup: UShort? = null
    private var showCells = false
    private var readingQuery = ""
    private var savedOverviewScrollY = 0
    private var savedCellsScrollY = 0
    private var pendingRestoreScrollY: Int? = null
    private var renderedStructure: List<Any?>? = null
    private val verified get() = latest.session?.connection?.readiness == MobileConnectionReadinessDto.VERIFIED
    private val bms get() = latest.bms.takeIf { verified }
    private val telemetry get() = latest.telemetry.takeIf { verified }
    private val allGroups get() = bms?.groups.orEmpty()

    private sealed interface CellSlot {
        val index: UShort
        val packNumber: UByte?
        val label: String?
        val group: MobileBmsGroupSnapshotDto?

        data class Reported(override val group: MobileBmsGroupSnapshotDto) : CellSlot {
            override val index: UShort get() = group.index
            override val packNumber: UByte? get() = group.packNumber
            override val label: String? get() = group.label
        }

        data class Missing(override val index: UShort) : CellSlot {
            override val packNumber: UByte? get() = null
            override val label: String? get() = null
            override val group: MobileBmsGroupSnapshotDto? get() = null
        }
    }

    init {
        setBackgroundColor(HorizonChromeColors.CANVAS)
        page.setPadding(0, 0, 0, ui.dp(32))
        body.setPadding(ui.dp(16), 0, ui.dp(16), 0)
        addView(page)
        rebuild()
    }

    /** Extends the header backdrop into the status-bar inset across rebuilds. */
    fun setTopInset(px: Int) {
        val safePx = px.coerceAtLeast(0)
        if (lastTopInset == safePx) return
        lastTopInset = safePx
        headerView?.setTopInset(safePx)
    }

    fun render(value: BlePresentation) {
        latest = value
        if (renderedStructure != structure()) {
            rebuild()
        } else {
            bindings.forEach { it() }
            groupListBindings.forEach { it() }
        }
        val restoreY = pendingRestoreScrollY
        if (restoreY != null && bms != null) {
            pendingRestoreScrollY = null
            post { scrollTo(0, restoreY) }
        }
    }

    /** Persist local view state only; Rust remains the owner of pack/BMS telemetry. */
    fun saveUiState(): Bundle = Bundle().apply {
        putInt(STATE_VERSION_KEY, STATE_VERSION)
        putBoolean(STATE_SHOW_CELLS_KEY, showCells)
        selectedGroup?.let { putInt(STATE_SELECTED_GROUP_KEY, it.toInt()) }
        putString(STATE_READING_QUERY_KEY, readingQuery)
        putInt(STATE_SCROLL_Y_KEY, scrollY)
        putInt(STATE_SAVED_OVERVIEW_SCROLL_Y_KEY, savedOverviewScrollY)
        putInt(STATE_SAVED_CELLS_SCROLL_Y_KEY, savedCellsScrollY)
    }

    /** Restore local view navigation, filter query, and scroll position. */
    fun restoreUiState(saved: Bundle?) {
        if (saved == null || saved.getInt(STATE_VERSION_KEY, 0) != STATE_VERSION) return
        showCells = saved.getBoolean(STATE_SHOW_CELLS_KEY, false)
        selectedGroup = if (saved.containsKey(STATE_SELECTED_GROUP_KEY)) {
            saved.getInt(STATE_SELECTED_GROUP_KEY).takeIf { it in 0..UShort.MAX_VALUE.toInt() }?.toUShort()
        } else {
            null
        }
        readingQuery = saved.getString(STATE_READING_QUERY_KEY).orEmpty()
        savedOverviewScrollY = saved.getInt(STATE_SAVED_OVERVIEW_SCROLL_Y_KEY, 0).coerceAtLeast(0)
        savedCellsScrollY = saved.getInt(STATE_SAVED_CELLS_SCROLL_Y_KEY, 0).coerceAtLeast(0)
        val targetScrollY = saved.getInt(STATE_SCROLL_Y_KEY, 0).coerceAtLeast(0)
        rebuild()
        if (bms != null) {
            pendingRestoreScrollY = null
            post { scrollTo(0, targetScrollY) }
        } else {
            pendingRestoreScrollY = targetScrollY
        }
    }

    fun handleBack(): Boolean {
        if (selectedGroup != null) {
            selectedGroup = null
            rebuild()
            restoreListScroll()
            return true
        }
        if (showCells) {
            showCells = false
            rebuild()
            restoreListScroll()
            return true
        }
        return false
    }

    /** Rebuild only when the rendered BMS tree changes shape, not for each new reading. */
    private fun structure(): List<Any?> {
        val snapshot = bms
        val groups = snapshot?.groups.orEmpty()
        val selected = selectedGroup?.let(::group)
        val inCellMap = showCells && selectedGroup == null
        return listOf(
            verified,
            snapshot?.availability,
            snapshot?.topology?.confidence,
            snapshot?.topology?.seriesGroupCount,
            snapshot?.topology?.parallelCount,
            snapshot?.groups?.isEmpty(),
            snapshot?.let(::isUnknownTopology),
            if (inCellMap) null else snapshot?.lowestGroupIndex,
            if (inCellMap) null else snapshot?.highestGroupIndex,
            if (inCellMap) null else snapshot?.cellDelta != null,
            if (inCellMap) null else snapshot?.energyPercent != null || controllerBatteryPercent() != null,
            if (inCellMap) null else snapshot?.voltage != null || telemetry?.voltage != null,
            if (inCellMap) null else snapshot?.let {
                displayedPackCurrents(it.bmsPackCurrent0?.value, it.bmsPackCurrent1?.value, it.current?.value)
                    .map { reading -> reading.packIndex }
            },
            if (inCellMap) null else snapshot?.balancingSummary != null,
            if (inCellMap) null else snapshot?.faultSummary != null,
            if (inCellMap) {
                groups.map { g -> listOf(g.index, g.packNumber, g.label) }
            } else {
                groups.map { g ->
                    listOf(
                        g.index, g.packNumber, g.label, g.voltage != null, g.alertLevel,
                        g.temperature != null, g.resistance != null, g.detail != null,
                        g.recentVoltages.size, g.latestVoltage != null, g.isBalancing != null,
                    )
                }
            },
            if (inCellMap) null else snapshot?.temperatures?.size,
            if (inCellMap) null else snapshot?.highestTemperature != null,
            if (inCellMap) null else snapshot?.faults?.map { it.label to it.alertLevel },
            selectedGroup,
            selected != null,
            selected?.let { g ->
                listOf(
                    g.voltage != null, g.alertLevel, g.isBalancing != null, g.detail != null,
                    g.temperature != null, g.resistance != null, g.recentVoltages.size,
                    g.latestVoltage != null && g.voltage?.value != g.latestVoltage,
                )
            },
            showCells,
        )
    }

    private fun isUnknownTopology(snapshot: MobileBmsSnapshotDto): Boolean =
        snapshot.topology.confidence == MobileBmsTopologyConfidenceDto.UNVERIFIED &&
            snapshot.topology.seriesGroupCount == null

    private fun group(index: UShort): MobileBmsGroupSnapshotDto? =
        allGroups.firstOrNull { it.index == index }

    private fun cellSlots(snapshot: MobileBmsSnapshotDto): List<CellSlot> {
        val byIndex = snapshot.groups.associateBy { it.index }
        val seriesCount = snapshot.topology.seriesGroupCount?.toInt() ?: 0
        val useSeriesGrid = seriesCount > 0
        val base = if (useSeriesGrid) {
            val maxIndex = maxOf(seriesCount, snapshot.groups.maxOfOrNull { it.index.toInt() } ?: 0)
            (1..maxIndex).map { position ->
                val idx = position.toUShort()
                byIndex[idx]?.let(CellSlot::Reported) ?: CellSlot.Missing(idx)
            }
        } else {
            snapshot.groups.map(CellSlot::Reported)
        }
        if (readingQuery.isBlank()) return base
        return base.filter { slot ->
            slot.index.toString().contains(readingQuery) ||
                slot.label?.contains(readingQuery, ignoreCase = true) == true
        }
    }

    private fun rebuild() {
        renderedStructure = structure()
        bindings.clear()
        groupListBindings.clear()
        groupListHolder = null
        page.removeAllViews()
        body.removeAllViews()
        val currentBms = bms
        val packSubtitle = when {
            currentBms == null || isUnknownTopology(currentBms) -> context.getString(R.string.pack_controller_readings)
            else -> currentBms.topology.seriesGroupCount?.let { count -> "${count.toInt()} series groups" }
                ?: topologyLabel(currentBms)
        }
        val headerGroup = selectedGroup?.let(::group)
        val headerTitle = headerGroup?.let(::groupName) ?: selectedGroup?.let { context.getString(R.string.pack_group, it.toInt()) } ?: resolveString(context, "pack_horizon_title", "Battery pack")
        val headerSubtitle = if (selectedGroup != null) "${currentBms?.let(::topologyLabel) ?: packSubtitle} · ${context.getString(R.string.pack_cell_map)}" else packSubtitle
        val header = HorizonScreenChrome.buildHeader(context, headerTitle, headerSubtitle, HorizonHeaderStyle.DETAIL, onBack = if (selectedGroup != null) ({ handleBack() }) else null).apply {
            if (selectedGroup != null) tag = "pack.detail.back"
            setTopInset(lastTopInset)
        }
        headerView = header
        page.addView(header, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        page.addView(body, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        body.addView(ui.space(8))
        val snapshot = bms
        val activeGroup = selectedGroup
        if (activeGroup != null && snapshot != null && verified) {
            renderDetail(snapshot, activeGroup)
            return
        }
        renderMain(snapshot)
    }

    private fun renderControllerMeasurements() {
        val card = card()
        card.addView(ui.text(context.getString(R.string.pack_controller_readings), 17f, true))
        card.addView(ui.space(8))
        metric(card, context.getString(R.string.battery)) { controllerBatteryText() }
        metric(card, context.getString(R.string.voltage)) {
            telemetry?.voltage?.value?.value?.let { number(it.toDouble() / 1000, 2) + " V" }
        }
        metric(card, ui.label("bms.pack.current")) { telemetry?.batteryCurrent?.value?.let(::currentText) }
    }

    private fun controllerBatteryPercent(): Int? =
        telemetry?.let(::mobileRiderDashboardProjection)?.dashboardMetrics
            ?.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.BatteryLevel>()
            ?.firstOrNull()?.reading?.value?.value?.toInt()?.coerceIn(0, 100)

    private fun controllerBatteryText(): String? =
        telemetry?.let(::mobileRiderDashboardProjection)?.dashboardMetrics
            ?.filterIsInstance<MobileRiderDashboardMetricDescriptorDto.BatteryLevel>()
            ?.firstOrNull()?.reading
            ?.let { (if (it.source == MobileValueSourceDto.ESTIMATED) "≈" else "") + "${it.value.value} %" }

    private fun renderMain(snapshot: MobileBmsSnapshotDto?) {
        when {
            !verified -> {
                emptyState(
                    context.getString(R.string.pack_no_readback),
                    context.getString(R.string.pack_no_readback_detail),
                )
            }
            snapshot == null -> {
                renderRecoveryMeasurements(null)
                body.addView(ui.text(context.getString(R.string.pack_no_readback), 16f, true, HorizonChromeColors.PEACH))
                body.addView(ui.text(resolveString(context, "pack_waiting_for_data_title", "Waiting for pack data"), 14f, true, HorizonChromeColors.PEACH).apply {
                    setPadding(0, ui.dp(20), 0, ui.dp(8))
                })
                body.addView(HorizonScreenChrome.buildInfoBox(context, resolveString(
                    context, "pack_waiting_for_data_detail",
                    "Waiting for pack data. The controller is connected. Cell voltages haven't arrived yet.",
                ), "pack.no-readback.info"), LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
                addReturnToRideButton()
            }
            snapshot.availability == MobileReadbackAvailabilityDto.UNSUPPORTED -> {
                emptyState(
                    context.getString(R.string.pack_unsupported),
                    context.getString(R.string.pack_unsupported_detail),
                )
                addReturnToRideButton()
            }
            snapshot.availability == MobileReadbackAvailabilityDto.UNAVAILABLE && snapshot.groups.isEmpty() -> {
                renderMeasurements(snapshot)
                emptyState(
                    context.getString(R.string.pack_unavailable),
                    context.getString(R.string.pack_unavailable_detail),
                )
                addReturnToRideButton()
            }
            isUnknownTopology(snapshot) -> {
                renderRecoveryMeasurements(snapshot)
                val reported = snapshot.observedGroupCount.toInt()
                val detailText = if (reported > 0) {
                    resolveString(
                        context,
                        "pack_unknown_topology_reported_detail",
                        "%1\$d groups reported. The pack layout is unknown, so there's no cell map.",
                    ).let { pattern ->
                        if (pattern.contains("%1\$d")) String.format(pattern, reported)
                        else "$reported groups reported. The pack layout is unknown, so there's no cell map."
                    }
                } else {
                    context.getString(R.string.pack_unknown_topology_detail)
                }
                body.addView(ui.text(context.getString(R.string.pack_unknown_topology), 14f, true, HorizonChromeColors.PEACH).apply {
                    setPadding(0, ui.dp(20), 0, ui.dp(8))
                })
                body.addView(HorizonScreenChrome.buildInfoBox(context, detailText, "pack.unknown-topology.info"), LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
                addReturnToRideButton()
            }
            else -> {
                heading(topologyLabel(snapshot))
                val counts = ui.text("", 14f, color = ui.muted)
                bind { counts.text = context.getString(R.string.pack_observed_groups, bms?.observedGroupCount?.toInt() ?: 0) }
                body.addView(counts)
                body.addView(ui.space(12))
                body.addView(ui.row().apply {
                    addView(
                        ui.action(context.getString(R.string.pack_overview), !showCells) {
                            saveListScroll()
                            showCells = false
                            rebuild()
                            restoreListScroll()
                        },
                        LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(6) },
                    )
                    addView(
                        ui.action(context.getString(R.string.pack_cell_map), showCells) {
                            saveListScroll()
                            showCells = true
                            rebuild()
                            restoreListScroll()
                        },
                        LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                    )
                })
                body.addView(ui.space(10))
                if (showCells) renderCellMap(snapshot) else renderOverview(snapshot)
            }
        }
    }

    private fun renderOverview(snapshot: MobileBmsSnapshotDto) {
        if (snapshot.availability == MobileReadbackAvailabilityDto.UNAVAILABLE) {
            val status = card()
            status.addView(ui.text(context.getString(R.string.pack_unavailable), 17f, true, ui.orange))
            status.addView(ui.text(context.getString(R.string.pack_unavailable_detail), 14f, color = ui.muted))
        }
        renderHeroSummary(snapshot)

        val lowest = snapshot.lowestGroupIndex?.let(::group)
        val highest = snapshot.highestGroupIndex?.let(::group)
        if (lowest != null && highest != null && snapshot.cellDelta != null) {
            val card = card()
            card.addView(ui.text(
                resolveString(context, "pack_group_voltage_title", "Group voltage"),
                14f,
                true,
                HorizonChromeColors.PEACH,
            ))
            card.addView(ui.space(8))
            val chart = PackVoltageBarChart(context, emptyList()).apply {
                tag = "pack.voltage-chart"
                contentDescription = context.getString(R.string.pack_chart)
                layoutParams = LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(110))
            }
            bind {
                chart.updateValues(bms?.groups.orEmpty().mapNotNull { g ->
                    g.voltage?.value?.value?.let { g.index.toInt() to (it.toDouble() / 1000.0) }
                })
            }
            card.addView(chart)
            card.addView(ui.space(8))
            card.addView(groupExtremeRow(context.getString(R.string.pack_lowest), lowest.index, "pack.overview.lowest"))
            card.addView(HorizonScreenChrome.buildDivider(context))
            card.addView(groupExtremeRow(context.getString(R.string.pack_highest), highest.index, "pack.overview.highest"))
        }

        renderMeasurements(snapshot)

        snapshot.groups
            .filter { it.alertLevel == MobileBmsAlertLevelDto.WARNING || it.alertLevel == MobileBmsAlertLevelDto.CRITICAL }
            .forEach { g ->
                body.addView(ui.action(context.getString(R.string.pack_warning, groupName(g))) {
                    openGroupDetail(g.index)
                }.apply { setTextColor(if (g.alertLevel == MobileBmsAlertLevelDto.CRITICAL) ui.red else ui.orange) })
            }

        if (snapshot.groups.isNotEmpty() && snapshot.groups.size <= 24) {
            body.addView(ui.space(12))
            sectionTitle(context.getString(R.string.pack_cells))
            renderGroups(snapshot.groups)
        }

        if (snapshot.temperatures.isNotEmpty()) {
            body.addView(ui.space(10))
            sectionTitle(context.getString(R.string.pack_temperatures))
            val tempCard = card()
            snapshot.temperatures.indices.forEach { index ->
                metric(tempCard, context.getString(R.string.pack_sensor, index + 1)) {
                    bms?.temperatures?.getOrNull(index)?.let { "${rideTemperatureDisplay(it.value.value).text} °C" }
                }
            }
        } else if (snapshot.highestTemperature != null) {
            val c = card()
            metric(c, context.getString(R.string.temperature)) {
                bms?.highestTemperature?.let { "${rideTemperatureDisplay(it.value.value).text} °C" }
            }
        }
        if (snapshot.groups.isNotEmpty() || (snapshot.topology.seriesGroupCount?.toInt() ?: 0) > 0) {
            body.addView(ui.space(12))
            body.addView(
                primaryButton(resolveString(context, "pack_explore_cell_map", "Explore cell map"), "pack.explore-cell-map") {
                    saveListScroll()
                    showCells = true
                    rebuild()
                    post { scrollTo(0, 0) }
                },
                LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }
        snapshot.faults.forEach { fault ->
            body.addView(ui.text("⚠  ${fault.label}", 16f, true, alertColor(fault.alertLevel)))
        }
    }

    private fun renderHeroSummary(snapshot: MobileBmsSnapshotDto) {
        val hero = ui.column().apply { setPadding(0, 0, 0, 0) }
        val energyView = ui.text("", 38f, true, HorizonChromeColors.INK).apply { tag = "pack.overview.energy"; gravity = Gravity.START }
        val bar = SegmentedPackBarView(context).apply {
            tag = "pack.overview.segmented-bar"
            layoutParams = LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(24)).apply {
                topMargin = ui.dp(8)
                bottomMargin = ui.dp(14)
            }
        }
        bind {
            val currentBms = bms
            val pct = currentBms?.energyPercent?.value?.value?.toInt()?.coerceIn(0, 100) ?: controllerBatteryPercent()
            val prefix = if (currentBms?.energyPercent?.source == MobileValueSourceDto.ESTIMATED) "≈" else ""
            energyView.text = pct?.let { "$prefix$it%" } ?: "—"
            bar.updatePercent(pct ?: 0)
        }
        hero.addView(energyView)
        hero.addView(bar)

        val statsRow = ui.row()
        statsRow.addView(summaryColumn(context.getString(R.string.voltage), "pack.metric.${context.getString(R.string.voltage)}") {
            val mv = bms?.voltage?.value?.value ?: telemetry?.voltage?.value?.value
            mv?.let { number(it.toDouble() / 1000, 2) + " V" }
        }, LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        statsRow.addView(summaryColumn(resolveString(context, "pack_spread_label", "Spread"), "pack.overview.spread") {
            bms?.cellDelta?.value?.value?.let { "$it mV" }
        }, LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        statsRow.addView(summaryColumn(resolveString(context, "pack_temp_short", "Temp"), "pack.overview.temp") {
            val temp = bms?.highestTemperature ?: bms?.temperatures?.maxByOrNull { it.value.value }
            temp?.let { "${rideTemperatureDisplay(it.value.value).text}°C" }
        }, LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        hero.addView(statsRow, LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
        hero.addView(HorizonScreenChrome.buildDivider(context))
        body.addView(hero, LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun renderRecoveryMeasurements(snapshot: MobileBmsSnapshotDto?) {
        val row = ui.row().apply { gravity = Gravity.CENTER_VERTICAL }
        row.addView(summaryColumn(context.getString(R.string.battery), "pack.metric.battery") {
            snapshot?.energyPercent?.let { (if (it.source == MobileValueSourceDto.ESTIMATED) "≈" else "") + "${it.value.value}%" }
                ?: controllerBatteryText()
        }, LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        row.addView(summaryColumn(context.getString(R.string.voltage), "pack.metric.${context.getString(R.string.voltage)}") {
            (snapshot?.voltage?.value?.value ?: telemetry?.voltage?.value?.value)?.let { "${rideVoltageDisplay(it).text} V" }
        }, LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        body.addView(row)
        body.addView(HorizonScreenChrome.buildDivider(context))
    }

    private fun summaryColumn(label: String, valueTag: String, valueProvider: () -> String?): LinearLayout =
        ui.column().apply {
            addView(ui.text(label, 12f, color = ui.muted))
            addView(ui.space(2))
            val valueView = ui.text("—", 18f, true, if (label == context.getString(R.string.voltage) || label == context.getString(R.string.battery)) HorizonChromeColors.PEACH else HorizonChromeColors.INK).apply { tag = valueTag }
            bind { valueView.text = valueProvider() ?: "—" }
            addView(valueView)
        }

    private fun renderMeasurements(snapshot: MobileBmsSnapshotDto, includeControllerFallback: Boolean = false) {
        val currents = displayedPackCurrents(snapshot.bmsPackCurrent0?.value, snapshot.bmsPackCurrent1?.value, snapshot.current?.value)
        val hasBattery = snapshot.energyPercent != null || (includeControllerFallback && controllerBatteryPercent() != null)
        val hasVoltage = snapshot.voltage != null || (includeControllerFallback && telemetry?.voltage != null)
        if (!hasBattery && !hasVoltage && currents.isEmpty() && snapshot.balancingSummary == null && snapshot.faultSummary == null) return
        val card = card()
        if (hasBattery) {
            metric(card, context.getString(R.string.battery)) {
                bms?.energyPercent?.let { (if (it.source == MobileValueSourceDto.ESTIMATED) "≈" else "") + "${it.value.value} %" }
                    ?: if (includeControllerFallback) controllerBatteryText() else null
            }
        }
        if (hasVoltage) {
            val voltageLabel = context.getString(R.string.voltage)
            metric(card, voltageLabel) {
                (bms?.voltage?.value?.value ?: if (includeControllerFallback) telemetry?.voltage?.value?.value else null)
                    ?.let { number(it.toDouble() / 1000, 2) + " V" }
            }
        }
        currents.forEachIndexed { index, reading ->
            metric(card, packCurrentLabel(reading.packIndex)) {
                bms?.let { displayedPackCurrents(it.bmsPackCurrent0?.value, it.bmsPackCurrent1?.value, it.current?.value) }
                    ?.getOrNull(index)?.current?.let(::currentText)
            }
        }
        if (snapshot.balancingSummary != null) metric(card, context.getString(R.string.pack_balancing)) { bms?.balancingSummary }
        if (snapshot.faultSummary != null) metric(card, context.getString(R.string.pack_faults)) { bms?.faultSummary }
    }

    private fun renderCellMap(snapshot: MobileBmsSnapshotDto) {
        body.addView(ui.text(
            resolveString(context, "pack_cell_map_subtitle", "Tap a group to inspect its voltage."),
            14f,
            color = ui.muted,
        ))
        body.addView(ui.space(8))
        if (cellSlots(snapshot).size > 24 || readingQuery.isNotBlank()) {
            val search = EditText(context).apply {
                setSingleLine(true)
                hint = context.getString(R.string.pack_find_reading)
                setText(readingQuery)
                setTextColor(ui.foreground)
                setHintTextColor(ui.muted)
                background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INPUT_FILL, HorizonChromeColors.INPUT_BORDER, 12f, 1f)
                setPadding(ui.dp(12), ui.dp(10), ui.dp(12), ui.dp(10))
                contentDescription = context.getString(R.string.pack_find_reading)
                tag = "pack.search"
                addTextChangedListener(object : android.text.TextWatcher {
                    override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                    override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                        readingQuery = s?.toString().orEmpty()
                        renderGroupList()
                    }
                    override fun afterTextChanged(s: android.text.Editable?) = Unit
                })
            }
            body.addView(search)
            body.addView(ui.space(8))
        }
        val holder = ui.column().apply { tag = "pack.group-list-holder" }
        groupListHolder = holder
        body.addView(holder, LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
        renderGroupList()
        body.addView(ui.space(12))
        val footer = card()
        footer.addView(ui.text(
            resolveString(context, "pack_cell_map_legend", "Group number · Volts"),
            13f,
            color = ui.muted,
        ))
        detailMetric(footer, resolveString(context, "pack_spread_label", "Spread"), "pack.cell-map.spread") {
            bms?.cellDelta?.value?.value?.let { "$it mV" }
        }
    }

    private fun renderGroupList() {
        val holder = groupListHolder ?: return
        groupListBindings.clear()
        holder.removeAllViews()
        val snapshot = bms ?: return
        val container = ui.column().apply { tag = "pack.group-list" }
        val slots = cellSlots(snapshot)
        if (slots.isEmpty() && readingQuery.isNotBlank()) {
            container.addView(
                ui.text(
                    resolveString(context, "pack_search_empty", "No groups match \u201C%1\$s\u201D.").let { pattern ->
                        if (pattern.contains("%1\$s")) String.format(Locale.getDefault(), pattern, readingQuery)
                        else "No groups match \u201C$readingQuery\u201D."
                    },
                    14f,
                    color = ui.muted,
                ).apply {
                    tag = "pack.search.empty"
                    setPadding(0, ui.dp(8), 0, ui.dp(8))
                },
            )
        } else {
            val grouped = slots.groupBy { it.packNumber }
            val usePacks = grouped.keys.any { it != null } && grouped.values.sumOf { it.size } == slots.size
            if (usePacks) {
                grouped.entries.sortedBy { it.key?.toInt() ?: Int.MAX_VALUE }.forEach { (packNumber, packSlots) ->
                    if (packNumber != null) {
                        container.addView(ui.text(context.getString(R.string.pack_number, packNumber.toInt()), 15f, true, ui.muted))
                    }
                    slotGrid(container, packSlots, groupListBindings)
                }
            } else {
                slotGrid(container, slots, groupListBindings)
            }
        }
        holder.addView(container, LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun renderGroups(groups: List<MobileBmsGroupSnapshotDto>) =
        slotGrid(body, groups.map(CellSlot::Reported))

    private fun slotGrid(
        parent: LinearLayout,
        slots: List<CellSlot>,
        targetBindings: MutableList<() -> Unit> = bindings,
    ) {
        val grid = GridLayout(context).apply { columnCount = 5 }
        slots.forEach { slot ->
            val index = slot.index
            val button = LinearLayout(context).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER
                minimumHeight = ui.dp(43)
                setPadding(ui.dp(2), ui.dp(3), ui.dp(2), 0)
                isClickable = true
                isFocusable = true
                setOnClickListener { if (slot.group != null) openGroupDetail(index) }
                tag = if (slot is CellSlot.Missing) "pack.group.missing.$index" else "pack.group.$index"
                isEnabled = slot is CellSlot.Reported
                background = HorizonScreenChrome.clickableBackground(context, 0xFF1F1A2B.toInt(), 10f)
            }
            val indexView = ui.text(index.toString(), 13f, true, HorizonChromeColors.INK).apply {
                gravity = Gravity.CENTER
            }
            val voltageView = ui.text("—", 11f, color = HorizonChromeColors.MUTED_INK).apply {
                gravity = Gravity.CENTER
            }
            val statusView = View(context)
            val borderDrawable = android.graphics.drawable.GradientDrawable().apply {
                setColor(android.graphics.Color.TRANSPARENT)
                setStroke(ui.dp(1), 0xFF2F273B.toInt())
                cornerRadius = ui.dp(10).toFloat()
            }
            button.addView(indexView)
            button.addView(voltageView)
            button.addView(
                statusView,
                LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(3)).apply { topMargin = ui.dp(2) },
            )
            button.foreground = borderDrawable
            bindTo(targetBindings) {
                val currentSnapshot = bms
                val current = group(index)
                val mv = current?.voltage?.value?.value
                val isLowest = currentSnapshot?.lowestGroupIndex == index && mv != null
                val isHighest = currentSnapshot?.highestGroupIndex == index && mv != null
                indexView.text = index.toString()
                voltageView.text = current?.let(::groupVoltage)?.removeSuffix(" V") ?: "—"
                statusView.setBackgroundColor(when {
                    current?.alertLevel == MobileBmsAlertLevelDto.CRITICAL -> ui.red
                    current?.alertLevel == MobileBmsAlertLevelDto.WARNING || isLowest || isHighest -> HorizonChromeColors.PEACH
                    current == null || mv == null -> HorizonChromeColors.DIVIDER
                    else -> HorizonChromeColors.MINT
                })
                borderDrawable.setStroke(
                    ui.dp(1),
                    when (current?.alertLevel) {
                        MobileBmsAlertLevelDto.CRITICAL -> ui.red
                        MobileBmsAlertLevelDto.WARNING -> HorizonChromeColors.PEACH
                        else -> 0xFF2F273B.toInt()
                    },
                )
                val a11yMarker = when { isLowest -> ", lowest"; isHighest -> ", highest"; else -> "" }
                button.contentDescription = context.getString(
                    R.string.pack_group_accessibility,
                    current?.let(::groupName) ?: context.getString(R.string.pack_group, index.toInt()),
                    current?.let(::groupVoltage) ?: context.getString(R.string.unavailable),
                ) + a11yMarker
            }
            grid.addView(button, GridLayout.LayoutParams().apply {
                width = 0
                height = android.view.ViewGroup.LayoutParams.WRAP_CONTENT
                columnSpec = GridLayout.spec(GridLayout.UNDEFINED, 1f)
                setMargins(0, 0, ui.dp(4), ui.dp(4))
            })
        }
        parent.addView(grid, LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun renderDetail(snapshot: MobileBmsSnapshotDto, selectedIndex: UShort) {
        fun current() = group(selectedIndex)
        val selected = current()
        if (selected == null) {
            val missingCard = card().apply { tag = "pack.detail.unavailable" }
            missingCard.addView(ui.text(context.getString(R.string.pack_group, selectedIndex.toInt()), 20f, true))
            missingCard.addView(ui.space(4))
            missingCard.addView(ui.text("—", 32f, true, ui.muted).apply { tag = "pack.detail.voltage" })
            missingCard.addView(ui.space(8))
            missingCard.addView(ui.text(
                resolveString(
                    context,
                    "pack_detail_group_unavailable",
                    "Group %1\$d is no longer reported in the current pack readback.",
                ).let { pattern ->
                    if (pattern.contains("%1\$d")) String.format(pattern, selectedIndex.toInt())
                    else "Group ${selectedIndex.toInt()} is no longer reported in the current pack readback."
                },
                14f,
                color = ui.muted,
            ))
            addDetailNavigation(snapshot, selectedIndex)
            return
        }

        val card = card()
        val groupLabel = ui.text("", 20f, true).apply { gravity = Gravity.START; visibility = View.GONE }
        bind { groupLabel.text = current()?.let(::groupName).orEmpty() }
        card.addView(groupLabel)
        val subtitle = ui.text("${topologyLabel(snapshot)} · ${context.getString(R.string.pack_cell_map)}", 13f, color = ui.muted)
        card.addView(subtitle)
        card.addView(ui.space(6))
        val voltage = ui.text("", 36f, true).apply { tag = "pack.detail.voltage"; gravity = Gravity.START }
        bind { voltage.text = current()?.let(::groupVoltage) ?: "—" }
        card.addView(voltage)
        card.addView(ui.space(10))

        detailMetric(card, resolveString(context, "pack_detail_above_lowest", "Above lowest"), "pack.detail.above-lowest") {
            val curMv = current()?.voltage?.value?.value
            val lowMv = bms?.lowestGroupIndex?.let(::group)?.voltage?.value?.value
            if (curMv != null && lowMv != null) {
                val delta = curMv - lowMv
                if (delta > 0) "+$delta mV" else "$delta mV"
            } else null
        }
        detailMetric(card, resolveString(context, "pack_detail_pack_spread", "Pack spread"), "pack.detail.spread") {
            bms?.cellDelta?.value?.value?.let { "$it mV" }
        }

        val warning = ui.text(context.getString(R.string.pack_cell_warning), 15f, true)
        bind {
            val level = current()?.alertLevel
            warning.visibility = if (level == MobileBmsAlertLevelDto.WARNING || level == MobileBmsAlertLevelDto.CRITICAL) View.VISIBLE else View.GONE
            warning.setTextColor(level?.let(::alertColor) ?: ui.muted)
        }
        card.addView(warning)
        val balancing = ui.text(context.getString(R.string.pack_balancing), 15f, true, ui.cyan)
        bind { balancing.visibility = if (current()?.isBalancing == true) View.VISIBLE else View.GONE }
        card.addView(balancing)
        val detail = ui.text("", 14f, color = ui.muted)
        bind { detail.text = current()?.detail.orEmpty(); detail.visibility = if (detail.text.isBlank()) View.GONE else View.VISIBLE }
        card.addView(detail)

        if (selected.temperature != null) {
            metric(card, context.getString(R.string.temperature)) {
                current()?.temperature?.let { "${rideTemperatureDisplay(it.value.value).text} °C" }
            }
        }
        if (selected.resistance != null) {
            metric(card, context.getString(R.string.pack_resistance)) {
                current()?.resistance?.let { number(it.value.toDouble(), 2) + " mΩ" }
            }
        }
        val historySize = selected.recentVoltages.size
        val history = current()?.recentVoltages.orEmpty().map { it.value.toDouble() / 1000.0 }
        if (historySize > 1) {
            card.addView(ui.space(10))
            card.addView(ui.text(context.getString(R.string.pack_recent_history), 17f, true))
            val chart = GroupVoltageChart(context, history).apply {
                contentDescription = context.getString(R.string.pack_recent_history_accessibility, historySize)
                layoutParams = LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(120))
            }
            bind { chart.updateValues(current()?.recentVoltages.orEmpty().map { it.value.toDouble() / 1000.0 }) }
            card.addView(chart)
            metric(card, context.getString(R.string.pack_recent_range)) {
                val values = current()?.recentVoltages.orEmpty().map { it.value.toDouble() / 1000.0 }
                if (values.isEmpty()) null else "${number(values.min(), 3)}–${number(values.max(), 3)} V"
            }
            if (selected.latestVoltage != null && selected.voltage?.value != selected.latestVoltage) {
                metric(card, context.getString(R.string.pack_latest_raw)) {
                    current()?.latestVoltage?.takeIf { current()?.voltage?.value != it }?.let {
                        number(it.value.toDouble() / 1000, 3) + " V"
                    }
                }
            }
            card.addView(ui.text(context.getString(R.string.pack_stabilized_explanation), 13f, color = ui.muted))
        }
        addDetailNavigation(snapshot, selectedIndex)
    }

    private fun addDetailNavigation(snapshot: MobileBmsSnapshotDto, selectedIndex: UShort) {
        val ordered = snapshot.groups.sortedBy { it.index }
        val position = ordered.indexOfFirst { it.index == selectedIndex }
        val prevTarget = when {
            position > 0 -> ordered[position - 1]
            else -> ordered.lastOrNull { it.index < selectedIndex }
        }
        val nextTarget = when {
            position in 0 until ordered.lastIndex -> ordered[position + 1]
            else -> ordered.firstOrNull { it.index > selectedIndex }
        }
        if (prevTarget != null || nextTarget != null) {
            body.addView(ui.space(12))
            body.addView(ui.row().apply {
                if (prevTarget != null) {
                    addView(
                        HorizonScreenChrome.buildSecondaryButton(context, context.getString(R.string.pack_previous), "pack.detail.previous") {
                            selectedGroup = prevTarget.index
                            rebuild()
                        },
                        LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                            if (nextTarget != null) marginEnd = ui.dp(8)
                        },
                    )
                }
                if (nextTarget != null) {
                    addView(
                        HorizonScreenChrome.buildSecondaryButton(context, context.getString(R.string.pack_next), "pack.detail.next") {
                            selectedGroup = nextTarget.index
                            rebuild()
                        },
                        LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                    )
                }
            })
        }
        body.addView(ui.space(10))
        body.addView(
            primaryButton(resolveString(context, "pack_see_all_groups", "See all groups"), "pack.detail.see-all") {
                selectedGroup = null
                showCells = true
                rebuild()
                post { scrollTo(0, 0) }
            },
            LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT),
        )
    }

    private fun addReturnToRideButton() {
        body.addView(ui.space(16))
        body.addView(
            primaryButton(resolveString(context, "pack_return_to_ride", "Return to Ride"), "pack.return-to-ride", onReturnToRide),
            LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT),
        )
    }

    private fun openGroupDetail(index: UShort) {
        saveListScroll()
        selectedGroup = index
        rebuild()
        post { scrollTo(0, 0) }
    }

    private fun saveListScroll() {
        if (selectedGroup != null) return
        if (showCells) savedCellsScrollY = scrollY else savedOverviewScrollY = scrollY
    }

    private fun restoreListScroll() {
        val targetY = if (showCells) savedCellsScrollY else savedOverviewScrollY
        post { scrollTo(0, targetY) }
    }

    private fun groupExtremeRow(title: String, index: UShort, tagValue: String): View = ui.row().apply {
        tag = tagValue
        isClickable = true
        isFocusable = true
        minimumHeight = ui.dp(48)
        setPadding(0, ui.dp(8), 0, ui.dp(8))
        val nameView = ui.text("", 15f)
        val valueView = ui.text("", 15f, true, ui.brand).apply { gravity = Gravity.END }
        bind {
            val g = group(index)
            val label = g?.let(::groupName) ?: context.getString(R.string.pack_group, index.toInt())
            nameView.text = "$title · $label"
            valueView.text = g?.let(::groupVoltage) ?: "—"
        }
        addView(nameView, LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(valueView, LinearLayout.LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT))
        setOnClickListener { openGroupDetail(index) }
    }

    private fun emptyState(title: String, detail: String) {
        body.addView(ui.text(title, 14f, true, HorizonChromeColors.PEACH).apply { isAccessibilityHeading = true })
        body.addView(ui.space(8))
        body.addView(HorizonScreenChrome.buildInfoBox(context, detail), LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun primaryButton(label: String, tagValue: String, onClick: () -> Unit): Button {
        val styled = HorizonScreenChrome.buildPrimaryButton(context, label, tagValue, onClick = onClick)
        return Button(context).apply {
            text = styled.text
            tag = tagValue
            gravity = styled.gravity
            isAllCaps = false
            includeFontPadding = false
            elevation = 0f
            stateListAnimator = null
            setTextSize(android.util.TypedValue.COMPLEX_UNIT_PX, styled.textSize)
            typeface = styled.typeface
            setTextColor(styled.currentTextColor)
            minimumHeight = styled.minimumHeight
            setPadding(styled.paddingLeft, styled.paddingTop, styled.paddingRight, styled.paddingBottom)
            background = styled.background
            isClickable = true
            isFocusable = true
            setOnClickListener { onClick() }
        }
    }

    private fun heading(value: String) {
        val label = ui.text(value, 17f, true)
        bind { label.text = bms?.let { if (isUnknownTopology(it)) value else topologyLabel(it) } ?: value }
        body.addView(label)
        body.addView(ui.space(4))
    }

    private fun sectionTitle(value: String) {
        body.addView(ui.text(value, 18f, true))
    }

    private fun card() = ui.column().apply {
        setPadding(0, 0, 0, 0)
        setBackgroundColor(android.graphics.Color.TRANSPARENT)
        body.addView(this, LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = ui.dp(8) })
    }

    private fun metric(parent: LinearLayout, label: String, customTag: String? = null, value: () -> String?) {
        val row = ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ui.dp(48)
            setPadding(0, ui.dp(8), 0, ui.dp(8))
        }
        row.addView(ui.text(label, 15f, color = ui.muted), LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        val reading = ui.text("", 20f, true).apply {
            gravity = Gravity.END
            tag = customTag ?: "pack.metric.$label"
        }
        row.addView(reading)
        bind { reading.text = value() ?: "—" }
        parent.addView(row, LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
        parent.addView(HorizonScreenChrome.buildDivider(context))
    }

    private fun detailMetric(parent: LinearLayout, label: String, customTag: String, value: () -> String?) {
        val row = ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ui.dp(52)
            setPadding(0, ui.dp(11), 0, ui.dp(11))
        }
        row.addView(ui.text(label, 15f, color = ui.foreground), LinearLayout.LayoutParams(0, android.view.ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        val reading = ui.text("", 14f, true, HorizonChromeColors.PEACH).apply { gravity = Gravity.END; tag = customTag }
        bind { reading.text = value() ?: "—" }
        row.addView(reading)
        parent.addView(row, LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.WRAP_CONTENT))
        parent.addView(HorizonScreenChrome.buildDivider(context))
    }

    private fun bind(update: () -> Unit) = bindTo(bindings, update)

    private fun bindTo(target: MutableList<() -> Unit>, update: () -> Unit) {
        target += update
        update()
    }

    private fun groupName(g: MobileBmsGroupSnapshotDto) = g.label ?: context.getString(R.string.pack_group, g.index.toInt())

    private fun topologyLabel(snapshot: MobileBmsSnapshotDto): String = if (
        snapshot.topology.confidence == MobileBmsTopologyConfidenceDto.UNVERIFIED &&
        snapshot.topology.seriesGroupCount == null && snapshot.topology.parallelCount == null && snapshot.groups.isNotEmpty()
    ) context.getString(R.string.pack_unverified_topology, snapshot.observedGroupCount.toInt()) else snapshot.topology.layoutLabel

    private fun groupVoltage(g: MobileBmsGroupSnapshotDto) = g.voltage?.value?.value?.let { number(it.toDouble() / 1000, 3) + " V" }

    private fun alertColor(level: MobileBmsAlertLevelDto) = when (level) {
        MobileBmsAlertLevelDto.CRITICAL -> ui.red
        MobileBmsAlertLevelDto.WARNING -> ui.orange
        MobileBmsAlertLevelDto.NOMINAL -> ui.foreground
        MobileBmsAlertLevelDto.UNKNOWN -> ui.muted
    }

    private fun number(value: Double, places: Int) = String.format(Locale.getDefault(), "%.${places}f", value)

    private fun packCurrentLabel(packIndex: UByte?): String = when (packIndex?.toInt()) {
        1 -> context.getString(R.string.pack_current_1)
        2 -> context.getString(R.string.pack_current_2)
        else -> ui.label("bms.pack.current")
    }

    private fun currentText(value: BatteryCurrent): String = TelemetryValueFormatting.current(context, value)

    @Suppress("DiscouragedApi") // Resolves Wave 2 string keys until added to strings.xml.
    private fun resolveString(context: Context, name: String, fallback: String): String {
        val id = context.resources.getIdentifier(name, "string", context.packageName)
        return if (id != 0) context.getString(id) else fallback
    }

    private companion object {
        const val STATE_VERSION_KEY = "version"
        const val STATE_VERSION = 1
        const val STATE_SHOW_CELLS_KEY = "show_cells"
        const val STATE_SELECTED_GROUP_KEY = "selected_group"
        const val STATE_READING_QUERY_KEY = "reading_query"
        const val STATE_SCROLL_Y_KEY = "scroll_y"
        const val STATE_SAVED_OVERVIEW_SCROLL_Y_KEY = "saved_overview_scroll_y"
        const val STATE_SAVED_CELLS_SCROLL_Y_KEY = "saved_cells_scroll_y"
    }
}

/** Segmented battery level bar matching the Horizon Pack overview. */
private class SegmentedPackBarView(context: Context) : View(context) {
    private val filledPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = HorizonChromeColors.PEACH
        style = Paint.Style.FILL
    }
    private val trackPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = 0xFF3A3045.toInt()
        style = Paint.Style.FILL
    }
    private var percent: Int = 0

    fun updatePercent(next: Int) {
        val clamped = next.coerceIn(0, 100)
        if (percent == clamped) return
        percent = clamped
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        val segments = 32
        val gap = 2f * resources.displayMetrics.density
        val segWidth = ((w - gap * (segments - 1)) / segments).coerceAtLeast(2f)
        val corner = (segWidth / 2f).coerceAtMost(3f * resources.displayMetrics.density)
        val activeCount = ((percent / 100f) * segments).toInt()
        for (i in 0 until segments) {
            val left = i * (segWidth + gap)
            val paint = if (i < activeCount) filledPaint else trackPaint
            canvas.drawRoundRect(left, 0f, left + segWidth, h, corner, corner, paint)
        }
    }
}

/** Swift-equivalent cell overview bars with labeled voltage ticks and cached geometry. */
internal class PackVoltageBarChart(context: Context, private var groups: List<Pair<Int, Double>>) : View(context) {
    private val gridPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = HorizonChromeColors.DIVIDER
        strokeWidth = resources.displayMetrics.density
        style = Paint.Style.STROKE
    }
    private val barPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = HorizonChromeColors.MINT
        style = Paint.Style.FILL
    }
    private val axisPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = HorizonChromeColors.MUTED_INK
        val density = resources.displayMetrics.density
        textSize = (10f * density * resources.configuration.fontScale).coerceAtMost(13f * density)
        textAlign = Paint.Align.RIGHT
    }
    private val axisFontMetrics = Paint.FontMetrics()
    private var cachedWidth = -1
    private var cachedHeight = -1
    private var geometryDirty = true
    private var cachedGeometry: List<RectF> = emptyList()
    private var cachedMinIndex = -1
    private var cachedLowLabel = ""
    private var cachedHighLabel = ""

    fun updateValues(next: List<Pair<Int, Double>>) {
        if (groups == next) return
        groups = next
        geometryDirty = true
        invalidate()
    }

    /** Geometry is calculated from only the Rust-projected group observations. */
    internal fun barGeometry(width: Int, height: Int): List<RectF> {
        if (!geometryDirty && width == cachedWidth && height == cachedHeight) {
            return cachedGeometry
        }
        cachedWidth = width
        cachedHeight = height
        geometryDirty = false
        if (groups.isEmpty()) {
            cachedGeometry = emptyList()
            cachedMinIndex = -1
            cachedLowLabel = ""
            cachedHighLabel = ""
            return cachedGeometry
        }
        val density = resources.displayMetrics.density
        val left = 48f * density
        val right = width - 8f * density
        val top = 6f * density
        val bottom = height - 4f * density
        if (right <= left || bottom <= top) {
            cachedGeometry = emptyList()
            cachedMinIndex = -1
            cachedLowLabel = ""
            cachedHighLabel = ""
            return cachedGeometry
        }
        var minVal = Double.POSITIVE_INFINITY
        var maxVal = Double.NEGATIVE_INFINITY
        var minIdx = 0
        var firstIndex = Int.MAX_VALUE
        var lastIndex = Int.MIN_VALUE
        for (i in groups.indices) {
            val (idx, v) = groups[i]
            if (v < minVal) {
                minVal = v
                minIdx = i
            }
            if (v > maxVal) maxVal = v
            if (idx < firstIndex) firstIndex = idx
            if (idx > lastIndex) lastIndex = idx
        }
        val low = (minVal - 0.005).coerceAtLeast(0.0)
        val high = maxVal + 0.005
        val span = (high - low).coerceAtLeast(0.001)
        val slotCount = lastIndex - firstIndex + 1
        val slot = (right - left) / slotCount
        val barWidth = (slot * 0.58f).coerceAtMost(22f * density)
        val baseline = bottom
        cachedMinIndex = minIdx
        cachedLowLabel = String.format(Locale.getDefault(), "%.3f", low)
        cachedHighLabel = String.format(Locale.getDefault(), "%.3f", high)
        cachedGeometry = List(groups.size) { i ->
            val (idx, v) = groups[i]
            val center = left + slot * (idx - firstIndex + 0.5f)
            val valueY = bottom - ((v - low) / span * (bottom - top)).toFloat()
            RectF(center - barWidth / 2f, valueY, center + barWidth / 2f, baseline)
        }
        return cachedGeometry
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val geometry = barGeometry(width, height)
        if (geometry.isEmpty()) return
        val density = resources.displayMetrics.density
        val left = 48f * density
        val right = width - 8f * density
        val top = 6f * density
        val bottom = height - 4f * density
        val labelX = left - 6f * density
        axisPaint.getFontMetrics(axisFontMetrics)
        canvas.drawText(cachedHighLabel, labelX, top - axisFontMetrics.ascent, axisPaint)
        canvas.drawText(cachedLowLabel, labelX, bottom - axisFontMetrics.descent, axisPaint)
        canvas.drawLine(left, top, right, top, gridPaint)
        canvas.drawLine(left, bottom, right, bottom, gridPaint)
        val radius = 2f * density
        for (index in geometry.indices) {
            barPaint.color = if (index == cachedMinIndex) HorizonChromeColors.PEACH else HorizonChromeColors.MINT
            canvas.drawRoundRect(geometry[index], radius, radius, barPaint)
        }
    }
}

/** Detail history remains a line chart, matching Swift's per-reading trend. */
private class GroupVoltageChart(context: Context, private var values: List<Double>) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = android.graphics.Color.rgb(10, 132, 255)
        strokeWidth = resources.displayMetrics.density * 2f
        style = Paint.Style.STROKE
    }
    private val path = android.graphics.Path()

    fun updateValues(next: List<Double>) {
        values = next
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (values.size < 2) return
        val min = values.min()
        val max = values.max()
        val range = (max - min).takeIf { it > 0.000001 } ?: 0.01
        val left = paddingLeft + 4f
        val right = width - paddingRight - 4f
        val top = paddingTop + 12f
        val bottom = height - paddingBottom - 12f
        path.reset()
        values.forEachIndexed { index, value ->
            val x = left + (right - left) * index / (values.lastIndex)
            val y = bottom - (value - min) / range * (bottom - top)
            if (index == 0) path.moveTo(x, y.toFloat()) else path.lineTo(x, y.toFloat())
        }
        canvas.drawPath(path, paint)
    }
}
