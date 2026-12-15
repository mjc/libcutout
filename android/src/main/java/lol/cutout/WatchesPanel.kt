package lol.cutout

import android.Manifest
import android.app.NotificationManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.google.android.gms.wearable.CapabilityClient
import com.google.android.gms.wearable.Wearable

/** Report reachable CutOut companions separately from phone pairing and vehicle telemetry. */
internal class WatchesPanel(
    context: Context,
    private val app: CutoutApplication,
    private val openAlarms: () -> Unit,
    private val checkWearOs: ((Result<Boolean>) -> Unit) -> Unit = { callback ->
        Wearable.getCapabilityClient(context)
            .getCapability("cutout_ride_v1", CapabilityClient.FILTER_REACHABLE)
            .addOnCompleteListener { result ->
                if (!result.isSuccessful) {
                    callback(Result.failure(result.exception ?: IllegalStateException("Wear OS check failed")))
                } else {
                    callback(Result.success(result.result.nodes.isNotEmpty()))
                }
            }
    },
    private val checkGarmin: ((Result<Boolean>) -> Unit) -> Unit = { callback ->
        callback(Result.success(app.garminConnected))
    },
    private val hasNotificationPermission: () -> Boolean = {
        val granted = context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
        val enabled = context.getSystemService(NotificationManager::class.java)?.areNotificationsEnabled() != false
        granted && enabled
    },
    private val openNotificationSettings: () -> Unit = {
        try {
            context.startActivity(
                Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                    .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        } catch (error: ActivityNotFoundException) {
            Log.w(TAG, "Unable to open notification settings", error)
        }
    },
    private val openGarminConnect: () -> Unit = {
        val launchIntent = context.packageManager.getLaunchIntentForPackage(GARMIN_CONNECT_PACKAGE)
            ?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        try {
            if (launchIntent != null) {
                context.startActivity(launchIntent)
            } else {
                context.startActivity(
                    Intent(
                        Intent.ACTION_VIEW,
                        Uri.parse("https://play.google.com/store/apps/details?id=$GARMIN_CONNECT_PACKAGE"),
                    ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                )
            }
        } catch (error: ActivityNotFoundException) {
            Log.w(TAG, "Unable to open Garmin Connect", error)
        }
    },
) : ScrollView(context) {
    private enum class WatchState { NOT_CONNECTED, CONNECTED, ERROR }

    private data class WatchCardViews(
        val status: TextView,
        val checkingBadge: TextView,
        val errorBanner: TextView,
        val recoveryRow: LinearLayout,
        val retryButton: Button,
        val secondaryButton: Button,
    )

    private val ui = WatchPanelChrome(context)
    private val page = ui.column()
    private val wearCard: WatchCardViews
    private val garminCard: WatchCardViews
    private var wearState = WatchState.NOT_CONNECTED
    private var garminState = if (app.garminConnected) WatchState.CONNECTED else WatchState.NOT_CONNECTED
    private var wearChecking = false
    private var garminChecking = false
    private var wearErrorMessage: String? = null
    private var garminErrorMessage: String? = null
    private var generation = 0L

    init {
        tag = "watches.screen"
        setBackgroundColor(HorizonChromeColors.CANVAS)
        isFillViewport = true
        page.setPadding(0, 0, 0, ui.dp(24))
        addView(page)

        page.addView(HorizonScreenChrome.buildHeader(context, context.getString(R.string.watches_title), "Companion devices", HorizonHeaderStyle.DETAIL))
        page.addView(ui.space(10))
        page.addView(LinearLayout(context).apply {
            gravity = android.view.Gravity.CENTER
            orientation = LinearLayout.VERTICAL
            minimumHeight = ui.dp(160)
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, HorizonChromeColors.INPUT_BORDER, 30f, 3f)
            addView(TextView(context).apply {
                text = "28.4"
                textSize = 36f
                typeface = android.graphics.Typeface.create("sans-serif", android.graphics.Typeface.BOLD)
                setTextColor(HorizonChromeColors.INK)
            })
            addView(TextView(context).apply { text = "mph"; textSize = 13f; setTextColor(HorizonChromeColors.MUTED_INK) })
            addView(TextView(context).apply {
                text = "58% headroom"
                textSize = 14f
                typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
                setTextColor(HorizonChromeColors.PEACH)
                setPadding(0, ui.dp(7), 0, 0)
            })
        }, LinearLayout.LayoutParams(ui.dp(128), ui.dp(160)).apply {
            gravity = android.view.Gravity.CENTER_HORIZONTAL
            bottomMargin = ui.dp(18)
        })

        wearCard = addCompanionCard(
            cardTag = "watches.wear.card",
            prefix = "watches.wear",
            nameRes = R.string.watches_wear,
            instructionsRes = R.string.watches_wear_help,
            secondaryLabelRes = R.string.watches_allow_notifications,
            onRetry = ::refreshWearOnly,
            onSecondary = openNotificationSettings,
        )
        page.addView(ui.space(14))

        garminCard = addCompanionCard(
            cardTag = "watches.garmin.card",
            prefix = "watches.garmin",
            nameRes = R.string.watches_garmin,
            instructionsRes = R.string.watches_garmin_guidance,
            secondaryLabelRes = R.string.watches_open_garmin_connect,
            onRetry = ::refreshGarminOnly,
            onSecondary = openGarminConnect,
        )
        page.addView(ui.space(14))

        page.addView(
            ui.navigationRow(context.getString(R.string.phone_alarm_title), CutoutSymbol.BELL, openAlarms).apply {
                tag = "watches.alarms"
                background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
            },
        )
        page.addView(ui.space(18))
        page.addView(
            HorizonScreenChrome.buildPrimaryButton(context, context.getString(R.string.watches_refresh), tag = "watches.refresh") { refresh() },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        renderCards()
    }

    private fun addCompanionCard(
        cardTag: String,
        prefix: String,
        nameRes: Int,
        instructionsRes: Int,
        secondaryLabelRes: Int,
        onRetry: () -> Unit,
        onSecondary: () -> Unit,
    ): WatchCardViews {
        val card = ui.column().apply {
            tag = cardTag
            setPadding(0, ui.dp(12), 0, ui.dp(12))
            background = HorizonScreenChrome.roundedDrawable(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
        }
        val status = ui.text("", 15f, true).apply {
            tag = "$prefix.status"
            accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
        }
        val checkingBadge = ui.text(context.getString(R.string.watches_checking_badge), 12f, true, HorizonChromeColors.PEACH).apply {
            tag = "$prefix.checking"
            visibility = View.GONE
            setPadding(ui.dp(8), 0, 0, 0)
        }
        card.addView(
            ui.row().apply {
                addView(
                    ui.text(context.getString(nameRes), 18f, true).apply { isAccessibilityHeading = true },
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
                addView(status)
                addView(checkingBadge)
            },
        )
        card.addView(ui.space(8))
        val errorBanner = ui.text("", 13f, color = 0xFFFF8A8A.toInt()).apply {
            tag = "$prefix.error"
            visibility = View.GONE
        }
        card.addView(errorBanner)
        card.addView(HorizonScreenChrome.buildInfoBox(context, context.getString(instructionsRes)))
        card.addView(ui.space(10))

        val retryButton = ui.action(context.getString(R.string.watches_retry_check)) { onRetry() }.apply {
            tag = "$prefix.retry"
        }
        val secondaryButton = ui.action(context.getString(secondaryLabelRes)) { onSecondary() }.apply {
            tag = "$prefix.recovery"
        }
        val recoveryRow = ui.row().apply {
            addView(
                secondaryButton,
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            addView(
                retryButton,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    marginStart = ui.dp(8)
                },
            )
        }
        card.addView(recoveryRow)
        page.addView(card, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        page.addView(HorizonScreenChrome.buildDivider(context))
        return WatchCardViews(status, checkingBadge, errorBanner, recoveryRow, retryButton, secondaryButton)
    }

    fun refresh() {
        val request = ++generation
        refreshWear(request)
        refreshGarmin(request)
    }

    private fun refreshWearOnly() {
        refreshWear(++generation)
    }

    private fun refreshGarminOnly() {
        refreshGarmin(++generation)
    }

    private fun refreshWear(request: Long) {
        wearChecking = true
        wearErrorMessage = null
        renderCards()
        checkWearOs { result ->
            if (request != generation) return@checkWearOs
            wearChecking = false
            result.onSuccess { connected ->
                wearState = if (connected) WatchState.CONNECTED else WatchState.NOT_CONNECTED
                wearErrorMessage = null
            }.onFailure { error ->
                wearState = WatchState.ERROR
                wearErrorMessage = error.message?.takeIf(String::isNotBlank)
                    ?: context.getString(R.string.watches_check_failed)
            }
            renderCards()
        }
    }

    private fun refreshGarmin(request: Long) {
        garminChecking = true
        garminErrorMessage = null
        renderCards()
        checkGarmin { result ->
            if (request != generation) return@checkGarmin
            garminChecking = false
            result.onSuccess { connected ->
                garminState = if (connected) WatchState.CONNECTED else WatchState.NOT_CONNECTED
                garminErrorMessage = null
            }.onFailure { error ->
                garminState = WatchState.ERROR
                garminErrorMessage = error.message?.takeIf(String::isNotBlank)
                    ?: context.getString(R.string.watches_check_failed)
            }
            renderCards()
        }
    }

    private fun renderCards() {
        renderCard(
            views = wearCard,
            state = wearState,
            checking = wearChecking,
            errorMessage = wearErrorMessage,
            showSecondary = !hasNotificationPermission(),
        )
        renderCard(
            views = garminCard,
            state = garminState,
            checking = garminChecking,
            errorMessage = garminErrorMessage,
            showSecondary = garminState != WatchState.CONNECTED,
        )
    }

    private fun renderCard(
        views: WatchCardViews,
        state: WatchState,
        checking: Boolean,
        errorMessage: String?,
        showSecondary: Boolean,
    ) {
        // Retain the last known association status while a refresh is in flight.
        val statusRes = when (state) {
            WatchState.CONNECTED -> R.string.connected
            WatchState.NOT_CONNECTED -> R.string.watches_not_connected
            WatchState.ERROR -> R.string.watches_check_failed
        }
        views.status.setText(statusRes)
        views.status.setTextColor(
            when (state) {
                WatchState.CONNECTED -> HorizonChromeColors.PEACH
                WatchState.NOT_CONNECTED -> HorizonChromeColors.MUTED_INK
                WatchState.ERROR -> 0xFFFF8A8A.toInt()
            },
        )
        views.checkingBadge.visibility = if (checking) View.VISIBLE else View.GONE
        views.errorBanner.text = errorMessage.orEmpty()
        views.errorBanner.visibility = if (errorMessage.isNullOrBlank()) View.GONE else View.VISIBLE

        val showRetry = !checking && (state == WatchState.ERROR || state == WatchState.NOT_CONNECTED)
        views.secondaryButton.visibility = if (showSecondary) View.VISIBLE else View.GONE
        views.retryButton.visibility = if (showRetry) View.VISIBLE else View.GONE
        views.recoveryRow.visibility = if (showSecondary || showRetry) View.VISIBLE else View.GONE
    }

    override fun onDetachedFromWindow() {
        generation++
        super.onDetachedFromWindow()
    }

    private companion object {
        const val TAG = "CutoutWatchesPanel"
        const val GARMIN_CONNECT_PACKAGE = "com.garmin.android.apps.connectmobile"
    }
}


/** Small Horizon-only view helpers for the Watches route. */
private class WatchPanelChrome(private val context: Context) {
    fun dp(value: Int): Int = (value * context.resources.displayMetrics.density).toInt()
    fun column() = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
    fun row() = LinearLayout(context).apply { orientation = LinearLayout.HORIZONTAL; gravity = android.view.Gravity.CENTER_VERTICAL }
    fun space(height: Int) = View(context).apply { layoutParams = LinearLayout.LayoutParams(1, dp(height)) }
    fun text(value: String, size: Float, bold: Boolean = false, color: Int = HorizonChromeColors.INK) = TextView(context).apply {
        text = value; textSize = size; setTextColor(color)
        if (bold) typeface = android.graphics.Typeface.create("sans-serif", android.graphics.Typeface.BOLD)
    }
    fun action(label: String, onClick: () -> Unit): Button = Button(context).apply {
        text = label
        textSize = 14f
        setTextColor(HorizonChromeColors.INK)
        minHeight = dp(44)
        background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.SECONDARY_BUTTON_FILL, 12f)
        setOnClickListener { onClick() }
    }
    fun navigationRow(label: String, symbol: CutoutSymbol, onClick: () -> Unit) = HorizonScreenChrome.buildFlatRow(
        context, label, leadingIcon = CutoutIcon(symbol, HorizonChromeColors.PEACH), showChevron = true, onClick = onClick,
    )
}
