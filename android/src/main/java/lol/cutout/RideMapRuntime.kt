package lol.cutout

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileGarageCommand
import uniffi.cutout_mobile_ffi.MobileGarageOwner
import uniffi.cutout_mobile_ffi.MobileGarageSnapshotObservationDto
import uniffi.cutout_mobile_ffi.MobileGarageVehicleDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.telemetrySampleIsFresh
import uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyOwner
import uniffi.cutout_mobile_ffi.MobileMusicProviderLifecycle
import uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto
import uniffi.cutout_mobile_ffi.MobileRideHistorySelection
import uniffi.cutout_mobile_ffi.MobileRideIdDto
import uniffi.cutout_mobile_ffi.MobileRideLifecycleStateDto
import uniffi.cutout_mobile_ffi.MobileRideMapCore
import uniffi.cutout_mobile_ffi.MobileRideMapCoreOutcomeDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSnapshotDto
import uniffi.cutout_mobile_ffi.MobileRideMapLifecyclePollDto
import uniffi.cutout_mobile_ffi.MobileRideMapLocationAcquisitionDto
import uniffi.cutout_mobile_ffi.MobileRideMapLocationDemandReceipt
import uniffi.cutout_mobile_ffi.MobileRideMapLocationEnvironmentDto
import uniffi.cutout_mobile_ffi.MobileRideMapRecordingWorkPermit
import uniffi.cutout_mobile_ffi.MobileRideMapSpeedObservationDto
import uniffi.cutout_mobile_ffi.MobileRideMapTelemetryObservationDto
import uniffi.cutout_mobile_ffi.RideDatabaseHandle
import uniffi.cutout_mobile_ffi.openRideDatabase
import uniffi.cutout_mobile_ffi.shouldPublishRideSnapshot
import java.io.Closeable
import java.util.concurrent.CompletableFuture
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

/** A UI-facing copy of the authoritative Rust ride state. */
data class RideMapPresentation(
    val snapshot: MobileRideMapCoreSnapshotDto? = null,
    val error: String? = null,
    val ready: Boolean = false,
    val locationAcquisition: MobileRideMapLocationAcquisitionDto? = null,
)

/** Native callback owner that must drain Rust-required effects before a Stop reaches Core. */
interface RideMapStopAdmissionFence {
    fun beforeRideStop(proceed: () -> Unit)
    fun onRideStopFailed()
    fun onRideRecordingActive()
}

/**
 * Process-scoped owner for the one durable ride database and its Rust ride-map core.
 * All FFI reads and mutations share one bounded serialized worker. Platform location and
 * permission effects remain with the Activity/foreground-service owner.
 */
class RideMapRuntime internal constructor(context: Context, private val databaseName: String) : Closeable {
    constructor(context: Context) : this(context, DATABASE_NAME)
    private val appContext = context.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private val worker = ThreadPoolExecutor(
        1, 1, 0L, TimeUnit.MILLISECONDS, LinkedBlockingQueue(),
        { task -> Thread(task, "CutoutRideMap").apply { isDaemon = true } },
        ThreadPoolExecutor.AbortPolicy(),
    )
    private val observers = linkedSetOf<(RideMapPresentation) -> Unit>()
    private val garageObservers = java.util.concurrent.CopyOnWriteArraySet<(List<MobileGarageVehicleDto>) -> Unit>()
    private val garageOwner = MobileGarageOwner()
    private val lock = Any()
    private val requiredWorkLock = Any()
    private val selectionLock = Any()
    private val databaseReady = CompletableFuture<RideDatabaseHandle>()
    private var ordinaryQueued = 0
    private var inFlightReservations = 0
    private var cleanupScheduled = false

    @Volatile private var database: RideDatabaseHandle? = null
    @Volatile private var core: MobileRideMapCore? = null
    @Volatile private var locationDemandController: uniffi.cutout_mobile_ffi.MobileRideMapLocationDemandController? = null
    @Volatile private var historySelection: MobileRideHistorySelection? = null
    @Volatile private var presentation = RideMapPresentation()
    @Volatile private var closed = false
    @Volatile private var stopAdmissionFence: RideMapStopAdmissionFence? = null
    @Volatile private var musicHistoryPolicyOwner: MobileMusicHistoryPolicyOwner? = null

