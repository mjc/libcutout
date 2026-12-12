package lol.cutout

import android.content.Context
import android.os.SystemClock
import com.google.android.gms.wearable.DataClient
import com.google.android.gms.wearable.DataMap
import com.google.android.gms.wearable.PutDataMapRequest
import com.google.android.gms.wearable.Wearable
import uniffi.cutout_mobile_ffi.MobilePhoneAlarmEventDto
import uniffi.cutout_mobile_ffi.MobileRideCockpitTracker
import uniffi.cutout_mobile_ffi.telemetrySampleIsFresh

/** Publishes only Rust-owned presentation values and Rust-approved alarm events to paired watches. */
class WearablePhoneBridge(context: Context, private val app: CutoutApplication) : DataClient.OnDataChangedListener {
    private val context = context.applicationContext
    private val dataClient = Wearable.getDataClient(context)
    private val messageClient = Wearable.getMessageClient(context)
    private val garmin = GarminConnectIqBridge(context)
    private val cockpitTracker = MobileRideCockpitTracker()
    private var observedToken: String? = null
    private var observedSnapshot: uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto? = null
    private val observers = listOf(
        app.bluetooth.addObserver(::publish),
        app.phoneAlarms.addAlarmObserver { event -> publishAlarm(event); garmin.publishAlarm(event) },
    )

    fun start() {
        garmin.start()
        dataClient.addListener(this)
        publish(app.bluetooth.latestPresentation)
    }

    fun close() {
        dataClient.removeListener(this)
        observers.forEach(AutoCloseable::close)
        garmin.close()
        cockpitTracker.close()
    }

    override fun onDataChanged(events: com.google.android.gms.wearable.DataEventBuffer) = Unit

    private fun publish(presentation: BlePresentation) {
        val snapshot = presentation.telemetry
        val now = SystemClock.elapsedRealtime().toULong()
        val connected = presentation.session?.connection?.let {
            it.readiness.name == "VERIFIED" && it.transport.name == "CONNECTED"
        } == true
        val platformIdentifier = presentation.session?.connection?.token?.platformIdentifier
        if (!connected || observedToken != platformIdentifier) {
            cockpitTracker.reset()
            observedSnapshot = null
            observedToken = platformIdentifier.takeIf { connected }
        }
        val speedFresh = snapshot?.let {
            telemetrySampleIsFresh(it.speedObservedAtMs?.milliseconds, now)
        } == true
        val batteryFresh = snapshot?.let {
            telemetrySampleIsFresh(it.voltageObservedAtMs?.milliseconds, now)
        } == true
        val pwmFresh = snapshot?.let {
            telemetrySampleIsFresh(it.pwmObservedAtMs?.milliseconds, now)
        } == true
        if (connected && snapshot != null && snapshot != observedSnapshot) {
            cockpitTracker.observeSnapshot(snapshot, snapshot.atMs?.milliseconds ?: now)
            observedSnapshot = snapshot
        }
        val headroom = if (connected && pwmFresh) {
            cockpitTracker.projectHeadroomTrace(now, 2_000UL, 0.toUShort()).latestHeadroomPermille
        } else null
        val data = DataMap().apply {
            putString("type", "ride")
            putBoolean("connected", connected)
            putBoolean("stale", !connected || snapshot == null ||
                !(speedFresh || batteryFresh || pwmFresh))
            putLong("updatedAtElapsedMs", now.toLong())
            putLong("publishedAtEpochMs", System.currentTimeMillis())
            putBoolean("hasSpeed", connected && speedFresh && snapshot?.speed != null)
            snapshot?.speed?.let { putInt("speedMmPerSecond", it.value.value) }
            putBoolean("hasBattery", connected && batteryFresh && snapshot?.batteryLevelReported != null)
            snapshot?.batteryLevelReported?.let { putInt("batteryPercent", it.value.value.toInt()) }
            putBoolean("hasPwm", connected && pwmFresh && snapshot?.pwm != null)
            snapshot?.pwm?.let { putInt("dutyPermille", it.permille.toInt()) }
            putBoolean("hasHeadroom", connected && headroom != null)
            headroom?.let { putInt("headroomPermille", it.toInt()) }
        }
        val request = PutDataMapRequest.create(RIDE_PATH).apply { dataMap.putAll(data) }
            .asPutDataRequest().setUrgent()
        dataClient.putDataItem(request)
        garmin.publish(presentation, headroom?.toInt())
    }

    private fun publishAlarm(event: MobilePhoneAlarmEventDto) {
        val (title, body) = event.notificationText(context)
        val message = DataMap().apply {
            putString("type", "alert")
            putString("type", "alert")
            putString("title", title)
            putString("body", body)
            putLong("createdAtElapsedMs", SystemClock.elapsedRealtime())
        }
        val bytes = message.toByteArray()
        Wearable.getNodeClient(context).connectedNodes.addOnSuccessListener { nodes ->
            nodes.forEach { node -> messageClient.sendMessage(node.id, ALARM_PATH, bytes) }
        }
    }

    companion object {
        const val RIDE_PATH = "/cutout/ride/v1"
        const val ALARM_PATH = "/cutout/alarm/v1"
    }
}
