package lol.cutout

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileDemoTelemetryFrameDto
import uniffi.cutout_mobile_ffi.MobileDemoVehicleProfileDto
import uniffi.cutout_mobile_ffi.MobileDeviceActionIdDto
import uniffi.cutout_mobile_ffi.MobileDeviceActionSubmissionException
import uniffi.cutout_mobile_ffi.MobileDeviceSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionStepDto
import uniffi.cutout_mobile_ffi.MobileDeviceSettingRequestException
import uniffi.cutout_mobile_ffi.MobileFakeDemoDevice
import uniffi.cutout_mobile_ffi.MobileHeadroomTraceProjectionDto
import uniffi.cutout_mobile_ffi.MobileParserDiagnosticsDto
import uniffi.cutout_mobile_ffi.MobilePhoneControlException
import uniffi.cutout_mobile_ffi.MobilePhoneDriveSnapshotDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveTransportStatusDto
import uniffi.cutout_mobile_ffi.MobileRideSessionPeaksDto
import uniffi.cutout_mobile_ffi.MobileSettingIdDto
import uniffi.cutout_mobile_ffi.MobileSettingValueDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVehicleSelectionException
import uniffi.cutout_mobile_ffi.MobileVescDrivetrainDraft
import uniffi.cutout_mobile_ffi.MobileVescDrivetrainException
import java.io.Closeable

/** Snapshot published by [DemoModeController] to drive production UI panels without DB writes. */
data class DemoDashboardState(
    val profile: MobileDemoVehicleProfileDto,
    val frame: MobileDemoTelemetryFrameDto,
    val presentation: BlePresentation,
    val traceProjection: MobileHeadroomTraceProjectionDto,
    val sessionPeaks: MobileRideSessionPeaksDto,
    val diagnostics: MobileParserDiagnosticsDto,
    val drivetrainDraft: MobileVescDrivetrainDraft?,
    val phoneDrive: MobilePhoneDriveSnapshotDto,
    /** Current time in the fake device's monotonic clock domain. */
    val monotonicNowMs: ULong,
    val inDropout: Boolean,
    val parked: Boolean,
    val charging: Boolean = false,
    val onTriggerDropout: () -> Unit,
    val onSetParked: (Boolean) -> Unit,
    val onSetCharging: (Boolean) -> Unit = {},
    val onExitDemo: () -> Unit,
) {
    val supportsCharging: Boolean
        get() = profile == MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD
}

/**
 * Isolated interactive Demo Mode driver backed by [MobileFakeDemoDevice] and its in-memory
 * [CutoutSessionStateHandle]. Never touches [RideDatabaseHandle], garage persistence, or SQLite.
 */
