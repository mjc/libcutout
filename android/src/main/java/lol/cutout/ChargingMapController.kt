package lol.cutout

import kotlinx.coroutines.CancellationException
import uniffi.cutout_mobile_ffi.MobileChargingDatabaseFailureStage
import uniffi.cutout_mobile_ffi.MobileChargingErrorKindDto
import uniffi.cutout_mobile_ffi.MobileChargingException
import uniffi.cutout_mobile_ffi.MobileChargingFilterDto
import uniffi.cutout_mobile_ffi.MobileChargingInputDto
import uniffi.cutout_mobile_ffi.MobileChargingMapOwner
import uniffi.cutout_mobile_ffi.MobileChargingMapSnapshotDto
import uniffi.cutout_mobile_ffi.MobileChargingResolutionDto
import uniffi.cutout_mobile_ffi.MobileChargingReconciliation
import uniffi.cutout_mobile_ffi.MobileChargingSpotDto
import uniffi.cutout_mobile_ffi.MobileChargingSyncConflictDto
import uniffi.cutout_mobile_ffi.MobileChargingVoteDto
import uniffi.cutout_mobile_ffi.MobileChargingVoteStart
import uniffi.cutout_mobile_ffi.MobileChargingWithdrawalStart
import uniffi.cutout_mobile_ffi.MobileChargingWriteReceiptDto
import uniffi.cutout_mobile_ffi.MobileGeoBoundsDto
import uniffi.cutout_mobile_ffi.MobileMapPointCursorDto
import uniffi.cutout_mobile_ffi.RideDatabaseHandle
import uniffi.cutout_mobile_ffi.mobileChargingErrorKind
import uniffi.cutout_mobile_ffi.mobileChargingFallbackError

data class ChargingMapState(
    val spots: List<MobileChargingSpotDto> = emptyList(),
    val selected: MobileChargingSpotDto? = null,
    val loadingSelectionId: String? = null,
    val cursor: MobileMapPointCursorDto? = null,
    val loading: Boolean = false,
    val loadingMore: Boolean = false,
    val limitReached: Boolean = false,
    val error: String? = null,
    val busySpotId: String? = null,
    val blockedOperations: List<MobileChargingSyncConflictDto> = emptyList(),
    val loadingBlockedOperations: Boolean = false,
)

/** Bounded charging-directory effects delegating all state and ordering policy to Rust. */
class ChargingMapController(private val client: AndroidChargingClient) {
    private val owner = MobileChargingMapOwner(MobileChargingFilterDto(null, null, null, null))
    private val conflictReadbackReconciliation = MobileChargingReconciliation()
    var state = owner.snapshot().toChargingMapState()
        private set
    val filter: MobileChargingFilterDto
        get() = owner.snapshot().filter
    var onChanged: (() -> Unit)? = null

    fun currentBounds(): MobileGeoBoundsDto? = owner.currentBounds()

    fun close() {
        owner.dispose()
    }

    fun loadBlockedOperations() {
        val generation = owner.beginBlockedOperationsLoad() ?: return
        syncState()
        notifyChanged()
        client.withDatabase({ it.listBlockedChargingOperations() }) { result ->
            val accepted = result.fold(
                onSuccess = { owner.completeBlockedOperationsLoad(generation, it) },
                onFailure = { owner.failBlockedOperationsLoad(generation, it.toChargingErrorKind()) },
            )
            if (!accepted) return@withDatabase
            syncState()
            notifyChanged()
        }
    }

    fun resolveBlocked(
        conflict: MobileChargingSyncConflictDto,
        resolution: MobileChargingResolutionDto,
        completed: (Result<Unit>) -> Unit,
    ) {
        val request = owner.beginBlockedMutation(conflict)
        if (request == null) {
            completed(closedFailure())
            return
        }
        val reconciliationTicket = conflictReadbackReconciliation.beginObservation()
        syncState()
        notifyChanged()
        client.withDatabase({ database ->
            database.resolveChargingOperation(
                request.operationId,
                request.expectedLocalRevision,
                resolution,
            )
            readSpotAfterResolution(database, request.spotId)
        }) { result ->
            val accepted = result.fold(
                onSuccess = { readback ->
                    owner.completeBlockedMutation(
                        request.operationId,
                        request.spotId,
                        request.requestTicket,
                        readback.getOrNull()?.let { conflictReadbackReconciliation.reconcileReadback(reconciliationTicket, it) },
                        null,
                        readback.isFailure,
                    )
                },
                onFailure = { error ->
                    owner.completeBlockedMutation(
                        request.operationId,
                        request.spotId,
                        request.requestTicket,
                        null,
                        error.toChargingErrorKind(),
                        false,
                    )
                },
            )
            if (owner.snapshot().disposed) {
                completed(result.map { Unit })
                return@withDatabase
            }
            syncState()
            if (accepted) {
                loadBlockedOperations()
                refreshCurrentViewport()
            } else {
                notifyChanged()
            }
            completed(result.map { Unit })
        }
    }

