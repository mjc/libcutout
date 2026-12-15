package lol.cutout

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.res.ColorStateList
import android.provider.Settings
import android.util.Log
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import uniffi.cutout_mobile_ffi.MobilePhoneAlarmPreferencesDto

/** Tune-route presentation for the Rust-owned phone alarm settings. */
class PhoneAlarmPanel(
    context: Context,
    private val client: AndroidPhoneAlarmClient,
    private val onRequestNotificationPermission: () -> Unit,
) : LinearLayout(context) {
    private val ui = CutoutUi(context)
    private val configured = ui.column().apply { tag = "phone-alarm.configured" }
    private val title = ui.text(context.getString(R.string.phone_alarm_title), 28f, true).apply {
        isAccessibilityHeading = true
    }
    private val deviceTitle = ui.text("", 15f, color = ui.muted).apply {
        tag = "phone-alarm.device-title"
    }
    private val summary = ui.text(context.getString(R.string.phone_alarm_summary), 15f, color = ui.muted)
    private val unavailable = ui.text(context.getString(R.string.phone_alarm_no_device), 15f, color = ui.muted)
    private val enabled = Switch(context).apply {
        text = context.getString(R.string.phone_alarm_enabled)
        textSize = 17f
        setTextColor(ui.foreground)
        minimumHeight = ui.dp(48)
        tag = "phone-alarm.enabled"
        thumbTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
        trackTintList = ColorStateList(
            arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
            intArrayOf(HorizonChromeColors.PEACH, HorizonChromeColors.DIVIDER),
        )
    }
    private val dutyTitle = ui.text(context.getString(R.string.phone_alarm_pwm_section), 14f, true, HorizonChromeColors.PEACH).apply { isAccessibilityHeading = true }
    private val dutyValue = ui.text("", 32f, true).apply {
        tag = "phone-alarm.pwm-duty.value"
    }
    private val dutySlider = SeekBar(context).apply {
        tag = "phone-alarm.pwm-duty.slider"
        max = MAX_DUTY_PERCENT - MIN_DUTY_PERCENT
        contentDescription = context.getString(R.string.phone_alarm_pwm_section)
        progressTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
        thumbTintList = ColorStateList.valueOf(HorizonChromeColors.PEACH)
    }
    private val dutyMinus = ui.action("−") { changeDuty(-1) }.apply {
        tag = "phone-alarm.pwm-duty.decrease"
        contentDescription = context.getString(R.string.phone_alarm_decrease_pwm)
    }
    private val dutyPlus = ui.action("+") { changeDuty(1) }.apply {
        tag = "phone-alarm.pwm-duty.increase"
        contentDescription = context.getString(R.string.phone_alarm_increase_pwm)
    }
    private val headroom = ui.text("", 15f, color = ui.muted).apply {
        tag = "phone-alarm.pwm-headroom.value"
    }
    private val pwmExplanation = ui.text("", 14f, color = ui.muted)
    private val sourceExplanation = ui.text(
        resolveString(
            context,
            "phone_alarm_source_horizon_explanation",
            "The phone uses ride data. Vehicle warnings are configured separately.",
        ),
        14f,
        color = ui.muted,
    ).apply { tag = "phone-alarm.source.explanation" }
    private val notificationsTitle = ui.text(
        context.getString(R.string.phone_alarm_notifications_section),
        17f,
        true,
    ).apply { isAccessibilityHeading = true }
    private val authorization = ui.text("", 14f, color = ui.muted).apply {
        tag = "phone-alarm.notifications.status"
    }
    private val notificationsChevron = ui.icon(CutoutSymbol.CHEVRON, ui.muted, 16)
    private val notificationsRow = ui.row().apply {
        tag = "phone-alarm.notifications.row"
        minimumHeight = ui.dp(48)
        isClickable = true
        isFocusable = true
        setOnClickListener { recoverNotificationsPermission() }
    }
    private val requestPermission = ui.action(context.getString(R.string.phone_alarm_request_permission), primary = true) {
        client.notePermissionRequestStarted()
        onRequestNotificationPermission()
    }.apply { tag = "phone-alarm.permission.request" }
    private val openSettings = ui.action(context.getString(R.string.phone_alarm_open_settings)) {
        openNotificationSettings()
    }.apply { tag = "phone-alarm.permission.settings" }
    private val previewButton = HorizonScreenChrome.buildPrimaryButton(context, resolveString(context, "phone_alarm_preview_button", "Preview alarm"), "phone-alarm.preview") { showPreview() }.apply { tag = "phone-alarm.preview" }
    private val previewCard = ui.column().apply {
        tag = "phone-alarm.preview-card"
        background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
        setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
        visibility = GONE
    }
    private val previewTitle = ui.text("", 17f, true)
    private val previewBody = ui.text("", 15f)
    private val previewNote = ui.text(
        resolveString(
            context,
            "phone_alarm_preview_note",
            "Preview only. No ride started, no notification sent, and no command sent to your vehicle.",
        ),
        13f,
        color = ui.muted,
    )
    private val previewClose = ui.action(
        resolveString(context, "phone_alarm_preview_close", "Close preview"),
    ) { dismissPreview() }.apply { tag = "phone-alarm.preview-close" }
    private val error = ui.text("", 14f, color = ui.red)
    private var latest: PhoneAlarmPresentation = client.currentPresentation()
    private var observer: AutoCloseable? = null
    private var rendering = false
    private var previewVisible = false

    init {
        orientation = VERTICAL
        setBackgroundColor(HorizonChromeColors.CANVAS)
        setPadding(0, 0, 0, 0)
        addView(HorizonScreenChrome.buildHeader(context, context.getString(R.string.phone_alarm_title), "", HorizonHeaderStyle.DETAIL))
        addView(ui.space(4))
        addView(deviceTitle)
        addView(ui.space(4))
        addView(summary)
        addView(ui.space(20))
        addView(unavailable)
        unavailable.visibility = GONE
        addView(configured)

        addCard(listOf(enabled))
        configured.addView(ui.space(18))

        val thresholdCard = ui.column().apply {
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
            setPadding(ui.dp(16), ui.dp(14), ui.dp(16), ui.dp(14))
        }
        thresholdCard.addView(dutyTitle)
        thresholdCard.addView(ui.space(6))
        thresholdCard.addView(dutyValue)
        thresholdCard.addView(ui.space(6))
        thresholdCard.addView(dutySlider, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        thresholdCard.addView(ui.space(6))
        thresholdCard.addView(headroom)
        thresholdCard.addView(ui.space(4))
        thresholdCard.addView(pwmExplanation)
        thresholdCard.addView(ui.space(10))
        val controls = ui.row().apply {
            gravity = Gravity.CENTER_VERTICAL
            addView(dutyMinus, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ui.dp(8) })
            addView(dutyPlus, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        }
        thresholdCard.addView(controls, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        configured.addView(thresholdCard, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

        configured.addView(ui.space(14))
        addCard(listOf(sourceExplanation))

        configured.addView(ui.space(16))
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
        addCard(listOf(notificationsRow, requestPermission, openSettings))

        configured.addView(ui.space(18))
        previewButton.apply {
            minimumHeight = ui.dp(56)
            setTextColor(HorizonChromeColors.BANNER_INK)
            background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.PEACH, 14f)
        }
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

        addView(error)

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
                render(latest)
                if (latest.permissionRequestAvailable) {
                    client.enableAfterAuthorization()
                    client.notePermissionRequestStarted()
                    onRequestNotificationPermission()
                } else openNotificationSettings()
            } else client.setEnabled(checked)
        }
        render(latest)
    }

    fun render(value: PhoneAlarmPresentation) {
        latest = value
        val settings = value.preferences
        rendering = true
        try {
            val hasSettings = settings != null
            unavailable.visibility = if (hasSettings) GONE else VISIBLE
            configured.visibility = if (hasSettings) VISIBLE else GONE
            val label = value.deviceLabel.orEmpty()
            deviceTitle.text = label
            deviceTitle.visibility = if (label.isBlank()) GONE else VISIBLE
            summary.visibility = if (hasSettings && label.isNotBlank()) GONE else VISIBLE
            if (!hasSettings) previewVisible = false
            settings?.let { renderPreferences(it) }
            authorization.text = context.getString(authorizationString(value.authorization))
            val needsRecovery = value.permissionRequestAvailable ||
                value.authorization == AndroidPhoneAlarmAuthorization.DISABLED
            notificationsRow.isClickable = needsRecovery
            notificationsChevron.visibility = if (needsRecovery) VISIBLE else GONE
            requestPermission.visibility = if (value.permissionRequestAvailable) VISIBLE else GONE
            openSettings.visibility = if (value.authorization == AndroidPhoneAlarmAuthorization.DISABLED) VISIBLE else GONE
            previewCard.visibility = if (hasSettings && previewVisible) VISIBLE else GONE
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
        if (latest.preferences == null) return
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

    private fun addCard(children: List<View>) {
        val card = ui.column().apply {
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.INFO_CARD_FILL, radiusDp = 14f)
            setPadding(ui.dp(16), ui.dp(10), ui.dp(16), ui.dp(10))
        }
        children.forEachIndexed { index, child ->
            if (index > 0) card.addView(ui.space(8))
            card.addView(child, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        }
        configured.addView(card, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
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
    }
}
