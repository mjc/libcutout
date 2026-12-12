package lol.cutout

import android.os.Handler
import android.os.Looper
import uniffi.cutout_mobile_ffi.Angle
import uniffi.cutout_mobile_ffi.AngleReading
import uniffi.cutout_mobile_ffi.BatteryCurrent
import uniffi.cutout_mobile_ffi.BatteryCurrentReading
import uniffi.cutout_mobile_ffi.BatteryLevel
import uniffi.cutout_mobile_ffi.BatteryLevelReading
import uniffi.cutout_mobile_ffi.Distance
import uniffi.cutout_mobile_ffi.DistanceReading
import uniffi.cutout_mobile_ffi.DutyCycle
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptSnapshotDto
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileConnectionTransportStateDto
import uniffi.cutout_mobile_ffi.MobileDemoTelemetryFrameDto
import uniffi.cutout_mobile_ffi.MobileDemoTelemetrySimulator
import uniffi.cutout_mobile_ffi.MobileDemoVehicleProfileDto
import uniffi.cutout_mobile_ffi.MobileDeviceIdentityDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTraceProjectionDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobileProtocolFamilyDto
import uniffi.cutout_mobile_ffi.MobileRideSessionPeaksDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationProvenanceDto
import uniffi.cutout_mobile_ffi.MobileVehicleClassificationRequirementDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.MobileVescApplicationDiscoveryDto
import uniffi.cutout_mobile_ffi.PhaseCurrent
import uniffi.cutout_mobile_ffi.PhaseCurrentReading
import uniffi.cutout_mobile_ffi.Power
import uniffi.cutout_mobile_ffi.PowerFlowDirection
import uniffi.cutout_mobile_ffi.PowerReading
import uniffi.cutout_mobile_ffi.RideOperatingState
import uniffi.cutout_mobile_ffi.Speed
import uniffi.cutout_mobile_ffi.SpeedReading
import uniffi.cutout_mobile_ffi.Temperature
import uniffi.cutout_mobile_ffi.TemperatureReading
import uniffi.cutout_mobile_ffi.Voltage
import uniffi.cutout_mobile_ffi.VoltageReading
import java.io.Closeable
import java.util.Locale
import kotlin.math.abs

/** Snapshot published by [DemoModeController] to drive [RideDashboardView] without DB writes. */
data class DemoDashboardState(
    val profile: MobileDemoVehicleProfileDto,
    val frame: MobileDemoTelemetryFrameDto,
    val presentation: BlePresentation,
    val traceProjection: MobileHeadroomTraceProjectionDto,
    val sessionPeaks: MobileRideSessionPeaksDto,
    val inDropout: Boolean,
    val onTriggerDropout: () -> Unit,
    val onExitDemo: () -> Unit,
)

/**
 * Isolated interactive Demo Mode driver backed by [MobileDemoTelemetrySimulator].
 * Never touches [RideDatabaseHandle], garage persistence, or ride recording.
 */
