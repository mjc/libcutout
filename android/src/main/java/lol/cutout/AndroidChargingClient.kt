package lol.cutout

import android.content.Context
import android.os.Handler
import android.os.Looper
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.cutout_mobile_ffi.MobileChargingContentReport
import uniffi.cutout_mobile_ffi.MobileChargingException
import uniffi.cutout_mobile_ffi.MobileChargingIdentityDto
import uniffi.cutout_mobile_ffi.MobileChargingRegistrationAdmission
import uniffi.cutout_mobile_ffi.MobileChargingReportReceiptDto
import uniffi.cutout_mobile_ffi.MobileChargingSyncAction
import uniffi.cutout_mobile_ffi.MobileChargingSyncCredentialState
import uniffi.cutout_mobile_ffi.MobileChargingSyncResult
import uniffi.cutout_mobile_ffi.MobileChargingSyncRunState
import uniffi.cutout_mobile_ffi.MobileChargingSyncStep
import uniffi.cutout_mobile_ffi.MobileChargingSyncSummaryDto
import uniffi.cutout_mobile_ffi.MobileCommunityAccountDeletionReceiptDto
import uniffi.cutout_mobile_ffi.RideDatabaseHandle
import uniffi.cutout_mobile_ffi.mobileChargingRegistrationAdmission
import uniffi.cutout_mobile_ffi.mobileChargingSyncObserveError
import uniffi.cutout_mobile_ffi.mobileChargingSyncObserveSummary
import uniffi.cutout_mobile_ffi.mobileRegisterChargingIdentity
import java.io.Closeable
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/** Keeps the same immutable Rust operation alive across transport-unknown retries. */
internal class ChargingReportOperationStore<T>(
    private val create: (spotId: String, message: String) -> T,
    private val close: (T) -> Unit,
) : Closeable {
    private val lock = Any()
    private val operations = mutableMapOf<String, T>()
    private var closed = false

    fun getOrCreate(spotId: String, message: String): T = synchronized(lock) {
        check(!closed) { "Charging report store is closed" }
        operations.getOrPut(spotId) { create(spotId, message) }
    }

    fun get(spotId: String): T? = synchronized(lock) { operations[spotId] }

    fun received(spotId: String, operation: T) {
        val removed = synchronized(lock) {
            if (closed) return
            if (operations[spotId] == operation) operations.remove(spotId) else null
        }
        if (removed != null) close(removed)
    }

    override fun close() {
        val toClose = synchronized(lock) {
            if (closed) return
            closed = true
            operations.values.toList().also { operations.clear() }
        }
        toClose.forEach(close)
    }
}

data class ChargingClientStatus(
    val credentialState: MobileChargingSyncCredentialState,
    val result: MobileChargingSyncResult? = null,
    val pendingCount: UInt = 0u,
    val downloaded: UInt = 0u,
    val uploaded: UInt = 0u,
    val lastUpdatedMilliseconds: ULong? = null,
    val message: String? = null,
)

