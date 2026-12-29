package lol.cutout

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import java.util.UUID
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
    @Volatile private var connectIq: ConnectIQ? = null
    private val stateLock = Any()
    private val devices = linkedMapOf<Long, Pair<IQDevice, IQApp>>()
    internal val hasConnectedApp: Boolean
        get() = !closed && ready && synchronized(stateLock) { devices.isNotEmpty() }
    private val lookups = mutableMapOf<Long, Any>()
    private val registeredDeviceIds = mutableSetOf<Long>()
    private val unresolvedDeviceIds = mutableSetOf<Long>()
    private val discoveryHandler = Handler(Looper.getMainLooper())
    private var discoveryRetryCount = 0
    private var retryScheduled = false
    private val discoveryRetry = Runnable {
        retryScheduled = false
        if (closed || !ready) return@Runnable
        discoverDevices()
    }
    private val phoneSession = UUID.randomUUID().toString()
    @Volatile private var latestTelemetry: Map<String, Any> = emptyMap()
    @Volatile private var ready = false
    @Volatile private var closed = false

    fun start() {
        if (closed) return
        try {
            val instance = connectIq ?: ConnectIQ.getInstance(context, ConnectIQ.IQConnectType.WIRELESS).also {
                if (closed) return
                connectIq = it
            }
            if (closed) return
            instance.initialize(context, false, this)
        } catch (error: Exception) {
            Log.i(TAG, "Connect IQ is unavailable until Garmin Connect Mobile is installed", error)
        }
    }

    override fun onSdkReady() {
        discoveryHandler.post {
            if (closed) return@post
            ready = true
            clearDiscoveryRetry()
            discoverDevices()
        }
    }

    private fun discoverDevices() {
        if (closed || !ready) return
        val instance = connectIq ?: return
        val knownDevices = try {
            instance.knownDevices.orEmpty()
        } catch (error: Exception) {
            Log.w(TAG, "Could not enumerate Connect IQ devices; retrying discovery", error)
            scheduleDiscoveryRetry()
            return
        }
        if (closed || !ready) return

        var registrationFailed = false
        knownDevices.forEach { device ->
            if (closed || !ready) return
            if (!register(instance, device)) registrationFailed = true
        }
        val knownIds = knownDevices.map { it.deviceIdentifier }.toSet()
        val hasUnresolved = synchronized(stateLock) {
            unresolvedDeviceIds.retainAll(knownIds)
            unresolvedDeviceIds.isNotEmpty()
        }
        if (registrationFailed || knownDevices.isEmpty() || hasUnresolved) scheduleDiscoveryRetry()
        else clearDiscoveryRetry()
    }

    private fun scheduleDiscoveryRetry() {
        if (closed || !ready || retryScheduled) return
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
        synchronized(stateLock) {
            lookups.clear()
            registeredDeviceIds.clear()
            unresolvedDeviceIds.clear()
            devices.clear()
        }
    }

    override fun onSdkShutDown() {
        discoveryHandler.post {
            if (closed) return@post
            ready = false
            clearDiscoveryRetry()
            clearRegisteredDevices()
        }
    }

    override fun onInitializeError(status: ConnectIQ.IQSdkErrorStatus) {
        discoveryHandler.post {
            if (closed) return@post
            ready = false
            clearDiscoveryRetry()
            clearRegisteredDevices()
            Log.i(TAG, "Connect IQ initialization failed: $status")
        }
    }

    fun publish(presentation: BlePresentation, headroomPermille: Int?, useMetricUnits: Boolean = false) {
        // No installed watch app can consume this frame; skip the FFI formatting entirely.
        if (!hasConnectedApp) return
        val message = buildRideMessage(
            presentation = presentation,
            headroomPermille = headroomPermille,
            useMetricUnits = useMetricUnits,
            phoneSession = phoneSession,
            now = android.os.SystemClock.elapsedRealtime().toULong(),
            nowEpochMs = System.currentTimeMillis(),
        )
        latestTelemetry = message.toMap()
        send(message)
    }

    fun publishAlarm(event: uniffi.cutout_mobile_ffi.MobilePhoneAlarmEventDto) {
        val snapshot = latestTelemetry
        if (snapshot["connected"] != true) return
        val rideSession = snapshot["rideSession"] as? String ?: return
        if (rideSession.isEmpty()) return
        send(
            hashMapOf(
                "type" to "alert",
                "rideSession" to rideSession,
                "alert" to event.notificationText(context).second,
                "createdAtEpochSeconds" to System.currentTimeMillis() / 1_000L,
            ),
        )
    }

    fun close() {
        if (closed) return
        closed = true
        ready = false
        val shutdown = Runnable {
            clearDiscoveryRetry()
            val instance = connectIq
            connectIq = null
            runCatching { instance?.unregisterAllForEvents() }
                .onFailure { Log.w(TAG, "Could not unregister Connect IQ events", it) }
            runCatching { instance?.shutdown(context) }
                .onFailure { Log.w(TAG, "Could not shut down Connect IQ", it) }
            clearRegisteredDevices()
        }
        if (Looper.myLooper() == discoveryHandler.looper) {
            shutdown.run()
        } else {
            discoveryHandler.removeCallbacks(discoveryRetry)
            discoveryHandler.post(shutdown)
        }
    }

    private fun register(instance: ConnectIQ, device: IQDevice): Boolean {
        val deviceId = device.deviceIdentifier
        val alreadyRegistered = synchronized(stateLock) { deviceId in registeredDeviceIds }
        if (!alreadyRegistered) {
            try {
                instance.registerForDeviceEvents(device) { changed, status ->
                    discoveryHandler.post {
                        if (closed || !ready) return@post
                        val isRegistered = synchronized(stateLock) {
                            if (changed.deviceIdentifier !in registeredDeviceIds) {
                                false
                            } else {
                                unresolvedDeviceIds.remove(changed.deviceIdentifier)
                                if (status != IQDevice.IQDeviceStatus.CONNECTED) {
                                    lookups.remove(changed.deviceIdentifier)
                                    devices.remove(changed.deviceIdentifier)
                                }
                                true
                            }
                        }
                        if (!isRegistered) return@post
                        if (status == IQDevice.IQDeviceStatus.CONNECTED) resolveApplication(instance, changed)
                    }
                }
                synchronized(stateLock) { registeredDeviceIds.add(deviceId) }
            } catch (error: InvalidStateException) {
                Log.w(TAG, "Connect IQ is not ready to register device events", error)
                return false
            } catch (error: ServiceUnavailableException) {
                Log.w(TAG, "Connect IQ service is unavailable while registering device events", error)
                return false
            }
        } else {
            val isUnresolved = synchronized(stateLock) { deviceId in unresolvedDeviceIds }
            if (!isUnresolved) return true
        }
        // Retry status and app lookup without replacing a healthy event listener.
        synchronized(stateLock) { unresolvedDeviceIds.remove(deviceId) }
        try {
            if (instance.getDeviceStatus(device) == IQDevice.IQDeviceStatus.CONNECTED) {
                resolveApplication(instance, device)
            }
        } catch (error: InvalidStateException) {
            removeApplication(device, "Connect IQ state changed while checking device status", error)
        } catch (error: ServiceUnavailableException) {
            removeApplication(device, "Connect IQ service became unavailable while checking device status", error)
        }
        return true
    }

    private fun resolveApplication(instance: ConnectIQ, device: IQDevice) {
        if (closed || !ready) return
        val id = device.deviceIdentifier
        val lookup = Any()
        synchronized(stateLock) { lookups[id] = lookup }
        try {
            instance.getApplicationInfo(APP_ID, device, object : ConnectIQ.IQApplicationInfoListener {
                override fun onApplicationInfoReceived(application: IQApp) {
                    discoveryHandler.post {
                        if (closed || !ready) return@post
                        var installed = false
                        val current = synchronized(stateLock) {
                            if (lookups[id] !== lookup) return@synchronized false
                            lookups.remove(id)
                            if (application.status == IQApp.IQAppStatus.INSTALLED) {
                                devices[id] = device to application
                                installed = true
                            } else {
                                devices.remove(id)
                                unresolvedDeviceIds.add(id)
                            }
                            true
                        }
                        if (!current) return@post
                        if (installed) sendLatestTelemetry()
                        else scheduleDiscoveryRetry()
                    }
                }
                override fun onApplicationNotInstalled(applicationId: String) {
                    discoveryHandler.post {
                        if (closed || !ready) return@post
                        val current = synchronized(stateLock) {
                            if (lookups[id] !== lookup) return@synchronized false
                            lookups.remove(id)
                            devices.remove(id)
                            unresolvedDeviceIds.add(id)
                            true
                        }
                        if (current) scheduleDiscoveryRetry()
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
        synchronized(stateLock) {
            devices.remove(device.deviceIdentifier)
            lookups.remove(device.deviceIdentifier)
            unresolvedDeviceIds.add(device.deviceIdentifier)
        }
        scheduleDiscoveryRetry()
        Log.w(TAG, "$reason; retrying with the existing device listener", error)
    }

    private fun send(data: Map<String, Any>) {
        if (closed || !ready) return
        val instance = connectIq ?: return
        val targets = synchronized(stateLock) { devices.values.toList() }
        targets.forEach { (device, iqApp) ->
            if (closed || !ready) return
            try {
                instance.sendMessage(device, iqApp, data, null)
            } catch (error: Exception) {
                Log.d(TAG, "Connect IQ watch did not accept the latest snapshot", error)
            }
        }
    }

    private fun sendLatestTelemetry() {
        if (closed || !ready) return
        val snapshot = latestTelemetry
        val publishedAt = snapshot["publishedAtEpochMs"] as? Long ?: return
        val now = System.currentTimeMillis()
        val age = now - publishedAt
        val fresh = age in 0L until MAX_TELEMETRY_AGE_MS && snapshot["connected"] == true && snapshot["fresh"] == true
        if (fresh) send(snapshot)
        else send(hashMapOf(
            "type" to "ride",
            "rideSession" to (snapshot["rideSession"] as? String).orEmpty(),
            "connected" to (snapshot["connected"] == true),
            "fresh" to false,
            "publishedAtEpochMs" to now,
            "publishedAtEpochSeconds" to (now / 1_000L),
        ))
    }

    companion object {
        const val APP_ID = "8b9c688962d74f848fb6399af7d32684"
        private const val TAG = "CutoutConnectIQ"
        private const val MAX_TELEMETRY_AGE_MS = 2_000L
        private val DISCOVERY_RETRY_DELAYS_MS = longArrayOf(1_000, 2_000, 4_000, 8_000, 16_000)
        private const val DISCOVERY_POLL_DELAY_MS = 60_000L

        internal fun buildRideMessage(
            presentation: BlePresentation,
            headroomPermille: Int?,
            useMetricUnits: Boolean,
            phoneSession: String,
            now: ULong,
            nowEpochMs: Long,
        ): HashMap<String, Any> {
            val connected = presentation.session?.connection?.let {
                it.readiness == MobileConnectionReadinessDto.VERIFIED &&
                    it.transport == MobileConnectionTransportStateDto.CONNECTED
            } == true
            val snapshot = presentation.telemetry
            val speed = snapshot?.speed
            val speedObservedAtMs = snapshot?.speedObservedAtMs?.milliseconds
            val pwm = snapshot?.pwm
            val pwmObservedAtMs = snapshot?.pwmObservedAtMs?.milliseconds
            val battery = snapshot?.horizonBattery(now)
            val batteryObservedAtMs = battery?.observedAtMs
            val speedFresh = telemetrySampleIsFresh(speedObservedAtMs, now)
            val pwmFresh = telemetrySampleIsFresh(pwmObservedAtMs, now)
            val hasSpeed = connected && speedFresh && speed != null
            val hasBattery = connected && battery != null
            val hasPwm = connected && pwmFresh && pwm != null
            val oldestIncludedSampleAtMs = listOfNotNull(
                speedObservedAtMs?.takeIf { hasSpeed },
                batteryObservedAtMs?.takeIf { hasBattery },
                pwmObservedAtMs?.takeIf { hasPwm },
            ).minOrNull()
            val frameAgeMs = oldestIncludedSampleAtMs?.let { (now - it).toLong() } ?: 0L
            val validUntilEpochMs = oldestIncludedSampleAtMs?.let { observedAtMs ->
                nowEpochMs + (MAX_TELEMETRY_AGE_MS - frameAgeMs).coerceAtLeast(0L)
            } ?: nowEpochMs
            val frameFresh = connected && oldestIncludedSampleAtMs != null && validUntilEpochMs > nowEpochMs
            val token = presentation.session?.connection?.token
            val rideSession = token?.let { "$phoneSession:${it.generation}" }
            val message = hashMapOf<String, Any>(
                "rideSession" to rideSession.orEmpty(),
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
            battery?.takeIf { hasBattery }?.let {
                message["battery"] = it.percent.toInt()
                message["batteryEstimated"] = it.isEstimated
            }
            if (hasPwm && headroomPermille != null) message["headroom"] = headroomPermille / 10
            message["type"] = "ride"
            return message
        }
    }
}
