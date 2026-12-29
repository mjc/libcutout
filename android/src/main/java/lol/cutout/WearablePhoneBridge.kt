package lol.cutout

import android.content.Context
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import com.google.android.gms.wearable.CapabilityClient
import com.google.android.gms.wearable.DataMap
import com.google.android.gms.wearable.PutDataMapRequest
import com.google.android.gms.wearable.Wearable
import java.util.UUID
import java.util.concurrent.atomic.AtomicBoolean
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileHorizonMarginSeverityDto
import uniffi.cutout_mobile_ffi.MobileHorizonWristMarginPolicyDto
import uniffi.cutout_mobile_ffi.MobilePhoneAlarmEventDto
import uniffi.cutout_mobile_ffi.MobileRideDisplayUnitDto
import uniffi.cutout_mobile_ffi.mobileResolveHorizonWristMargin
import uniffi.cutout_mobile_ffi.rideDistanceDisplayForUnits
import uniffi.cutout_mobile_ffi.rideSpeedDisplayForUnits
import uniffi.cutout_mobile_ffi.telemetrySampleIsFresh

/** Publishes only Rust-owned presentation values and Rust-approved alarm events to paired watches. */
class WearablePhoneBridge(context: Context, private val app: CutoutApplication) {
    private val context = context.applicationContext
    private val dataClient = Wearable.getDataClient(context)
    // Rust allocates request IDs monotonically within one phone process.
    private val alarmSession = UUID.randomUUID().toString()
    private val messageClient = Wearable.getMessageClient(context)
    private val garmin = GarminConnectIqBridge(context)
    internal val garminConnected: Boolean get() = garmin.hasConnectedApp
    @Volatile private var sessionState: CutoutSessionStateHandle? = null
    @Volatile private var useMetricUnits: Boolean = false
    @Volatile private var closed = false
    // A watch frame is only worth building while some companion can receive it.
    @Volatile private var wearReachable: Boolean = false
    private var lastWearCheckAtMs: Long = 0L
    private var lastRidePublishAtMs: Long = 0L
    private val sessionStateRequested = AtomicBoolean(false)
    private val observers = listOf(
        app.bluetooth.addObserver { presentation -> publish(presentation) },
        app.phoneAlarms.addAlarmObserver { requestId, event ->
            publishAlarm(requestId, event)
            garmin.publishAlarm(event)
        },
        app.phoneAlarms.addAlarmCancellationObserver(::cancelAlarm),
    )

    fun start() {
        if (closed) return
        garmin.start()
        ensureSessionState()
        publish(app.bluetooth.latestPresentation, force = true)
    }

    fun setUseMetricUnits(enabled: Boolean) {
        if (useMetricUnits == enabled) return
        useMetricUnits = enabled
        if (!closed) {
            publish(app.bluetooth.latestPresentation, force = true)
        }
    }

    fun close() {
        if (closed) return
        closed = true
        observers.forEach(AutoCloseable::close)
        garmin.close()
    }

    private fun resolveSessionState(): CutoutSessionStateHandle? {
        sessionState?.let { return it }
        if (Looper.myLooper() != Looper.getMainLooper()) {
            return app.sessionStateForNativeOwner().also { sessionState = it }
        }
        ensureSessionState()
        return null
    }

    private fun ensureSessionState() {
        if (closed || sessionState != null || !sessionStateRequested.compareAndSet(false, true)) return
        app.rides.withDatabase({ app.sessionStateForNativeOwner() }) { result ->
            result.onSuccess { handle ->
                sessionState = handle
                if (!closed) {
                    publish(app.bluetooth.latestPresentation, force = true)
                }
            }.onFailure {
                sessionStateRequested.set(false)
            }
        }
    }

    private fun refreshWearReachability(elapsedMs: Long) {
        if (elapsedMs - lastWearCheckAtMs < WEAR_RECHECK_MS) return
        lastWearCheckAtMs = elapsedMs
        try {
            Wearable.getCapabilityClient(context)
                .getCapability(CAPABILITY, CapabilityClient.FILTER_REACHABLE)
                .addOnSuccessListener { capability ->
                    wearReachable = capability.nodes.isNotEmpty()
                }
                .addOnFailureListener { wearReachable = false }
        } catch (error: Exception) {
            wearReachable = false
            Log.w(TAG, "Could not check Wear OS reachability", error)
        }
    }

