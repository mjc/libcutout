package lol.cutout

import android.content.Context
import android.graphics.Typeface
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout

/** Phone-scoped recording, alarm, and Ride display entry points. */
internal class PhonePreferencesPanel(
    context: Context,
    initialRecordOnConnect: Boolean?,
    initialBusy: Boolean,
    private val onRecordOnConnect: (Boolean) -> Unit,
    private val onPhoneAlarms: () -> Unit,
    private val onRideDisplay: () -> Unit,
    onBack: () -> Unit,
) : LinearLayout(context), HorizonTopInsetTarget {
    private val ui = CutoutUi(context)
    private val header: HorizonScreenHeaderView
    private var bindingRecordSwitch = false
    private val recordRow = HorizonScreenChrome.buildToggleRow(
        context = context,
        title = context.getString(R.string.picker_record_on_connect),
        leadingIcon = CutoutIcon(CutoutSymbol.SETTINGS, HorizonChromeColors.PEACH),
        rowTag = "phone.preferences.record_on_connect_row",
        switchTag = "phone.preferences.record_on_connect",
        switchContentDescription = context.getString(R.string.picker_record_on_connect),
        titleBold = true,
        minHeightDp = 64,
        verticalPaddingDp = 12,
    ) { checked ->
        if (!bindingRecordSwitch) onRecordOnConnect(checked)
    }
    private val recordSwitch = recordRow.toggle

    init {
        orientation = VERTICAL
        setBackgroundColor(HorizonChromeColors.CANVAS)
        val scaffold = HorizonScreenChrome.attachScreenScaffold(
            this,
            title = context.getString(R.string.phone_preferences_title),
            subtitle = context.getString(R.string.phone_preferences_summary),
            style = HorizonHeaderStyle.DETAIL,
            onBack = onBack,
            bottomPaddingDp = 24,
        )
        header = scaffold.header.apply {
            tag = "phone.preferences.header"
        }
        val body = scaffold.body
        body.addView(HorizonScreenChrome.buildSectionLabel(context, context.getString(R.string.tune_on_this_phone)).apply {
            isAccessibilityHeading = true
        }, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = ui.dp(18)
        })
        body.addView(recordRow.row)
        body.addView(
            HorizonScreenChrome.buildFlatRow(
                context = context,
                title = context.getString(R.string.phone_alarm_title),
                subtitle = context.getString(R.string.phone_preferences_alarm_summary),
                leadingIcon = CutoutIcon(CutoutSymbol.SETTINGS, HorizonChromeColors.PEACH),
                showChevron = true,
                tag = "phone.preferences.alarms",
                onClick = onPhoneAlarms,
            ).apply {
                minimumHeight = ui.dp(64)
                setPadding(0, ui.dp(12), 0, ui.dp(12))
                contentDescription = "${context.getString(R.string.phone_alarm_title)}. ${context.getString(R.string.phone_preferences_alarm_summary)}"
                descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
                for (index in 0 until childCount) getChildAt(index).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },
        )
        body.addView(
            HorizonScreenChrome.buildFlatRow(
                context = context,
                title = context.getString(R.string.ride_display_settings),
                subtitle = context.getString(R.string.phone_preferences_display_summary),
                leadingIcon = CutoutIcon(CutoutSymbol.SETTINGS, HorizonChromeColors.PEACH),
                showChevron = true,
                tag = "phone.preferences.ride_display",
                onClick = onRideDisplay,
            ).apply {
                minimumHeight = ui.dp(64)
                setPadding(0, ui.dp(12), 0, ui.dp(12))
                contentDescription = "${context.getString(R.string.ride_display_settings)}. ${context.getString(R.string.phone_preferences_display_summary)}"
                descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
                for (index in 0 until childCount) getChildAt(index).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },
        )
        setRecordOnConnect(initialRecordOnConnect, initialBusy)
    }

    /** Extends the header backdrop into the status-bar inset. */
    override fun setTopInset(px: Int) = header.setTopInset(px)

    fun setRecordOnConnect(enabled: Boolean?, busy: Boolean) {
        bindingRecordSwitch = true
        try {
            recordSwitch.isChecked = enabled == true
            recordSwitch.isEnabled = enabled != null && !busy
        } finally {
            bindingRecordSwitch = false
        }
    }
}
