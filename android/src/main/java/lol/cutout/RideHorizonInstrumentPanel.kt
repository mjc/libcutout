package lol.cutout

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.RippleDrawable
import android.os.Build
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextUtils
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.Space
import android.widget.TextView
import uniffi.cutout_mobile_ffi.BatteryLevelReading
import uniffi.cutout_mobile_ffi.MobileFootpadTelemetryDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowDto
import uniffi.cutout_mobile_ffi.MobileRideSessionPeaksDto
import uniffi.cutout_mobile_ffi.MobileRideTelemetryTileKindDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import kotlin.math.roundToInt

/** Immutable render payload for the Horizon Ride lower instrument panel. */
internal data class HorizonInstrumentState(
    val palette: RideCockpitPalette,
    val showChargePanel: Boolean,
    val chargingStopped: Boolean,
    val effectiveMissing: Boolean,
    val batteryPercent: Int?,
    val batteryReading: BatteryLevelReading?,
    val voltageText: String,
    val cellSpreadMv: Int?,
    val liveHeadroomPermille: Int?,
    val alarmBoundaryPermille: Int,
    val headroomAlert: HorizonAlertLevel,
    val headroomStale: Boolean,
    val supportsHeadroom: Boolean,
    val showsPowerFlow: Boolean,
    val powerFlow: MobileHorizonPowerFlowDto?,
    val powerFlowText: String,
    val signalLost: Boolean,
    val balanceSummary: Boolean,
    val tripText: String,
    val powerText: String,
    val efficiencyText: String,
    val rangeLabel: String,
    val rangeText: String,
    val phoneDriveButtons: Boolean,
    val hasDisclosureContent: Boolean,
    val moreReadingsExpanded: Boolean,
    val footpadTelemetryFresh: MobileFootpadTelemetryDto?,
    val footpadText: String,
    val showSessionStrip: Boolean,
    val recordingTripText: String,
    val sessionPeaks: MobileRideSessionPeaksDto,
    val useMetricUnits: Boolean,
    val tiles: List<MobileRideTelemetryTileKindDto>,
    val standardVesc: Boolean,
    val boardDistances: Boolean,
    val tileValueProvider: (MobileRideTelemetryTileKindDto) -> String,
)

/**
 * Responsive lower panel for Horizon Ride containing the primary instrument pair (or charging
 * summary), divider, responsive metrics grid, and expandable secondary readings.
 *
 * All layout is driven by standard Android containers without manual `onLayout` child moves or
 * negative offsets so compact widths, landscape splits, and large font scales avoid clipping.
 */
