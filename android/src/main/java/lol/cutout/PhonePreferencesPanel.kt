package lol.cutout

import android.content.Context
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
    private val header: HorizonScreenHeaderView
    private var bindingRecordSwitch = false
    private val recordRow = HorizonScreenChrome.buildToggleRow(
        context = context,
        title = context.getString(R.string.picker_record_on_connect),
        rowTag = "phone.preferences.record_on_connect_row",
        switchTag = "phone.preferences.record_on_connect",
        switchContentDescription = context.getString(R.string.picker_record_on_connect),
        titleBold = true,
        minHeightDp = 52,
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
            subtitle = context.getString(R.string.phone_preferences_subtitle),
            style = HorizonHeaderStyle.DETAIL,
            onBack = onBack,
            bottomPaddingDp = 24,
        )
        header = scaffold.header.apply {
            tag = "phone.preferences.header"
        }
        val body = scaffold.body
        body.addView(recordRow.row)
        body.addView(preferenceRow(R.string.phone_alarm_title, CutoutSymbol.BELL, "phone.preferences.alarms", onPhoneAlarms))
        body.addView(preferenceRow(R.string.ride_display_settings, CutoutSymbol.RIDE, "phone.preferences.ride_display", onRideDisplay))
        setRecordOnConnect(initialRecordOnConnect, initialBusy)
    }

    private fun preferenceRow(titleId: Int, symbol: CutoutSymbol, rowTag: String, action: () -> Unit): View {
        val title = context.getString(titleId)
        return HorizonScreenChrome.buildFlatRow(
            context = context,
            title = title,
            leadingIcon = CutoutIcon(symbol, HorizonChromeColors.PEACH),
            showChevron = true,
            tag = rowTag,
            onClick = action,
        ).apply {
            contentDescription = title
            descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
            for (index in 0 until childCount) getChildAt(index).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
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