    init {
        enqueue(
            work = {
                var openedDatabase: RideDatabaseHandle? = null
                var openedCore: MobileRideMapCore? = null
                try {
                    val databaseFile = appContext.getDatabasePath(databaseName)
                    databaseFile.parentFile?.mkdirs()
                    val db = openRideDatabase(databaseFile.absolutePath)
                    openedDatabase = db
                    val rideCore = MobileRideMapCore.withDatabase(db)
                    openedCore = rideCore
                    locationDemandController = rideCore.newLocationDemandController()
                    // Restore must complete on the serialized ride owner before any ride command.
                    rideCore.restore(elapsedRealtimeMillis())
                    val restored = RideMapPresentation(
                        snapshot = rideCore.currentSnapshot(elapsedRealtimeMillis()),
                        error = rideCore.initializationError()?.toString(),
                        ready = rideCore.isReady(),
                    )
                    database = db
                    core = rideCore
                    synchronized(selectionLock) {
                        if (!closed) {
                            historySelection = db.createHistorySelection()
                        }
                    }
                    databaseReady.complete(db)
                    restored
                } catch (error: Exception) {
                    databaseReady.completeExceptionally(error)
                    try {
                        openedCore?.close()
                    } catch (_: Throwable) {
                    }
                    try {
                        openedDatabase?.close()
                    } catch (_: Throwable) {
                    }
                    throw error
                }
            },
            completed = { result ->
                publish(result.fold(
                    onSuccess = { it },
                    onFailure = {
                        databaseReady.completeExceptionally(it)
                        RideMapPresentation(error = it.message ?: it.toString(), ready = false)
                    },
                ))
            },
        )
    }

    /** Returns this runtime's shared database to another serialized native owner. */
    fun databaseForNativeOwner(): RideDatabaseHandle {
        check(Looper.myLooper() != Looper.getMainLooper()) {
            "Waiting for the ride database is not allowed on the main thread"
        }
        return try {
            databaseReady.get()
        } catch (error: Exception) {
            throw IllegalStateException("Ride database initialization failed", error.cause ?: error)
        }
    }

    fun observe(observer: (RideMapPresentation) -> Unit): AutoCloseable {
        synchronized(lock) { observers += observer }
        main.post {
            val snapshot = synchronized(lock) {
                if (closed || observer !in observers) return@post
                presentation
            }
            observer(snapshot)
        }
        return Closeable { synchronized(lock) { observers -= observer } }
    }

    internal fun observeGarageChanges(observer: (List<MobileGarageVehicleDto>) -> Unit): AutoCloseable {
        garageObservers.add(observer)
        return Closeable { garageObservers.remove(observer) }
    }

    /** Called on the BLE owner, independent of any Activity. */
    internal fun recordGarageSnapshot(
        value: BlePresentation,
        state: CutoutSessionStateHandle,
        wallMs: ULong = System.currentTimeMillis().coerceAtLeast(0L).toULong(),
        elapsedMs: ULong = elapsedRealtimeMillis(),
    ) {
        val observation = if (state.isRecordOnlyConnection()) null else
            garageObservationForPresentation(value, wallMs, elapsedMs)
        val command = observation?.let { MobileGarageCommand.Observe(it) }
            ?: MobileGarageCommand.Disconnect(wallMs, elapsedMs)
        submitGarage(command) { result ->
            result.onFailure { Log.w("CutoutGarage", "Failed to sync vehicle snapshot", it) }
        }
    }

    internal fun submitGarage(command: MobileGarageCommand, completed: (Result<Boolean>) -> Unit) {
        if (closed) return
        val work = garageOwner.submit(command) ?: return
        withDatabase({ db -> work.execute(db) }) { result ->
            work.close()
            if (closed) return@withDatabase
            if (result.getOrNull() == true && garageObservers.isNotEmpty()) {
                val rows = garageOwner.snapshot().vehicles
                garageObservers.forEach { it(rows) }
            }
            completed(result)
        }
    }