internal class HorizonInstrumentPanelView(
    context: Context,
    showsPowerFlow: Boolean,
    showsHeadroom: Boolean,
    classificationPending: Boolean,
    val showsEfficiencyAndRange: Boolean,
    showFootpadView: Boolean,
    classificationBanner: View?,
    availableWidthPx: Int,
    onOpenDetails: () -> Unit,
    onToggleMoreReadings: () -> Unit,
) : LinearLayout(context) {
    private val ui = CutoutUi(context)

    val standardSummaryRow: LinearLayout
    val powerFlowView: HorizonPowerFlowView?
    val headroomView: HorizonHeadroomView?
    val pendingInstrumentView: LinearLayout?
    val batteryView: HorizonBatteryView
    val chargeSummaryView: HorizonChargeSummaryView
    val metricsPanel: HorizonMetricsPanelView
    val disclosureRow: View?
    val footpadCockpitView: CockpitFootpadView?
    val moreReadingsContainer: LinearLayout
    val tileDeckView: CockpitTileDeckView
    val sessionStripView: CockpitSessionStripView

    val powerValueView: TextView?
        get() = metricsPanel.powerCell.valueView.takeIf { hasPowerSlot }
    val rangeLabelView: TextView?
        get() = metricsPanel.rangeCell.labelView.takeIf { showsEfficiencyAndRange }
    val rangeValueView: TextView?
        get() = metricsPanel.rangeCell.valueView.takeIf { showsEfficiencyAndRange }

    private val hasPowerSlot: Boolean = !showsPowerFlow && showsHeadroom
    private var lastBalanceSummary: Boolean = false
    private var lastAvailableWidthPx: Int = availableWidthPx.coerceAtLeast(0)

    init {
        orientation = VERTICAL
        setBackgroundColor(Color.TRANSPARENT)

        val railGapDp = if (showsPowerFlow) DRIVE_RAIL_GAP_DP else BALANCE_RAIL_GAP_DP
        standardSummaryRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.TOP
            isBaselineAligned = false
            minimumHeight = ui.dp(SUMMARY_MIN_HEIGHT_DP)
        }
        when {
            showsPowerFlow -> {
                powerFlowView = HorizonPowerFlowView(context)
                headroomView = null
                pendingInstrumentView = null
                standardSummaryRow.addView(
                    powerFlowView,
                    LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, DRIVE_POWER_WEIGHT).apply {
                        marginEnd = ui.dp(railGapDp)
                    },
                )
            }
            showsHeadroom -> {
                powerFlowView = null
                headroomView = HorizonHeadroomView(context)
                pendingInstrumentView = null
                standardSummaryRow.addView(
                    headroomView,
                    LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                        marginEnd = ui.dp(railGapDp)
                    },
                )
            }
            classificationPending -> {
                powerFlowView = null
                headroomView = null
                pendingInstrumentView = buildPendingInstrument()
                standardSummaryRow.addView(
                    pendingInstrumentView,
                    LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                        marginEnd = ui.dp(railGapDp)
                    },
                )
            }
            else -> {
                powerFlowView = null
                headroomView = null
                pendingInstrumentView = null
            }
        }
        batteryView = HorizonBatteryView(context, onOpenDetails)
        val batteryWeight = if (showsPowerFlow) DRIVE_BATTERY_WEIGHT else 1f
        standardSummaryRow.addView(
            batteryView,
            LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, batteryWeight),
        )
        addView(
            standardSummaryRow,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        if (classificationBanner != null) {
            addView(
                classificationBanner,
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(CLASSIFICATION_TOP_MARGIN_DP)
                },
            )
        }

        chargeSummaryView = HorizonChargeSummaryView(context).apply {
            visibility = GONE
        }
        addView(
            chargeSummaryView,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        addView(
            View(context).apply { setBackgroundColor(HorizonTokens.DIVIDER) },
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ui.dp(1).coerceAtLeast(1)).apply {
                topMargin = ui.dp(DIVIDER_TOP_MARGIN_DP)
                bottomMargin = ui.dp(DIVIDER_BOTTOM_MARGIN_DP)
            },
        )

        metricsPanel = HorizonMetricsPanelView(
            context = context,
            hasPowerSlot = hasPowerSlot,
            showsEfficiencyAndRange = showsEfficiencyAndRange,
            classificationPending = classificationPending,
            initialAvailableWidthPx = lastAvailableWidthPx,
        )
        if (classificationPending) {
            disclosureRow = null
            addView(
                metricsPanel,
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        } else {
            disclosureRow = LinearLayout(context).apply {
                orientation = HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = RippleDrawable(ColorStateList.valueOf(DISCLOSURE_RIPPLE_COLOR), null, null)
                minimumHeight = ui.dp(MIN_TOUCH_TARGET_DP)
                isClickable = true
                isFocusable = true
                tag = TAG_MORE_READINGS
                setOnClickListener { onToggleMoreReadings() }
                addView(
                    metricsPanel,
                    LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
            }
            addView(
                disclosureRow,
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
        }

        footpadCockpitView = if (showFootpadView) {
            CockpitFootpadView(context).also { view ->
                addView(
                    view,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        topMargin = ui.dp(10)
                    },
                )
            }
        } else {
            null
        }

        moreReadingsContainer = LinearLayout(context).apply {
            orientation = VERTICAL
            visibility = GONE
        }
        tileDeckView = CockpitTileDeckView(context)
        moreReadingsContainer.addView(
            tileDeckView,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(8)
            },
        )
        sessionStripView = CockpitSessionStripView(context)
        moreReadingsContainer.addView(
            sessionStripView,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(6)
            },
        )
        addView(
            moreReadingsContainer,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
    }

    /** Updates available panel width so the metrics grid can reflow between 1-row and 2-row modes. */
    fun updateAvailableWidth(widthPx: Int): Boolean {
        val safeWidth = widthPx.coerceAtLeast(0)
        if (safeWidth == lastAvailableWidthPx) return false
        lastAvailableWidthPx = safeWidth
        return metricsPanel.updateLayout(balanceSummary = lastBalanceSummary, availableWidthPx = safeWidth)
    }

    /** Updates only the trip metric text (used by live recording distance ticks). */
    fun updateTripText(tripText: String) {
        metricsPanel.bindTrip(tripText, stacked = lastBalanceSummary)
    }

    /** Updates disclosure visibility, accessibility label, and expanded container state. */
    fun updateDisclosureState(
        phoneDriveButtons: Boolean,
        hasDisclosureContent: Boolean,
        moreReadingsExpanded: Boolean,
    ) {
        val row = disclosureRow ?: return
        row.visibility = if (phoneDriveButtons) GONE else VISIBLE
        if (phoneDriveButtons || !hasDisclosureContent) {
            row.isClickable = false
            row.isFocusable = false
            row.contentDescription = null
            moreReadingsContainer.visibility = GONE
            return
        }
        row.isClickable = true
        row.isFocusable = true
        row.contentDescription = context.getString(
            if (moreReadingsExpanded) R.string.ride_horizon_hide_readings else R.string.ride_horizon_more_readings,
        )
        moreReadingsContainer.visibility = if (moreReadingsExpanded) VISIBLE else GONE
    }

    /** Binds the full lower panel projection without replacing view instances. */
    fun bind(state: HorizonInstrumentState) {
        if (state.showChargePanel && !state.effectiveMissing) {
            standardSummaryRow.visibility = GONE
            chargeSummaryView.visibility = VISIBLE
            chargeSummaryView.bind(
                voltageText = state.voltageText,
                batteryPercent = state.batteryPercent,
                chargingStopped = state.chargingStopped,
            )
        } else {
            chargeSummaryView.visibility = GONE
            standardSummaryRow.visibility = VISIBLE
        }

        val unavailable = context.getString(R.string.unavailable)
        batteryView.update(
            batteryPercent = if (state.effectiveMissing) null else state.batteryPercent,
            batteryEstimated = state.batteryReading?.source == MobileValueSourceDto.ESTIMATED,
            voltageText = if (state.effectiveMissing) unavailable else state.voltageText,
            cellSpreadMv = if (state.effectiveMissing) null else state.cellSpreadMv,
        )
        headroomView?.update(
            permille = state.liveHeadroomPermille,
            thresholdPermille = state.alarmBoundaryPermille,
            alert = state.headroomAlert,
            stale = state.headroomStale,
            supported = state.supportsHeadroom,
        )
        if (state.showsPowerFlow) {
            powerFlowView?.update(
                value = state.powerFlow,
                text = state.powerFlowText,
                signalLost = state.signalLost,
            )
        }

        lastBalanceSummary = state.balanceSummary
        metricsPanel.updateLayout(
            balanceSummary = state.balanceSummary,
            availableWidthPx = lastAvailableWidthPx,
        )
        metricsPanel.bind(
            balanceSummary = state.balanceSummary,
            tripText = state.tripText,
            powerText = state.powerText,
            efficiencyText = state.efficiencyText,
            rangeLabel = state.rangeLabel,
            rangeText = state.rangeText,
        )

        footpadCockpitView?.update(state.palette, state.footpadTelemetryFresh, state.footpadText)
        footpadCockpitView?.visibility = GONE
        if (state.showSessionStrip) {
            sessionStripView.visibility = VISIBLE
            sessionStripView.update(
                palette = state.palette,
                rideDistanceText = state.recordingTripText,
                peaks = state.sessionPeaks,
                useMetricUnits = state.useMetricUnits,
            )
        } else {
            sessionStripView.visibility = GONE
        }
        tileDeckView.update(
            palette = state.palette,
            tiles = state.tiles,
            standardVesc = state.standardVesc,
            boardDistances = state.boardDistances,
            valueProvider = state.tileValueProvider,
        )
        updateDisclosureState(
            phoneDriveButtons = state.phoneDriveButtons,
            hasDisclosureContent = state.hasDisclosureContent,
            moreReadingsExpanded = state.moreReadingsExpanded,
        )
    }

    private fun buildPendingInstrument(): LinearLayout {
        val label = context.getString(R.string.ride_horizon_pending_controls)
        val unavailable = context.getString(R.string.ride_horizon_instrument_unavailable)
        val detail = context.getString(R.string.ride_horizon_pending_vehicle_type)
        return LinearLayout(context).apply {
            orientation = VERTICAL
            minimumHeight = ui.dp(SUMMARY_MIN_HEIGHT_DP)
            setPadding(0, ui.dp(2), 0, ui.dp(4))
            tag = TAG_PENDING_INSTRUMENT
            contentDescription = "$label, $unavailable, $detail"
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
            isFocusable = true
            addView(
                ui.text(label, 15.5f, false, HorizonTokens.MUTED).apply {
                    tag = TAG_PENDING_LABEL
                    includeFontPadding = false
                    importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
                },
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
            )
            addView(
                ui.text(unavailable, 24f, true, HorizonTokens.INK).apply {
                    tag = TAG_PENDING_VALUE
                    includeFontPadding = false
                    typeface = horizonMetricValueTypeface()
                    importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
                },
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(10)
                },
            )
            addView(
                ui.text(detail, 14f, false, HorizonTokens.MUTED).apply {
                    tag = TAG_PENDING_DETAIL
                    includeFontPadding = false
                    importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
                },
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(4)
                },
            )
        }
    }

    internal companion object {
        const val TAG_MORE_READINGS = "ride.horizon.more_readings"
        const val TAG_PENDING_INSTRUMENT = "ride.horizon.pending.instrument"
        const val TAG_PENDING_LABEL = "ride.horizon.pending.label"
        const val TAG_PENDING_VALUE = "ride.horizon.pending.value"
        const val TAG_PENDING_DETAIL = "ride.horizon.pending.detail"
        const val TAG_CHARGE_VOLTAGE = "ride.horizon.charge.voltage"
        const val TAG_METRIC_TRIP = "ride.horizon.metric.trip"
        const val TAG_METRIC_POWER = "ride.horizon.metric.power"
        const val TAG_METRIC_EFFICIENCY = "ride.horizon.metric.efficiency"
        const val TAG_METRIC_RANGE = "ride.horizon.metric.range"

        const val SUMMARY_MIN_HEIGHT_DP = 108
        const val VALUE_MIN_HEIGHT_DP = 58
        const val TRACK_AREA_HEIGHT_DP = 18
        const val SUMMARY_LABEL_TO_VALUE_DP = 10
        const val SUMMARY_VALUE_TO_TRACK_DP = 2
        private const val DRIVE_POWER_WEIGHT = 166f
        private const val DRIVE_BATTERY_WEIGHT = 150f
        private const val DRIVE_RAIL_GAP_DP = 26
        private const val BALANCE_RAIL_GAP_DP = 42
        private const val CLASSIFICATION_TOP_MARGIN_DP = 18
        private const val DIVIDER_TOP_MARGIN_DP = 23
        private const val DIVIDER_BOTTOM_MARGIN_DP = 14
        private const val MIN_TOUCH_TARGET_DP = 44
        private const val DISCLOSURE_RIPPLE_COLOR = 0x18FFF5E8
    }
}

