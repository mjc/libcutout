package lol.cutout.wear

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Application
import android.content.Context
import android.content.pm.PackageManager
import android.os.VibrationEffect
import android.os.VibratorManager
import androidx.core.app.NotificationCompat
import androidx.wear.phone.interactions.notifications.BridgingConfig
import androidx.wear.phone.interactions.notifications.BridgingManager
import com.google.android.gms.wearable.DataEvent
import com.google.android.gms.wearable.DataEventBuffer
import com.google.android.gms.wearable.DataMap
import com.google.android.gms.wearable.DataMapItem
import com.google.android.gms.wearable.MessageEvent
import com.google.android.gms.wearable.WearableListenerService
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceUpdateRequester
import android.content.ComponentName
import android.util.Log

class WearApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        runCatching {
            BridgingManager.fromContext(this).setConfig(
                BridgingConfig.Builder(this, true)
                    .addExcludedTag(WEAR_ALARM_BRIDGE_TAG)
                    .build(),
            )
        }.onFailure { error ->
            Log.w("WearApplication", "Could not configure notification bridging", error)
        }
    }

    private companion object {
        const val WEAR_ALARM_BRIDGE_TAG = "cutout_ride_alert"
    }
}

class WearRideDataService : WearableListenerService() {
    override fun onDataChanged(dataEvents: DataEventBuffer) {
        dataEvents.forEach { event ->
            if (event.dataItem.uri.path == RIDE_PATH &&
                (event.type == DataEvent.TYPE_CHANGED || event.type == DataEvent.TYPE_DELETED)
            ) {
                val frame = if (event.type == DataEvent.TYPE_CHANGED) {
                    DataMapItem.fromDataItem(event.dataItem).dataMap
                } else DataMap()
                WearRideState.write(this, frame)
                androidx.wear.tiles.TileService.getUpdater(this).requestUpdate(RideTileService::class.java)
                ComplicationDataSourceUpdateRequester.create(
                    this,
                    ComponentName(this, RideComplicationService::class.java),
                ).requestUpdateAll()
            }
        }
    }

    @Synchronized
    override fun onMessageReceived(messageEvent: MessageEvent) {
        if (messageEvent.path != ALARM_PATH) return
        val data = runCatching { DataMap.fromByteArray(messageEvent.data) }.getOrElse { return }
        if (!data.containsKey("requestId")) return
        val session = data.getString("alarmSession") ?: return
        val requestId = data.getLong("requestId").toULong()
        val tag = "cutout-alarm-${messageEvent.sourceNodeId}-$session-$requestId"
        val now = System.currentTimeMillis()
        val manager = getSystemService(NotificationManager::class.java) ?: run {
            Log.w(TAG, "NotificationManager unavailable; dropping alarm message")
            return
        }
        when (data.getString("type")) {
            "cancel" -> {
                // Node discovery can deliver cancellation before the matching alert.
                // Mark either message as seen before touching notifications or haptics.
                rememberAlarm(tag, now)
                manager.cancel(tag, ALARM_ID)
                return
            }
            "alert" -> Unit
            else -> return
        }
        if (!data.containsKey("expiresAtEpochMs")) return
        val expiresAt = data.getLong("expiresAtEpochMs")
        val remainingLifetime = expiresAt - now
        if (remainingLifetime <= 0L) return

        val createdAt = data.getLong("createdAtEpochMs", expiresAt - ALARM_MAX_AGE_MS)
        if (createdAt - now > MAX_CLOCK_SKEW_MS || now - createdAt > ALARM_MAX_AGE_MS ||
            expiresAt - createdAt !in 1L..ALARM_MAX_AGE_MS
        ) return
        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            Log.w(TAG, "POST_NOTIFICATIONS permission not granted; skipping ride alert notification")
            return
        }
        if (!rememberAlarm(tag, now)) return
        val title = data.getString("title") ?: getString(R.string.ride_alert)
        val body = data.getString("body") ?: getString(R.string.check_ride)
        val channel = NotificationChannel(ALARM_CHANNEL, getString(R.string.ride_alerts), NotificationManager.IMPORTANCE_HIGH).apply {
            enableVibration(false)
        }
        manager.createNotificationChannel(channel)
        val timeoutMs = minOf(remainingLifetime, expiresAt - createdAt)
        val notification: Notification = NotificationCompat.Builder(this, ALARM_CHANNEL)
            .setSmallIcon(android.R.drawable.stat_notify_error)
            .setContentTitle(title).setContentText(body)
            .setCategory(Notification.CATEGORY_ALARM).setPriority(NotificationCompat.PRIORITY_MAX)
            .setAutoCancel(true)
            .setWhen(createdAt).setShowWhen(true).setTimeoutAfter(timeoutMs)
            .build()
        manager.notify(tag, ALARM_ID, notification)
        getSystemService(VibratorManager::class.java)?.defaultVibrator?.vibrate(
            VibrationEffect.createOneShot(350L, VibrationEffect.DEFAULT_AMPLITUDE),
        ) ?: Log.w(TAG, "VibratorManager unavailable; skipping ride alert haptic")
    }

    private fun rememberAlarm(key: String, now: Long): Boolean {
        val preferences = getSharedPreferences(ALARM_PREFERENCES, Context.MODE_PRIVATE)
        val seen = preferences.getStringSet(SEEN_ALARM_KEYS, emptySet()).orEmpty().toMutableSet()
        seen.removeAll { value ->
            val createdAt = value.substringAfterLast(':').toLongOrNull()
            createdAt == null || now - createdAt > ALARM_MAX_AGE_MS
        }
        if (seen.any { it.substringBeforeLast(':') == key }) return false
        seen.add("$key:$now")
        preferences.edit().putStringSet(SEEN_ALARM_KEYS, seen).apply()
        return true
    }

    companion object {
        private const val RIDE_PATH = "/cutout/ride/v1"
        private const val ALARM_PATH = "/cutout/alarm/v1"
        private const val ALARM_CHANNEL = "cutout_ride_alerts"
        private const val ALARM_ID = 1104
        private const val ALARM_PREFERENCES = "wear_alarms"
        private const val SEEN_ALARM_KEYS = "seen_alarm_keys"
        private const val TAG = "WearRideDataService"
        private const val ALARM_MAX_AGE_MS = 30_000L
        private const val MAX_CLOCK_SKEW_MS = 10_000L
    }
}