    fun replaceBlocked(
        conflict: MobileChargingSyncConflictDto,
        input: MobileChargingInputDto,
        completed: (Result<MobileChargingWriteReceiptDto>) -> Unit,
    ) {
        val request = owner.beginBlockedMutation(conflict)
        if (request == null) {
            completed(closedFailure())
            return
        }
        val reconciliationTicket = conflictReadbackReconciliation.beginObservation()
        syncState()
        notifyChanged()
        client.withDatabase({ database ->
            val receipt = database.replaceBlockedChargingOperation(
                request.operationId,
                request.expectedLocalRevision,
                input,
            )
            receipt to readSpotAfterResolution(database, receipt.id)
        }) { result ->
            val accepted = result.fold(
                onSuccess = { (receipt, readback) ->
                    owner.completeBlockedMutation(
                        request.operationId,
                        receipt.id,
                        request.requestTicket,
                        readback.getOrNull()?.let { conflictReadbackReconciliation.reconcileReadback(reconciliationTicket, it) },
                        null,
                        readback.isFailure,
                    )
                },
                onFailure = { error ->
                    owner.completeBlockedMutation(
                        request.operationId,
                        request.spotId,
                        request.requestTicket,
                        null,
                        error.toChargingErrorKind(),
                        false,
                    )
                },
            )
            if (owner.snapshot().disposed) {
                completed(result.map { it.first })
                return@withDatabase
            }
            syncState()
            if (accepted) {
                loadBlockedOperations()
                refreshCurrentViewport()
            } else {
                notifyChanged()
            }
            completed(result.map { it.first })
        }
    }

    fun load(bounds: MobileGeoBoundsDto, append: Boolean = false) {
        owner.setViewport(bounds)
        val request = owner.beginPageLoad(append) ?: return
        syncState()
        notifyChanged()
        client.withDatabase({ database ->
            database.chargingSpotsInBounds(
                request.bounds,
                request.filter,
                request.cursor,
                request.limit,
            )
        }) { result ->
            val accepted = result.fold(
                onSuccess = { page ->
                    owner.completePageLoad(
                        request.generation,
                        request.requestTicket,
                        request.append,
                        page,
                    ).applied
                },
                onFailure = { error ->
                    owner.failPageLoad(
                        request.generation,
                        request.append,
                        error.toChargingErrorKind(),
                    )
                },
            )
            if (!accepted) return@withDatabase
            syncState()
            notifyChanged()
        }
    }

    fun refreshCurrentViewport() {
        owner.currentBounds()?.let { load(it) }
    }

    fun setFilter(value: MobileChargingFilterDto) {
        if (!owner.setFilter(value)) return
        syncState()
        notifyChanged()
        owner.currentBounds()?.let { load(it) }
    }

    fun select(id: String?) {
        val request = owner.beginSelectionRead(id)
        syncState()
        notifyChanged()
        if (request == null) return
        client.withDatabase({ it.chargingSpot(request.id) }) { result ->
            val accepted = result.fold(
                onSuccess = { spot ->
                    owner.completeSelectionRead(
                        request.selectionGeneration,
                        request.requestTicket,
                        request.id,
                        spot,
                    )
                },
                onFailure = { error ->
                    owner.failSelectionRead(
                        request.selectionGeneration,
                        error.toChargingErrorKind(),
                    )
                },
            )
            if (!accepted) return@withDatabase
            syncState()
            notifyChanged()
        }
    }

    fun reloadSpot(id: String, completed: (Result<MobileChargingSpotDto?>) -> Unit = {}) {
        val request = owner.beginSpotRead(id)
        if (request == null) {
            completed(closedFailure())
            return
        }
        val reconciliationTicket = conflictReadbackReconciliation.beginObservation()
        client.withDatabase({ it.chargingSpot(request.id) }) { result ->
            if (owner.snapshot().disposed) {
                completed(closedFailure())
                return@withDatabase
            }
            completed(result.map { spot ->
                spot?.let { conflictReadbackReconciliation.reconcileReadback(reconciliationTicket, it) }
            })
        }
    }

    fun vote(
        spot: MobileChargingSpotDto,
        selected: MobileChargingVoteDto,
        completed: (Result<MobileChargingSpotDto?>) -> Unit,
    ) {
        val request = when (val admission = owner.beginVote(spot, selected)) {
            is MobileChargingVoteStart.Start -> admission.request
            MobileChargingVoteStart.Disposed -> {
                completed(closedFailure())
                return
            }
            MobileChargingVoteStart.Withdrawn,
            MobileChargingVoteStart.NotSelected,
            MobileChargingVoteStart.Busy,
            -> {
                completed(Result.success(null))
                return
            }
        }
        syncState()
        notifyChanged()
        client.withDatabase({ database ->
            database.voteChargingSpot(request.id, request.expectedRevision, request.vote)
            database.chargingSpot(request.id)
        }) { result ->
            owner.completeVote(
                request.id,
                if (result.isSuccess) request.requestTicket else null,
                result.getOrNull(),
                result.exceptionOrNull()?.toChargingErrorKind(),
            )
            if (owner.snapshot().disposed) {
                completed(result)
                return@withDatabase
            }
            syncState()
            notifyChanged()
            completed(result)
        }
    }