/**
 * Responsive charging / charging-stopped summary row aligned with Horizon's `Pack voltage` and
 * `Charge power` / `Battery` baseline planes using native horizontal rows (no custom `onLayout`).
 */
internal class HorizonChargeSummaryView(context: Context) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private val rightLabelView: TextView
    private val voltageValueView: TextView
    private val rightValueView: TextView
    private val rightSubtitleView: TextView
    private val rightBarView: HorizonBatteryBarView
    private var lastChargingStopped: Boolean? = null

    init {
        orientation = VERTICAL
        minimumHeight = ui.dp(HorizonInstrumentPanelView.SUMMARY_MIN_HEIGHT_DP)
        setPadding(0, ui.dp(2), 0, 0)

        val columnGap = ui.dp(COLUMN_GAP_DP)
        val labelsRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            isBaselineAligned = true
        }
        val voltageLabelView = TextView(context).apply {
            text = if (context.resources.configuration.locales[0]?.language == "en") {
                PACK_VOLTAGE_LABEL
            } else {
                context.getString(R.string.ride_tile_pack_voltage)
            }
            textSize = SUMMARY_LABEL_SP
            typeface = horizonMediumTypeface()
            setTextColor(HorizonTokens.MUTED)
            includeFontPadding = false
            gravity = Gravity.START
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
        }
        rightLabelView = TextView(context).apply {
            text = context.getString(R.string.ride_horizon_charge_power)
            textSize = SUMMARY_LABEL_SP
            typeface = horizonMediumTypeface()
            setTextColor(HorizonTokens.MUTED)
            includeFontPadding = false
            gravity = Gravity.END
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
        }
        labelsRow.addView(voltageLabelView, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = columnGap })
        labelsRow.addView(rightLabelView, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(labelsRow, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        val valuesRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            isBaselineAligned = true
        }
        voltageValueView = TextView(context).apply {
            text = context.getString(R.string.unavailable)
            textSize = CHARGE_VALUE_SP
            typeface = cockpitSemiboldTypeface()
            letterSpacing = VALUE_LETTER_SPACING
            fontFeatureSettings = "tnum"
            setTextColor(HorizonTokens.INK)
            includeFontPadding = false
            gravity = Gravity.START or Gravity.BOTTOM
            minimumHeight = ui.dp(HorizonInstrumentPanelView.VALUE_MIN_HEIGHT_DP)
            maxLines = 1
            setHorizontallyScrolling(false)
            setAutoSizeTextTypeUniformWithConfiguration(MIN_CHARGE_VALUE_SP, CHARGE_VALUE_SP.roundToInt(), 1, TypedValue.COMPLEX_UNIT_SP)
            tag = HorizonInstrumentPanelView.TAG_CHARGE_VOLTAGE
        }
        rightValueView = TextView(context).apply {
            text = context.getString(R.string.unavailable)
            textSize = CHARGE_VALUE_SP
            typeface = cockpitSemiboldTypeface()
            letterSpacing = VALUE_LETTER_SPACING
            fontFeatureSettings = "tnum"
            setTextColor(HorizonTokens.INK)
            includeFontPadding = false
            gravity = Gravity.END or Gravity.BOTTOM
            minimumHeight = ui.dp(HorizonInstrumentPanelView.VALUE_MIN_HEIGHT_DP)
            maxLines = 1
            setHorizontallyScrolling(false)
            setAutoSizeTextTypeUniformWithConfiguration(MIN_CHARGE_VALUE_SP, CHARGE_VALUE_SP.roundToInt(), 1, TypedValue.COMPLEX_UNIT_SP)
        }
        valuesRow.addView(voltageValueView, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = columnGap })
        valuesRow.addView(rightValueView, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(
            valuesRow,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(HorizonInstrumentPanelView.SUMMARY_LABEL_TO_VALUE_DP)
            },
        )

        val footerRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ui.dp(HorizonInstrumentPanelView.TRACK_AREA_HEIGHT_DP)
        }
        footerRow.addView(
            Space(context),
            LayoutParams(0, 0, 1f).apply { marginEnd = columnGap },
        )
        val rightFooter = FrameLayout(context)
        rightSubtitleView = TextView(context).apply {
            text = context.getString(R.string.ride_horizon_instrument_unavailable)
            textSize = CHARGE_SUBTITLE_SP
            typeface = horizonMediumTypeface()
            setTextColor(HorizonTokens.MUTED)
            includeFontPadding = false
            gravity = Gravity.END or Gravity.CENTER_VERTICAL
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
        }
        rightBarView = HorizonBatteryBarView(context).apply {
            visibility = GONE
        }
        rightFooter.addView(
            rightSubtitleView,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.END or Gravity.CENTER_VERTICAL),
        )
        rightFooter.addView(
            rightBarView,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ui.dp(HorizonInstrumentPanelView.TRACK_AREA_HEIGHT_DP),
                Gravity.CENTER_VERTICAL,
            ),
        )
        footerRow.addView(rightFooter, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(
            footerRow,
            LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(HorizonInstrumentPanelView.SUMMARY_VALUE_TO_TRACK_DP)
            },
        )
    }

    fun bind(voltageText: String, batteryPercent: Int?, chargingStopped: Boolean) {
        voltageValueView.text = formatInlineQuantity(
            value = voltageText,
            unitRatio = CHARGE_UNIT_RATIO,
            unitColor = HorizonTokens.INK,
        )
        if (lastChargingStopped != chargingStopped) {
            lastChargingStopped = chargingStopped
            val maxSp = if (chargingStopped) STOPPED_BATTERY_VALUE_SP else CHARGE_VALUE_SP.roundToInt()
            rightValueView.setAutoSizeTextTypeUniformWithConfiguration(
                MIN_CHARGE_VALUE_SP,
                maxSp,
                1,
                TypedValue.COMPLEX_UNIT_SP,
            )
        }
        if (chargingStopped) {
            rightLabelView.setText(R.string.battery)
            rightValueView.text = batteryPercent?.let { "$it%" } ?: context.getString(R.string.unavailable)
            rightSubtitleView.visibility = GONE
            rightBarView.visibility = VISIBLE
            rightBarView.update(batteryPercent)
        } else {
            rightLabelView.setText(R.string.ride_horizon_charge_power)
            rightValueView.text = context.getString(R.string.unavailable)
            rightSubtitleView.visibility = VISIBLE
            rightBarView.visibility = GONE
        }
    }

    private companion object {
        const val PACK_VOLTAGE_LABEL = "Pack voltage"
        const val SUMMARY_LABEL_SP = 16f
        const val CHARGE_VALUE_SP = 47f
        const val STOPPED_BATTERY_VALUE_SP = 51
        const val MIN_CHARGE_VALUE_SP = 14
        const val CHARGE_SUBTITLE_SP = 14f
        const val CHARGE_UNIT_RATIO = 23f / 47f
        const val VALUE_LETTER_SPACING = -0.045f
        const val COLUMN_GAP_DP = 18
    }
}