    fun <T> withDatabase(work: (RideDatabaseHandle) -> T, completed: (Result<T>) -> Unit) {
        enqueue({ work(checkNotNull(database) { "Ride database is not ready" }) }, completed)
    }

    fun <T> withCore(work: (MobileRideMapCore) -> T, completed: (Result<T>) -> Unit) {
        enqueue({ work(checkNotNull(core) { "Ride map is not ready" }) }, completed)
    }

    /** Registers the one app-scoped music owner whose accepted history work precedes Stop. */
    fun setStopAdmissionFence(fence: RideMapStopAdmissionFence?) {
        stopAdmissionFence = fence
    }

    /** Uses the same database-backed owner for every future ride creation path. */
    fun setMusicHistoryPolicyOwner(owner: MobileMusicHistoryPolicyOwner) {
        musicHistoryPolicyOwner = owner
    }

    private fun futureRideMusicHistoryPolicy(): MobileMusicHistoryPolicyDto =
        musicHistoryPolicyOwner?.snapshot()?.policy ?: MobileMusicHistoryPolicyDto.DISABLED

    /** Binds observation admission to this runtime's exact Rust Core before client callbacks start. */
    fun bindMusicObservationLifecycle(
        lifecycle: MobileMusicProviderLifecycle,
        completed: (Result<Unit>) -> Unit,
    ) {
        withCore({ it.bindMusicObservationLifecycle(lifecycle) }, completed)
    }

    fun startGpsRide(
        policy: MobileMusicHistoryPolicyDto? = null,
        completed: (Result<MobileRideMapCoreSnapshotDto>) -> Unit,
    ) {
        mutate({ result ->
            if (result.isSuccess) stopAdmissionFence?.onRideRecordingActive()
            completed(result)
        }) { rideCore ->
            val command = rideCore.beginStartGpsOnlyCommand(elapsedRealtimeMillis(), policy ?: futureRideMusicHistoryPolicy())
            try {
                while (true) {
                    if (closed) throw IllegalStateException("Ride map runtime is closed")
                    when (val state = command.poll()) {
                        MobileRideMapLifecyclePollDto.Pending -> Thread.sleep(POLL_INTERVAL_MS)
                        is MobileRideMapLifecyclePollDto.Completed -> return@mutate state.snapshot
                    }
                }
                error("Unreachable ride start state")
            } finally {
                command.close()
            }
        }
    }

    fun pause(completed: (Result<MobileRideMapCoreSnapshotDto>) -> Unit) =
        mutate(completed) { it.pauseAt(elapsedRealtimeMillis()) }

    fun resume(completed: (Result<MobileRideMapCoreSnapshotDto>) -> Unit) =
        mutate({ result ->
            if (result.isSuccess) stopAdmissionFence?.onRideRecordingActive()
            completed(result)
        }) { it.resumeAt(elapsedRealtimeMillis()) }

    fun stop(completed: (Result<MobileRideMapCoreSnapshotDto>) -> Unit) {
        val submit = {
            mutate({ result ->
                if (result.isFailure) stopAdmissionFence?.onRideStopFailed()
                completed(result)
            }) { it.stopAt(elapsedRealtimeMillis()) }
        }
        val fence = stopAdmissionFence
        if (fence == null) submit() else fence.beforeRideStop(submit)
    }

    fun save(completed: (Result<MobileRideMapCoreSnapshotDto>) -> Unit) =
        mutate(completed) { it.save() }

    fun discard(completed: (Result<MobileRideMapCoreSnapshotDto>) -> Unit) =
        mutate(completed) { it.discard() }

    fun refreshLocationEnvironment(
        environment: MobileRideMapLocationEnvironmentDto,
        completed: (Result<MobileRideMapLocationAcquisitionDto>) -> Unit,
    ) = refreshLocationDemand(environment) { result -> completed(result.map { it.acquisition() }) }

