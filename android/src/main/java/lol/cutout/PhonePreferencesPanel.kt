package lol.cutout

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.LinearLayout
import android.widget.Switch

/** Phone-scoped recording, alarm, and Ride display entry points. */
internal class PhonePreferencesPanel(
    context: Context,
    initialRecordOnConnect: Boolean?,
    initialBusy: Boolean,
    private val onRecordOnConnect: (Boolean) -> Unit,
    private val onPhoneAlarms: () -> Unit,
    private val onRideDisplay: () -> Unit,
    onBack: () -> Unit,
) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private var bindingRecordSwitch = false
    private val recordSwitch = Switch(context).apply {
        tag = "phone.preferences.record_on_connect"
        contentDescription = context.getString(R.string.picker_record_on_connect)
        minHeight = ui.dp(48)
        minimumHeight = ui.dp(48)
        minWidth = ui.dp(48)
        minimumWidth = ui.dp(48)
        thumbTintList = ColorStateList(
            arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
            intArrayOf(0xFF160F20.toInt(), HorizonChromeColors.INK),
        )
        trackTintList = ColorStateList(
            arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
            intArrayOf(HorizonChromeColors.PEACH, 0xFF403548.toInt()),
        )
        setOnCheckedChangeListener { _, checked ->
            if (!bindingRecordSwitch) onRecordOnConnect(checked)
        }
    }

    init {
        orientation = VERTICAL
        setBackgroundColor(HorizonChromeColors.CANVAS)
        setPadding(ui.dp(20), 0, ui.dp(20), ui.dp(24))
        val header = HorizonScreenChrome.buildHeader(
            context,
            context.getString(R.string.phone_preferences_title),
            context.getString(R.string.phone_preferences_summary),
            HorizonHeaderStyle.DETAIL,
            onBack = onBack,
        )
        header.tag = "phone.preferences.header"
        addView(header, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            leftMargin = -ui.dp(20)
            rightMargin = -ui.dp(20)
        })
        addView(HorizonScreenChrome.buildSectionLabel(context, context.getString(R.string.tune_on_this_phone)).apply {
            isAccessibilityHeading = true
        }, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = ui.dp(18)
        })
        addView(buildRecordRow())
        addView(buildNavigationRow(
            context.getString(R.string.phone_alarm_title),
            context.getString(R.string.phone_preferences_alarm_summary),
            "phone.preferences.alarms",
            onPhoneAlarms,
        ))
        addView(buildNavigationRow(
            context.getString(R.string.ride_display_settings),
            context.getString(R.string.phone_preferences_display_summary),
            "phone.preferences.ride_display",
            onRideDisplay,
        ))
        setRecordOnConnect(initialRecordOnConnect, initialBusy)
    }

    fun setRecordOnConnect(enabled: Boolean?, busy: Boolean) {
        bindingRecordSwitch = true
        try {
            recordSwitch.isChecked = enabled == true
            recordSwitch.isEnabled = enabled != null && !busy
        } finally {
            bindingRecordSwitch = false
        }
    }

    private fun buildRecordRow(): View = row("phone.preferences.record_on_connect_row").apply {
        addView(ui.icon(CutoutSymbol.SETTINGS, HorizonChromeColors.PEACH, 22))
        addView(ui.text(context.getString(R.string.picker_record_on_connect), 16f, true),
            LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = ui.dp(12); marginEnd = ui.dp(8) })
        addView(recordSwitch)
    }

    private fun buildNavigationRow(title: String, subtitle: String, tagName: String, action: () -> Unit): View = row(tagName).apply {
        isClickable = true
        isFocusable = true
        contentDescription = "$title. $subtitle"
        accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = Button::class.java.name
            }
        }
        descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
        addView(ui.icon(CutoutSymbol.SETTINGS, HorizonChromeColors.PEACH, 22))
        addView(ui.column().apply {
            setPadding(ui.dp(12), 0, ui.dp(8), 0)
            addView(ui.text(title, 16f, true))
            addView(ui.text(subtitle, 13.5f, color = HorizonChromeColors.MUTED_INK))
        }, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK, 16))
        for (index in 0 until childCount) getChildAt(index).importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        setOnClickListener { action() }
    }

    private fun row(tagName: String) = LinearLayout(context).apply {
        tag = tagName
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = ui.dp(64)
        setPadding(0, ui.dp(12), 0, ui.dp(12))
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
    }
}