class DemoModeController(
    private val handler: Handler = Handler(Looper.getMainLooper()),
    private val tickIntervalMs: Long = DEFAULT_TICK_INTERVAL_MS,
    private val alarmHeadroomPermille: () -> UShort = { 200u },
    private val monotonicNowMs: () -> Long = SystemClock::elapsedRealtime,
    private val wallClockNowMs: () -> Long = System::currentTimeMillis,
    private val onUpdate: (DemoDashboardState?) -> Unit,
) : Closeable {
    internal data class DropoutWindow(val startMs: ULong, val endMs: ULong)

    internal var drive: PhoneDriveSession? = null
        private set
    private var fakeDevice: MobileFakeDemoDevice? = null
    private var ownedSessionState: CutoutSessionStateHandle? = null
    private var latestState: DemoDashboardState? = null
    private var elapsedMs: ULong = 0uL
    private var dropoutWindow: DropoutWindow? = null
    private var revision: ULong = 0uL
    private var tickRunnable: Runnable? = null
    private var tickerPaused: Boolean = false

    val isActive: Boolean
        get() = fakeDevice != null

    fun activeProfile(): MobileDemoVehicleProfileDto? = fakeDevice?.profile()

    fun currentElapsedMs(): ULong = elapsedMs

    fun currentState(): DemoDashboardState? = latestState

    internal fun activeDropoutWindow(): DropoutWindow? = dropoutWindow

    fun sessionState(): CutoutSessionStateHandle? = fakeDevice?.sessionState()

    internal fun phoneDrive(target: DriveTarget, event: DriveEvent): Result<MobilePhoneDriveSnapshotDto> {
        val device = fakeDevice
        val current = drive
        if (current == null || device == null || target.demo !== current || target.token != device.token()) {
            return Result.failure(MobilePhoneControlException.DeviceChanged())
        }
        return try {
            val input = if (event is DriveEvent.Contact) event.copy(at = device.monotonicMs()) else event
            Result.success(current.handle(input))
        } catch (error: MobilePhoneControlException) {
            Result.failure(error)
        }
    }

    fun isParked(): Boolean = fakeDevice?.isParked() == true

    fun setParked(parked: Boolean) {
        val device = fakeDevice ?: return
        device.setParked(parked)
        stepBy(0uL)
    }

    fun isCharging(): Boolean = fakeDevice?.isCharging() == true

    fun setCharging(charging: Boolean) {
        val device = fakeDevice ?: return
        if (device.profile() != MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD) return
        device.setCharging(charging)
        stepBy(0uL)
    }

    fun start(profile: MobileDemoVehicleProfileDto) {
        stopInternal(notify = false)
        tickerPaused = false
        revision = 0uL
        elapsedMs = 0uL
        dropoutWindow = null
        val baseMs = monotonicNowMs().coerceAtLeast(0L).toULong()
        val device = MobileFakeDemoDevice.withBaseMs(profile, baseMs)
        fakeDevice = device
        val session = device.sessionState()
        ownedSessionState = session
        val token = device.token()
        // Synthetic receipts live exclusively in the fake session. No Android BLE client is involved.
        drive = PhoneDriveSession(session, token, device::monotonicMs) { output ->
            output.phoneDrive?.let { write ->
                session.markPhoneDriveTransport(token, write, MobilePhoneDriveTransportStatusDto.SUBMITTED, device.monotonicMs())
            }
        }
        publishAt(device, 0uL)
        scheduleNextTick()
    }

    /** Advances deterministic simulation time in bounded increments and publishes the latest state. */
    fun stepBy(deltaMs: ULong) {
        val device = fakeDevice ?: return
        if (deltaMs == 0uL) {
            publishAt(device, elapsedMs)
            return
        }
        val target = elapsedMs + deltaMs
        var cursor = elapsedMs
        var lastStep: MobileDeviceSessionStepDto? = null
        val alarm = alarmHeadroomPermille()
        while (cursor < target) {
            cursor = minOf(target, cursor + MAX_STEP_CHUNK_MS)
            lastStep = device.step(cursor, alarm)
        }
        elapsedMs = target
        lastStep?.let { publishStep(device, it, target) }
    }

    /** Steps deterministically up to [targetElapsedMs]. */
    fun stepTo(targetElapsedMs: ULong) {
        if (targetElapsedMs >= elapsedMs) {
            stepBy(targetElapsedMs - elapsedMs)
        } else {
            val device = fakeDevice ?: return
            elapsedMs = targetElapsedMs
            publishAt(device, targetElapsedMs)
        }
    }

    /** Injects a simulated telemetry dropout and advances past the staleness threshold. */
    fun triggerDropout(durationMs: ULong = DEFAULT_DROPOUT_DURATION_MS) {
        val device = fakeDevice ?: return
        val startMs = elapsedMs + 1uL
        device.injectDropout(startMs, durationMs)
        dropoutWindow = DropoutWindow(startMs, startMs + durationMs)
        stepBy(DROPOUT_IMMEDIATE_ADVANCE_MS)
    }

    /** Restores an already-running outage without advancing the saved demo clock. */
    internal fun restoreDropout(window: DropoutWindow) {
        val device = fakeDevice ?: return
        if (window.endMs <= window.startMs) return
        device.injectDropout(window.startMs, window.endMs - window.startMs)
        dropoutWindow = window
        publishAt(device, elapsedMs)
    }

    /** Restores a saved lost state if an older bundle has no recorded window. */
    internal fun restoreDropoutAtCurrentTime() {
        val startMs = elapsedMs
        restoreDropout(DropoutWindow(startMs, startMs + DEFAULT_DROPOUT_DURATION_MS))
    }

    fun submitSetting(
        token: MobileConnectionAttemptTokenDto,
        id: MobileSettingIdDto,
        value: MobileSettingValueDto,
        refused: () -> Unit = {},
    ) {
        val device = fakeDevice
        val state = ownedSessionState
        if (device == null || state == null || device.token() != token) {
            refused()
            return
        }
        try {
            state.submitSetting(token, id, value, device.monotonicMs())
        } catch (error: MobileDeviceSettingRequestException) {
            Log.w(TAG, "Demo setting refused for $id", error)
            publishAt(device, elapsedMs)
            refused()
            return
        }
        stepBy(0uL)
    }

    fun submitAction(
        token: MobileConnectionAttemptTokenDto,
        id: MobileDeviceActionIdDto,
        refused: () -> Unit = {},
    ) {
        val device = fakeDevice
        val state = ownedSessionState
        if (device == null || state == null || device.token() != token) {
            refused()
            return
        }
        try {
            state.submitAction(token, id, device.monotonicMs())
        } catch (error: MobileDeviceActionSubmissionException) {
            Log.w(TAG, "Demo action refused for $id", error)
            publishAt(device, elapsedMs)
            refused()
            return
        }
        stepBy(0uL)
    }

    fun selectVehicleKind(
        token: MobileConnectionAttemptTokenDto,
        kind: MobileVehicleKindDto,
        completed: (Result<MobileDeviceSessionSnapshotDto>) -> Unit,
    ) {
        val device = fakeDevice
        val state = ownedSessionState
        if (device == null || state == null || device.token() != token) {
            completed(Result.failure(IllegalStateException("Demo device session unavailable")))
            return
        }
        val result = try {
            Result.success(
                state.selectConnectionVehicleKind(
                    token,
                    kind,
                    wallClockNowMs().coerceAtLeast(0L).toULong(),
                ),
            )
        } catch (error: MobileVehicleSelectionException) {
            Log.w(TAG, "Demo vehicle kind selection failed for $kind", error)
            Result.failure(error)
        }
        completed(result)
        if (result.isSuccess) {
            stepBy(0uL)
        }
    }

    fun loadDrivetrain(
        token: MobileConnectionAttemptTokenDto,
        completed: (Result<MobileVescDrivetrainDraft?>) -> Unit,
    ) {
        val device = fakeDevice
        val state = ownedSessionState
        if (device == null || state == null || device.token() != token) {
            completed(Result.failure(IllegalStateException("Demo device session unavailable")))
            return
        }
        val result = try {
            Result.success(state.restoreConnectionVescDrivetrain(token))
        } catch (error: MobileVescDrivetrainException) {
            Log.w(TAG, "Demo drivetrain load failed", error)
            Result.failure(error)
        }
        completed(result)
    }

    fun saveDrivetrain(
        token: MobileConnectionAttemptTokenDto,
        draft: MobileVescDrivetrainDraft,
        completed: (Result<MobileVescDrivetrainDraft>) -> Unit,
    ) {
        val device = fakeDevice
        val state = ownedSessionState
        if (device == null || state == null || device.token() != token) {
            completed(Result.failure(IllegalStateException("Demo device session unavailable")))
            return
        }
        val result = try {
            Result.success(
                state.saveConnectionVescDrivetrain(
                    token,
                    draft,
                    wallClockNowMs().coerceAtLeast(0L).toULong(),
                ),
            )
        } catch (error: MobileVescDrivetrainException) {
            Log.w(TAG, "Demo drivetrain save failed", error)
            Result.failure(error)
        }
        completed(result)
        if (result.isSuccess) {
            stepBy(0uL)
        }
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
        drive = null
        ownedSessionState?.close()
        ownedSessionState = null
        fakeDevice?.close()
        fakeDevice = null
        dropoutWindow = null
        latestState = null
        if (notify) onUpdate(null)
    }

    private fun scheduleNextTick() {
        tickRunnable?.let(handler::removeCallbacks)
        if (tickerPaused || tickIntervalMs <= 0L || fakeDevice == null) return
        val runnable = object : Runnable {
            override fun run() {
                val device = fakeDevice ?: return
                val next = elapsedMs + tickIntervalMs.toULong()
                elapsedMs = next
                publishAt(device, next)
                if (!tickerPaused && fakeDevice === device && tickRunnable === this) {
                    handler.postDelayed(this, tickIntervalMs)
                }
            }
        }
        tickRunnable = runnable
        handler.postDelayed(runnable, tickIntervalMs)
    }

    private fun publishAt(device: MobileFakeDemoDevice, atMs: ULong) {
        val step = device.step(atMs, alarmHeadroomPermille())
        publishStep(device, step, atMs)
    }

    private fun publishStep(
        device: MobileFakeDemoDevice,
        step: MobileDeviceSessionStepDto,
        atMs: ULong,
    ) {
        val state = ownedSessionState ?: return
        revision += 1uL
        val alarm = alarmHeadroomPermille()
        val sessionSnapshot = state.deviceSessionSnapshot()
        val settingsSnapshot = state.settings()
        val bmsSnapshot = state.bmsSnapshot()
        val drivetrainDraft = device.drivetrainDraft()
        drive?.tick(true)
        val phoneDriveSnapshot = state.phoneDriveSnapshot()
        val frame = device.latestFrame()
        val trace = device.headroomTrace(atMs, STALE_AFTER_MS, alarm)
        val peaks = device.sessionPeaks()
        val window = dropoutWindow
        val inDropout = (window != null && atMs >= window.startMs && atMs < window.endMs) ||
            (frame.pwmPermille != null && trace.isStale)
        if (window != null && atMs >= window.endMs) {
            dropoutWindow = null
        }
        val presentation = BlePresentation(
            scanning = false,
            devices = emptyList(),
            phase = NativePhase.IDLE,
            session = sessionSnapshot,
            telemetry = step.telemetry,
            settings = settingsSnapshot,
            bms = bmsSnapshot,
            problem = false,
            selectedVehicleIdentifier = sessionSnapshot.connection.token?.platformIdentifier,
            notificationCount = revision,
            chargeEstimate = null,
            phoneDrive = phoneDriveSnapshot,
        )
        val supportsCharging = frame.profile == MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD
        val published = DemoDashboardState(
            profile = frame.profile,
            frame = frame,
            presentation = presentation,
            traceProjection = trace,
            sessionPeaks = peaks,
            diagnostics = step.diagnostics,
            drivetrainDraft = drivetrainDraft,
            phoneDrive = phoneDriveSnapshot,
            monotonicNowMs = device.monotonicMs(),
            inDropout = inDropout,
            parked = device.isParked(),
            charging = supportsCharging && device.isCharging(),
            onTriggerDropout = { triggerDropout() },
            onSetParked = ::setParked,
            onSetCharging = ::setCharging,
            onExitDemo = { stop() },
        )
        latestState = published
        onUpdate(published)
    }

    companion object {
        private const val TAG = "CutoutDemoMode"
        internal const val DEFAULT_TICK_INTERVAL_MS = 250L
        internal const val STALE_AFTER_MS = 2_000uL
        internal const val DEFAULT_DROPOUT_DURATION_MS = 4_500uL
        private const val DROPOUT_IMMEDIATE_ADVANCE_MS = 2_500uL
        private const val MAX_STEP_CHUNK_MS = 500uL
    }
}
