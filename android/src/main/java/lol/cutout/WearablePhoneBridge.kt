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
        val battery = snapshot?.batteryLevelReported ?: snapshot?.batteryLevelEstimated
        val batteryObservedAtMs = when {
            snapshot?.batteryLevelReported != null ->
                snapshot.batteryLevelReportedObservedAtMs?.milliseconds
            snapshot?.batteryLevelEstimated != null ->
                snapshot.batteryLevelEstimatedObservedAtMs?.milliseconds
            else -> null
        }
        val batteryFresh = battery != null && telemetrySampleIsFresh(batteryObservedAtMs, now)
        val pwmFresh = snapshot?.let {
            telemetrySampleIsFresh(it.pwmObservedAtMs?.milliseconds, now)
        } == true
        val hasSpeed = connected && speedFresh && snapshot?.speed != null
        val hasBattery = connected && batteryFresh && battery != null
        val hasPwm = connected && pwmFresh && snapshot?.pwm != null
        val oldestIncludedSampleAtMs = listOfNotNull(
            snapshot?.speed?.takeIf { hasSpeed }?.let { snapshot?.speedObservedAtMs?.milliseconds },
            battery?.takeIf { hasBattery }?.let { batteryObservedAtMs },
            snapshot?.pwm?.takeIf { hasPwm }?.let { snapshot?.pwmObservedAtMs?.milliseconds },
        ).minOrNull()
        val nowEpochMs = System.currentTimeMillis()
        val validUntilEpochMs = oldestIncludedSampleAtMs?.let { observedAtMs ->
            nowEpochMs + (MAX_TELEMETRY_AGE_MS - (now - observedAtMs).toLong()).coerceAtLeast(0L)
        } ?: nowEpochMs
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
                !(hasSpeed || hasBattery || hasPwm) || validUntilEpochMs <= nowEpochMs)
            putLong("updatedAtElapsedMs", now.toLong())
            putLong("publishedAtEpochMs", nowEpochMs)
            putLong("validUntilEpochMs", validUntilEpochMs)
            putBoolean("hasSpeed", hasSpeed)
            snapshot?.speed?.let { putInt("speedMmPerSecond", it.value.value) }
            putBoolean("hasBattery", hasBattery)
            battery?.let { putInt("batteryPercent", it.value.value.toInt()) }
            putBoolean("hasPwm", hasPwm)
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
        private const val MAX_TELEMETRY_AGE_MS = 2_000L
    }
}