class DemoModeController(
    private val handler: Handler = Handler(Looper.getMainLooper()),
    private val tickIntervalMs: Long = DEFAULT_TICK_INTERVAL_MS,
    private val alarmHeadroomPermille: () -> UShort = { 200u },
    private val onUpdate: (DemoDashboardState?) -> Unit,
) : Closeable {
    private data class DropoutWindow(val startMs: ULong, val endMs: ULong)

    private var simulator: MobileDemoTelemetrySimulator? = null
    private var elapsedMs: ULong = 0uL
    private var dropoutWindow: DropoutWindow? = null
    private var connectionGeneration: ULong = 1uL
    private var revision: ULong = 0uL
    private var tickRunnable: Runnable? = null
    private var tickerPaused: Boolean = false

    val isActive: Boolean
        get() = simulator != null

    fun activeProfile(): MobileDemoVehicleProfileDto? = simulator?.profile()

    fun currentElapsedMs(): ULong = elapsedMs

    fun start(profile: MobileDemoVehicleProfileDto) {
        stopInternal(notify = false)
        tickerPaused = false
        connectionGeneration += 1uL
        revision = 0uL
        elapsedMs = 0uL
        dropoutWindow = null
        val sim = MobileDemoTelemetrySimulator(profile)
        simulator = sim
        publishAt(sim, 0uL)
        scheduleNextTick()
    }

    /** Advances deterministic simulation time in bounded increments and publishes the latest frame. */
    fun stepBy(deltaMs: ULong) {
        val sim = simulator ?: return
        if (deltaMs == 0uL) {
            publishAt(sim, elapsedMs)
            return
        }
        val target = elapsedMs + deltaMs
        var cursor = elapsedMs
        while (cursor < target) {
            cursor = minOf(target, cursor + MAX_STEP_CHUNK_MS)
            sim.step(cursor)
        }
        elapsedMs = target
        publishLastStepped(sim, target)
    }

    /** Steps deterministically up to [targetElapsedMs]. */
    fun stepTo(targetElapsedMs: ULong) {
        if (targetElapsedMs >= elapsedMs) {
            stepBy(targetElapsedMs - elapsedMs)
        } else {
            val sim = simulator ?: return
            elapsedMs = targetElapsedMs
            publishAt(sim, targetElapsedMs)
        }
    }

    /** Injects a simulated telemetry dropout and advances past the staleness threshold. */
    fun triggerDropout(durationMs: ULong = DEFAULT_DROPOUT_DURATION_MS) {
        val sim = simulator ?: return
        val startMs = elapsedMs + 1uL
        sim.injectDropout(startMs, durationMs)
        dropoutWindow = DropoutWindow(startMs, startMs + durationMs)
        stepBy(DROPOUT_IMMEDIATE_ADVANCE_MS)
    }

    fun stop() {
        stopInternal(notify = true)
    }

    fun pauseTicker() {
        tickerPaused = true
        tickRunnable?.let(handler::removeCallbacks)
        tickRunnable = null
    }

    fun resumeTicker() {
        if (!tickerPaused) return
        tickerPaused = false
        scheduleNextTick()
    }

    override fun close() {
        stopInternal(notify = false)
    }

    private fun stopInternal(notify: Boolean) {
        tickerPaused = false
        tickRunnable?.let(handler::removeCallbacks)
        tickRunnable = null
        simulator?.close()
        simulator = null
        dropoutWindow = null
        if (notify) onUpdate(null)
    }

    private fun scheduleNextTick() {
        tickRunnable?.let(handler::removeCallbacks)
        if (tickerPaused || tickIntervalMs <= 0L || simulator == null) return
        val runnable = object : Runnable {
            override fun run() {
                val sim = simulator ?: return
                val next = elapsedMs + tickIntervalMs.toULong()
                elapsedMs = next
                publishAt(sim, next)
                if (simulator != null) {
                    handler.postDelayed(this, tickIntervalMs)
                }
            }
        }
        tickRunnable = runnable
        handler.postDelayed(runnable, tickIntervalMs)
    }

    private fun publishAt(sim: MobileDemoTelemetrySimulator, atMs: ULong) {
        val frame = sim.step(atMs)
        publishFrame(sim, frame, atMs)
    }

    private fun publishLastStepped(sim: MobileDemoTelemetrySimulator, atMs: ULong) {
        val frame = sim.step(atMs)
        publishFrame(sim, frame, atMs)
    }

    private fun publishFrame(
        sim: MobileDemoTelemetrySimulator,
        frame: MobileDemoTelemetryFrameDto,
        atMs: ULong,
    ) {
        revision += 1uL
        val trace = sim.projectHeadroomTrace(atMs, STALE_AFTER_MS, alarmHeadroomPermille())
        val peaks = sim.sessionPeaks()
        val window = dropoutWindow
        val inDropout = (window != null && atMs >= window.startMs && atMs < window.endMs) ||
            (frame.pwmPermille != null && trace.isStale)
        if (window != null && atMs >= window.endMs) {
            dropoutWindow = null
        }
        val presentation = demoFrameToBlePresentation(frame, connectionGeneration, revision)
        onUpdate(
            DemoDashboardState(
                profile = frame.profile,
                frame = frame,
                presentation = presentation,
                traceProjection = trace,
                sessionPeaks = peaks,
                inDropout = inDropout,
                onTriggerDropout = { triggerDropout() },
                onExitDemo = { stop() },
            ),
        )
    }

    companion object {
        internal const val DEFAULT_TICK_INTERVAL_MS = 250L
        internal const val STALE_AFTER_MS = 2_000uL
        internal const val DEFAULT_DROPOUT_DURATION_MS = 4_500uL
        private const val DROPOUT_IMMEDIATE_ADVANCE_MS = 2_500uL
        private const val MAX_STEP_CHUNK_MS = 500uL
    }
}

