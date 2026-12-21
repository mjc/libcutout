package lol.cutout

import android.Manifest
import android.app.NotificationManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.net.Uri
import android.provider.Settings
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.api.ApiException
import com.google.android.gms.common.api.CommonStatusCodes
import com.google.android.gms.wearable.CapabilityClient
import com.google.android.gms.wearable.Wearable
import java.util.Locale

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
        } catch (error: SecurityException) {
            Log.w(TAG, "Security error opening notification settings", error)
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
        } catch (error: SecurityException) {
            Log.w(TAG, "Security error opening Garmin Connect", error)
        }
    },
    private val onRequestNotifications: (() -> Unit)? = null,
) : HorizonPageView(
    context,
    title = context.getString(R.string.watches_title),
    subtitle = context.getString(R.string.watches_android_subtitle),
    bodyTopPaddingDp = 6,
) {
    private enum class WatchState { NOT_CONNECTED, CONNECTED }

    private data class WatchCompanionRow(
        val status: TextView,
        val checking: TextView,
        val error: TextView,
        val actionRow: View,
    )

    private val ui = CutoutUi(context)
    private val wearRow: WatchCompanionRow
    private val garminRow: WatchCompanionRow
    private var wearState = WatchState.NOT_CONNECTED
    private var garminState = if (app.garminConnected) WatchState.CONNECTED else WatchState.NOT_CONNECTED
    private var wearChecking = false
    private var garminChecking = false
    private var wearErrorMessage: String? = null
    private var garminErrorMessage: String? = null
    private var wearGeneration = 0L
    private var garminGeneration = 0L

    private val bezelPreview = WatchBezelPreview(context)

    init {
        tag = "watches.screen"
        body.addView(
            bezelPreview,
            LinearLayout.LayoutParams(ui.dp(156), ui.dp(168)).apply {
                gravity = Gravity.CENTER_HORIZONTAL
                topMargin = ui.dp(6)
                bottomMargin = ui.dp(16)
            },
        )

        wearRow = addCompanionRow(
            prefix = "watches.wear",
            nameRes = R.string.watches_wear,
            actionLabelRes = R.string.watches_allow_notifications,
            actionIcon = CutoutSymbol.BELL,
            onRetry = ::refreshWearOnly,
            onAction = onRequestNotifications ?: openNotificationSettings,
        )
        garminRow = addCompanionRow(
            prefix = "watches.garmin",
            nameRes = R.string.watches_garmin,
            actionLabelRes = R.string.watches_open_garmin_connect,
            actionIcon = CutoutSymbol.WATCH,
            onRetry = ::refreshGarminOnly,
            onAction = openGarminConnect,
        )

        body.addView(
            HorizonScreenChrome.buildFlatRow(
                context = context,
                title = context.getString(R.string.phone_alarm_title),
                leadingIcon = CutoutIcon(CutoutSymbol.BELL, HorizonChromeColors.PEACH),
                showChevron = true,
                showBottomDivider = true,
                tag = "watches.alarms",
                onClick = openAlarms,
            ).apply {
                setPadding(0, ui.dp(12), 0, ui.dp(12))
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        body.addView(
            HorizonScreenChrome.buildInfoBox(context, context.getString(R.string.watches_garmin_guidance)),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(16)
            },
        )
        body.addView(
            HorizonScreenChrome.buildPrimaryButton(
                context,
                context.getString(R.string.watches_refresh),
                tag = "watches.refresh",
            ) { refresh() },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = ui.dp(16)
            },
        )
        renderRows()
    }

    private fun addCompanionRow(
        prefix: String,
        nameRes: Int,
        actionLabelRes: Int,
        actionIcon: CutoutSymbol,
        onRetry: () -> Unit,
        onAction: () -> Unit,
    ): WatchCompanionRow {
        val status = ui.text("", 14f, true).apply {
            tag = "$prefix.status"
            accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
        }
        val checking = ui.text(context.getString(R.string.watches_checking_badge), 12f, true, HorizonChromeColors.PEACH).apply {
            tag = "$prefix.checking"
            visibility = View.GONE
            setPadding(ui.dp(8), 0, 0, 0)
        }
        val statusRow = ui.row().apply {
            tag = "$prefix.card"
            minimumHeight = ui.dp(52)
            setPadding(0, ui.dp(11), 0, ui.dp(11))
            background = HorizonScreenChrome.clickableBackground(context, HorizonChromeColors.CANVAS, radiusDp = 0f)
            foreground = BottomHairlineDrawable(HorizonChromeColors.DIVIDER, ui.dp(1).toFloat())
            isClickable = true
            isFocusable = true
            setOnClickListener { onRetry() }
            addView(
                ui.text(context.getString(nameRes), 16f, false, HorizonChromeColors.INK).apply {
                    isAccessibilityHeading = true
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            addView(status)
            addView(checking)
        }
        val error = ui.text("", 13f, color = HorizonTokens.CORAL).apply {
            tag = "$prefix.error"
            setPadding(0, ui.dp(6), 0, ui.dp(4))
            visibility = View.GONE
        }
        val actionRow = HorizonScreenChrome.buildFlatRow(
            context = context,
            title = context.getString(actionLabelRes),
            leadingIcon = CutoutIcon(actionIcon, HorizonChromeColors.PEACH),
            showChevron = true,
            showBottomDivider = true,
            tag = "$prefix.recovery",
            onClick = onAction,
        ).apply {
            setPadding(0, ui.dp(10), 0, ui.dp(10))
            visibility = View.GONE
        }
        body.addView(statusRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        body.addView(error, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        body.addView(actionRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        return WatchCompanionRow(status, checking, error, actionRow)
    }

    fun setUseMetricUnits(enabled: Boolean) {
        bezelPreview.setUseMetricUnits(enabled)
    }

    fun refresh() {
        refreshWear(++wearGeneration)
        refreshGarmin(++garminGeneration)
    }

    private fun refreshWearOnly() {
        refreshWear(++wearGeneration)
    }

    private fun refreshGarminOnly() {
        refreshGarmin(++garminGeneration)
    }

    private fun refreshWear(request: Long) {
        wearChecking = true
        wearErrorMessage = null
        renderRows()
        checkWearOs { result ->
            if (request != wearGeneration) return@checkWearOs
            wearChecking = false
            result.onSuccess { connected ->
                wearState = if (connected) WatchState.CONNECTED else WatchState.NOT_CONNECTED
                wearErrorMessage = null
            }.onFailure { error ->
                Log.w(TAG, "Could not check the Wear OS companion", error)
                val unavailable = (error as? ApiException)?.statusCode in setOf(
                    ConnectionResult.API_UNAVAILABLE, CommonStatusCodes.API_NOT_CONNECTED,
                ) ||
                    error.message.orEmpty().contains("Wearable.API is not available", ignoreCase = true)
                if (unavailable) wearState = WatchState.NOT_CONNECTED
                wearErrorMessage = context.getString(
                    if (unavailable) R.string.watches_wear_unavailable else R.string.watches_check_failed,
                )
            }
            renderRows()
        }
    }

    private fun refreshGarmin(request: Long) {
        garminChecking = true
        garminErrorMessage = null
        renderRows()
        checkGarmin { result ->
            if (request != garminGeneration) return@checkGarmin
            garminChecking = false
            result.onSuccess { connected ->
                garminState = if (connected) WatchState.CONNECTED else WatchState.NOT_CONNECTED
                garminErrorMessage = null
            }.onFailure { error ->
                Log.w(TAG, "Could not check the Garmin companion", error)
                garminErrorMessage = context.getString(R.string.watches_check_failed)
            }
            renderRows()
        }
    }

    private fun renderRows() {
        renderRow(
            views = wearRow,
            state = wearState,
            checking = wearChecking,
            errorMessage = wearErrorMessage,
            showAction = !hasNotificationPermission(),
        )
        renderRow(
            views = garminRow,
            state = garminState,
            checking = garminChecking,
            errorMessage = garminErrorMessage,
            showAction = garminState != WatchState.CONNECTED,
        )
    }

    private fun renderRow(
        views: WatchCompanionRow,
        state: WatchState,
        checking: Boolean,
        errorMessage: String?,
        showAction: Boolean,
    ) {
        // Retain the last known association status while a refresh is in flight.
        val statusRes = when (state) {
            WatchState.CONNECTED -> R.string.connected
            WatchState.NOT_CONNECTED -> R.string.watches_not_connected
        }
        views.status.setText(statusRes)
        views.status.setTextColor(
            when (state) {
                WatchState.CONNECTED -> HorizonChromeColors.MINT
                WatchState.NOT_CONNECTED -> HorizonChromeColors.PEACH
            },
        )
        views.checking.visibility = if (checking) View.VISIBLE else View.GONE
        views.error.text = errorMessage.orEmpty()
        views.error.visibility = if (errorMessage.isNullOrBlank()) View.GONE else View.VISIBLE
        views.actionRow.visibility = if (showAction) View.VISIBLE else View.GONE
    }

    override fun onDetachedFromWindow() {
        wearGeneration++
        garminGeneration++
        wearChecking = false
        garminChecking = false
        renderRows()
        super.onDetachedFromWindow()
    }

    private companion object {
        const val TAG = "CutoutWatchesPanel"
        const val GARMIN_CONNECT_PACKAGE = "com.garmin.android.apps.connectmobile"
    }
}

private class WatchBezelPreview(context: Context) : View(context) {
    private val density = resources.displayMetrics.density
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val frame = RectF()
    private var useMetricUnits = false

    fun setUseMetricUnits(enabled: Boolean) {
        if (useMetricUnits == enabled) return
        useMetricUnits = enabled
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        val cx = width / 2f
        val top = height * 0.12f
        val bottom = height * 0.88f

        paint.style = Paint.Style.FILL
        paint.color = STRAP_COLOR
        canvas.drawRoundRect(
            cx - 25 * density,
            0f,
            cx + 25 * density,
            height.toFloat(),
            12 * density,
            12 * density,
            paint,
        )

        frame.set(cx - 66 * density, top, cx + 66 * density, bottom)
        paint.color = FACE_COLOR
        canvas.drawRoundRect(frame, 28 * density, 28 * density, paint)

        paint.color = BEZEL_STROKE_COLOR
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 4 * density
        canvas.drawRoundRect(frame, 28 * density, 28 * density, paint)

        paint.style = Paint.Style.FILL
        paint.textAlign = Paint.Align.CENTER
        paint.typeface = Typeface.create("sans-serif", Typeface.BOLD)
        paint.textSize = 35 * density
        paint.color = HorizonChromeColors.INK
        canvas.drawText(RideMetricFormatting.rideSpeed(SAMPLE_SPEED_MM_PER_S, useMetricUnits), cx, top + 57 * density, paint)

        paint.typeface = Typeface.create("sans-serif", Typeface.NORMAL)
        paint.textSize = 13 * density
        paint.color = UNIT_COLOR
        canvas.drawText(RideMetricFormatting.rideSpeedUnit(context, useMetricUnits), cx, top + 78 * density, paint)

        paint.typeface = Typeface.create("sans-serif", Typeface.BOLD)
        paint.textSize = 14 * density
        paint.color = HorizonChromeColors.PEACH
        val headroomLabel = context.getString(R.string.ride_detail_cursor_headroom).lowercase(Locale.getDefault())
        canvas.drawText("58% $headroomLabel", cx, top + 105 * density, paint)
    }

    private companion object {
        const val SAMPLE_SPEED_MM_PER_S = 12_696L // 28.4 mph / 45.7 km/h
        const val STRAP_COLOR = 0xFF433945.toInt()
        const val FACE_COLOR = 0xFF0B0A12.toInt()
        const val BEZEL_STROKE_COLOR = 0xFF6E6177.toInt()
        const val UNIT_COLOR = 0xFFDDD1D0.toInt()
    }
}
