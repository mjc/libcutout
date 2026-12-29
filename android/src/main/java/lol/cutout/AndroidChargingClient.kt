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
import uniffi.cutout_mobile_ffi.MobileChargingCommunityOwner
import uniffi.cutout_mobile_ffi.MobileChargingException
import uniffi.cutout_mobile_ffi.MobileChargingIdentityDto
import uniffi.cutout_mobile_ffi.MobileChargingRegistrationAdmission
import uniffi.cutout_mobile_ffi.MobileChargingRegistrationResolution
import uniffi.cutout_mobile_ffi.MobileChargingReportReceiptDto
import uniffi.cutout_mobile_ffi.MobileChargingSyncAction
import uniffi.cutout_mobile_ffi.MobileChargingSyncCredentialState
import uniffi.cutout_mobile_ffi.MobileChargingSyncResult
import uniffi.cutout_mobile_ffi.MobileChargingSyncStep
import uniffi.cutout_mobile_ffi.MobileChargingSyncSummaryDto
import uniffi.cutout_mobile_ffi.MobileCommunityAccountDeletionReceiptDto
import uniffi.cutout_mobile_ffi.RideDatabaseHandle
import uniffi.cutout_mobile_ffi.mobileRegisterChargingIdentity
import java.io.Closeable
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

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
    private val communityOwner = MobileChargingCommunityOwner()
    @Volatile internal var loadCredential: () -> ChargingCredentialRecord? = credentials::load
    @Volatile internal var beginRegistrationClaim: () -> Boolean = credentials::beginRegistration
    @Volatile internal var saveRegisteredIdentity: (String, String) -> Unit = credentials::saveIdentity
    @Volatile internal var markDeletionPending: () -> Unit = credentials::markDeletionPending
    @Volatile internal var registerIdentity: suspend () -> MobileChargingIdentityDto = { mobileRegisterChargingIdentity() }
    @Volatile internal var synchronizeDirectory: suspend (RideDatabaseHandle, String) -> MobileChargingSyncSummaryDto =
        { database, token -> database.synchronizeChargingSpots(token) }
    @Volatile internal var refreshPublicDirectory: suspend (RideDatabaseHandle) -> MobileChargingSyncSummaryDto =
        { database -> database.refreshChargingDirectory() }
    @Volatile internal var readDirectoryTimestamp: suspend (RideDatabaseHandle) -> ULong? =
        { database -> database.chargingDirectoryLastUpdatedMs() }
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
        val plan = communityOwner.requestSync(explicitRetry)
        if (!plan.runNow) {
            main.post { completed(Result.success(status)) }
            return
        }
        runSyncGeneration(plan.generation, plan.explicitRetry, completed)
    }

    private fun runSyncGeneration(
        generation: ULong,
        explicitRetry: Boolean,
        completed: (Result<ChargingClientStatus>) -> Unit,
    ) {
        withDatabase({ database -> synchronize(database, explicitRetry, generation) }) { result ->
            completed(result)
            communityOwner.nextSync(generation)?.let { next ->
                runSyncGeneration(next.generation, next.explicitRetry, {})
            }
        }
    }

    private suspend fun synchronize(
        database: RideDatabaseHandle,
        explicitRetry: Boolean,
        syncGeneration: ULong,
    ): ChargingClientStatus {
        check(!closed) { "Charging client is closed" }
        val lifecycleGeneration = communityOwner.admitCredential(
            MobileChargingSyncCredentialState.MISSING, false,
        ).generation
        val stored = try {
            loadCredential()
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            check(communityOwner.isSyncCurrent(syncGeneration)) {
                "Charging sync was superseded"
            }
            check(communityOwner.isCurrent(lifecycleGeneration)) {
                "Charging sync was superseded"
            }
            val step = refreshUnauthenticatedDirectory(syncGeneration, database)
            return publishRefresh(
                syncGeneration,
                database, MobileChargingSyncCredentialState.UNREADABLE, step, error.message,
            )
        }
        val ticket = communityOwner.admitCredential(credentialState(stored), explicitRetry)
        val admission = ticket.admission
        check(communityOwner.isSyncCurrent(syncGeneration) && communityOwner.isCurrent(ticket.generation)) {
            "Charging sync was superseded"
        }
        val credential = when (admission) {
            MobileChargingRegistrationAdmission.BEGIN_REGISTRATION -> {
                val began = try {
                    beginRegistrationClaim()
                } catch (error: CancellationException) {
                    throw error
                } catch (error: Exception) {
                    return reconcileRegistrationFailure(syncGeneration, database, error)
                }
                if (began) {
                    try {
                        registerAndPersist(ticket.generation)
                    } catch (error: CancellationException) {
                        throw error
                    } catch (error: Exception) {
                        return reconcileRegistrationFailure(syncGeneration, database, error)
                    }
                } else {
                    val (raced, persisted) = reloadCredentialState()
                    val resolution = communityOwner.reconcileLostRegistrationClaim(syncGeneration, persisted)
                        ?: error("Charging sync was superseded")
                    if (resolution == MobileChargingRegistrationResolution.UseReadyCredential &&
                        raced is ChargingCredentialRecord.Ready
                    ) {
                        MobileChargingIdentityDto(raced.identityId, raced.token)
                    } else {
                        val message = if (resolution == MobileChargingRegistrationResolution.RegistrationUncertain) {
                            "Registration needs an explicit retry."
                        } else {
                            null
                        }
                        return finishRegistrationResolution(
                            syncGeneration, database, resolution, persisted, message,
                        )
                    }
                }
            }
            MobileChargingRegistrationAdmission.REGISTER_IDENTITY -> try {
                registerAndPersist(ticket.generation)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                return reconcileRegistrationFailure(syncGeneration, database, error)
            }
            MobileChargingRegistrationAdmission.SYNCHRONIZE -> {
                val ready = stored as? ChargingCredentialRecord.Ready
                    ?: error("Ready charging credential was unavailable")
                MobileChargingIdentityDto(ready.identityId, ready.token)
            }
            MobileChargingRegistrationAdmission.PUBLIC_REFRESH -> {
                val persisted = credentialState(stored)
                val resolution = communityOwner.reconcilePublicRefresh(syncGeneration, persisted)
                    ?: error("Charging sync was superseded")
                return finishRegistrationResolution(syncGeneration, database, resolution, persisted)
            }
            MobileChargingRegistrationAdmission.REQUIRE_EXPLICIT_RETRY -> {
                val step = refreshUnauthenticatedDirectory(syncGeneration, database)
                return publishRefresh(
                    syncGeneration,
                    database,
                    MobileChargingSyncCredentialState.REGISTRATION_STARTED,
                    step,
                    "Registration outcome is uncertain. Retry to continue.",
                )
            }
        }
        if (!communityOwner.isCurrent(ticket.generation)) {
            error("Charging identity operation was superseded")
        }

        val step = driveSyncEffect(syncGeneration) { synchronizeDirectory(database, credential.token) }
        check(communityOwner.isCurrent(ticket.generation)) { "Charging identity operation was superseded" }
        val result = (step.action as? MobileChargingSyncAction.Finished)?.result
        if (result == MobileChargingSyncResult.AUTHENTICATION_REQUIRED) {
            refreshUnauthenticatedDirectory(syncGeneration, database)
        }
        return publishRefresh(syncGeneration, database, MobileChargingSyncCredentialState.READY, step)
    }

    /** Public and authenticated requests share Rust's generation-scoped sync policy. */
    private suspend fun refreshUnauthenticatedDirectory(
        generation: ULong,
        database: RideDatabaseHandle,
    ): MobileChargingSyncStep = driveSyncEffect(generation) { refreshPublicDirectory(database) }

    private suspend fun driveSyncEffect(
        generation: ULong,
        request: suspend () -> MobileChargingSyncSummaryDto,
    ): MobileChargingSyncStep {
        while (true) {
            coroutineContext.ensureActive()
            check(!closed && communityOwner.isSyncCurrent(generation)) {
                "Charging sync was superseded"
            }
            val step = try {
                val summary = request()
                coroutineContext.ensureActive()
                check(!closed && communityOwner.isSyncCurrent(generation)) {
                    "Charging sync was superseded"
                }
                communityOwner.observeSyncSummary(generation, summary)
                    ?: throw IllegalStateException("Charging sync was superseded")
            } catch (error: CancellationException) {
                throw error
            } catch (error: MobileChargingException) {
                coroutineContext.ensureActive()
                check(!closed && communityOwner.isSyncCurrent(generation)) {
                    "Charging sync was superseded"
                }
                communityOwner.observeSyncError(generation, error)
                    ?: throw IllegalStateException("Charging sync was superseded")
            } catch (_: Exception) {
                coroutineContext.ensureActive()
                check(!closed && communityOwner.isSyncCurrent(generation)) {
                    "Charging sync was superseded"
                }
                communityOwner.observeSyncError(generation, MobileChargingException.StorageFailure())
                    ?: throw IllegalStateException("Charging sync was superseded")
            }
            when (val action = step.action) {
                MobileChargingSyncAction.NextRound -> continue
                is MobileChargingSyncAction.Retry -> {
                    delay(action.afterSeconds.toLong() * 1_000L)
                    coroutineContext.ensureActive()
                    check(!closed && communityOwner.isSyncCurrent(generation)) {
                        "Charging sync was superseded"
                    }
                }
                is MobileChargingSyncAction.Finished -> return step
            }
        }
    }

    private fun reloadCredentialState(): Pair<ChargingCredentialRecord?, MobileChargingSyncCredentialState> = try {
        val record = loadCredential()
        record to credentialState(record)
    } catch (error: CancellationException) {
        throw error
    } catch (_: Exception) {
        null to MobileChargingSyncCredentialState.UNREADABLE
    }

    private suspend fun reconcileRegistrationFailure(
        syncGeneration: ULong,
        database: RideDatabaseHandle,
        error: Exception,
    ): ChargingClientStatus {
        val (_, persisted) = reloadCredentialState()
        val mapped = error as? MobileChargingException ?: MobileChargingException.StorageFailure()
        val resolution = communityOwner.reconcileRegistrationFailure(syncGeneration, persisted, mapped)
            ?: error("Charging sync was superseded")
        val message = if (resolution == MobileChargingRegistrationResolution.RegistrationUncertain) {
            "Registration outcome is uncertain. Retry to continue."
        } else {
            null
        }
        return finishRegistrationResolution(syncGeneration, database, resolution, persisted, message)
    }

    private suspend fun finishRegistrationResolution(
        syncGeneration: ULong,
        database: RideDatabaseHandle,
        resolution: MobileChargingRegistrationResolution,
        persisted: MobileChargingSyncCredentialState,
        message: String? = null,
    ): ChargingClientStatus {
        val step = refreshUnauthenticatedDirectory(syncGeneration, database)
        val (credential, resultOverride) = when (resolution) {
            MobileChargingRegistrationResolution.UseReadyCredential ->
                MobileChargingSyncCredentialState.UNREADABLE to MobileChargingSyncResult.STORAGE_UNAVAILABLE
            MobileChargingRegistrationResolution.RegistrationUncertain ->
                MobileChargingSyncCredentialState.REGISTRATION_STARTED to null
            MobileChargingRegistrationResolution.DeletionPending ->
                MobileChargingSyncCredentialState.DELETION_PENDING to null
            MobileChargingRegistrationResolution.Deleted ->
                MobileChargingSyncCredentialState.DELETED to null
            is MobileChargingRegistrationResolution.PublicRefresh -> persisted to resolution.result
        }
        return publishRefresh(syncGeneration, database, credential, step, message, resultOverride)
    }

    private suspend fun publishRefresh(
        generation: ULong,
        database: RideDatabaseHandle,
        credential: MobileChargingSyncCredentialState,
        step: MobileChargingSyncStep,
        message: String? = null,
        resultOverride: MobileChargingSyncResult? = null,
    ): ChargingClientStatus {
        val result = resultOverride ?: (step.action as? MobileChargingSyncAction.Finished)?.result
        val timestamp = directoryTimestamp(database)
        coroutineContext.ensureActive()
        check(!closed && communityOwner.isSyncCurrent(generation)) {
            "Charging sync was superseded"
        }
        return publish(ChargingClientStatus(
            credential,
            result,
            step.state.pendingCount,
            step.state.downloaded,
            step.state.uploaded,
            timestamp,
            message,
        ))
    }

    private suspend fun directoryTimestamp(database: RideDatabaseHandle): ULong? = try {
        readDirectoryTimestamp(database)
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
            val current = credentialState(loadCredential())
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
            val generation = communityOwner.currentGeneration()
            communityOwner.prepareReport(spotId, message).use { report ->
                val credential = credentialForExplicitAction()
                check(communityOwner.isCurrent(generation)) { "Charging report was superseded" }
                val receipt = report.submit(credential.token)
                check(communityOwner.acceptReportReceipt(generation, report)) { "Charging report was superseded" }
                generation to receipt
            }
        }) { result ->
            completed(result.mapCatching { (generation, receipt) ->
                check(communityOwner.isCurrent(generation)) { "Charging report was superseded" }
                receipt
            })
        }
    }

    fun pendingReportMessage(spotId: String): String? = communityOwner.pendingReportMessage(spotId)

    fun deleteAccount(completed: (Result<MobileCommunityAccountDeletionReceiptDto>) -> Unit) {
        val generation = communityOwner.beginDeletion()
        withDatabase({ database ->
            var deletionMarked = false
            try {
                when (val record = loadCredential()) {
                    is ChargingCredentialRecord.Ready -> {
                        markDeletionPending()
                        deletionMarked = true
                        publish(status.copy(credentialState = MobileChargingSyncCredentialState.DELETION_PENDING))
                    }
                    is ChargingCredentialRecord.DeletionPending -> deletionMarked = true
                    ChargingCredentialRecord.RegistrationStarted,
                    ChargingCredentialRecord.Deleted,
                    null,
                    -> error("No active charging identity is available")
                }
                val pending = loadCredential() as ChargingCredentialRecord.DeletionPending
                val receipt = database.deleteCommunityAccount(pending.token)
                credentials.finishDeletion()
                check(communityOwner.finishDeletion(generation, true)) { "Account deletion was superseded" }
                publish(ChargingClientStatus(
                    MobileChargingSyncCredentialState.DELETED,
                    result = MobileChargingSyncResult.SYNCED,
                    lastUpdatedMilliseconds = directoryTimestamp(database),
                    message = "Community account deleted.",
                ))
                receipt
            } catch (error: Exception) {
                // Keep both Rust's deletion fence and the encrypted token for safe retry.
                if (deletionMarked) communityOwner.finishDeletion(generation, false)
                else communityOwner.abortDeletion(generation)
                throw error
            }
        }, completed = { result ->
            if (result.isFailure) communityOwner.abortDeletion(generation)
            completed(result)
        })
    }

    /** Only an explicit capture Send may obtain or provision this existing private identity. */
    internal suspend fun captureCredential(): MobileChargingIdentityDto = credentialForExplicitAction()

    internal fun existingCaptureCredential(): MobileChargingIdentityDto? {
        val stored = loadCredential()
        if (communityOwner.admitCredential(credentialState(stored), false).admission
            != MobileChargingRegistrationAdmission.SYNCHRONIZE
        ) {
            return null
        }
        val ready = stored as? ChargingCredentialRecord.Ready ?: return null
        return MobileChargingIdentityDto(ready.identityId, ready.token)
    }

    private suspend fun credentialForExplicitAction(): MobileChargingIdentityDto {
        val stored = loadCredential()
        val ticket = communityOwner.admitCredential(credentialState(stored), false)
        val identity = when (ticket.admission) {
            MobileChargingRegistrationAdmission.SYNCHRONIZE -> {
                val ready = stored as? ChargingCredentialRecord.Ready ?: error("Credential unavailable")
                MobileChargingIdentityDto(ready.identityId, ready.token)
            }
            MobileChargingRegistrationAdmission.BEGIN_REGISTRATION -> {
                if (beginRegistrationClaim()) registerAndPersist(ticket.generation)
                else {
                    val raced = loadCredential() as? ChargingCredentialRecord.Ready
                        ?: error("Charging identity registration needs an explicit retry")
                    MobileChargingIdentityDto(raced.identityId, raced.token)
                }
            }
            MobileChargingRegistrationAdmission.REGISTER_IDENTITY -> registerAndPersist(ticket.generation)
            MobileChargingRegistrationAdmission.PUBLIC_REFRESH,
            MobileChargingRegistrationAdmission.REQUIRE_EXPLICIT_RETRY -> error("Charging identity needs recovery")
        }
        check(communityOwner.isCurrent(ticket.generation)) { "Charging identity operation was superseded" }
        return identity
    }

    private suspend fun registerAndPersist(generation: ULong): MobileChargingIdentityDto {
        val identity = registerIdentity()
        check(communityOwner.isCurrent(generation)) { "Charging identity registration was superseded" }
        saveRegisteredIdentity(identity.identityId, identity.token)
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
            chargingDispatcher.close()
            captureBatchDispatcher.close()
        }
    }

    companion object {
        private const val CLOSE_DRAIN_TIMEOUT_SECONDS = 5L
    }
}