    private fun publish(presentation: BlePresentation, force: Boolean = false) {
        if (closed) return
        val elapsedMs = SystemClock.elapsedRealtime()
        refreshWearReachability(elapsedMs)
        if (!wearReachable && !garmin.hasConnectedApp) return
        if (!force && elapsedMs - lastRidePublishAtMs < RIDE_PUBLISH_INTERVAL_MS) return
        lastRidePublishAtMs = elapsedMs
        val metric = useMetricUnits
        val snapshot = presentation.telemetry
        val now = elapsedMs.toULong()
        val connected = presentation.session?.connection?.let {
            it.readiness == MobileConnectionReadinessDto.VERIFIED &&
                it.transport == MobileConnectionTransportStateDto.CONNECTED
        } == true
        val pwmFresh = telemetrySampleIsFresh(snapshot?.pwmObservedAtMs?.milliseconds, now)
        val headroom = if (connected && pwmFresh) {
            resolveSessionState()?.deviceCockpitHeadroomSummary(now, 2_000UL, 0.toUShort())?.latestHeadroomPermille
        } else null
        val data = buildRideData(
            presentation = presentation,
            now = now,
            nowEpochMs = System.currentTimeMillis(),
            headroom = headroom,
            useMetricUnits = metric,
        )
        if (closed) return
        val request = PutDataMapRequest.create(RIDE_PATH).apply { dataMap.putAll(data) }
            .asPutDataRequest().setUrgent()
        dataClient.putDataItem(request)
            .addOnFailureListener { error ->
                Log.w(TAG, "Could not publish ride telemetry to Wear OS", error)
            }
        garmin.publish(presentation, headroom?.toInt(), metric)
    }

    private fun publishAlarm(requestId: ULong, event: MobilePhoneAlarmEventDto) {
        val (title, body) = event.notificationText(context)
        val createdAt = System.currentTimeMillis()
        val message = DataMap().apply {
            putString("type", "alert")
            putLong("requestId", requestId.toLong())
            putString("title", title)
            putString("body", body)
            putLong("createdAtEpochMs", createdAt)
            putLong("expiresAtEpochMs", createdAt + WEAR_ALARM_MAX_AGE_MS)
        }
        sendAlarmMessage(message)
    }

    private fun cancelAlarm(requestId: ULong) {
        sendAlarmMessage(DataMap().apply {
            putString("type", "cancel")
            putLong("requestId", requestId.toLong())
        })
    }

    private fun sendAlarmMessage(message: DataMap) {
        if (closed) return
        message.putString("alarmSession", alarmSession)
        val bytes = message.toByteArray()
        Wearable.getNodeClient(context).connectedNodes
            .addOnSuccessListener { nodes ->
                if (closed) return@addOnSuccessListener
                nodes.forEach { node ->
                    if (!closed) {
                        messageClient.sendMessage(node.id, ALARM_PATH, bytes)
                            .addOnFailureListener { error ->
                                Log.w(TAG, "Could not send alarm message to Wear OS node ${node.id}", error)
                            }
                    }
                }
            }
            .addOnFailureListener { error ->
                Log.w(TAG, "Could not enumerate connected Wear OS nodes for alarm message", error)
            }
    }

