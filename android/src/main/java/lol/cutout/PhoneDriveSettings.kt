package lol.cutout

import android.app.Dialog
import android.content.Context
import android.text.InputType
import android.text.method.DigitsKeyListener
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.view.WindowInsets
import android.widget.LinearLayout
import android.widget.ScrollView
import uniffi.cutout_mobile_ffi.MobilePhoneControlException
import uniffi.cutout_mobile_ffi.MobilePhoneControlModeDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveSnapshotDto
import java.math.BigDecimal

/** The dialog owns only the draft. Saving and activating are separate Rust operations. */
internal class PhoneDriveSettings(
    context: Context,
    preview: Boolean,
    private val send: (DriveEvent, (Result<MobilePhoneDriveSnapshotDto>) -> Unit) -> Unit,
    private val closed: (ULong?) -> Unit,
) : Dialog(context) {
    private val ui = CutoutUi(context)
    private val chrome = HorizonScreenChrome
    private val scroll = ScrollView(context)
    private val body = ui.column()
    private val status = ui.text("", 15f, color = HorizonChromeColors.PEACH)
    private var activation: ULong? = null
    private var busy = false

    init {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        val column = ui.column().apply {
            setBackgroundColor(HorizonChromeColors.CANVAS)
            addView(chrome.buildHeader(context, context.getString(R.string.tune_phone_control),
                context.getString(if (preview) R.string.drive_preview else R.string.drive_board),
                HorizonHeaderStyle.DETAIL, onBack = { dismiss() }), LinearLayout.LayoutParams(-1, -2))
        }
        body.setPadding(ui.dp(20), 0, ui.dp(20), ui.dp(20))
        column.addView(body)
        scroll.addView(column)
        scroll.setBackgroundColor(HorizonChromeColors.CANVAS)
        scroll.isFillViewport = true
        scroll.setOnApplyWindowInsetsListener { view, insets ->
            val padding = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime())
            view.setPadding(padding.left, padding.top, padding.right, padding.bottom)
            insets
        }
        setContentView(scroll)
        setOnDismissListener { closed(activation) }
        setOnShowListener {
            window?.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
            load()
        }
    }

    private fun load() {
        body.removeAllViews()
        status.text = context.getString(R.string.drive_loading)
        body.addView(status)
        send(DriveEvent.Open) { result ->
            if (!isShowing) return@send
            result.fold(::showFields) {
                status.text = context.getString(R.string.drive_load_error)
                body.addView(chrome.buildSecondaryButton(context, context.getString(R.string.drive_retry)) { load() })
            }
        }
    }

    private fun showFields(snapshot: MobilePhoneDriveSnapshotDto) {
        body.removeAllViews()
        val modes = listOf(MobilePhoneControlModeDto.DISABLED, MobilePhoneControlModeDto.BUTTONS, MobilePhoneControlModeDto.AREA)
        var mode = snapshot.mode
        val brakes = input(R.string.drive_brake_amps, snapshot.limits.brakeMilliamps, "brake")
        val throttle = input(R.string.drive_throttle_amps, snapshot.limits.throttleMilliamps, "throttle")
        val info = chrome.buildInfoBox(context, "")
        val choice = ui.column()
        body.addView(chrome.buildSectionLabel(context, context.getString(R.string.drive_input_mode)))
        body.addView(choice)
        body.addView(info)
        val fields = ui.row()
        fields.addView(brakes, LinearLayout.LayoutParams(0, -2, 1f))
        fields.addView(View(context), LinearLayout.LayoutParams(ui.dp(12), 1))
        fields.addView(throttle, LinearLayout.LayoutParams(0, -2, 1f))
        body.addView(fields)
        status.visibility = View.GONE
        status.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_ASSERTIVE
        body.addView(status)
        body.addView(ui.space(12))

        fun submit(activate: Boolean) {
            if (busy) return
            busy = true
            setEnabled(body, false)
            val event = DriveEvent.Save(mode, throttle.amps(), brakes.amps())
            send(event) { result ->
                if (!isShowing) return@send
                busy = false
                setEnabled(body, true)
                val saved = result.getOrNull()
                if (saved != null && (!activate || saved.generation != null)) {
                    activation = saved.generation.takeIf { activate }
                    dismiss()
                } else {
                    status.setText(if (result.exceptionOrNull() is MobilePhoneControlException.InvalidLimits)
                        R.string.drive_bad_limits else R.string.drive_save_error)
                    status.visibility = View.VISIBLE
                    status.post { scroll.smoothScrollTo(0, (body.top + status.top - ui.dp(12)).coerceAtLeast(0)) }
                }
            }
        }
        val activate = chrome.buildPrimaryButton(context, context.getString(R.string.drive_activate),
            "drive.activate") { submit(true) }
        val save = chrome.buildSecondaryButton(context, context.getString(R.string.drive_save),
            "drive.save") { submit(false) }
        body.addView(activate)
        body.addView(ui.space(8))
        body.addView(save)
        body.addView(chrome.buildInfoBox(context, context.getString(R.string.drive_limits_note)))
        fun choose(next: MobilePhoneControlModeDto) {
            mode = next
            val labels = listOf(R.string.drive_off, R.string.drive_buttons, R.string.drive_area).map { context.getString(it) }
            choice.removeAllViews()
            val bar = chrome.buildSegmentedBar(context, labels, modes.indexOf(mode)) { choose(modes[it]) }
            modes.forEachIndexed { index, item ->
                bar.getChildAt(index).apply {
                    tag = "drive.mode.$item"
                    isSelected = mode == item
                    minimumHeight = ui.dp(48)
                }
            }
            choice.addView(bar)
            activate.visibility = if (mode == MobilePhoneControlModeDto.DISABLED) View.GONE else View.VISIBLE
            info.setText(when (mode) {
                MobilePhoneControlModeDto.DISABLED -> R.string.drive_off_hint
                MobilePhoneControlModeDto.BUTTONS -> R.string.drive_buttons_hint
                MobilePhoneControlModeDto.AREA -> R.string.drive_area_hint
            })
        }
        choose(mode)
    }

    private class CurrentField(context: Context, label: Int, value: UInt, key: String) : LinearLayout(context) {
        private val separator = java.text.DecimalFormatSymbols.getInstance().decimalSeparator
        fun amps() = field.text.toString().replace(separator, '.').replace(',', '.')
        val field = HorizonScreenChrome.buildInputField(context, context.getString(label),
            BigDecimal.valueOf(value.toLong(), 3).stripTrailingZeros().toPlainString().replace('.', separator), "drive.$key.amps").apply {
            inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL
            keyListener = DecimalKeyListener()
            id = View.generateViewId()
        }

        init {
            orientation = VERTICAL
            addView(HorizonScreenChrome.buildSectionLabel(context, context.getString(label)).apply {
                labelFor = field.id
            })
            field.minimumHeight = (48 * resources.displayMetrics.density).toInt()
            addView(field)
        }

        @Suppress("DEPRECATION")
        private class DecimalKeyListener : DigitsKeyListener(false, true) {
            override fun getAcceptedChars(): CharArray = ACCEPTED

            private companion object {
                val ACCEPTED = charArrayOf('0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '.', ',')
            }
        }
    }

    private fun input(label: Int, value: UInt, key: String): CurrentField = CurrentField(context, label, value, key)

    private fun setEnabled(view: View, enabled: Boolean) {
        view.isEnabled = enabled
        if (view is ViewGroup) for (i in 0 until view.childCount) setEnabled(view.getChildAt(i), enabled)
    }
}