/**
 * Responsive lower metrics grid supporting Horizon's 4-column Balance layout, 3-column Drive
 * layout, 1-column pending layout, and automatic 2-row reflow on narrow widths or large text.
 *
 * Every [MetricCell] owns its own bounds (`clipChildren = true`) and stays alive across mode
 * switches so view tags and references remain stable without manual `onLayout` positioning.
 */
internal class HorizonMetricsPanelView(
    context: Context,
    private val hasPowerSlot: Boolean,
    private val showsEfficiencyAndRange: Boolean,
    private val classificationPending: Boolean,
    initialAvailableWidthPx: Int,
) : LinearLayout(context) {
    internal enum class LayoutMode {
        PENDING,
        DRIVE_SINGLE_ROW,
        DRIVE_TWO_ROW,
        BALANCE_SINGLE_ROW,
        BALANCE_TWO_ROW,
    }

    internal class MetricCell(
        context: Context,
        defaultLabel: String,
        valueTag: String,
        exposeLabelTag: Boolean,
    ) : LinearLayout(context) {
        private val ui = CutoutUi(context)

        val labelView: TextView = TextView(context).apply {
            text = defaultLabel
            textSize = METRIC_LABEL_SP
            typeface = horizonMediumTypeface()
            setTextColor(HorizonTokens.MUTED)
            includeFontPadding = false
            ellipsize = TextUtils.TruncateAt.END
            if (exposeLabelTag) tag = "$valueTag.label"
        }

        val valueView: TextView = TextView(context).apply {
            text = context.getString(R.string.unavailable)
            textSize = METRIC_VALUE_SP
            typeface = horizonMetricValueTypeface()
            letterSpacing = METRIC_VALUE_LETTER_SPACING
            fontFeatureSettings = "tnum"
            setTextColor(HorizonTokens.INK)
            includeFontPadding = false
            maxLines = 1
            setHorizontallyScrolling(false)
            setPadding(0, 0, 0, ui.dp(1))
            setAutoSizeTextTypeUniformWithConfiguration(
                MIN_METRIC_VALUE_SP,
                METRIC_VALUE_SP.roundToInt(),
                1,
                TypedValue.COMPLEX_UNIT_SP,
            )
            tag = valueTag
        }

        val unitView: TextView = TextView(context).apply {
            text = ""
            textSize = METRIC_UNIT_SP
            typeface = horizonMediumTypeface()
            setTextColor(HorizonTokens.MUTED)
            includeFontPadding = false
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            tag = "$valueTag.unit"
        }

        init {
            orientation = VERTICAL
            clipChildren = true
            clipToPadding = true
            isBaselineAligned = false
            addView(labelView, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(
                valueView,
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(DRIVE_VALUE_TOP_MARGIN_DP)
                },
            )
            addView(
                unitView,
                LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = ui.dp(BALANCE_UNIT_TOP_MARGIN_DP)
                },
            )
        }

        fun configurePresentation(
            alignment: Int,
            stacked: Boolean,
            labelMaxLines: Int,
            paddingStartDp: Int = 0,
            paddingEndDp: Int = 0,
        ) {
            gravity = alignment
            labelView.gravity = alignment
            labelView.maxLines = labelMaxLines
            valueView.gravity = alignment
            unitView.gravity = alignment
            setPadding(ui.dp(paddingStartDp), 0, ui.dp(paddingEndDp), 0)
            (valueView.layoutParams as? LayoutParams)?.let { params ->
                val targetMargin = ui.dp(if (stacked) BALANCE_VALUE_TOP_MARGIN_DP else DRIVE_VALUE_TOP_MARGIN_DP)
                if (params.topMargin != targetMargin) {
                    params.topMargin = targetMargin
                    valueView.layoutParams = params
                }
            }
        }

        fun bindQuantity(value: String, stacked: Boolean) {
            valueView.setTextColor(HorizonTokens.INK)
            val boundary = value.lastIndexOf(' ')
            if (!stacked) {
                unitView.text = ""
                unitView.visibility = GONE
                valueView.text = formatInlineQuantity(
                    value = value,
                    unitRatio = DRIVE_UNIT_RATIO,
                    unitColor = HorizonTokens.INK,
                )
                return
            }
            unitView.visibility = VISIBLE
            valueView.text = if (boundary < 0) value else value.substring(0, boundary)
            unitView.text = if (boundary < 0) "" else value.substring(boundary + 1)
        }
    }

    private val ui = CutoutUi(context)
    val tripCell = MetricCell(
        context = context,
        defaultLabel = context.getString(R.string.ride_tile_trip_distance),
        valueTag = HorizonInstrumentPanelView.TAG_METRIC_TRIP,
        exposeLabelTag = false,
    )
    val powerCell = MetricCell(
        context = context,
        defaultLabel = context.getString(R.string.ride_tile_power),
        valueTag = HorizonInstrumentPanelView.TAG_METRIC_POWER,
        exposeLabelTag = false,
    )
    val efficiencyCell = MetricCell(
        context = context,
        defaultLabel = context.getString(R.string.ride_horizon_efficiency),
        valueTag = HorizonInstrumentPanelView.TAG_METRIC_EFFICIENCY,
        exposeLabelTag = true,
    )
    val rangeCell = MetricCell(
        context = context,
        defaultLabel = context.getString(R.string.ride_horizon_estimated_range),
        valueTag = HorizonInstrumentPanelView.TAG_METRIC_RANGE,
        exposeLabelTag = true,
    )

    internal var currentLayoutMode: LayoutMode? = null
        private set

    init {
        orientation = VERTICAL
        clipChildren = true
        clipToPadding = true
        minimumHeight = ui.dp(METRICS_MIN_HEIGHT_DP)
        updateLayout(balanceSummary = false, availableWidthPx = initialAvailableWidthPx)
    }

    fun updateLayout(balanceSummary: Boolean, availableWidthPx: Int): Boolean {
        val nextMode = resolveLayoutMode(balanceSummary, availableWidthPx)
        if (currentLayoutMode == nextMode) return false
        currentLayoutMode = nextMode
        applyLayoutMode(nextMode)
        return true
    }

    fun bindTrip(tripText: String, stacked: Boolean) {
        tripCell.bindQuantity(tripText, stacked)
    }

    fun bind(
        balanceSummary: Boolean,
        tripText: String,
        powerText: String,
        efficiencyText: String,
        rangeLabel: String,
        rangeText: String,
    ) {
        val stacked = balanceSummary
        tripCell.bindQuantity(tripText, stacked)
        if (hasPowerSlot) {
            powerCell.visibility = if (balanceSummary) VISIBLE else GONE
            powerCell.bindQuantity(powerText, stacked)
        } else {
            powerCell.visibility = GONE
        }
        if (showsEfficiencyAndRange) {
            efficiencyCell.bindQuantity(efficiencyText, stacked)
            rangeCell.labelView.text = rangeLabel
            rangeCell.bindQuantity(rangeText, stacked)
        }
    }

    private fun resolveLayoutMode(balanceSummary: Boolean, availableWidthPx: Int): LayoutMode {
        if (classificationPending) return LayoutMode.PENDING
        val density = resources.displayMetrics.density.coerceAtLeast(1f)
        val widthDp = if (availableWidthPx > 0) availableWidthPx / density else DEFAULT_PANEL_WIDTH_DP
        val fontScale = resources.configuration.fontScale
        val useTwoRows = fontScale >= TWO_ROW_FONT_SCALE_THRESHOLD || widthDp < TWO_ROW_WIDTH_THRESHOLD_DP
        return if (balanceSummary) {
            if (useTwoRows) LayoutMode.BALANCE_TWO_ROW else LayoutMode.BALANCE_SINGLE_ROW
        } else {
            if (useTwoRows) LayoutMode.DRIVE_TWO_ROW else LayoutMode.DRIVE_SINGLE_ROW
        }
    }

    private fun applyLayoutMode(mode: LayoutMode) {
        detachAllCells()
        removeAllViews()
        val fontScale = resources.configuration.fontScale
        val singleRowLabelLines = if (fontScale > 1.1f) 2 else 1
        when (mode) {
            LayoutMode.PENDING -> {
                setPadding(0, ui.dp(DRIVE_TOP_PADDING_DP), 0, ui.dp(BOTTOM_PADDING_DP))
                tripCell.visibility = VISIBLE
                tripCell.configurePresentation(Gravity.START, stacked = false, labelMaxLines = singleRowLabelLines)
                addView(
                    tripCell,
                    LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
                )
            }
            LayoutMode.DRIVE_SINGLE_ROW -> {
                setPadding(0, ui.dp(DRIVE_TOP_PADDING_DP), 0, ui.dp(BOTTOM_PADDING_DP))
                val row = createRow()
                tripCell.visibility = VISIBLE
                tripCell.configurePresentation(
                    alignment = Gravity.START,
                    stacked = false,
                    labelMaxLines = singleRowLabelLines,
                    paddingEndDp = CELL_INNER_GAP_DP,
                )
                row.addView(tripCell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, DRIVE_TRIP_WEIGHT))
                if (hasPowerSlot) {
                    powerCell.visibility = GONE
                    row.addView(powerCell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0f))
                }
                if (showsEfficiencyAndRange) {
                    efficiencyCell.visibility = VISIBLE
                    efficiencyCell.configurePresentation(
                        alignment = Gravity.START,
                        stacked = false,
                        labelMaxLines = singleRowLabelLines,
                        paddingEndDp = CELL_INNER_GAP_DP,
                    )
                    rangeCell.visibility = VISIBLE
                    rangeCell.configurePresentation(
                        alignment = Gravity.END,
                        stacked = false,
                        labelMaxLines = singleRowLabelLines,
                    )
                    row.addView(efficiencyCell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, DRIVE_EFFICIENCY_WEIGHT))
                    row.addView(rangeCell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, DRIVE_RANGE_WEIGHT))
                }
                addView(row, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            LayoutMode.DRIVE_TWO_ROW -> {
                setPadding(0, ui.dp(BALANCE_TOP_PADDING_DP), 0, ui.dp(BOTTOM_PADDING_DP))
                val row1 = createRow()
                tripCell.visibility = VISIBLE
                tripCell.configurePresentation(
                    alignment = Gravity.START,
                    stacked = false,
                    labelMaxLines = 2,
                    paddingEndDp = TWO_ROW_HALF_GAP_DP,
                )
                row1.addView(tripCell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                if (hasPowerSlot) {
                    powerCell.visibility = GONE
                    row1.addView(powerCell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0f))
                }
                if (showsEfficiencyAndRange) {
                    efficiencyCell.visibility = VISIBLE
                    efficiencyCell.configurePresentation(
                        alignment = Gravity.END,
                        stacked = false,
                        labelMaxLines = 2,
                        paddingStartDp = TWO_ROW_HALF_GAP_DP,
                    )
                    row1.addView(efficiencyCell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                }
                addView(row1, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                if (showsEfficiencyAndRange) {
                    val row2 = createRow()
                    rangeCell.visibility = VISIBLE
                    rangeCell.configurePresentation(
                        alignment = Gravity.START,
                        stacked = false,
                        labelMaxLines = 2,
                    )
                    row2.addView(rangeCell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                    addView(
                        row2,
                        LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                            topMargin = ui.dp(TWO_ROW_VERTICAL_GAP_DP)
                        },
                    )
                }
            }
            LayoutMode.BALANCE_SINGLE_ROW -> {
                setPadding(0, ui.dp(BALANCE_TOP_PADDING_DP), 0, ui.dp(BOTTOM_PADDING_DP))
                val row = createRow()
                val cells = buildBalanceCells()
                cells.forEachIndexed { index, cell ->
                    cell.visibility = VISIBLE
                    val startPad = if (index == 0) 0 else BALANCE_CELL_PAD_DP
                    val endPad = if (index == cells.lastIndex) 0 else BALANCE_CELL_PAD_DP
                    cell.configurePresentation(
                        alignment = Gravity.CENTER_HORIZONTAL,
                        stacked = true,
                        labelMaxLines = singleRowLabelLines,
                        paddingStartDp = startPad,
                        paddingEndDp = endPad,
                    )
                    row.addView(cell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                }
                addView(row, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            LayoutMode.BALANCE_TWO_ROW -> {
                setPadding(0, ui.dp(BALANCE_TOP_PADDING_DP), 0, ui.dp(BOTTOM_PADDING_DP))
                val cells = buildBalanceCells()
                cells.chunked(2).forEachIndexed { rowIndex, rowCells ->
                    val row = createRow()
                    rowCells.forEachIndexed { colIndex, cell ->
                        cell.visibility = VISIBLE
                        cell.configurePresentation(
                            alignment = Gravity.CENTER_HORIZONTAL,
                            stacked = true,
                            labelMaxLines = 2,
                            paddingStartDp = if (colIndex == 0) 0 else TWO_ROW_HALF_GAP_DP,
                            paddingEndDp = if (colIndex == rowCells.lastIndex) 0 else TWO_ROW_HALF_GAP_DP,
                        )
                        row.addView(cell, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                    }
                    addView(
                        row,
                        LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                            if (rowIndex > 0) topMargin = ui.dp(TWO_ROW_VERTICAL_GAP_DP)
                        },
                    )
                }
            }
        }
    }

    private fun buildBalanceCells(): List<MetricCell> = buildList {
        add(tripCell)
        if (hasPowerSlot) add(powerCell)
        if (showsEfficiencyAndRange) {
            add(efficiencyCell)
            add(rangeCell)
        }
    }

    private fun createRow(): LinearLayout = LinearLayout(context).apply {
        orientation = HORIZONTAL
        gravity = Gravity.TOP
        clipChildren = true
        clipToPadding = true
        isBaselineAligned = false
    }

    private fun detachAllCells() {
        listOf(tripCell, powerCell, efficiencyCell, rangeCell).forEach { cell ->
            (cell.parent as? ViewGroup)?.removeView(cell)
        }
    }

    internal companion object {
        const val METRICS_MIN_HEIGHT_DP = 82
        private const val METRIC_LABEL_SP = 15f
        private const val METRIC_VALUE_SP = 29f
        private const val MIN_METRIC_VALUE_SP = 10
        private const val METRIC_UNIT_SP = 15f
        private const val METRIC_VALUE_LETTER_SPACING = -0.04f
        private const val DRIVE_UNIT_RATIO = 14f / 29f
        // Matches Horizon SVG columns (24..141, 141..268, 268..366) inside 342dp content width.
        private const val DRIVE_TRIP_WEIGHT = 117f
        private const val DRIVE_EFFICIENCY_WEIGHT = 127f
        private const val DRIVE_RANGE_WEIGHT = 98f
        private const val DRIVE_TOP_PADDING_DP = 10
        private const val DRIVE_VALUE_TOP_MARGIN_DP = 8
        private const val BALANCE_TOP_PADDING_DP = 4
        private const val BALANCE_VALUE_TOP_MARGIN_DP = 4
        private const val BALANCE_UNIT_TOP_MARGIN_DP = 2
        private const val BOTTOM_PADDING_DP = 4
        private const val CELL_INNER_GAP_DP = 4
        private const val BALANCE_CELL_PAD_DP = 2
        private const val TWO_ROW_HALF_GAP_DP = 6
        private const val TWO_ROW_VERTICAL_GAP_DP = 12
        private const val TWO_ROW_FONT_SCALE_THRESHOLD = 1.35f
        private const val TWO_ROW_WIDTH_THRESHOLD_DP = 300f
        private const val DEFAULT_PANEL_WIDTH_DP = 342f
    }
}

private fun formatInlineQuantity(value: String, unitRatio: Float, unitColor: Int): CharSequence {
    val boundary = value.lastIndexOf(' ')
    if (boundary < 0) return value
    return SpannableStringBuilder(value).apply {
        setSpan(
            ForegroundColorSpan(unitColor),
            boundary,
            length,
            Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
        )
        setSpan(
            RelativeSizeSpan(unitRatio),
            boundary,
            length,
            Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
        )
    }
}

private fun horizonMediumTypeface(): Typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)

private fun horizonMetricValueTypeface(): Typeface =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        Typeface.create(Typeface.SANS_SERIF, 600, false)
    } else {
        Typeface.create("sans-serif-medium", Typeface.NORMAL)
    }