/** Android-native owner for Rust charging sync and its encrypted contributor credential. */
class AndroidChargingClient(
    context: Context,
    private val runtime: RideMapRuntime,
    private val credentials: AndroidChargingCredentials = AndroidChargingCredentials(context),
) : Closeable {
    private data class PendingChargingReport(val message: String, val report: MobileChargingContentReport)
    private val main = Handler(Looper.getMainLooper())
    // Charging FFI calls can await bounded HTTP. Keep that wait and its retry delay away
    // from RideMapRuntime's serialized recording and required-callback worker.
    private val worker = ThreadPoolExecutor(
        1, 1, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue(32),
        { task -> Thread(task, "CutoutChargingIO").apply { isDaemon = true } },
        ThreadPoolExecutor.AbortPolicy(),
    )
    private val chargingDispatcher = worker.asCoroutineDispatcher()
    private val scope = CoroutineScope(SupervisorJob() + chargingDispatcher)
    private val operationOrder = Mutex()
    // Capture batches can wait on large HTTP transfers. Keep that work off the shared
    // charging/database worker while bounding both concurrency and queued batches.
    private val captureBatchWorker = ThreadPoolExecutor(
        1, 1, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue(1),
        { task -> Thread(task, "CutoutCaptureBatchIO").apply { isDaemon = true } },
        ThreadPoolExecutor.AbortPolicy(),
    )
    private val captureBatchDispatcher = captureBatchWorker.asCoroutineDispatcher()
    private val captureBatchScope = CoroutineScope(SupervisorJob() + captureBatchDispatcher)
    @Volatile var status: ChargingClientStatus = ChargingClientStatus(MobileChargingSyncCredentialState.MISSING)
        private set
    @Volatile private var closed = false
    private val reportOperations = ChargingReportOperationStore(
        create = { spotId, message -> PendingChargingReport(message, MobileChargingContentReport(spotId, message)) },
        close = { it.report.close() },
    )

    fun <T> withDatabase(operation: suspend (RideDatabaseHandle) -> T, completed: (Result<T>) -> Unit) {
        launchCharging({ operation(runtime.databaseForNativeOwner()) }, completed)
    }

    private fun <T> launchCharging(operation: suspend () -> T, completed: (Result<T>) -> Unit) {
        if (closed) {
            main.post { completed(Result.failure(IllegalStateException("Charging client is closed"))) }
            return
        }
        val delivered = AtomicBoolean(false)
        fun deliver(result: Result<T>) {
            if (delivered.compareAndSet(false, true)) main.post { completed(result) }
        }
        try {
            val job = scope.launch {
                val result = try {
                    operationOrder.withLock {
                        check(!closed) { "Charging client is closed" }
                        Result.success(operation())
                    }
                } catch (error: CancellationException) {
                    throw error
                } catch (error: Exception) {
                    Result.failure(error)
                }
                deliver(result)
            }
            // A full executor cancels the job inside dispatch, before this body runs.
            job.invokeOnCompletion { cause ->
                if (cause != null) deliver(Result.failure(cause))
            }
        } catch (error: RejectedExecutionException) {
            deliver(Result.failure(error))
        }
    }

    /** Runs one local capture review away from the charging worker. */
    internal fun <T> runCaptureReview(
        operation: suspend (RideDatabaseHandle) -> T,
        completed: (Result<T>) -> Unit,
    ) {
        runCaptureBatch({ operation(runtime.databaseForNativeOwner()) }, completed)
    }

    /** Runs one admitted, long-running capture batch away from charging/database work. */
    internal fun <T> runCaptureBatch(operation: suspend () -> T, completed: (Result<T>) -> Unit) {
        if (closed) {
            main.post { completed(Result.failure(IllegalStateException("Charging client is closed"))) }
            return
        }
        val delivered = AtomicBoolean(false)
        fun deliver(result: Result<T>) {
            if (delivered.compareAndSet(false, true)) main.post { completed(result) }
        }
        try {
            val job = captureBatchScope.launch {
                val result = try {
                    check(!closed) { "Charging client is closed" }
                    Result.success(operation())
                } catch (error: CancellationException) {
                    throw error
                } catch (error: Exception) {
                    Result.failure(error)
                }
                deliver(result)
            }
            job.invokeOnCompletion { error ->
                if (error != null) deliver(Result.failure(error))
            }
        } catch (error: RejectedExecutionException) {
            deliver(Result.failure(error))
        }
    }

    /** Equivalent to Swift's charging-page sync request; registration uncertainty is retained. */
    fun synchronize(explicitRetry: Boolean = false, completed: (Result<ChargingClientStatus>) -> Unit) {
        withDatabase({ database -> synchronize(database, explicitRetry) }, completed)
    }

    private suspend fun synchronize(
        database: RideDatabaseHandle,
        explicitRetry: Boolean,
    ): ChargingClientStatus {
        check(!closed) { "Charging client is closed" }
        val stored = try {
            credentials.load()
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            val step = refreshUnauthenticatedDirectory(database)
            return publishRefresh(
                database, MobileChargingSyncCredentialState.UNREADABLE, step, error.message,
            )
        }
        val admission = mobileChargingRegistrationAdmission(credentialState(stored), explicitRetry)
        val credential = try { when (admission) {
            MobileChargingRegistrationAdmission.BEGIN_REGISTRATION -> {
                if (credentials.beginRegistration()) registerAndPersist()
                else when (val raced = credentials.load()) {
                    is ChargingCredentialRecord.Ready -> MobileChargingIdentityDto(raced.identityId, raced.token)
                    ChargingCredentialRecord.RegistrationStarted,
                    is ChargingCredentialRecord.DeletionPending,
                    ChargingCredentialRecord.Deleted,
                    null,
                    -> {
                        val step = refreshUnauthenticatedDirectory(database)
                        val message = if (raced == ChargingCredentialRecord.RegistrationStarted) {
                            "Registration needs an explicit retry."
                        } else {
                            null
                        }
                        return publishRefresh(
                            database,
                            credentialState(raced),
                            step,
                            message,
                        )
                    }
                }
            }
            MobileChargingRegistrationAdmission.REGISTER_IDENTITY -> registerAndPersist()
            MobileChargingRegistrationAdmission.SYNCHRONIZE -> {
                val ready = stored as? ChargingCredentialRecord.Ready
                    ?: error("Ready charging credential was unavailable")
                MobileChargingIdentityDto(ready.identityId, ready.token)
            }
            MobileChargingRegistrationAdmission.PUBLIC_REFRESH -> {
                val step = refreshUnauthenticatedDirectory(database)
                return publishRefresh(database, credentialState(stored), step)
            }
            MobileChargingRegistrationAdmission.REQUIRE_EXPLICIT_RETRY -> {
                val step = refreshUnauthenticatedDirectory(database)
                return publishRefresh(
                    database,
                    MobileChargingSyncCredentialState.REGISTRATION_STARTED,
                    step,
                    "Registration outcome is uncertain. Retry to continue.",
                )
            }
        } } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            val current = try {
                credentials.load()
            } catch (loadError: CancellationException) {
                throw loadError
            } catch (_: Exception) {
                null
            }
            if (current == ChargingCredentialRecord.RegistrationStarted) {
                val step = refreshUnauthenticatedDirectory(database)
                return publishRefresh(
                    database,
                    MobileChargingSyncCredentialState.REGISTRATION_STARTED,
                    step,
                    "Registration outcome is uncertain. Retry to continue.",
                )
            }
            throw error
        }

        var runState = MobileChargingSyncRunState(0u, 0u, 0u, 0u, 0u)
        while (true) {
            val step = observeAuthenticated(database, credential.token, runState)
            runState = step.state
            when (val action = step.action) {
                MobileChargingSyncAction.NextRound -> continue
                is MobileChargingSyncAction.Retry -> delay(action.afterSeconds.toLong() * 1_000L)
                is MobileChargingSyncAction.Finished -> {
                    if (action.result == MobileChargingSyncResult.AUTHENTICATION_REQUIRED) {
                        refreshUnauthenticatedDirectory(database, runState)
                    }
                    return publishRefresh(
                        database, MobileChargingSyncCredentialState.READY, step,
                    )
                }
            }
        }
    }

    /** Public directory refresh using Rust's bounded retry. `delay` stays cancellable. */
    private suspend fun refreshUnauthenticatedDirectory(
        database: RideDatabaseHandle,
        initial: MobileChargingSyncRunState = MobileChargingSyncRunState(0u, 0u, 0u, 0u, 0u),
    ): MobileChargingSyncStep {
        var runState = initial
        while (true) {
            val step = observeRefresh(database, runState)
            runState = step.state
            when (val action = step.action) {
                MobileChargingSyncAction.NextRound -> continue
                is MobileChargingSyncAction.Retry -> delay(action.afterSeconds.toLong() * 1_000L)
                is MobileChargingSyncAction.Finished -> return step
            }
        }
    }

    private suspend fun observeRefresh(
        database: RideDatabaseHandle,
        runState: MobileChargingSyncRunState,
    ): MobileChargingSyncStep = observe(runState) { database.refreshChargingDirectory() }

    private suspend fun observeAuthenticated(
        database: RideDatabaseHandle,
        token: String,
        runState: MobileChargingSyncRunState,
    ): MobileChargingSyncStep = observe(runState) { database.synchronizeChargingSpots(token) }

    private suspend fun observe(
        runState: MobileChargingSyncRunState,
        request: suspend () -> MobileChargingSyncSummaryDto,
    ): MobileChargingSyncStep {
        coroutineContext.ensureActive()
        check(!closed) { "Charging client is closed" }
        return try {
            val summary = request()
            coroutineContext.ensureActive()
            mobileChargingSyncObserveSummary(runState, summary)
        } catch (error: CancellationException) {
            throw error
        } catch (error: MobileChargingException) {
            mobileChargingSyncObserveError(runState, error)
        } catch (_: Exception) {
            mobileChargingSyncObserveError(runState, MobileChargingException.StorageFailure())
        }
    }

    private suspend fun publishRefresh(
        database: RideDatabaseHandle,
        credential: MobileChargingSyncCredentialState,
        step: MobileChargingSyncStep,
        message: String? = null,
    ): ChargingClientStatus {
        val result = (step.action as? MobileChargingSyncAction.Finished)?.result
        return publish(ChargingClientStatus(
            credential,
            result,
            step.state.pendingCount,
            step.state.downloaded,
            step.state.uploaded,
            directoryTimestamp(database),
            message,
        ))
    }

    private suspend fun directoryTimestamp(database: RideDatabaseHandle): ULong? = try {
        database.chargingDirectoryLastUpdatedMs()
    } catch (error: CancellationException) {
        throw error
    } catch (_: Exception) {
        null
    }

    fun refreshDirectory(completed: (Result<MobileChargingSyncSummaryDto>) -> Unit) =
        withDatabase({ it.refreshChargingDirectory() }, completed)

    /** Reads the encrypted credential owner without triggering registration or network work. */
    fun refreshAccountCredentialState(completed: (Result<MobileChargingSyncCredentialState>) -> Unit) {
        launchCharging({
            val current = credentialState(credentials.load())
            publish(status.copy(credentialState = current))
            current
        }, completed)
    }

    fun submitReport(spotId: String, message: String, completed: (Result<MobileChargingReportReceiptDto>) -> Unit) {
        if (closed) {
            main.post { completed(Result.failure(IllegalStateException("Charging client is closed"))) }
            return
        }
        withDatabase({
            check(!closed) { "Charging client is closed" }
            val pending = reportOperations.getOrCreate(spotId, message)
            val credential = credentialForExplicitAction()
            pending to pending.report.submit(credential.token)
        }) { result ->
            completed(result.map { (pending, receipt) ->
                reportOperations.received(spotId, pending)
                receipt
            })
        }
    }

    fun pendingReportMessage(spotId: String): String? = reportOperations.get(spotId)?.message

    fun deleteAccount(completed: (Result<MobileCommunityAccountDeletionReceiptDto>) -> Unit) {
        withDatabase({ database ->
            when (val record = credentials.load()) {
                is ChargingCredentialRecord.Ready -> {
                    credentials.markDeletionPending()
                    publish(status.copy(credentialState = MobileChargingSyncCredentialState.DELETION_PENDING))
                }
                is ChargingCredentialRecord.DeletionPending -> Unit
                ChargingCredentialRecord.RegistrationStarted,
                ChargingCredentialRecord.Deleted,
                null,
                -> error("No active charging identity is available")
            }
            val pending = credentials.load() as ChargingCredentialRecord.DeletionPending
            try {
                val receipt = database.deleteCommunityAccount(pending.token)
                credentials.finishDeletion()
                publish(ChargingClientStatus(
                    MobileChargingSyncCredentialState.DELETED,
                    result = MobileChargingSyncResult.SYNCED,
                    lastUpdatedMilliseconds = directoryTimestamp(database),
                    message = "Community account deleted.",
                ))
                receipt
            } catch (error: Exception) {
                // Keep both Rust's deletion fence and the encrypted token for safe retry.
                throw error
            }
        }, completed)
    }

    /** Only an explicit capture Send may obtain or provision this existing private identity. */
    internal suspend fun captureCredential(): MobileChargingIdentityDto = credentialForExplicitAction()

    internal fun existingCaptureCredential(): MobileChargingIdentityDto? {
        val stored = credentials.load()
        if (mobileChargingRegistrationAdmission(credentialState(stored), false)
            != MobileChargingRegistrationAdmission.SYNCHRONIZE
        ) {
            return null
        }
        val ready = stored as? ChargingCredentialRecord.Ready ?: return null
        return MobileChargingIdentityDto(ready.identityId, ready.token)
    }

    private suspend fun credentialForExplicitAction(): MobileChargingIdentityDto {
        val stored = credentials.load()
        return when (mobileChargingRegistrationAdmission(credentialState(stored), false)) {
            MobileChargingRegistrationAdmission.SYNCHRONIZE -> {
                val ready = stored as? ChargingCredentialRecord.Ready ?: error("Credential unavailable")
                MobileChargingIdentityDto(ready.identityId, ready.token)
            }
            MobileChargingRegistrationAdmission.BEGIN_REGISTRATION -> {
                if (credentials.beginRegistration()) registerAndPersist()
                else {
                    val raced = credentials.load() as? ChargingCredentialRecord.Ready
                        ?: error("Charging identity registration needs an explicit retry")
                    MobileChargingIdentityDto(raced.identityId, raced.token)
                }
            }
            MobileChargingRegistrationAdmission.REGISTER_IDENTITY -> registerAndPersist()
            MobileChargingRegistrationAdmission.PUBLIC_REFRESH,
            MobileChargingRegistrationAdmission.REQUIRE_EXPLICIT_RETRY -> error("Charging identity needs recovery")
        }
    }

    private suspend fun registerAndPersist(): MobileChargingIdentityDto {
        val identity = mobileRegisterChargingIdentity()
        credentials.saveIdentity(identity.identityId, identity.token)
        return identity
    }

    private fun credentialState(record: ChargingCredentialRecord?): MobileChargingSyncCredentialState = when (record) {
        null -> MobileChargingSyncCredentialState.MISSING
        ChargingCredentialRecord.RegistrationStarted -> MobileChargingSyncCredentialState.REGISTRATION_STARTED
        is ChargingCredentialRecord.Ready -> MobileChargingSyncCredentialState.READY
        is ChargingCredentialRecord.DeletionPending -> MobileChargingSyncCredentialState.DELETION_PENDING
        ChargingCredentialRecord.Deleted -> MobileChargingSyncCredentialState.DELETED
    }

    private fun publish(value: ChargingClientStatus): ChargingClientStatus {
        status = value
        return value
    }

    override fun close() {
        if (closed) return
        closed = true
        worker.shutdown()
        captureBatchWorker.shutdown()
        try {
            val chargingDrained = worker.awaitTermination(CLOSE_DRAIN_TIMEOUT_SECONDS, TimeUnit.SECONDS)
            val captureBatchesDrained = captureBatchWorker.awaitTermination(CLOSE_DRAIN_TIMEOUT_SECONDS, TimeUnit.SECONDS)
            if (!chargingDrained || !captureBatchesDrained) {
                scope.cancel()
                captureBatchScope.cancel()
                worker.shutdownNow()
                captureBatchWorker.shutdownNow()
            }
        } catch (error: InterruptedException) {
            Thread.currentThread().interrupt()
            scope.cancel()
            captureBatchScope.cancel()
            worker.shutdownNow()
            captureBatchWorker.shutdownNow()
        } finally {
            reportOperations.close()
            chargingDispatcher.close()
            captureBatchDispatcher.close()
        }
    }

    companion object {
        private const val CLOSE_DRAIN_TIMEOUT_SECONDS = 5L
    }
}
