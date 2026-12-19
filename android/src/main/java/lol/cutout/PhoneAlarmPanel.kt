package lol.cutout

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.provider.Settings
import android.util.Log
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.Switch
import uniffi.cutout_mobile_ffi.MobilePhoneAlarmPreferencesDto

/** Tune-route presentation for the Rust-owned phone alarm settings. */
class PhoneAlarmPanel(
    context: Context,
    private val client: AndroidPhoneAlarmClient,
    private val onRequestNotificationPermission: () -> Unit,
) : LinearLayout(context) {
    /** Optional host hook to show the runtime prompt when eligible without opening Android Settings. */
    internal var onRequestNotificationPermissionIfEligible: (() -> Boolean)? = null

    private val ui = CutoutUi(context)
    private val header = HorizonScreenChrome.buildHeader(
        context,
        context.getString(R.string.phone_alarm_title),
        "",
        HorizonHeaderStyle.DETAIL,
    ).apply {
        subtitleView.tag = "phone-alarm.device-title"
    }
    private val configured = ui.column().apply { tag = "phone-alarm.configured" }
    private val unavailable = HorizonScreenChrome.buildInfoBox(
        context,
        context.getString(R.string.phone_alarm_no_device),
    )
    private val enabled = Switch(context).apply {
        text = context.getString(R.string.phone_alarm_enabled)
        textSize = 16f
        setTextColor(HorizonChromeColors.INK)
        minimumHeight = ui.dp(54)
        setPadding(0, 0, 0, 0)
        tag = "phone-alarm.enabled"
        thumbTintList = ColorStateList(
            arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
            intArrayOf(HorizonChromeColors.BANNER_INK, HorizonChromeColors.INK),
        )
        trackTintList = ColorStateList(
            arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
            intArrayOf(HorizonChromeColors.PEACH, SWITCH_TRACK_OFF),
        )
    }
    private val dutyTitle = HorizonScreenChrome.buildSectionLabel(
        context,
        context.getString(R.string.phone_alarm_pwm_section),
    ).apply {
        setPadding(0, 0, 0, 0)
        isAccessibilityHeading = true
    }
    private val dutyValue = ui.text("", 42f, true, HorizonChromeColors.INK).apply {
        tag = "phone-alarm.pwm-duty.value"
    }
    private val dutySlider = SeekBar(context).apply {
        tag = "phone-alarm.pwm-duty.slider"
        max = MAX_DUTY_PERCENT - MIN_DUTY_PERCENT
        contentDescription = context.getString(R.string.phone_alarm_pwm_section)
        progressTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
        progressBackgroundTintList = ColorStateList.valueOf(HorizonTokens.TRACK)
        thumbTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
    }
    private val dutyMinus = horizonButton("−", primary = false, minHeightDp = 44) { changeDuty(-1) }.apply {
        tag = "phone-alarm.pwm-duty.decrease"
        contentDescription = context.getString(R.string.phone_alarm_decrease_pwm)
    }
    private val dutyPlus = horizonButton("+", primary = false, minHeightDp = 44) { changeDuty(1) }.apply {
        tag = "phone-alarm.pwm-duty.increase"
        contentDescription = context.getString(R.string.phone_alarm_increase_pwm)
    }
    private val headroom = ui.text("", 15f, true, HorizonChromeColors.PEACH).apply {
        tag = "phone-alarm.pwm-headroom.value"
    }
    private val pwmExplanation = ui.text("", 13.5f, color = HorizonChromeColors.MUTED_INK)
    private val sourceExplanationBox = HorizonScreenChrome.buildInfoBox(
        context,
        resolveString(
            context,
            "phone_alarm_source_horizon_explanation",
            "The phone uses ride data. Vehicle warnings are configured separately.",
        ),
        "phone-alarm.source.explanation",
    )
    private val notificationsTitle = ui.text(
        context.getString(R.string.phone_alarm_notifications_section),
        16f,
        true,
        HorizonChromeColors.INK,
    ).apply { isAccessibilityHeading = true }
    private val authorization = ui.text("", 13.5f, color = HorizonChromeColors.MUTED_INK).apply {
        tag = "phone-alarm.notifications.status"
    }
    private val notificationsChevron = ui.icon(CutoutSymbol.CHEVRON, HorizonChromeColors.MUTED_INK, 16)
    private val notificationsRow = ui.row().apply {
        tag = "phone-alarm.notifications.row"
        minimumHeight = ui.dp(56)
        setPadding(0, ui.dp(12), 0, ui.dp(12))
        setBackgroundColor(HorizonChromeColors.CANVAS)
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        isClickable = true
        isFocusable = true
        setOnClickListener { recoverNotificationsPermission() }
    }
    private val requestPermission = horizonButton(
        context.getString(R.string.phone_alarm_request_permission),
        primary = true,
    ) {
        client.notePermissionRequestStarted()
        onRequestNotificationPermission()
    }.apply { tag = "phone-alarm.permission.request" }
    private val openSettings = horizonButton(
        context.getString(R.string.phone_alarm_open_settings),
        primary = false,
    ) {
        openNotificationSettings()
    }.apply { tag = "phone-alarm.permission.settings" }
    private val previewButton = HorizonScreenChrome.buildPrimaryButton(
        context,
        resolveString(context, "phone_alarm_preview_button", "Preview alarm"),
        "phone-alarm.preview",
    ) { showPreview() }
    private val previewCard = ui.column().apply {
        tag = "phone-alarm.preview-card"
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
        setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
        visibility = GONE
    }
    private val previewTitle = ui.text("", 16f, true, HorizonChromeColors.PEACH)
    private val previewBody = ui.text("", 15f, color = HorizonChromeColors.INK)
    private val previewNote = ui.text(
        resolveString(
            context,
            "phone_alarm_preview_note",
            "Preview only. No ride started, no notification sent, and no command sent to your vehicle.",
        ),
        13f,
        color = HorizonChromeColors.MUTED_INK,
    )
    private val previewClose = HorizonScreenChrome.buildSecondaryButton(
        context,
        resolveString(context, "phone_alarm_preview_close", "Close preview"),
        "phone-alarm.preview-close",
        minHeightDp = 48,
    ) { dismissPreview() }
    private val thresholdSection = ui.column().apply {
        setBackgroundColor(HorizonChromeColors.CANVAS)
        setPadding(0, ui.dp(16), 0, ui.dp(16))
        foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
    }
    private val error = ui.text("", 14f, color = ui.red)
    private var latest: PhoneAlarmPresentation = client.currentPresentation()
    private var observer: AutoCloseable? = null
    private var rendering = false
    private var previewVisible = false
    private var balanceVehicleSupported = true

    init {
        orientation = VERTICAL
        setBackgroundColor(HorizonChromeColors.CANVAS)
        setPadding(0, 0, 0, 0)
        addView(header)
        unavailable.visibility = GONE
        addView(unavailable, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
            marginStart = ui.dp(20)
            marginEnd = ui.dp(20)
            topMargin = ui.dp(16)
        })
        configured.setPadding(ui.dp(20), ui.dp(6), ui.dp(20), ui.dp(28))
        addView(configured)

        enabled.foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
        configured.addView(enabled, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

        thresholdSection.addView(dutyTitle)
        thresholdSection.addView(ui.space(6))
        val heroReadout = ui.row().apply {
            gravity = Gravity.BOTTOM
            addView(dutyValue, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
            addView(headroom, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = ui.dp(6)
            })
        }
        thresholdSection.addView(heroReadout, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        thresholdSection.addView(ui.space(8))
        thresholdSection.addView(dutySlider, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        thresholdSection.addView(ui.space(6))
        thresholdSection.addView(pwmExplanation)
        thresholdSection.addView(ui.space(12))
        val controls = ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
            addView(dutyMinus, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(8) })
            addView(dutyPlus, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        }
        thresholdSection.addView(controls, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        configured.addView(thresholdSection, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

        configured.addView(ui.space(14))
        configured.addView(sourceExplanationBox, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

        configured.addView(ui.space(12))
        val notificationLabels = ui.column().apply {
            addView(notificationsTitle)
            addView(ui.space(2))
            addView(authorization)
        }
        notificationsRow.addView(ui.icon(CutoutSymbol.BELL, HorizonChromeColors.PEACH, 22))
        notificationsRow.addView(
            notificationLabels,
            LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = ui.dp(12) },
        )
        notificationsRow.addView(notificationsChevron)
        configured.addView(notificationsRow, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

        requestPermission.visibility = GONE
        openSettings.visibility = GONE
        configured.addView(requestPermission, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
            topMargin = ui.dp(12)
        })
        configured.addView(openSettings, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
            topMargin = ui.dp(10)
        })

        configured.addView(ui.space(16))
        configured.addView(previewButton, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        configured.addView(ui.space(12))

        previewCard.addView(previewTitle)
        previewCard.addView(ui.space(4))
        previewCard.addView(previewBody)
        previewCard.addView(ui.space(6))
        previewCard.addView(previewNote)
        previewCard.addView(ui.space(12))
        previewCard.addView(previewClose, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        configured.addView(previewCard, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

        configured.addView(error, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
            topMargin = ui.dp(8)
        })

        dutySlider.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                if (rendering || !fromUser) return
                val next = (progress + MIN_DUTY_PERCENT).coerceIn(MIN_DUTY_PERCENT, MAX_DUTY_PERCENT)
                val current = latest.preferences?.pwmDutyPercent?.toInt()
                if (next != current) client.setPwmDutyPercent(next)
            }

            override fun onStartTrackingTouch(seekBar: SeekBar?) = Unit
            override fun onStopTrackingTouch(seekBar: SeekBar?) = Unit
        })

        enabled.setOnCheckedChangeListener { _, checked ->
            if (rendering) return@setOnCheckedChangeListener
            if (checked && !latest.canSchedule) {
                client.enableAfterAuthorization()
                val ifEligible = onRequestNotificationPermissionIfEligible
                if (ifEligible != null) {
                    if (ifEligible()) {
                        client.notePermissionRequestStarted()
                        render(latest)
                    } else {
                        client.setEnabled(true)
                    }
                } else if (latest.permissionRequestAvailable) {
                    client.notePermissionRequestStarted()
                    render(latest)
                    onRequestNotificationPermission()
                } else {
                    client.setEnabled(true)
                }
            } else client.setEnabled(checked)
        }
        render(latest)
    }

    private fun horizonButton(label: String, primary: Boolean, minHeightDp: Int = 50, onClick: () -> Unit): Button =
        Button(context).apply {
            text = label
            textSize = 16f
            isAllCaps = false
            includeFontPadding = false
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            setTextColor(if (primary) HorizonChromeColors.BANNER_INK else HorizonChromeColors.INK)
            minHeight = ui.dp(minHeightDp)
            minimumHeight = ui.dp(minHeightDp)
            minWidth = 0
            minimumWidth = 0
            setPadding(ui.dp(16), ui.dp(10), ui.dp(16), ui.dp(10))
            elevation = 0f
            stateListAnimator = null
            background = HorizonScreenChrome.clickableBackground(
                context,
                if (primary) HorizonChromeColors.PEACH else HorizonChromeColors.SECONDARY_BUTTON_FILL,
                14f,
            )
            setOnClickListener { onClick() }
        }

    /** Controls visibility of PWM duty threshold controls and alarm preview for non-balance vehicles. */
    fun setBalanceVehicleSupported(supported: Boolean) {
        if (balanceVehicleSupported == supported) return
        balanceVehicleSupported = supported
        if (!supported) previewVisible = false
        render(latest)
    }

    fun render(value: PhoneAlarmPresentation) {
        latest = value
        val settings = value.preferences
        rendering = true
        try {
            val hasSettings = settings != null
            val showPwm = hasSettings && balanceVehicleSupported
            unavailable.visibility = if (hasSettings) GONE else VISIBLE
            configured.visibility = if (hasSettings) VISIBLE else GONE
            thresholdSection.visibility = if (showPwm) VISIBLE else GONE
            previewButton.visibility = if (showPwm) VISIBLE else GONE
            val label = value.deviceLabel.orEmpty()
            header.updateSubtitle(label.ifBlank { context.getString(R.string.phone_alarm_summary) })
            if (!showPwm) previewVisible = false
            settings?.let { renderPreferences(it) }
            authorization.text = context.getString(authorizationString(value.authorization))
            val needsRecovery = value.permissionRequestAvailable ||
                value.authorization == AndroidPhoneAlarmAuthorization.DISABLED
            notificationsRow.isClickable = needsRecovery
            notificationsRow.background = if (needsRecovery) {
                HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.CANVAS, 0f, 0x22FFF5E8)
            } else {
                HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
            }
            notificationsChevron.visibility = if (needsRecovery) VISIBLE else GONE
            requestPermission.visibility = if (value.permissionRequestAvailable) VISIBLE else GONE
            openSettings.visibility = if (value.authorization == AndroidPhoneAlarmAuthorization.DISABLED) VISIBLE else GONE
            previewCard.visibility = if (showPwm && previewVisible) VISIBLE else GONE
            error.text = value.error.orEmpty()
            error.visibility = if (value.error.isNullOrBlank()) GONE else VISIBLE
        } finally { rendering = false }
    }

    private fun renderPreferences(settings: MobilePhoneAlarmPreferencesDto) {
        val duty = settings.pwmDutyPercent.toInt().coerceIn(MIN_DUTY_PERCENT, MAX_DUTY_PERCENT)
        val remaining = settings.pwmHeadroomPercent.toInt().coerceIn(0, 99)
        enabled.isChecked = settings.enabled
        enabled.isEnabled = true
        dutyValue.text = context.getString(R.string.phone_alarm_percent, duty)
        dutyValue.contentDescription = context.getString(R.string.phone_alarm_pwm_duty_value, duty)
        val sliderProgress = duty - MIN_DUTY_PERCENT
        if (dutySlider.progress != sliderProgress) dutySlider.progress = sliderProgress
        headroom.text = resolveString(
            context,
            "phone_alarm_headroom_remaining_short",
            "%1\$d%% headroom remaining",
        ).let { pattern ->
            if (pattern.contains("%1\$d")) String.format(pattern, remaining)
            else context.getString(R.string.phone_alarm_pwm_headroom_value, remaining)
        }
        pwmExplanation.text = context.getString(R.string.phone_alarm_pwm_explanation, duty, remaining)
        dutyMinus.isEnabled = duty > MIN_DUTY_PERCENT
        dutyPlus.isEnabled = duty < MAX_DUTY_PERCENT
        previewTitle.text = context.getString(R.string.phone_alarm_notification_pwm_title)
        previewBody.text = context.getString(R.string.phone_alarm_notification_pwm_body, duty, remaining)
    }

    private fun changeDuty(delta: Int) {
        val current = latest.preferences?.pwmDutyPercent?.toInt() ?: return
        val next = (current + delta).coerceIn(MIN_DUTY_PERCENT, MAX_DUTY_PERCENT)
        if (next != current) client.setPwmDutyPercent(next)
    }

    private fun showPreview() {
        if (latest.preferences == null || !balanceVehicleSupported) return
        previewVisible = true
        render(latest)
    }

    private fun dismissPreview() {
        previewVisible = false
        render(latest)
    }

    private fun recoverNotificationsPermission() {
        if (latest.permissionRequestAvailable) {
            client.notePermissionRequestStarted()
            onRequestNotificationPermission()
        } else if (latest.authorization == AndroidPhoneAlarmAuthorization.DISABLED) {
            openNotificationSettings()
        }
    }

    private fun authorizationString(value: AndroidPhoneAlarmAuthorization): Int = when (value) {
        AndroidPhoneAlarmAuthorization.UNAVAILABLE -> R.string.phone_alarm_authorization_unavailable
        AndroidPhoneAlarmAuthorization.NOT_REQUESTED -> R.string.phone_alarm_authorization_not_requested
        AndroidPhoneAlarmAuthorization.DISABLED -> R.string.phone_alarm_authorization_denied
        AndroidPhoneAlarmAuthorization.ALERTS_AND_SOUND -> R.string.phone_alarm_authorization_alerts_and_sound
        AndroidPhoneAlarmAuthorization.ALERTS_NO_SOUND -> R.string.phone_alarm_authorization_alerts_no_sound
    }

    private fun openNotificationSettings() {
        val intent = Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).apply {
            putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        try {
            context.startActivity(intent)
        } catch (error: ActivityNotFoundException) {
            Log.w(TAG, "Notification settings activity unavailable", error)
        }
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        observer?.close()
        observer = client.addObserver(::render)
    }

    override fun onDetachedFromWindow() {
        observer?.close()
        observer = null
        super.onDetachedFromWindow()
    }

    fun dispose() {
        observer?.close()
        observer = null
    }

    @Suppress("DiscouragedApi") // Resolves Wave 2 string keys until added to strings.xml.
    private fun resolveString(context: Context, name: String, fallback: String): String {
        val id = context.resources.getIdentifier(name, "string", context.packageName)
        return if (id != 0) context.getString(id) else fallback
    }

    private companion object {
        const val TAG = "PhoneAlarmPanel"
        const val MIN_DUTY_PERCENT = 1
        const val MAX_DUTY_PERCENT = 100
        const val SWITCH_TRACK_OFF = 0xFF50495C.toInt()
    }
}