    internal fun refreshLocationDemand(
        environment: MobileRideMapLocationEnvironmentDto,
        completed: (Result<MobileRideMapLocationDemandReceipt>) -> Unit,
    ) {
        enqueue({
            val receipt = checkNotNull(locationDemandController) { "Ride map is not ready" }
                .observeEnvironment(environment)
            val acquisition = receipt.acquisition()
            publishUpdated { it.copy(locationAcquisition = acquisition) }
            receipt
        }, completed)
    }

    /**
     * Admits one native location callback using Rust's recording token and timestamp policy.
     * Samples are forwarded as received. Invalid/stale/future admission is decided in Rust.
     */
    fun submitLocationCallback(
        samples: List<MobilePhoneLocationSampleDto>,
        receiptMonotonicMs: ULong = elapsedRealtimeMillis(),
        receiptWallClockUnixMs: ULong = System.currentTimeMillis().toULong(),
        completed: (Result<List<MobileRideMapCoreOutcomeDto>>) -> Unit,
    ) {
        val callback = try {
            checkNotNull(core) { "Ride map is not ready" }
                .admitLocationCallback(receiptMonotonicMs, receiptWallClockUnixMs, samples)
        } catch (error: Exception) {
            main.post { completed(Result.failure(error)) }
            return
        }
        val task = Runnable {
            val result = runCatching { callback.finish() }
            result.getOrNull()?.lastOrNull()?.let { outcome ->
                publishUpdated { it.copy(snapshot = outcome.snapshot) }
            }
            result.exceptionOrNull()?.let { error ->
                publishUpdated { it.copy(error = error.message ?: error.toString()) }
            }
            main.post { completed(result) }
        }
        val rejected = synchronized(requiredWorkLock) {
            if (closed) IllegalStateException("Ride map runtime is closed") else try {
                worker.execute(task)
                null
            } catch (error: RejectedExecutionException) {
                error
            }
        }
        if (rejected != null) {
            callback.close()
            main.post { completed(Result.failure(rejected)) }
        }
    }

    /** Applies a Rust-verified Bluetooth connection using the existing session owner. */
    fun observeConnection(
        value: BlePresentation,
        sessionState: CutoutSessionStateHandle,
        musicHistoryPolicy: MobileMusicHistoryPolicyDto? = null,
        completed: ((Result<MobileRideMapCoreSnapshotDto?>) -> Unit)? = null,
    ) {
        enqueue({
            val session = value.session ?: return@enqueue null
            val connection = session.connection
            val token = connection.token ?: return@enqueue null
            if (connection.readiness != MobileConnectionReadinessDto.VERIFIED) return@enqueue null
            val rideCore = checkNotNull(core) { "Ride map is not ready" }
            val admission = sessionState.beginRideRecordingForVerifiedConnection(
                rideCore, token, elapsedRealtimeMillis(), musicHistoryPolicy ?: futureRideMusicHistoryPolicy(),
            )
            try {
                val snapshot = admission.wait()
                if (snapshot != null) {
                    publishUpdated { it.copy(snapshot = snapshot) }
                    if (snapshot.state == MobileRideLifecycleStateDto.ACTIVE) {
                        stopAdmissionFence?.onRideRecordingActive()
                    }
                }
                snapshot
            } finally {
                admission.close()
            }
        }, completed ?: {})
    }

