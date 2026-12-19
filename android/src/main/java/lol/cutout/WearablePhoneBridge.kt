package lol.cutout

import android.content.Context
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import com.google.android.gms.wearable.DataClient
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
class WearablePhoneBridge(context: Context, private val app: CutoutApplication) : DataClient.OnDataChangedListener {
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
    private val sessionStateRequested = AtomicBoolean(false)
    private val observers = listOf(
        app.bluetooth.addObserver(::publish),
        app.phoneAlarms.addAlarmObserver { requestId, event ->
            publishAlarm(requestId, event)
            garmin.publishAlarm(event)
        },
        app.phoneAlarms.addAlarmCancellationObserver(::cancelAlarm),
    )

    fun start() {
        garmin.start()
        dataClient.addListener(this)
        ensureSessionState()
        publish(app.bluetooth.latestPresentation)
    }

    fun setUseMetricUnits(enabled: Boolean) {
        if (useMetricUnits == enabled) return
        useMetricUnits = enabled
        if (!closed) {
            publish(app.bluetooth.latestPresentation)
        }
    }

    fun close() {
        closed = true
        dataClient.removeListener(this)
        observers.forEach(AutoCloseable::close)
        garmin.close()
    }

    override fun onDataChanged(events: com.google.android.gms.wearable.DataEventBuffer) = Unit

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
                    publish(app.bluetooth.latestPresentation)
                }
            }.onFailure {
                sessionStateRequested.set(false)
            }
        }
    }

    private fun publish(presentation: BlePresentation) {
        if (closed) return
        val metric = useMetricUnits
        val snapshot = presentation.telemetry
        val now = SystemClock.elapsedRealtime().toULong()
        val connected = presentation.session?.connection?.let {
            it.readiness == MobileConnectionReadinessDto.VERIFIED &&
                it.transport == MobileConnectionTransportStateDto.CONNECTED
        } == true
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
        val validUntilEpochMs = oldestIncludedSampleAtMs?.let { observedAtMs ->
            nowEpochMs + (MAX_TELEMETRY_AGE_MS - (now - observedAtMs).toLong()).coerceAtLeast(0L)
        } ?: nowEpochMs
        val headroom = if (connected && pwmFresh) {
            resolveSessionState()?.deviceCockpitHeadroomTrace(now, 2_000UL, 0.toUShort())?.latestHeadroomPermille
        } else null
        val margin = mobileResolveHorizonWristMargin(
            headroom,
            !connected || snapshot == null || !(hasSpeed || hasBattery || hasPwm),
            MobileHorizonWristMarginPolicyDto.WearBands,
        )
        val speedDisplay = speed?.takeIf { hasSpeed }?.let {
            rideSpeedDisplayForUnits(it.value.value.toLong(), metric)
        }
        val distanceDisplay = snapshot?.tripDistance?.takeIf { connected }?.let {
            rideDistanceDisplayForUnits(it.value.value.coerceAtMost(Long.MAX_VALUE.toULong()).toLong(), metric)
        }
        val data = DataMap().apply {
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
            battery?.takeIf { hasBattery }?.let { putInt("batteryPercent", it.value.value.toInt()) }
            putBoolean("hasPwm", hasPwm)
            pwm?.takeIf { hasPwm }?.let { putInt("dutyPermille", it.permille.toInt()) }
            putBoolean("hasHeadroom", connected && headroom != null)
            headroom?.let { putInt("headroomPermille", it.toInt()) }
            putString("marginSeverity", margin.severity.wireValue())
            putBoolean("showsWarningRing", margin.showsWarningRing)
        }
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
        private const val MAX_TELEMETRY_AGE_MS = 2_000L
        private const val WEAR_ALARM_MAX_AGE_MS = 30_000L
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
