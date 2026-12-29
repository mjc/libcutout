package lol.cutout.local

import android.content.Context
import android.content.res.Configuration
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import lol.cutout.HorizonAlertLevel
import lol.cutout.HorizonBatteryBarView
import lol.cutout.HorizonInstrumentPanelView
import lol.cutout.HorizonInstrumentState
import lol.cutout.HorizonMetricsPanelView
import lol.cutout.HorizonTokens
import lol.cutout.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowFreshnessDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowStateDto
import uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto
import uniffi.cutout_mobile_ffi.MobileRideSessionPeaksDto
import kotlin.math.roundToInt

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w390dp-h844dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalRideHorizonInstrumentPanelTest {

    @Test
    fun driveSingleRowUsesThreeAlignedColumnsWithInlineUnitsAndConfinedBounds() {
        val context = RuntimeEnvironment.getApplication()
        val widthPx = dp(context, 342)
        val panel = createPanel(
            context = context,
            showsPowerFlow = true,
            showsHeadroom = false,
            classificationPending = false,
            showsEfficiencyAndRange = true,
            availableWidthPx = widthPx,
        )
        panel.bind(
            baseState(
                showsPowerFlow = true,
                balanceSummary = false,
                tripText = "14.8 mi",
                efficiencyText = "24.0 Wh/mi",
                rangeText = "18 mi",
            ),
        )
        measureAndLayout(panel, widthPx)

        val metrics = panel.metricsPanel
        assertEquals(HorizonMetricsPanelView.LayoutMode.DRIVE_SINGLE_ROW, metrics.currentLayoutMode)
        assertTrue(metrics.clipChildren)
        assertEquals(1, metrics.childCount)
        assertEquals(View.VISIBLE, metrics.tripCell.visibility)
        assertEquals(View.VISIBLE, metrics.efficiencyCell.visibility)
        assertEquals(View.VISIBLE, metrics.rangeCell.visibility)
        assertEquals(View.GONE, metrics.tripCell.unitView.visibility)
        assertEquals(View.GONE, metrics.efficiencyCell.unitView.visibility)
        assertEquals(View.GONE, metrics.rangeCell.unitView.visibility)
        assertEquals(Gravity.START, metrics.tripCell.labelView.gravity and Gravity.RELATIVE_HORIZONTAL_GRAVITY_MASK)
        assertEquals(Gravity.START, metrics.efficiencyCell.labelView.gravity and Gravity.RELATIVE_HORIZONTAL_GRAVITY_MASK)
        assertEquals(Gravity.END, metrics.rangeCell.labelView.gravity and Gravity.RELATIVE_HORIZONTAL_GRAVITY_MASK)
        assertEquals("14.8 mi", metrics.tripCell.valueView.text.toString())
        assertEquals("24.0 Wh/mi", metrics.efficiencyCell.valueView.text.toString())
        assertEquals("18 mi", metrics.rangeCell.valueView.text.toString())

        val spanned = metrics.tripCell.valueView.text as Spanned
        val sizeSpan = spanned.getSpans(0, spanned.length, RelativeSizeSpan::class.java).single()
        val colorSpan = spanned.getSpans(0, spanned.length, ForegroundColorSpan::class.java).single()
        assertEquals(14f / 29f, sizeSpan.sizeChange, 0.001f)
        assertEquals(HorizonTokens.INK, colorSpan.foregroundColor)

        assertCellsConfinedAndDisjoint(metrics)
        assertEquals(metrics.tripCell.left, 0)
        assertTrue(metrics.efficiencyCell.left > metrics.tripCell.left)
        assertTrue(metrics.rangeCell.left > metrics.efficiencyCell.left)
    }

    @Test
    fun balanceSingleRowUsesFourCenteredStackedColumnsAndPreservesIdentityAcrossRecovery() {
        val context = RuntimeEnvironment.getApplication()
        val widthPx = dp(context, 342)
        val panel = createPanel(
            context = context,
            showsPowerFlow = false,
            showsHeadroom = true,
            classificationPending = false,
            showsEfficiencyAndRange = true,
            availableWidthPx = widthPx,
        )
        val tripValueRef = panel.metricsPanel.tripCell.valueView
        val powerValueRef = panel.metricsPanel.powerCell.valueView
        val rangeValueRef = panel.metricsPanel.rangeCell.valueView
        val disclosureRef = panel.disclosureRow

        panel.bind(
            baseState(
                showsPowerFlow = false,
                balanceSummary = true,
                tripText = "14.8 mi",
                powerText = "1.42 kW",
                efficiencyText = "29.6 Wh/mi",
                rangeText = "38 mi",
            ),
        )
        measureAndLayout(panel, widthPx)

        val metrics = panel.metricsPanel
        assertEquals(HorizonMetricsPanelView.LayoutMode.BALANCE_SINGLE_ROW, metrics.currentLayoutMode)
        assertEquals(2, panel.standardSummaryRow.childCount)
        assertSame(panel.headroomView, panel.standardSummaryRow.getChildAt(0))
        assertSame(panel.batteryView, panel.standardSummaryRow.getChildAt(1))
        assertEquals(View.VISIBLE, metrics.powerCell.visibility)
        assertEquals(View.VISIBLE, metrics.tripCell.unitView.visibility)
        assertEquals("14.8", metrics.tripCell.valueView.text.toString())
        assertEquals("mi", metrics.tripCell.unitView.text.toString())
        assertEquals("1.42", metrics.powerCell.valueView.text.toString())
        assertEquals("kW", metrics.powerCell.unitView.text.toString())
        assertEquals("29.6", metrics.efficiencyCell.valueView.text.toString())
        assertEquals("Wh/mi", metrics.efficiencyCell.unitView.text.toString())
        assertEquals("38", metrics.rangeCell.valueView.text.toString())
        assertEquals("mi", metrics.rangeCell.unitView.text.toString())
        assertEquals(Gravity.CENTER_HORIZONTAL, metrics.tripCell.labelView.gravity and Gravity.RELATIVE_HORIZONTAL_GRAVITY_MASK)
        assertEquals(Gravity.CENTER_HORIZONTAL, metrics.rangeCell.labelView.gravity and Gravity.RELATIVE_HORIZONTAL_GRAVITY_MASK)
        assertCellsConfinedAndDisjoint(metrics)

        val columns = listOf(metrics.tripCell, metrics.powerCell, metrics.efficiencyCell, metrics.rangeCell)
        columns.zip(listOf(53, 143, 239, 332)).forEach { (cell, center) ->
            val actual = dp(context, 24) + cell.left + cell.valueView.left + cell.valueView.width / 2
            assertTrue("Expected center at $center dp, got $actual px", kotlin.math.abs(dp(context, center) - actual) <= 2)
        }

        // Transition to signal loss: power hides while remaining findable by tag, trip stays inline.
        panel.bind(
            baseState(
                showsPowerFlow = false,
                balanceSummary = false,
                effectiveMissing = true,
                signalLost = true,
                tripText = "14.8 mi",
                powerText = "—",
                efficiencyText = "—",
                rangeText = "—",
            ),
        )
        measureAndLayout(panel, widthPx)
        assertEquals(HorizonMetricsPanelView.LayoutMode.DRIVE_SINGLE_ROW, metrics.currentLayoutMode)
        assertEquals(View.GONE, metrics.powerCell.visibility)
        assertEquals("14.8 mi", metrics.tripCell.valueView.text.toString())
        assertEquals(View.GONE, metrics.tripCell.unitView.visibility)
        assertSame(powerValueRef, panel.findViewWithTag<TextView>(HorizonInstrumentPanelView.TAG_METRIC_POWER))

        // Recover back to Balance without replacing child views.
        panel.bind(
            baseState(
                showsPowerFlow = false,
                balanceSummary = true,
                tripText = "14.8 mi",
                powerText = "680 W",
                efficiencyText = "18.4 Wh/mi",
                rangeText = "14 mi",
            ),
        )
        measureAndLayout(panel, widthPx)
        assertEquals(HorizonMetricsPanelView.LayoutMode.BALANCE_SINGLE_ROW, metrics.currentLayoutMode)
        assertSame(tripValueRef, panel.metricsPanel.tripCell.valueView)
        assertSame(powerValueRef, panel.metricsPanel.powerCell.valueView)
        assertSame(rangeValueRef, panel.metricsPanel.rangeCell.valueView)
        assertSame(disclosureRef, panel.disclosureRow)
        assertCellsConfinedAndDisjoint(metrics)
    }

    @Test
    fun chargeAndChargingStoppedSwitchTopSummaryWithoutCustomOnLayout() {
        val context = RuntimeEnvironment.getApplication()
        val widthPx = dp(context, 342)
        val panel = createPanel(
            context = context,
            showsPowerFlow = false,
            showsHeadroom = true,
            classificationPending = false,
            showsEfficiencyAndRange = true,
            availableWidthPx = widthPx,
        )

        panel.bind(
            baseState(
                showsPowerFlow = false,
                balanceSummary = false,
                showChargePanel = true,
                chargingStopped = false,
                batteryPercent = 68,
                voltageText = "94.2 V",
                rangeText = "—",
            ),
        )
        measureAndLayout(panel, widthPx)

        assertEquals(View.GONE, panel.standardSummaryRow.visibility)
        assertEquals(View.VISIBLE, panel.chargeSummaryView.visibility)
        val voltage = panel.findViewWithTag<TextView>(HorizonInstrumentPanelView.TAG_CHARGE_VOLTAGE)
        assertEquals("94.2 V", voltage.text.toString())
        val sizeSpan = (voltage.text as Spanned).getSpans(0, voltage.text.length, RelativeSizeSpan::class.java).single()
        assertEquals(23f / 47f, sizeSpan.sizeChange, 0.001f)
        assertTrue(findTextViews(panel.chargeSummaryView).any { it.text.toString() == context.getString(R.string.ride_horizon_charge_power) })
        assertTrue(findTextViews(panel.chargeSummaryView).any { it.visibility == View.VISIBLE && it.text.toString() == context.getString(R.string.ride_horizon_instrument_unavailable) })
        assertEquals(View.GONE, findFirstOfType<HorizonBatteryBarView>(panel.chargeSummaryView).visibility)

        panel.bind(
            baseState(
                showsPowerFlow = false,
                balanceSummary = false,
                showChargePanel = true,
                chargingStopped = true,
                batteryPercent = 100,
                voltageText = "100.6 V",
                rangeText = "—",
            ),
        )
        measureAndLayout(panel, widthPx)

        assertEquals("100.6 V", voltage.text.toString())
        assertTrue(findTextViews(panel.chargeSummaryView).any { it.text.toString() == context.getString(R.string.battery) })
        assertTrue(findTextViews(panel.chargeSummaryView).any { it.text.toString() == "100%" })
        assertEquals(View.VISIBLE, findFirstOfType<HorizonBatteryBarView>(panel.chargeSummaryView).visibility)
        assertEquals(View.GONE, findTextViews(panel.chargeSummaryView).first { it.text.toString() == context.getString(R.string.ride_horizon_instrument_unavailable) }.visibility)

        panel.bind(
            baseState(
                showsPowerFlow = false,
                balanceSummary = false,
                showChargePanel = true,
                chargingStopped = true,
                batteryPercent = 64,
            ).copy(batteryEstimated = true),
        )
        assertTrue(findTextViews(panel.chargeSummaryView).any { it.text.toString() == "≈64%" })
        assertTrue(findTextViews(panel.chargeSummaryView).any { it.text.toString() == context.getString(R.string.estimated_battery) })
    }

    @Test
    fun compactWidthAndLargeFontScaleReflowToTwoRowsWithoutClipping() {
        val base = RuntimeEnvironment.getApplication()
        val largeContext = base.createConfigurationContext(
            Configuration(base.resources.configuration).apply { fontScale = 2.0f },
        )
        val narrowWidthPx = dp(base, 272)

        for ((label, ctx, widthPx) in listOf(
            Triple("compact", base, narrowWidthPx),
            Triple("large-text", largeContext, dp(largeContext, 342)),
        )) {
            val balancePanel = createPanel(
                context = ctx,
                showsPowerFlow = false,
                showsHeadroom = true,
                classificationPending = false,
                showsEfficiencyAndRange = true,
                availableWidthPx = widthPx,
            )
            balancePanel.bind(
                baseState(
                    showsPowerFlow = false,
                    balanceSummary = true,
                    tripText = "14.8 mi",
                    powerText = "1.42 kW",
                    efficiencyText = "29.6 Wh/mi",
                    rangeText = "38 mi",
                ),
            )
            measureAndLayout(balancePanel, widthPx)
            assertEquals("Expected 2-row Balance layout for $label", HorizonMetricsPanelView.LayoutMode.BALANCE_TWO_ROW, balancePanel.metricsPanel.currentLayoutMode)
            assertEquals(2, balancePanel.metricsPanel.childCount)
            assertCellsConfinedAndDisjoint(balancePanel.metricsPanel)

            val drivePanel = createPanel(
                context = ctx,
                showsPowerFlow = true,
                showsHeadroom = false,
                classificationPending = false,
                showsEfficiencyAndRange = true,
                availableWidthPx = widthPx,
            )
            drivePanel.bind(
                baseState(
                    showsPowerFlow = true,
                    balanceSummary = false,
                    tripText = "24.8 km",
                    efficiencyText = "100.0 Wh/km",
                    rangeText = "61 km",
                ),
            )
            measureAndLayout(drivePanel, widthPx)
            assertEquals("Expected 2-row Drive layout for $label", HorizonMetricsPanelView.LayoutMode.DRIVE_TWO_ROW, drivePanel.metricsPanel.currentLayoutMode)
            assertEquals(2, drivePanel.metricsPanel.childCount)
            assertCellsConfinedAndDisjoint(drivePanel.metricsPanel)
        }
    }

    @Test
    fun pendingModeShowsOnlyTripAndPendingInstrumentWithoutDisclosure() {
        val context = RuntimeEnvironment.getApplication()
        val widthPx = dp(context, 342)
        val panel = createPanel(
            context = context,
            showsPowerFlow = false,
            showsHeadroom = false,
            classificationPending = true,
            showsEfficiencyAndRange = false,
            availableWidthPx = widthPx,
        )
        panel.bind(
            baseState(
                showsPowerFlow = false,
                balanceSummary = false,
                tripText = "6.4 mi",
            ),
        )
        measureAndLayout(panel, widthPx)

        assertNull(panel.disclosureRow)
        assertNotNull(panel.pendingInstrumentView)
        assertEquals(2, panel.standardSummaryRow.childCount)
        assertSame(panel.pendingInstrumentView, panel.standardSummaryRow.getChildAt(0))
        assertSame(panel.batteryView, panel.standardSummaryRow.getChildAt(1))
        assertEquals(HorizonMetricsPanelView.LayoutMode.PENDING, panel.metricsPanel.currentLayoutMode)
        assertEquals("6.4 mi", panel.metricsPanel.tripCell.valueView.text.toString())
        assertEquals(View.GONE, panel.metricsPanel.tripCell.unitView.visibility)
        assertCellsConfinedAndDisjoint(panel.metricsPanel)
    }

    @Test
    fun disclosureRowUpdatesAccessibilityLabelAndRespectsPhoneDriveButtons() {
        val context = RuntimeEnvironment.getApplication()
        val widthPx = dp(context, 342)
        val panel = createPanel(
            context = context,
            showsPowerFlow = true,
            showsHeadroom = false,
            classificationPending = false,
            showsEfficiencyAndRange = true,
            availableWidthPx = widthPx,
        )
        val row = checkNotNull(panel.disclosureRow)

        panel.updateDisclosureState(phoneDriveButtons = false, hasDisclosureContent = true, moreReadingsExpanded = false)
        assertEquals(View.VISIBLE, row.visibility)
        assertTrue(row.isClickable)
        assertEquals(context.getString(R.string.ride_horizon_more_readings), row.contentDescription)
        assertEquals(View.GONE, panel.moreReadingsContainer.visibility)

        panel.updateDisclosureState(phoneDriveButtons = false, hasDisclosureContent = true, moreReadingsExpanded = true)
        assertEquals(context.getString(R.string.ride_horizon_hide_readings), row.contentDescription)
        assertEquals(View.VISIBLE, panel.moreReadingsContainer.visibility)

        panel.updateDisclosureState(phoneDriveButtons = true, hasDisclosureContent = true, moreReadingsExpanded = true)
        assertEquals(View.GONE, row.visibility)
        assertFalse(row.isClickable)
        assertNull(row.contentDescription)
        assertEquals(View.GONE, panel.moreReadingsContainer.visibility)
    }

    private fun createPanel(
        context: Context,
        showsPowerFlow: Boolean,
        showsHeadroom: Boolean,
        classificationPending: Boolean,
        showsEfficiencyAndRange: Boolean,
        availableWidthPx: Int,
    ): HorizonInstrumentPanelView = HorizonInstrumentPanelView(
        context = context,
        showsPowerFlow = showsPowerFlow,
        showsHeadroom = showsHeadroom,
        classificationPending = classificationPending,
        showsEfficiencyAndRange = showsEfficiencyAndRange,
        classificationBanner = null,
        availableWidthPx = availableWidthPx,
        onOpenDetails = {},
        onToggleMoreReadings = {},
    )

    private fun baseState(
        showsPowerFlow: Boolean,
        balanceSummary: Boolean,
        showChargePanel: Boolean = false,
        chargingStopped: Boolean = false,
        effectiveMissing: Boolean = false,
        batteryPercent: Int? = 73,
        voltageText: String = "84.0 V",
        signalLost: Boolean = false,
        tripText: String = "14.8 mi",
        powerText: String = "2.84 kW",
        efficiencyText: String = "24.0 Wh/mi",
        rangeText: String = "18 mi",
    ): HorizonInstrumentState = HorizonInstrumentState(
        palette = HorizonTokens.PALETTE,
        showChargePanel = showChargePanel,
        chargingStopped = chargingStopped,
        effectiveMissing = effectiveMissing,
        batteryPercent = batteryPercent,
        batteryEstimated = false,
        voltageText = voltageText,
        cellSpreadMv = null,
        liveHeadroomPermille = 580,
        alarmBoundaryPermille = 200,
        headroomAlert = HorizonAlertLevel.NONE,
        headroomStale = false,
        supportsHeadroom = !showsPowerFlow,
        showsPowerFlow = showsPowerFlow,
        powerFlow = if (showsPowerFlow && !signalLost) {
            MobileHorizonPowerFlowDto(
                powerMilliwatts = 2_840_000L,
                powerSource = null,
                powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
                powerObservedAtMs = null,
                batteryCurrentObservedAtMs = null,
                batteryCurrent = null,
                voltageObservedAtMs = null,
                speedObservedAtMs = null,
                powerFreshness = MobileHorizonPowerFlowFreshnessDto.FRESH,
                currentFreshness = MobileHorizonPowerFlowFreshnessDto.FRESH,
                displayUnit = null,
                normalizedMagnitudePermille = 700u,
                scaleBasisMilliwatts = 5_000_000u,
                state = MobileHorizonPowerFlowStateDto.DRAW,
            )
        } else {
            null
        },
        powerFlowText = if (signalLost) "—" else "2.84 kW",
        signalLost = signalLost,
        balanceSummary = balanceSummary,
        tripText = tripText,
        powerText = powerText,
        efficiencyText = efficiencyText,
        rangeLabel = "Est. range",
        rangeText = rangeText,
        phoneDriveButtons = false,
        hasDisclosureContent = true,
        moreReadingsExpanded = false,
        showSessionStrip = false,
        recordingTripText = "—",
        sessionPeaks = MobileRideSessionPeaksDto(null, null, null, null, null, null, null, null),
        useMetricUnits = false,
        tiles = emptyList(),
        standardVesc = false,
        boardDistances = false,
        tileValueProvider = { "—" },
    )

    private fun measureAndLayout(view: View, widthPx: Int) {
        val widthSpec = View.MeasureSpec.makeMeasureSpec(widthPx, View.MeasureSpec.EXACTLY)
        val heightSpec = View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED)
        view.measure(widthSpec, heightSpec)
        view.layout(0, 0, view.measuredWidth, view.measuredHeight)
    }

    private fun assertCellsConfinedAndDisjoint(metrics: HorizonMetricsPanelView) {
        for (i in 0 until metrics.childCount) {
            val child = metrics.getChildAt(i)
            val rowCells = if (child is ViewGroup && child !is HorizonMetricsPanelView.MetricCell) {
                (0 until child.childCount).map { child.getChildAt(it) }.filter { it.visibility == View.VISIBLE }
            } else {
                listOf(child).filter { it.visibility == View.VISIBLE }
            }
            var previousRight = -1
            for (cell in rowCells) {
                assertTrue("Cell width should be positive", cell.width > 0)
                assertTrue("Cell height should be positive", cell.height > 0)
                assertTrue("Cell left (${cell.left}) overlaps previous right ($previousRight)", cell.left >= previousRight)
                if (cell is ViewGroup) {
                    for (j in 0 until cell.childCount) {
                        val textChild = cell.getChildAt(j)
                        if (textChild.visibility != View.VISIBLE) continue
                        assertTrue("Text child left escaped parent cell: ${textChild.left}", textChild.left >= 0)
                        assertTrue(
                            "Text child right (${textChild.right}) escaped parent cell width (${cell.width})",
                            textChild.right <= cell.width,
                        )
                        assertTrue("Text child height should be positive", textChild.height > 0)
                    }
                }
                previousRight = cell.right
            }
        }
    }

    private fun findTextViews(root: View): List<TextView> = buildList {
        if (root is TextView) add(root)
        if (root is ViewGroup) {
            for (i in 0 until root.childCount) {
                addAll(findTextViews(root.getChildAt(i)))
            }
        }
    }

    private inline fun <reified T : View> findFirstOfType(root: View): T {
        if (root is T) return root
        if (root is ViewGroup) {
            for (i in 0 until root.childCount) {
                val found = findChildOfTypeOrNull(root.getChildAt(i), T::class.java)
                if (found != null) return found
            }
        }
        throw AssertionError("Expected view of type ${T::class.java.simpleName}")
    }

    private fun <T : View> findChildOfTypeOrNull(root: View, type: Class<T>): T? {
        if (type.isInstance(root)) return type.cast(root)
        if (root is ViewGroup) {
            for (i in 0 until root.childCount) {
                val found = findChildOfTypeOrNull(root.getChildAt(i), type)
                if (found != null) return found
            }
        }
        return null
    }

    private fun dp(context: Context, value: Int): Int =
        (value * context.resources.displayMetrics.density).roundToInt()
}