    /**
     * Admits one ordered Rust session step from the BLE owner. The callback time and speed
     * sample time are supplied by PevSession from that exact Rust session step.
     */
    fun observeRideTelemetry(
        sessionState: CutoutSessionStateHandle,
        token: MobileConnectionAttemptTokenDto,
        receivedAtMs: ULong,
        speedObservation: MobileRideMapSpeedObservationDto?,
        musicHistoryPolicy: MobileMusicHistoryPolicyDto? = null,
        completed: ((Result<MobileRideMapTelemetryObservationDto>) -> Unit)? = null,
    ) {
        val permit = reserveRecordingWorkOrFail(
            mainThreadMessage = "BLE ride observations must not block the main thread",
            completed = completed,
        ) ?: return
        enqueueRequired(permit, {
            val rideCore = checkNotNull(core) { "Ride map is not ready" }
            val admission = sessionState.beginRideRecordingForVerifiedConnection(
                rideCore,
                token,
                receivedAtMs,
                musicHistoryPolicy ?: futureRideMusicHistoryPolicy(),
            )
            try {
                val admitted = admission.wait()
                if (admitted != null) {
                    publishUpdated { it.copy(snapshot = admitted) }
                    if (admitted.state == MobileRideLifecycleStateDto.ACTIVE) {
                        stopAdmissionFence?.onRideRecordingActive()
                    }
                }
            } finally {
                admission.close()
            }

            val observed = sessionState.observeRideTelemetryForVerifiedConnection(
                rideCore,
                token,
                receivedAtMs,
                speedObservation,
            )
            rideCore.currentSnapshot(receivedAtMs)?.let { current ->
                publishUpdated { it.copy(snapshot = current, error = null) }
            }
            observed
        }, completed ?: {})
    }

    /**
     * Drains all earlier BLE telemetry before closing the Rust connection attempt. Callers
     * must await this main-thread completion before invalidating the token or releasing GATT.
     */
    fun prepareForTransportEnd(
        sessionState: CutoutSessionStateHandle,
        token: MobileConnectionAttemptTokenDto,
        atMs: ULong,
        completed: (Result<MobileRideMapCoreSnapshotDto?>) -> Unit,
    ) {
        val permit = reserveRecordingWorkOrFail(
            mainThreadMessage = "BLE transport teardown must not block the main thread",
            completed = completed,
        ) ?: return
        enqueueRequired(permit, {
            val rideCore = checkNotNull(core) { "Ride map is not ready" }
            if (!sessionState.connectionAttemptIsCurrent(token)) {
                return@enqueueRequired rideCore.currentSnapshot(atMs)
            }
            val current = rideCore.currentSnapshot(atMs)
            val prepared = rideCore.prepareDisconnect(current?.recordingToken, atMs)
            val latest = prepared ?: current
            publishUpdated { it.copy(snapshot = latest) }
            latest
        }, completed)
    }

    private fun mutate(
        completed: (Result<MobileRideMapCoreSnapshotDto>) -> Unit,
        operation: (MobileRideMapCore) -> MobileRideMapCoreSnapshotDto,
    ) {
        enqueue({
            val updated = operation(checkNotNull(core) { "Ride map is not ready" })
            publishUpdated { it.copy(snapshot = updated, error = null) }
            updated
        }, completed)
    }

    private fun <T> enqueue(work: () -> T, completed: (Result<T>) -> Unit, publishErrors: Boolean = true) {
        val task = Runnable {
            synchronized(requiredWorkLock) { ordinaryQueued-- }
            val result = runCatching(work)
            if (publishErrors) result.exceptionOrNull()?.let { error ->
                publishUpdated { it.copy(error = error.message ?: error.toString()) }
            }
            main.post { completed(result) }
        }
        val failure: Exception? = synchronized(requiredWorkLock) {
            if (closed) {
                IllegalStateException("Ride map runtime is closed")
            } else if (ordinaryQueued >= ORDINARY_QUEUE_CAPACITY) {
                RejectedExecutionException("Ride map runtime queue is full")
            } else {
                ordinaryQueued++
                try {
                    worker.execute(task)
                    null
                } catch (error: RejectedExecutionException) {
                    ordinaryQueued--
                    error
                }
            }
        }
        if (failure != null) {
            main.post { completed(Result.failure(failure)) }
        }
    }

