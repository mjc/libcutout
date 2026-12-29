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
import uniffi.cutout_mobile_ffi.MobileHorizonWristFrameDto
import uniffi.cutout_mobile_ffi.MobileHorizonWristInputDto
import uniffi.cutout_mobile_ffi.MobileHorizonMarginSeverityDto
import uniffi.cutout_mobile_ffi.MobileHorizonWristMarginPolicyDto
import uniffi.cutout_mobile_ffi.MobilePhoneAlarmEventDto
import uniffi.cutout_mobile_ffi.MobileRideDisplayUnitDto
import uniffi.cutout_mobile_ffi.mobileResolveHorizonWristFrame
import uniffi.cutout_mobile_ffi.mobileResolveHorizonWristMargin
import uniffi.cutout_mobile_ffi.rideDistanceDisplayForUnits
import uniffi.cutout_mobile_ffi.rideSpeedDisplayForUnits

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
        val frame = presentation.wristFrame(elapsedMs.toULong(), System.currentTimeMillis())
        val headroom = if (frame.pwmPermille != null) {
            resolveSessionState()?.deviceCockpitHeadroomSummary(frame.nowMs, frame.maxAgeMs, 0.toUShort())?.latestHeadroomPermille
        } else null
        if (closed) return
        if (wearReachable) {
            val data = buildRideData(frame, headroom, metric)
            val request = PutDataMapRequest.create(RIDE_PATH).apply { dataMap.putAll(data) }
                .asPutDataRequest().setUrgent()
            dataClient.putDataItem(request)
                .addOnFailureListener { error ->
                    Log.w(TAG, "Could not publish ride telemetry to Wear OS", error)
                }
        }
        garmin.publish(frame, headroom?.toInt(), metric)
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
        private const val WEAR_ALARM_MAX_AGE_MS = 30_000L

        internal fun buildRideData(
            frame: MobileHorizonWristFrameDto,
            headroom: UShort?,
            useMetricUnits: Boolean,
        ): DataMap {
            val stale = frame.validUntilEpochMs <= frame.nowEpochMs
            val margin = mobileResolveHorizonWristMargin(
                headroom, stale, MobileHorizonWristMarginPolicyDto.WearBands,
            )
            return DataMap().apply {
                putString("type", "ride")
                putBoolean("connected", frame.connected)
                putBoolean("stale", stale)
                putLong("updatedAtElapsedMs", frame.nowMs.toLong())
                putLong("publishedAtEpochMs", frame.nowEpochMs)
                putLong("validUntilEpochMs", frame.validUntilEpochMs)
                putLong("maxAgeMs", frame.maxAgeMs.coerceAtMost(Long.MAX_VALUE.toULong()).toLong())
                putLong("maxClockSkewMs", frame.maxClockSkewMs.coerceAtMost(Long.MAX_VALUE.toULong()).toLong())
                putBoolean("hasSpeed", frame.speedMmPerS != null)
                frame.speedMmPerS?.let { speed ->
                    val display = rideSpeedDisplayForUnits(speed.toLong(), useMetricUnits)
                    putInt("speedMmPerSecond", speed)
                    putString("speedDisplayText", display.text)
                    putString("speedDisplayUnit", rideDisplayUnit(display.unit))
                }
                frame.tripDistanceMm?.let { distance ->
                    val display = rideDistanceDisplayForUnits(distance.coerceAtMost(Long.MAX_VALUE.toULong()).toLong(), useMetricUnits)
                    putString("distanceDisplayText", display.text)
                    putString("distanceDisplayUnit", rideDisplayUnit(display.unit))
                }
                putBoolean("hasBattery", frame.battery != null)
                frame.battery?.let {
                    putInt("batteryPercent", it.percent.toInt())
                    putBoolean("batteryEstimated", it.isEstimated)
                }
                putBoolean("hasPwm", frame.pwmPermille != null)
                frame.pwmPermille?.let { putInt("dutyPermille", it.toInt()) }
                putBoolean("hasHeadroom", headroom != null)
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
    }
}

internal fun BlePresentation.wristFrame(nowMs: ULong, nowEpochMs: Long): MobileHorizonWristFrameDto =
    mobileResolveHorizonWristFrame(
        MobileHorizonWristInputDto(
            displayIsLive = false,
            connection = session?.connection,
            speedMmPerS = telemetry?.speed?.value?.value,
            speedAtMs = telemetry?.speedObservedAtMs?.milliseconds,
            pwmPermille = telemetry?.pwm?.permille,
            pwmAtMs = telemetry?.pwmObservedAtMs?.milliseconds,
            tripDistanceMm = telemetry?.tripDistance?.value?.value,
            reported = telemetry?.horizonBatteryReportedInput(),
            estimated = telemetry?.horizonBatteryEstimatedInput(),
            sampleAtMs = null,
            voltageAtMs = null,
            currentAtMs = null,
            powerAtMs = null,
            motorTemperatureAtMs = null,
            controllerTemperatureAtMs = null,
            footpadContactAtMs = null,
            footpadAdc1AtMs = null,
            footpadAdc2AtMs = null,
            nowMs = nowMs,
            nowEpochMs = nowEpochMs,
        ),
    )

internal fun rideDisplayUnit(unit: MobileRideDisplayUnitDto): String = when (unit) {
    MobileRideDisplayUnitDto.MILES_PER_HOUR -> "mph"
    MobileRideDisplayUnitDto.KILOMETRES_PER_HOUR -> "km/h"
    MobileRideDisplayUnitDto.MILES -> "mi"
    MobileRideDisplayUnitDto.KILOMETRES -> "km"
    MobileRideDisplayUnitDto.KILOWATTS -> "kW"
    MobileRideDisplayUnitDto.PERCENT -> "%"
}