    companion object {
        private const val TAG = "WearablePhoneBridge"
        const val RIDE_PATH = "/cutout/ride/v1"
        const val ALARM_PATH = "/cutout/alarm/v1"
        private const val CAPABILITY = "cutout_ride_v1"
        private const val WEAR_RECHECK_MS = 15_000L
        private const val RIDE_PUBLISH_INTERVAL_MS = 500L
        private const val MAX_TELEMETRY_AGE_MS = 2_000L
        private const val WEAR_ALARM_MAX_AGE_MS = 30_000L

        internal fun buildRideData(
            presentation: BlePresentation,
            now: ULong,
            nowEpochMs: Long,
            headroom: UShort?,
            useMetricUnits: Boolean,
        ): DataMap {
            val snapshot = presentation.telemetry
            val connected = presentation.session?.connection?.let {
                it.readiness == MobileConnectionReadinessDto.VERIFIED &&
                    it.transport == MobileConnectionTransportStateDto.CONNECTED
            } == true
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
            val validUntilEpochMs = oldestIncludedSampleAtMs?.let { observedAtMs ->
                nowEpochMs + (MAX_TELEMETRY_AGE_MS - (now - observedAtMs).toLong()).coerceAtLeast(0L)
            } ?: nowEpochMs
            val margin = mobileResolveHorizonWristMargin(
                headroom,
                !connected || snapshot == null || !(hasSpeed || hasBattery || hasPwm),
                MobileHorizonWristMarginPolicyDto.WearBands,
            )
            val speedDisplay = speed?.takeIf { hasSpeed }?.let {
                rideSpeedDisplayForUnits(it.value.value.toLong(), useMetricUnits)
            }
            val distanceDisplay = snapshot?.tripDistance?.takeIf { connected }?.let {
                rideDistanceDisplayForUnits(it.value.value.coerceAtMost(Long.MAX_VALUE.toULong()).toLong(), useMetricUnits)
            }
            return DataMap().apply {
                putString("type", "ride")
                putBoolean("connected", connected)
                putBoolean("stale", !connected || snapshot == null ||
                    !(hasSpeed || hasBattery || hasPwm) || validUntilEpochMs <= nowEpochMs)
                putLong("updatedAtElapsedMs", now.toLong())
                putLong("publishedAtEpochMs", nowEpochMs)
                putLong("validUntilEpochMs", validUntilEpochMs)
                putBoolean("hasSpeed", hasSpeed)
                speed?.takeIf { hasSpeed }?.let { putInt("speedMmPerSecond", it.value.value) }
                speedDisplay?.let {
                    putString("speedDisplayText", it.text)
                    putString("speedDisplayUnit", rideDisplayUnit(it.unit))
                }
                distanceDisplay?.let {
                    putString("distanceDisplayText", it.text)
                    putString("distanceDisplayUnit", rideDisplayUnit(it.unit))
                }
                putBoolean("hasBattery", hasBattery)
                battery?.takeIf { hasBattery }?.let {
                    putInt("batteryPercent", it.percent.toInt())
                    putBoolean("batteryEstimated", it.isEstimated)
                }
                putBoolean("hasPwm", hasPwm)
                pwm?.takeIf { hasPwm }?.let { putInt("dutyPermille", it.permille.toInt()) }
                putBoolean("hasHeadroom", connected && headroom != null)
                headroom?.let { putInt("headroomPermille", it.toInt()) }
                putString("marginSeverity", margin.severity.wireValue())
                putBoolean("showsWarningRing", margin.showsWarningRing)
            }
        }

        private fun MobileHorizonMarginSeverityDto.wireValue(): String = when (this) {
            MobileHorizonMarginSeverityDto.ALARM -> "ALARM"
            MobileHorizonMarginSeverityDto.CAUTION -> "CAUTION"
            MobileHorizonMarginSeverityDto.HEALTHY -> "HEALTHY"
            MobileHorizonMarginSeverityDto.STALE -> "STALE"
            MobileHorizonMarginSeverityDto.UNAVAILABLE -> "UNAVAILABLE"
        }

        private fun rideDisplayUnit(unit: MobileRideDisplayUnitDto): String = when (unit) {
            MobileRideDisplayUnitDto.MILES_PER_HOUR -> "mph"
            MobileRideDisplayUnitDto.KILOMETRES_PER_HOUR -> "km/h"
            MobileRideDisplayUnitDto.MILES -> "mi"
            MobileRideDisplayUnitDto.KILOMETRES -> "km"
            MobileRideDisplayUnitDto.KILOWATTS -> "kW"
            MobileRideDisplayUnitDto.PERCENT -> "%"
        }
    }
}