    private fun <T> reserveRecordingWorkOrFail(
        mainThreadMessage: String,
        completed: ((Result<T>) -> Unit)?,
    ): MobileRideMapRecordingWorkPermit? {
        val rideCore = try {
            check(Looper.myLooper() != Looper.getMainLooper()) { mainThreadMessage }
            synchronized(requiredWorkLock) {
                if (closed) throw IllegalStateException("Ride map runtime is closed")
                val currentCore = checkNotNull(core) { "Ride map is not ready" }
                inFlightReservations++
                currentCore
            }
        } catch (error: Exception) {
            main.post { completed?.invoke(Result.failure(error)) }
            return null
        }
        return try {
            rideCore.reserveRecordingWork(1UL)
        } catch (error: Exception) {
            val cleanupOnCaller = synchronized(requiredWorkLock) {
                inFlightReservations--
                tryScheduleTerminalCloseLocked()
            }
            if (cleanupOnCaller) finishRejectedCloseOnCaller()
            main.post { completed?.invoke(Result.failure(error)) }
            null
        }
    }

    /**
     * Required transport work is capacity-admitted by Rust before this handoff. The backing
     * queue accepts permit-admitted work without rejecting on the ordinary 64-item bound so an
     * accepted observation or terminal barrier preserves FIFO ordering with queued tasks.
     */
    private fun <T> enqueueRequired(
        permit: MobileRideMapRecordingWorkPermit,
        work: () -> T,
        completed: (Result<T>) -> Unit,
    ) {
        val task = Runnable {
            try {
                val result = runCatching(work)
                result.exceptionOrNull()?.let { error ->
                    publishUpdated { it.copy(error = error.message ?: error.toString()) }
                }
                main.post { completed(result) }
            } finally {
                permit.close()
            }
        }
        var cleanupOnCaller = false
        val rejectedError: Exception? = synchronized(requiredWorkLock) {
            inFlightReservations--
            if (closed) {
                cleanupOnCaller = tryScheduleTerminalCloseLocked()
                IllegalStateException("Ride map runtime is closed")
            } else {
                try {
                    worker.execute(task)
                    null
                } catch (error: Exception) {
                    error
                }
            }
        }
        if (rejectedError != null) {
            permit.close()
            if (cleanupOnCaller) finishRejectedCloseOnCaller()
            main.post { completed(Result.failure(rejectedError)) }
        }
    }

    private fun publishUpdated(update: (RideMapPresentation) -> RideMapPresentation) {
        synchronized(lock) { publish(update(presentation)) }
    }

    internal fun reportLocationFailure(message: String?) {
        publishUpdated { it.copy(error = message) }
    }

    private fun publish(next: RideMapPresentation) {
        synchronized(lock) {
            val current = presentation
            val incoming = next.snapshot
            val snapshot = if (incoming == null || shouldPublishRideSnapshot(
                    current.snapshot?.rideId,
                    incoming.rideId,
                    current.snapshot?.revision ?: 0UL,
                    incoming.revision,
                )
            ) incoming else current.snapshot
            val admitted = if (snapshot == incoming) next else next.copy(snapshot = snapshot)
            presentation = admitted
            val callbacks = observers.toList()
            // Queue while the assignment lock is held so a later snapshot cannot
            // be enqueued ahead of this one. The callbacks still run on main.
            main.post {
                callbacks.forEach { callback ->
                    val active = synchronized(lock) { !closed && callback in observers }
                    if (active) callback(admitted)
                }
            }
        }
    }

    private fun tryScheduleTerminalCloseLocked(): Boolean {
        if (!closed || cleanupScheduled || inFlightReservations > 0) return false
        cleanupScheduled = true
        var rejected = false
        try {
            worker.execute { closeNativeHandles() }
        } catch (_: RejectedExecutionException) {
            rejected = true
        }
        worker.shutdown()
        return rejected
    }

    private fun closeNativeHandles() {
        garageObservers.clear()
        garageOwner.close()
        synchronized(selectionLock) {
            historySelection?.clearSelection()
            historySelection?.close()
            historySelection = null
        }
        core?.close()
        database?.close()
        core = null
        database = null
        databaseReady.cancel(false)
    }

    private fun finishRejectedCloseOnCaller() {
        val terminated = try {
            worker.awaitTermination(5, TimeUnit.SECONDS)
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
            false
        }
        if (terminated && synchronized(requiredWorkLock) { inFlightReservations == 0 }) {
            closeNativeHandles()
        }
    }