    fun save(
        spot: MobileChargingSpotDto?,
        input: MobileChargingInputDto,
        completed: (Result<MobileChargingSpotDto?>) -> Unit,
    ) {
        val request = owner.beginSave(spot)
        if (request == null) {
            completed(closedFailure())
            return
        }
        val reconciliationTicket = conflictReadbackReconciliation.beginObservation()
        syncState()
        notifyChanged()
        client.withDatabase({ database ->
            val receipt = if (spot == null) {
                database.saveChargingSpot(input)
            } else {
                database.editChargingSpot(request.id, request.expectedRevision, input)
            }
            database.chargingSpot(receipt.id)
        }) { result ->
            val reconciledResult = result.map { spot ->
                spot?.let { conflictReadbackReconciliation.reconcileReadback(reconciliationTicket, it) }
            }
            val accepted = owner.completeSave(
                request.id,
                request.requestTicket,
                reconciledResult.getOrNull(),
                result.exceptionOrNull()?.toChargingErrorKind(),
            )
            if (owner.snapshot().disposed) {
                completed(reconciledResult)
                return@withDatabase
            }
            syncState()
            if (accepted) refreshCurrentViewport()
            notifyChanged()
            completed(reconciledResult)
        }
    }

    fun withdraw(spot: MobileChargingSpotDto, completed: (Result<Unit>) -> Unit) {
        val request = when (val admission = owner.beginWithdrawal(spot)) {
            is MobileChargingWithdrawalStart.Start -> admission.request
            MobileChargingWithdrawalStart.Disposed -> {
                completed(closedFailure())
                return
            }
            MobileChargingWithdrawalStart.AlreadyWithdrawn -> {
                syncState()
                notifyChanged()
                completed(Result.success(Unit))
                return
            }
            MobileChargingWithdrawalStart.NotOwned -> {
                completed(Result.failure(MobileChargingException.NotOwned()))
                return
            }
            MobileChargingWithdrawalStart.Busy -> {
                completed(Result.failure(MobileChargingException.Conflict()))
                return
            }
        }
        syncState()
        notifyChanged()
        client.withDatabase({ database ->
            database.withdrawChargingSpot(request.id, request.expectedRevision)
            Unit
        }) { result ->
            if (result.isSuccess) {
                conflictReadbackReconciliation.recordWithdrawal(request.id, request.expectedRevision)
            }
            val accepted = owner.completeWithdrawal(
                request.id,
                request.expectedRevision,
                result.exceptionOrNull()?.toChargingErrorKind(),
            )
            if (owner.snapshot().disposed) {
                completed(result)
                return@withDatabase
            }
            syncState()
            if (accepted) refreshCurrentViewport()
            notifyChanged()
            completed(result)
        }
    }

    fun verifyAccess(
        spot: MobileChargingSpotDto,
        completed: (Result<MobileChargingSpotDto?>) -> Unit,
    ) {
        val request = owner.beginVerify(spot)
        if (request == null) {
            completed(
                if (owner.snapshot().disposed) closedFailure()
                else Result.success(null),
            )
            return
        }
        syncState()
        notifyChanged()
        client.withDatabase({ database ->
            database.verifyChargingSpot(request.id, request.expectedRevision)
            database.chargingSpot(request.id)
        }) { result ->
            owner.completeVerify(
                request.id,
                request.requestTicket,
                result.getOrNull(),
                result.exceptionOrNull()?.toChargingErrorKind(),
            )
            if (owner.snapshot().disposed) {
                completed(result)
                return@withDatabase
            }
            syncState()
            notifyChanged()
            completed(result)
        }
    }

    private suspend fun readSpotAfterResolution(
        database: RideDatabaseHandle,
        id: String,
    ): Result<MobileChargingSpotDto?> = try {
        Result.success(database.chargingSpot(id))
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        Result.failure(error)
    }

    private fun syncState() {
        state = owner.snapshot().toChargingMapState()
    }

    private fun notifyChanged() {
        onChanged?.invoke()
    }

    private fun <T> closedFailure(): Result<T> =
        Result.failure(IllegalStateException("Charging map is closed"))

    private fun MobileChargingMapSnapshotDto.toChargingMapState(): ChargingMapState =
        ChargingMapState(
            spots = spots,
            selected = selected,
            loadingSelectionId = loadingSelectionId,
            cursor = cursor,
            loading = isLoading,
            loadingMore = isLoadingMore,
            limitReached = limitReached,
            error = errorMessage ?: voteErrorMessage ?: blockedOperationsErrorMessage,
            busySpotId = busySpotId,
            blockedOperations = blockedOperations,
            loadingBlockedOperations = loadingBlockedOperations,
        )

    private fun Throwable.toChargingErrorKind(): MobileChargingErrorKindDto = when (this) {
        is MobileChargingException -> mobileChargingErrorKind(this)
        else -> mobileChargingErrorKind(
            mobileChargingFallbackError(MobileChargingDatabaseFailureStage.OPERATION),
        )
    }
}