internal fun demoFrameToBlePresentation(
    frame: MobileDemoTelemetryFrameDto,
    generation: ULong,
    revision: ULong,
): BlePresentation {
    val protocol = when (frame.profile) {
        MobileDemoVehicleProfileDto.ELECTRIC_UNICYCLE -> MobileProtocolFamilyDto.VETERAN_LEAPERKIM_NOSFET
        MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD -> MobileProtocolFamilyDto.VESC
        MobileDemoVehicleProfileDto.ELECTRIC_SKATEBOARD -> MobileProtocolFamilyDto.BACKFIRE
    }
    val vescApplication = when (frame.profile) {
        MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD -> MobileVescApplicationDiscoveryDto.REFLOAT
        MobileDemoVehicleProfileDto.ELECTRIC_UNICYCLE,
        MobileDemoVehicleProfileDto.ELECTRIC_SKATEBOARD,
        -> null
    }
    val identity = MobileDeviceIdentityDto(
        protocol = protocol,
        vehicleKind = frame.vehicleKind,
        classificationProvenance = MobileVehicleClassificationProvenanceDto.PROTOCOL,
        classificationRequirement = MobileVehicleClassificationRequirementDto.RESOLVED,
        vescApplication = vescApplication,
        vescApplicationQuery = null,
        model = frame.displayName,
    )
    val connection = MobileConnectionAttemptSnapshotDto(
        generation = generation,
        revision = revision,
        token = MobileConnectionAttemptTokenDto(
            generation = generation,
            platformIdentifier = "demo:${frame.profile.name.lowercase(Locale.ROOT)}",
        ),
        readiness = MobileConnectionReadinessDto.VERIFIED,
        transport = MobileConnectionTransportStateDto.CONNECTED,
        deadlineMs = null,
    )
    val batteryCurrent = when {
        frame.batteryCurrentMilliamps > 0 -> BatteryCurrent.CurrentOut(frame.batteryCurrentMilliamps.toUInt())
        frame.batteryCurrentMilliamps < 0 -> BatteryCurrent.CurrentIn((-frame.batteryCurrentMilliamps).toUInt())
        else -> BatteryCurrent.Zero
    }
    val timestamp = MobileMonotonicMillisDto(frame.elapsedMs)
    val src = MobileValueSourceDto.REPORTED
    val qual = MobileValueQualityDto.KNOWN
    val ver = MobileVerificationStatusDto.HARDWARE_VERIFIED

    val telemetry = MobileTelemetrySnapshotDto(
        atMs = timestamp,
        speedObservedAtMs = timestamp,
        batteryCurrentObservedAtMs = timestamp,
        voltageObservedAtMs = timestamp,
        pwmObservedAtMs = frame.pwmPermille?.let { timestamp },
        speed = SpeedReading(Speed(frame.speedMmPerS), src, qual, ver),
        vescDrivetrainContext = null,
        configuredVescDrivetrains = emptyList(),
        operatingState = if (abs(frame.speedMmPerS) > 300) RideOperatingState.RIDING else RideOperatingState.STANDING,
        vescOperatingMode = null,
        vescWarning = null,
        vescStopReason = null,
        voltage = VoltageReading(Voltage(frame.voltageMillivolts.toInt()), src, qual, ver),
        batteryCurrent = BatteryCurrentReading(batteryCurrent, src, qual, ver),
        chargeMode = null,
        motorCurrent = frame.motorCurrentMilliamps?.let { PhaseCurrentReading(PhaseCurrent(it), src, qual, ver) },
        power = PowerReading(Power(frame.powerMilliwatts.toLong()), src, qual, ver),
        powerObservedAtMs = timestamp,
        powerFlow = when {
            frame.batteryCurrentMilliamps > 0 -> PowerFlowDirection.DISCHARGE
            frame.batteryCurrentMilliamps < 0 -> PowerFlowDirection.REGENERATION
            else -> PowerFlowDirection.ZERO
        },
        voltageSag = null,
        controllerTemperature = TemperatureReading(Temperature(frame.temperatureMillicelsius), src, qual, ver),
        controllerTemperatureObservedAtMs = timestamp,
        motorTemperature = null,
        motorTemperatureObservedAtMs = null,
        batteryTemperature = null,
        batteryTemperatureObservedAtMs = null,
        pwm = frame.pwmPermille?.let { DutyCycle(it.coerceAtMost(1_000u).toShort()) },
        distance = DistanceReading(Distance(frame.odometerMm), src, qual, ver),
        tripDistance = DistanceReading(Distance(frame.tripDistanceMm), src, qual, ver),
        limpHomeRange = null,
        pitch = frame.pitchMillidegrees?.let { AngleReading(Angle(it), src, qual, ver) },
        balanceAngle = null,
        roll = frame.rollMillidegrees?.let { AngleReading(Angle(it), src, qual, ver) },
        footpad = null,
        batteryLevelReported = BatteryLevelReading(BatteryLevel(frame.batteryPercent), src, qual, ver),
        batteryLevelReportedObservedAtMs = timestamp,
        batteryLevelEstimated = null,
        batteryLevelEstimatedObservedAtMs = null,
    )

    return BlePresentation(
        scanning = false,
        devices = emptyList(),
        phase = NativePhase.IDLE,
        session = MobileDeviceSessionSnapshotDto(connection = connection, identity = identity),
        telemetry = telemetry,
        settings = null,
        bms = null,
        problem = false,
        selectedVehicleIdentifier = connection.token?.platformIdentifier,
        notificationCount = revision,
        chargeEstimate = null,
    )
}
