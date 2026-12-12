package lol.cutout.wear

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import androidx.core.app.NotificationCompat
import com.google.android.gms.wearable.DataEvent
import com.google.android.gms.wearable.DataEventBuffer
import com.google.android.gms.wearable.DataMap
import com.google.android.gms.wearable.DataMapItem
import com.google.android.gms.wearable.MessageEvent
import com.google.android.gms.wearable.WearableListenerService
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceUpdateRequester
import android.content.ComponentName

class WearRideDataService : WearableListenerService() {
    override fun onDataChanged(dataEvents: DataEventBuffer) {
        dataEvents.forEach { event ->
            if (event.type == DataEvent.TYPE_CHANGED && event.dataItem.uri.path == RIDE_PATH) {
                WearRideState.write(this, DataMapItem.fromDataItem(event.dataItem).dataMap)
                androidx.wear.tiles.TileService.getUpdater(this).requestUpdate(RideTileService::class.java)
                ComplicationDataSourceUpdateRequester.create(
                    this,
                    ComponentName(this, RideComplicationService::class.java),
                ).requestUpdateAll()
            }
        }
    }

    override fun onMessageReceived(messageEvent: MessageEvent) {
        if (messageEvent.path != ALARM_PATH) return
        val data = DataMap.fromByteArray(messageEvent.data)
        val title = data.getString("title") ?: "Ride alert"
        val body = data.getString("body") ?: "Check your ride"
        val manager = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            manager.createNotificationChannel(NotificationChannel(ALARM_CHANNEL, "Ride alerts", NotificationManager.IMPORTANCE_HIGH))
        }
        val notification: Notification = NotificationCompat.Builder(this, ALARM_CHANNEL)
            .setSmallIcon(android.R.drawable.stat_notify_error)
            .setContentTitle(title).setContentText(body)
            .setCategory(Notification.CATEGORY_ALARM).setPriority(NotificationCompat.PRIORITY_MAX)
            .setDefaults(Notification.DEFAULT_VIBRATE).setAutoCancel(true).build()
        manager.notify(ALARM_ID, notification)
        val vibrator = if (Build.VERSION.SDK_INT >= 31) {
            getSystemService(VibratorManager::class.java).defaultVibrator
        } else @Suppress("DEPRECATION") (getSystemService(Context.VIBRATOR_SERVICE) as Vibrator)
        vibrator.vibrate(VibrationEffect.createOneShot(350L, VibrationEffect.DEFAULT_AMPLITUDE))
    }

    companion object {
        private const val RIDE_PATH = "/cutout/ride/v1"
        private const val ALARM_PATH = "/cutout/alarm/v1"
        private const val ALARM_CHANNEL = "cutout_ride_alerts"
        private const val ALARM_ID = 1104
    }
}
