package lol.cutout

import java.util.logging.Logger
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileApplicationQueryTransportStatusDto
import uniffi.cutout_mobile_ffi.MobileApplicationQueryWriteDto
import uniffi.cutout_mobile_ffi.MobileCaptureNotificationEvidenceDto
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileDetectionActionDto
import uniffi.cutout_mobile_ffi.MobileDetectionEventDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileDeviceActionIdDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionStepDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveTransportStatusDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveWriteDto
import uniffi.cutout_mobile_ffi.MobileRideMapSpeedObservationDto
import uniffi.cutout_mobile_ffi.MobileSessionInputDto
import uniffi.cutout_mobile_ffi.MobileSessionInputKindDto
import uniffi.cutout_mobile_ffi.MobileSessionOutputDto
import uniffi.cutout_mobile_ffi.MobileSessionStepErrorDto
import uniffi.cutout_mobile_ffi.MobileSettingIdDto
import uniffi.cutout_mobile_ffi.MobileSettingTransportStatusDto
import uniffi.cutout_mobile_ffi.MobileSettingValueDto
import uniffi.cutout_mobile_ffi.MobileSettingsDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileTransportWriteLimitDto

/** Native event/effect adapter. Detection, admission, settings and wakeups stay in Rust. */
class PevSession(
    private val state: CutoutSessionStateHandle,
    val token: MobileConnectionAttemptTokenDto,
    private val now: () -> ULong,
    private val send: (MobileSessionOutputDto) -> Unit,
    private val onRideTelemetry: (
        MobileConnectionAttemptTokenDto,
        ULong,
        MobileRideMapSpeedObservationDto?,
    ) -> Unit = { _, _, _ -> },
    private val onVerified: (MobileConnectionAttemptTokenDto) -> Unit = {},
    private val onCaptureNotification: (
        ByteArray, ByteArray, ByteArray, MobileTelemetrySnapshotDto?,
        MobileCaptureNotificationEvidenceDto, ULong,
    ) -> Unit = { _, _, _, _, _, _ -> },
    private val onProtocolFailure: (MobileSessionStepErrorDto) -> Unit = {},
    private val onDetectionAction: (MobileDetectionActionDto, MobileDeviceSessionSnapshotDto) -> Unit = { _, _ -> },
    private val updated: (MobileDeviceSessionSnapshotDto, MobileTelemetrySnapshotDto?, MobileSettingsDto) -> Unit,
) {
    internal val phoneDrive = PhoneDriveSession(state, token, now, send)
    private var protocolLinked = false
    private var telemetry: MobileTelemetrySnapshotDto? = null
    val isCurrent: Boolean get() = state.connectionAttemptIsCurrent(token)

    fun identify(complete: Boolean = false, publishAfter: Boolean = true) {
        advanceConnectionDetection(
            if (complete) MobileDetectionEventDto.PROBE_FINISHED else MobileDetectionEventDto.EVIDENCE,
            publishAfter,
        )
    }

    fun advanceConnectionDetection(event: MobileDetectionEventDto, publishAfter: Boolean = true) {
        if (!isCurrent || state.connectionAttemptSnapshot().readiness != MobileConnectionReadinessDto.PENDING) return
        val outcome = state.advanceConnectionDetection(token, event, now())
        if (outcome.action == MobileDetectionActionDto.VERIFIED && !protocolLinked) {
            onVerified(token)
            protocolLinked = true
            input(MobileSessionInputKindDto.LINK_UP, writeLimit = writeLimit)
            return
        }
        onDetectionAction(outcome.action, outcome.session)
        if (publishAfter && outcome.action != MobileDetectionActionDto.IGNORED &&
            outcome.action != MobileDetectionActionDto.RETRY) publish()
    }

    var writeLimit: UShort = 20U
        private set

    fun negotiatedMtu(mtu: Int) {
        require(!protocolLinked)
        require(mtu in 23..517)
        writeLimit = minOf(mtu - 3, 512).toUShort()
    }

    fun notification(channel: ByteArray, service: ByteArray, bytes: ByteArray, capture: Boolean = true) {
        if (!isCurrent) return
        val receivedAtMs = now()
        state.observeConnectionNotificationOnChannel(token, channel, service, bytes)
        identify(publishAfter = false)
        val step = if (protocolLinked) input(
            MobileSessionInputKindDto.NOTIFICATION, channel, bytes, service = service, receivedAtMs = receivedAtMs,
        ) else null
        if (capture) onCaptureNotification(
            channel.copyOf(), service.copyOf(), bytes.copyOf(), step?.telemetry,
            step?.captureNotificationEvidence ?: MobileCaptureNotificationEvidenceDto.UNCLASSIFIED,
            receivedAtMs,
        )
        // `input` already published the decoded step; publish here only when none was decoded.
        if (step == null) publish()
    }

    /** Compatibility for session-only fixtures without native service metadata. */
    fun notification(channel: ByteArray, bytes: ByteArray) = notification(channel, byteArrayOf(), bytes)

    fun tick(canPoll: Boolean = true) {
        if (!isCurrent) return
        if (protocolLinked) {
            val at = now()
            state.tickSettingTransport(token, at)
            state.tickApplicationQueryTransport(token, at)
            if (canPoll) input(MobileSessionInputKindDto.TICK) else publish()
        } else identify()
    }

    fun submit(id: MobileSettingIdDto, value: MobileSettingValueDto) {
        check(isCurrent)
        val receivedAtMs = now()
        process(state.submitSetting(token, id, value, receivedAtMs), receivedAtMs)
    }

    /** Submit the next protocol-selected action step through the existing Rust session owner. */
    fun submitAction(id: MobileDeviceActionIdDto) {
        check(isCurrent)
        val receivedAtMs = now()
        process(state.submitAction(token, id, receivedAtMs), receivedAtMs)
    }

    fun writeIsCurrent(operationId: ULong?): Boolean = isCurrent && (operationId == null ||
        state.settingTransportIsCurrent(token, operationId, now()) ||
        state.settingReadTransportIsCurrent(token, operationId, now()))

    fun writeReceipt(operationId: ULong?, receipt: NativeReceipt) {
        if (operationId == null || !isCurrent) return
        val status = when (receipt) {
            NativeReceipt.QUEUED -> MobileSettingTransportStatusDto.QUEUED
            NativeReceipt.SUBMITTED -> MobileSettingTransportStatusDto.SUBMITTED
            NativeReceipt.REJECTED -> MobileSettingTransportStatusDto.REJECTED
            NativeReceipt.CANCELLED -> MobileSettingTransportStatusDto.CANCELLED
        }
        val setting = state.settings().settings.firstOrNull { it.requestId == operationId }
        if (setting != null) state.markSettingTransport(token, setting.id, operationId, status, now())
        else state.markSettingReadTransport(token, operationId, status, now())
        publish()
    }

    fun applicationQueryReceipt(query: MobileApplicationQueryWriteDto, index: UShort,
        count: UShort, receipt: NativeReceipt) {
        val status = when (receipt) {
            NativeReceipt.QUEUED -> MobileApplicationQueryTransportStatusDto.QUEUED
            NativeReceipt.SUBMITTED -> MobileApplicationQueryTransportStatusDto.SUBMITTED
            NativeReceipt.REJECTED -> MobileApplicationQueryTransportStatusDto.REJECTED
            NativeReceipt.CANCELLED -> MobileApplicationQueryTransportStatusDto.CANCELLED
        }
        state.markApplicationQueryTransport(token, query.queryId, index, count, status, now())
        publish()
    }

    internal fun driveReceipt(write: MobilePhoneDriveWriteDto, receipt: NativeReceipt) {
        val status = when (receipt) {
            NativeReceipt.QUEUED -> MobilePhoneDriveTransportStatusDto.QUEUED
            NativeReceipt.SUBMITTED -> MobilePhoneDriveTransportStatusDto.SUBMITTED
            NativeReceipt.REJECTED -> MobilePhoneDriveTransportStatusDto.REJECTED
            NativeReceipt.CANCELLED -> MobilePhoneDriveTransportStatusDto.CANCELLED
        }
        state.markPhoneDriveTransport(token, write, status, now())
    }

    /** Execute native ATT fragments; Rust owns query admission and delivery evidence. */
    fun enqueueWrite(
        queue: GattOperationQueue,
        key: String,
        chunks: List<ByteArray>,
        operationId: ULong?,
        applicationQuery: MobileApplicationQueryWriteDto?,
        start: (ByteArray) -> NativeStart,
        receipt: (NativeReceipt) -> Unit = {},
        drive: MobilePhoneDriveWriteDto? = null,
    ) {
        require(chunks.size in 1..UShort.MAX_VALUE.toInt())
        val aggregate = NativeWriteReceipt(chunks.size) { result ->
            if (drive != null) driveReceipt(drive, result) else writeReceipt(operationId, result)
            receipt(result)
        }
        chunks.forEachIndexed { index, chunk ->
            queue.enqueue(GattOperationQueue.Operation(key, {
                if (drive != null && !state.phoneDriveTransportIsCurrent(token, drive, now())) NativeStart.CANCELLED
                else if (!writeIsCurrent(operationId)) NativeStart.CANCELLED
                else if (applicationQuery != null && !state.applicationQueryTransportIsCurrent(
                        token, applicationQuery.queryId, now())) NativeStart.CANCELLED
                else start(chunk)
            }, { result ->
                if (applicationQuery != null) {
                    applicationQueryReceipt(applicationQuery, index.toUShort(), chunks.size.toUShort(), result)
                }
                aggregate.observe(index, result)
            }))
        }
    }

    fun nextWakeup(canPoll: Boolean): ULong? =
        if (isCurrent) state.deviceSessionNextWakeupAt(token, canPoll) else null

    fun publish() {
        if (isCurrent) updated(state.deviceSessionSnapshot(), telemetry, state.settings())
    }

    private fun input(
        kind: MobileSessionInputKindDto,
        channel: ByteArray = byteArrayOf(),
        bytes: ByteArray = byteArrayOf(),
        writeLimit: UShort? = null,
        receivedAtMs: ULong = now(),
        service: ByteArray = byteArrayOf(),
    ): MobileDeviceSessionStepDto? {
        val step = state.ingestDeviceSession(token, MobileSessionInputDto(kind,
            MobileMonotonicMillisDto(receivedAtMs), writeLimit?.let(::MobileTransportWriteLimitDto), channel, bytes,
            service))
        step?.let { process(it, receivedAtMs) }
        return step
    }

    private fun process(step: MobileDeviceSessionStepDto, receivedAtMs: ULong) {
        if (!isCurrent || step.session.connection.token != token) return
        step.result.error?.let { protocolFailure ->
            LOGGER.warning("Rust rejected a device session input: ${protocolFailure.kind}")
            onProtocolFailure(protocolFailure)
        }
        telemetry = step.telemetry
        step.result.outputs.forEach(send)
        val speedObservation = step.telemetry.speed?.let { speed ->
            step.telemetry.speedObservedAtMs?.let { observedAt ->
                MobileRideMapSpeedObservationDto(speed.value.value, observedAt.milliseconds)
            }
        }
        onRideTelemetry(token, receivedAtMs, speedObservation)
        publish()
    }

    companion object {
        private val LOGGER = Logger.getLogger("CutoutPevSession")
    }
}
