package lol.cutout

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import com.garmin.android.connectiq.ConnectIQ
import com.garmin.android.connectiq.IQApp
import com.garmin.android.connectiq.IQDevice
import com.garmin.android.connectiq.exception.InvalidStateException
import com.garmin.android.connectiq.exception.ServiceUnavailableException
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileRideDisplayUnitDto
import uniffi.cutout_mobile_ffi.rideDistanceDisplayForUnits
import uniffi.cutout_mobile_ffi.rideSpeedDisplayForUnits
import uniffi.cutout_mobile_ffi.telemetrySampleIsFresh

/** Routes the bounded, Rust-backed dashboard projection to the installed Connect IQ app. */
class GarminConnectIqBridge(context: Context) : ConnectIQ.ConnectIQListener {
    private val context = context.applicationContext
    private val connectIq = ConnectIQ.getInstance(context, ConnectIQ.IQConnectType.WIRELESS)
    private val devices = linkedMapOf<Long, Pair<IQDevice, IQApp>>()
    internal val hasConnectedApp: Boolean get() = ready && devices.isNotEmpty()
    private val lookups = mutableMapOf<Long, Any>()
    private val registeredDeviceIds = mutableSetOf<Long>()
    private val unresolvedDeviceIds = mutableSetOf<Long>()
    private val discoveryHandler = Handler(Looper.getMainLooper())
    private var discoveryRetryCount = 0
    private var retryScheduled = false
    private val discoveryRetry = Runnable {
        retryScheduled = false
        discoverDevices()
    }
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
        discoveryHandler.post {
            ready = true
            clearDiscoveryRetry()
            discoverDevices()
        }
    }

    private fun discoverDevices() {
        if (!ready) return
        val knownDevices = try {
            connectIq.knownDevices.orEmpty()
        } catch (error: Exception) {
            Log.w(TAG, "Could not enumerate Connect IQ devices; retrying discovery", error)
            scheduleDiscoveryRetry()
            return
        }

        var registrationFailed = false
        knownDevices.forEach { device ->
            if (!register(device)) registrationFailed = true
        }
        unresolvedDeviceIds.retainAll(knownDevices.map { it.deviceIdentifier }.toSet())
        if (registrationFailed || knownDevices.isEmpty() || unresolvedDeviceIds.isNotEmpty()) scheduleDiscoveryRetry()
        else clearDiscoveryRetry()
    }

    private fun scheduleDiscoveryRetry() {
        if (!ready || retryScheduled) return
        retryScheduled = true
        val delay = if (discoveryRetryCount < DISCOVERY_RETRY_DELAYS_MS.size) {
            DISCOVERY_RETRY_DELAYS_MS[discoveryRetryCount++]
        } else {
            // Keep unresolved startup discovery alive without retrying rapidly forever.
            DISCOVERY_POLL_DELAY_MS
        }
        discoveryHandler.removeCallbacks(discoveryRetry)
        discoveryHandler.postDelayed(discoveryRetry, delay)
    }

    private fun clearDiscoveryRetry() {
        discoveryHandler.removeCallbacks(discoveryRetry)
        retryScheduled = false
        discoveryRetryCount = 0
    }

    private fun clearRegisteredDevices() {
        lookups.clear()
        registeredDeviceIds.clear()
        unresolvedDeviceIds.clear()
        devices.clear()
    }

    override fun onSdkShutDown() {
        discoveryHandler.post {
            ready = false
            clearDiscoveryRetry()
            clearRegisteredDevices()
        }
    }

    override fun onInitializeError(status: ConnectIQ.IQSdkErrorStatus) {
        discoveryHandler.post {
            ready = false
            clearDiscoveryRetry()
            clearRegisteredDevices()
            Log.i(TAG, "Connect IQ initialization failed: $status")
        }
    }

    fun publish(presentation: BlePresentation, headroomPermille: Int?, useMetricUnits: Boolean = false) {
        val connected = presentation.session?.connection?.let {
            it.readiness == MobileConnectionReadinessDto.VERIFIED &&
                it.transport == MobileConnectionTransportStateDto.CONNECTED
        } == true
        val snapshot = presentation.telemetry
        val now = android.os.SystemClock.elapsedRealtime().toULong()
        val speed = snapshot?.speed
        val speedObservedAtMs = snapshot?.speedObservedAtMs?.milliseconds
        val pwm = snapshot?.pwm
        val pwmObservedAtMs = snapshot?.pwmObservedAtMs?.milliseconds
        val battery = snapshot?.batteryLevelReported ?: snapshot?.batteryLevelEstimated
        val batteryObservedAtMs = when {
            snapshot?.batteryLevelReported != null -> snapshot.batteryLevelReportedObservedAtMs?.milliseconds
            snapshot?.batteryLevelEstimated != null -> snapshot.batteryLevelEstimatedObservedAtMs?.milliseconds
            else -> null
        }
        val speedFresh = telemetrySampleIsFresh(speedObservedAtMs, now)
        val batteryFresh = battery != null && telemetrySampleIsFresh(batteryObservedAtMs, now)
        val pwmFresh = telemetrySampleIsFresh(pwmObservedAtMs, now)
        val hasSpeed = connected && speedFresh && speed != null
        val hasBattery = connected && batteryFresh
        val hasPwm = connected && pwmFresh && pwm != null
        val oldestIncludedSampleAtMs = listOfNotNull(
            speedObservedAtMs?.takeIf { hasSpeed },
            batteryObservedAtMs?.takeIf { hasBattery },
            pwmObservedAtMs?.takeIf { hasPwm },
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
        speed?.takeIf { hasSpeed }?.let {
            val display = rideSpeedDisplayForUnits(kotlin.math.abs(it.value.value.toLong()), useMetricUnits)
            message["speed"] = display.scaled / 10.0
            message["speedUnit"] = when (display.unit) {
                MobileRideDisplayUnitDto.MILES_PER_HOUR -> "mph"
                MobileRideDisplayUnitDto.KILOMETRES_PER_HOUR -> "km/h"
                MobileRideDisplayUnitDto.MILES -> "mi"
                MobileRideDisplayUnitDto.KILOMETRES -> "km"
                MobileRideDisplayUnitDto.KILOWATTS -> "kW"
                MobileRideDisplayUnitDto.PERCENT -> "%"
            }
        }
        snapshot?.tripDistance?.takeIf { connected && frameFresh }?.let {
            val display = rideDistanceDisplayForUnits(it.value.value.coerceAtMost(Long.MAX_VALUE.toULong()).toLong(), useMetricUnits)
            message["distance"] = display.scaled / 10.0
            message["distanceUnit"] = when (display.unit) {
                MobileRideDisplayUnitDto.MILES_PER_HOUR -> "mph"
                MobileRideDisplayUnitDto.KILOMETRES_PER_HOUR -> "km/h"
                MobileRideDisplayUnitDto.MILES -> "mi"
                MobileRideDisplayUnitDto.KILOMETRES -> "km"
                MobileRideDisplayUnitDto.KILOWATTS -> "kW"
                MobileRideDisplayUnitDto.PERCENT -> "%"
            }
        }
        battery?.takeIf { hasBattery }?.let { message["battery"] = it.value.value.toInt() }
        pwm?.takeIf { hasPwm }?.let { message["duty"] = it.permille.toInt() / 10 }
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
        clearDiscoveryRetry()
        try {
            connectIq.unregisterAllForEvents()
            connectIq.shutdown(context)
        } catch (error: Exception) {
            Log.i(TAG, "Connect IQ shutdown skipped", error)
        }
        clearRegisteredDevices()
    }

    private fun register(device: IQDevice): Boolean {
        val deviceId = device.deviceIdentifier
        if (deviceId !in registeredDeviceIds) {
            try {
                connectIq.registerForDeviceEvents(device) { changed, status ->
                    discoveryHandler.post {
                        if (!ready || changed.deviceIdentifier !in registeredDeviceIds) return@post
                        unresolvedDeviceIds.remove(changed.deviceIdentifier)
                        if (status == IQDevice.IQDeviceStatus.CONNECTED) resolveApplication(changed)
                        else {
                            lookups.remove(changed.deviceIdentifier)
                            devices.remove(changed.deviceIdentifier)
                        }
                    }
                }
                registeredDeviceIds.add(deviceId)
            } catch (error: InvalidStateException) {
                Log.w(TAG, "Connect IQ is not ready to register device events", error)
                return false
            } catch (error: ServiceUnavailableException) {
                Log.w(TAG, "Connect IQ service is unavailable while registering device events", error)
                return false
            }
        } else if (deviceId !in unresolvedDeviceIds) {
            return true
        }
        // Retry status and app lookup without replacing a healthy event listener.
        unresolvedDeviceIds.remove(deviceId)
        try {
            if (connectIq.getDeviceStatus(device) == IQDevice.IQDeviceStatus.CONNECTED) resolveApplication(device)
        } catch (error: InvalidStateException) {
            removeApplication(device, "Connect IQ state changed while checking device status", error)
        } catch (error: ServiceUnavailableException) {
            removeApplication(device, "Connect IQ service became unavailable while checking device status", error)
        }
        return true
    }

    private fun resolveApplication(device: IQDevice) {
        val id = device.deviceIdentifier
        val lookup = Any()
        lookups[id] = lookup
        try {
            connectIq.getApplicationInfo(APP_ID, device, object : ConnectIQ.IQApplicationInfoListener {
                override fun onApplicationInfoReceived(application: IQApp) {
                    discoveryHandler.post {
                        if (!ready || lookups[id] !== lookup) return@post
                        lookups.remove(id)
                        if (application.status == IQApp.IQAppStatus.INSTALLED) {
                            devices[id] = device to application
                            sendLatestTelemetry()
                        } else {
                            devices.remove(id)
                            unresolvedDeviceIds.add(id)
                            scheduleDiscoveryRetry()
                        }
                    }
                }
                override fun onApplicationNotInstalled(applicationId: String) {
                    discoveryHandler.post {
                        if (lookups[id] !== lookup) return@post
                        lookups.remove(id)
                        devices.remove(id)
                    }
                }
            })
        } catch (error: InvalidStateException) {
            removeApplication(device, "Connect IQ state changed while resolving the watch app", error)
        } catch (error: ServiceUnavailableException) {
            removeApplication(device, "Connect IQ service became unavailable while resolving the watch app", error)
        }
    }

    /** Drop the app handle but keep its device listener so a later reconnect can recover. */
    private fun removeApplication(device: IQDevice, reason: String, error: Exception) {
        devices.remove(device.deviceIdentifier)
        lookups.remove(device.deviceIdentifier)
        unresolvedDeviceIds.add(device.deviceIdentifier)
        scheduleDiscoveryRetry()
        Log.w(TAG, "$reason; retrying with the existing device listener", error)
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
        val fresh = age in 0L until MAX_TELEMETRY_AGE_MS && latestTelemetry["connected"] == true && latestTelemetry["fresh"] == true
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
        private val DISCOVERY_RETRY_DELAYS_MS = longArrayOf(1_000, 2_000, 4_000, 8_000, 16_000)
        private const val DISCOVERY_POLL_DELAY_MS = 60_000L
    }
}