    override fun close() {
        val (cleanupOnCaller, shouldAwaitWorker) = synchronized(requiredWorkLock) {
            if (closed) return
            closed = true
            val rejected = tryScheduleTerminalCloseLocked()
            rejected to cleanupScheduled
        }
        if (cleanupOnCaller) {
            finishRejectedCloseOnCaller()
        } else if (shouldAwaitWorker) {
            try {
                worker.awaitTermination(5, TimeUnit.SECONDS)
            } catch (_: InterruptedException) {
                Thread.currentThread().interrupt()
            }
        }
        synchronized(lock) { observers.clear() }
    }

    internal val isClosed: Boolean
        get() = closed

    internal fun beginHistorySelection(rideId: MobileRideIdDto, current: () -> Boolean = { true }): ULong? =
        synchronized(selectionLock) {
            if (closed || !current()) null else historySelection?.beginSelection(rideId)
        }

    internal fun beginHistorySelectionByIdString(idString: String, current: () -> Boolean = { true }): ULong? =
        synchronized(selectionLock) {
            if (closed || !current()) null else historySelection?.beginSelectionByIdString(idString)
        }

    internal fun clearHistorySelection() {
        synchronized(selectionLock) {
            if (!closed) {
                historySelection?.clearSelection()
            }
        }
    }

    internal fun isHistorySelectionTokenCurrent(token: ULong): Boolean =
        synchronized(selectionLock) {
            if (closed) false else historySelection?.isTokenCurrent(token) == true
        }

    // The serial worker owns load and close. Only the controller can tell whether
    // the result (including a failure) still belongs to the current selection.
    internal fun <T> withHistorySelection(work: (MobileRideHistorySelection) -> T, completed: (Result<T>) -> Unit) {
        enqueue({ work(checkNotNull(historySelection) { "Ride history is not ready" }) }, completed, publishErrors = false)
    }

    private fun elapsedRealtimeMillis(): ULong = (SystemClock.elapsedRealtimeNanos() / 1_000_000L).toULong()

    companion object {
        private const val DATABASE_NAME = "ride.sqlite"
        private const val POLL_INTERVAL_MS = 25L
        private const val ORDINARY_QUEUE_CAPACITY = 64
    }
}

internal fun garageObservationForPresentation(
    value: BlePresentation,
    nowWallMs: ULong,
    nowMonotonicMs: ULong,
): MobileGarageSnapshotObservationDto? {
    val session = value.session ?: return null
    val connection = session.connection
    val token = connection.token ?: return null
    if (connection.readiness != MobileConnectionReadinessDto.VERIFIED) return null
    val id = token.platformIdentifier
    val displayName = session.identity?.model?.takeIf(String::isNotBlank)
        ?: value.devices.firstOrNull { it.id == id }?.name?.takeIf(String::isNotBlank)
        ?: ""
    val vehicleKind = session.identity?.vehicleKind ?: MobileVehicleKindDto.UNKNOWN
    val telemetry = value.telemetry
    val telemetryAtMs = telemetry?.atMs?.milliseconds
    val battery = telemetry?.horizonBattery(nowMonotonicMs)
    val voltageMv = telemetry?.voltage?.value?.value?.takeIf { it >= 0 }?.toUInt()
    val voltageObservedAtMs = telemetry?.voltageObservedAtMs?.milliseconds
    val voltageFresh = voltageMv != null &&
        telemetrySampleIsFresh(voltageObservedAtMs ?: telemetryAtMs, nowMonotonicMs)

    return MobileGarageSnapshotObservationDto(
        platformIdentifier = id,
        displayName = displayName,
        vehicleKind = vehicleKind,
        connected = true,
        wallNowMs = nowWallMs,
        monotonicNowMs = nowMonotonicMs,
        batteryPercent = battery?.percent,
        voltageMv = voltageMv,
        odometerMm = telemetry?.distance?.value?.value,
        batteryFresh = battery != null,
        voltageFresh = voltageFresh,
        telemetryObservedAtMs = telemetryAtMs,
        voltageObservedAtMs = voltageObservedAtMs,
        batteryObservedAtMs = battery?.observedAtMs,
    )
}
