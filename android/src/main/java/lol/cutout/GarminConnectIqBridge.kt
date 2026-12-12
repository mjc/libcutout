package lol.cutout

import android.content.Context
import android.util.Log
import com.garmin.android.connectiq.ConnectIQ
import com.garmin.android.connectiq.IQApp
import com.garmin.android.connectiq.IQDevice
import uniffi.cutout_mobile_ffi.telemetrySampleIsFresh

/** Routes the bounded, Rust-backed dashboard projection to the installed Connect IQ app. */
class GarminConnectIqBridge(context: Context) : ConnectIQ.ConnectIQListener {
    private val context = context.applicationContext
    private val connectIq = ConnectIQ.getInstance(context, ConnectIQ.IQConnectType.WIRELESS)
    private val devices = linkedMapOf<Long, Pair<IQDevice, IQApp>>()
    @Volatile private var latestTelemetry: Map<String, Any> = emptyMap()
    @Volatile private var ready = false

    fun start() {
        try {
            connectIq.initialize(context, false, this)
        } catch (error: Exception) {
            Log.i(TAG, "Connect IQ is unavailable until Garmin Connect Mobile is installed", error)
        }
    }

    override fun onSdkReady() {
        ready = true
        try {
            connectIq.knownDevices.orEmpty().forEach(::register)
        } catch (error: Exception) {
            Log.w(TAG, "Could not enumerate Connect IQ devices", error)
        }
    }

    override fun onSdkShutDown() { ready = false; devices.clear() }

    override fun onInitializeError(status: ConnectIQ.IQSdkErrorStatus) {
        ready = false
        Log.i(TAG, "Connect IQ initialization failed: $status")
    }

    fun publish(presentation: BlePresentation, headroomPermille: Int?) {
        val connected = presentation.session?.connection?.let {
            it.readiness.name == "VERIFIED" && it.transport.name == "CONNECTED"
        } == true
        val snapshot = presentation.telemetry
        val now = android.os.SystemClock.elapsedRealtime().toULong()
        val speedFresh = snapshot != null && telemetrySampleIsFresh(snapshot.speedObservedAtMs?.milliseconds, now)
        val battery = snapshot?.batteryLevelReported ?: snapshot?.batteryLevelEstimated
        val batteryObservedAtMs = when {
            snapshot?.batteryLevelReported != null ->
                snapshot.batteryLevelReportedObservedAtMs?.milliseconds
            snapshot?.batteryLevelEstimated != null ->
                snapshot.batteryLevelEstimatedObservedAtMs?.milliseconds
            else -> null
        }
        val batteryFresh = battery != null && telemetrySampleIsFresh(batteryObservedAtMs, now)
        val pwmFresh = snapshot != null && telemetrySampleIsFresh(snapshot.pwmObservedAtMs?.milliseconds, now)
        val hasSpeed = connected && speedFresh && snapshot?.speed != null
        val hasBattery = connected && batteryFresh && battery != null
        val hasPwm = connected && pwmFresh && snapshot?.pwm != null
        val oldestIncludedSampleAtMs = listOfNotNull(
            snapshot?.speed?.takeIf { hasSpeed }?.let { snapshot?.speedObservedAtMs?.milliseconds },
            battery?.takeIf { hasBattery }?.let { batteryObservedAtMs },
            snapshot?.pwm?.takeIf { hasPwm }?.let { snapshot?.pwmObservedAtMs?.milliseconds },
        ).minOrNull()
        val nowEpochMs = System.currentTimeMillis()
        val frameAgeMs = oldestIncludedSampleAtMs?.let { (now - it).toLong() } ?: 0L
        val validUntilEpochMs = oldestIncludedSampleAtMs?.let { observedAtMs ->
            nowEpochMs + (MAX_TELEMETRY_AGE_MS - frameAgeMs).coerceAtLeast(0L)
        } ?: nowEpochMs
        val frameFresh = connected && oldestIncludedSampleAtMs != null && validUntilEpochMs > nowEpochMs
        val message = hashMapOf<String, Any>(
            "connected" to connected,
            "fresh" to frameFresh,
            "publishedAtEpochMs" to (nowEpochMs - frameAgeMs),
            "publishedAtEpochSeconds" to ((nowEpochMs - frameAgeMs) / 1_000L),
        )
        if (hasSpeed) snapshot?.speed?.let { message["speed"] = it.value.value / 1000.0 * 2.236936 }
        if (hasBattery) battery?.let { message["battery"] = it.value.value.toInt() }
        if (hasPwm) snapshot?.pwm?.let { message["duty"] = it.permille.toInt() / 10 }
        if (hasPwm && headroomPermille != null) message["headroom"] = headroomPermille / 10
        message["type"] = "ride"
        latestTelemetry = message.toMap()
        send(message)
    }

    fun publishAlarm(event: uniffi.cutout_mobile_ffi.MobilePhoneAlarmEventDto) {
        send(
            hashMapOf(
                "type" to "alert",
                "alert" to event.notificationText(context).second,
                "createdAtEpochSeconds" to System.currentTimeMillis() / 1_000L,
            ),
        )
    }

    fun close() {
        ready = false
        try {
            devices.values.forEach { (device, _) -> connectIq.unregisterForDeviceEvents(device) }
            connectIq.unregisterAllForEvents()
            connectIq.shutdown(context)
        } catch (error: Exception) {
            Log.i(TAG, "Connect IQ shutdown skipped", error)
        }
        devices.clear()
    }

    private fun register(device: IQDevice) {
        connectIq.registerForDeviceEvents(device) { changed, status ->
            if (status == IQDevice.IQDeviceStatus.CONNECTED) resolveApplication(changed)
            else devices.remove(changed.deviceIdentifier)
        }
        if (connectIq.getDeviceStatus(device) == IQDevice.IQDeviceStatus.CONNECTED) resolveApplication(device)
    }

    private fun resolveApplication(device: IQDevice) {
        connectIq.getApplicationInfo(APP_ID, device, object : ConnectIQ.IQApplicationInfoListener {
            override fun onApplicationInfoReceived(application: IQApp) {
                if (application.status == IQApp.IQAppStatus.INSTALLED) {
                    devices[device.deviceIdentifier] = device to application
                    sendLatestTelemetry()
                }
            }
            override fun onApplicationNotInstalled(applicationId: String) {
                devices.remove(device.deviceIdentifier)
            }
        })
    }

    private fun send(data: Map<String, Any>) {
        if (!ready) return
        devices.values.forEach { (device, iqApp) ->
            try {
                connectIq.sendMessage(device, iqApp, data, null)
            } catch (error: Exception) {
                Log.d(TAG, "Connect IQ watch did not accept the latest snapshot", error)
            }
        }
    }

    private fun sendLatestTelemetry() {
        val publishedAt = latestTelemetry["publishedAtEpochMs"] as? Long ?: return
        val age = System.currentTimeMillis() - publishedAt
        val fresh = age in 0L..3_000L && latestTelemetry["connected"] == true && latestTelemetry["fresh"] == true
        if (fresh) send(latestTelemetry)
        else send(hashMapOf(
            "type" to "ride",
            "connected" to false,
            "fresh" to false,
            "publishedAtEpochMs" to System.currentTimeMillis(),
            "publishedAtEpochSeconds" to System.currentTimeMillis() / 1_000L,
        ))
    }

    companion object {
        const val APP_ID = "8b9c688962d74f848fb6399af7d32684"
        private const val TAG = "CutoutConnectIQ"
        private const val MAX_TELEMETRY_AGE_MS = 2_000L
    }
}
