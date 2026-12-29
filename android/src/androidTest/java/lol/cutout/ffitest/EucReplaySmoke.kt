package lol.cutout.smoke

import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileCaptureNotificationEvidenceDto
import uniffi.cutout_mobile_ffi.MobileGattFingerprintDto
import uniffi.cutout_mobile_ffi.MobileGattRoleDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobileNotificationIngestOutcomeDto
import uniffi.cutout_mobile_ffi.MobileSessionInputDto
import uniffi.cutout_mobile_ffi.MobileSessionInputKindDto
import uniffi.cutout_mobile_ffi.MobileSessionOutputKindDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileTransportWriteLimitDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto

private class ParsedEucReplay(
    val inputs: List<MobileSessionInputDto>,
    val gatt: List<MobileGattFingerprintDto>,
)

private val parsedEucReplay: ParsedEucReplay by lazy {
    val stream = checkNotNull(
        ParsedEucReplay::class.java.getResourceAsStream("/aero-veteran-live.jsonl"),
    ) { "Missing /aero-veteran-live.jsonl test resource" }
    val lines = stream.bufferedReader(Charsets.UTF_8).use { it.readLines() }.filter { it.isNotBlank() }
    val header = JSONObject(lines.first()).getJSONObject("header")
    val annotations = header.getJSONArray("annotations")
    val isPublic = (0 until annotations.length()).any { annotations.getString(it) == "capture_privacy=public" }
    check(isPublic) { "Only a public capture may be packaged in the test app" }

    fun JSONArray.toByteArray(): ByteArray = ByteArray(length()) { getInt(it).toByte() }

    val gatt = header.getJSONArray("gatt_fingerprints").let { fingerprints ->
        List(fingerprints.length()) { index ->
            val fp = fingerprints.getJSONObject(index)
            val roleNames = fp.getJSONObject("roles").getJSONArray("roles")
            val roles = List(roleNames.length()) { roleIndex ->
                when (val role = roleNames.getString(roleIndex)) {
                    "Read" -> MobileGattRoleDto.READ
                    "Write" -> MobileGattRoleDto.WRITE
                    "WriteWithoutResponse" -> MobileGattRoleDto.WRITE_WITHOUT_RESPONSE
                    "Notify" -> MobileGattRoleDto.NOTIFY
                    "Indicate" -> MobileGattRoleDto.INDICATE
                    else -> error("Unsupported GATT role in replay fixture: $role")
                }
            }
            MobileGattFingerprintDto(
                fp.getJSONArray("service").toByteArray(),
                fp.getJSONArray("characteristic").toByteArray(),
                roles,
                MobileVerificationStatusDto.HARDWARE_VERIFIED,
            )
        }
    }

    val inputs = lines.drop(1).mapNotNull { line ->
        val record = JSONObject(line).getJSONObject("record")
        val kind = when (record.getString("direction")) {
            "LinkUp" -> MobileSessionInputKindDto.LINK_UP
            "Inbound" -> MobileSessionInputKindDto.NOTIFICATION
            "LinkDown" -> MobileSessionInputKindDto.LINK_DOWN
            else -> return@mapNotNull null
        }
        val writeLimit = if (record.isNull("link_max_write_len")) {
            null
        } else {
            MobileTransportWriteLimitDto(record.getInt("link_max_write_len").toUShort())
        }
        MobileSessionInputDto(
            kind,
            MobileMonotonicMillisDto(record.getLong("monotonic_ms").toULong()),
            writeLimit,
            record.getJSONArray("characteristic").toByteArray(),
            record.getJSONArray("bytes").toByteArray(),
        )
    }
    ParsedEucReplay(inputs = inputs, gatt = gatt)
}

internal fun eucReplayInputs(): List<MobileSessionInputDto> = parsedEucReplay.inputs
internal fun eucReplayGatt(): List<MobileGattFingerprintDto> = parsedEucReplay.gatt

/** Executable Kotlin usage: one ordered worker owns a generic, Rust-selected PEV session. */
fun checkEucCaptureReplay() {
    val worker = Executors.newSingleThreadExecutor()
    try {
        val snapshot = worker.submit<MobileTelemetrySnapshotDto> {
            val inputs = eucReplayInputs()
            val notifications = inputs.filter { it.kind == MobileSessionInputKindDto.NOTIFICATION }
            check(notifications.size == 13)
            CutoutSessionStateHandle().use { state ->
                val token = checkNotNull(state.beginConnectionAttempt("replay-device", 0UL).token)
                state.connectionLinkEstablished(token)

                // Identification pass: the capture's model label does not select the decoder.
                for (notification in notifications) {
                    state.observeConnectionNotification(token, notification.bytes.copyOf())
                }
                val session = state.resolveDeviceSession(token, true, 1UL)
                check(session.identity?.vehicleKind == MobileVehicleKindDto.ELECTRIC_UNICYCLE)
                check(session.identity?.model == "NOSFET Aero")

                var semantic = 0
                var buffered = 0
                var stationary = 0
                var subscribed = false
                var latest: MobileTelemetrySnapshotDto? = null
                // Replay pass: preserve the captured timestamps, channels and chunk boundaries.
                for (input in inputs) {
                    val step = checkNotNull(state.ingestDeviceSession(token, input))
                    check(step.session.connection.token == token)
                    check(step.result.error == null)
                    // Each result owns this input's ordered outputs. Consume each exactly once;
                    // replay observes transport requests but never executes them on hardware.
                    for (output in step.result.outputs) {
                        when (output.ingest) {
                            is MobileNotificationIngestOutcomeDto.SemanticEvents -> semantic++
                            is MobileNotificationIngestOutcomeDto.BufferedFragment -> buffered++
                            is MobileNotificationIngestOutcomeDto.ParserDiagnostic,
                            is MobileNotificationIngestOutcomeDto.KnownReserved,
                            is MobileNotificationIngestOutcomeDto.ParserGap,
                            is MobileNotificationIngestOutcomeDto.Ignored,
                            null,
                            -> Unit
                        }
                        if (output.kind == MobileSessionOutputKindDto.SUBSCRIBE) subscribed = true
                    }
                    if (step.captureNotificationEvidence ==
                        MobileCaptureNotificationEvidenceDto.STATIONARY_TELEMETRY) stationary++
                    latest = step.telemetry
                }
                check(subscribed) { "Resolved EUC session did not request a subscription" }
                check(semantic > 0 && buffered > 0) {
                    "Capture did not exercise both complete and fragmented parsing: $semantic/$buffered"
                }
                check(stationary == 0) {
                    "Fragmented notifications must retain every chunk, including at zero speed"
                }
                val owned = checkNotNull(latest)
                check(checkNotNull(owned.voltage).value.value > 0)
                check(owned.speed != null)

                val oldNotification = notifications.first()
                state.disconnectConnectionAttempt()
                val replacement = checkNotNull(
                    state.beginConnectionAttempt("replay-device", 2_000UL).token,
                )
                state.connectionLinkEstablished(replacement)
                check(replacement != token)
                // A callback retains the attempt captured when the native connection began.
                check(state.observeConnectionNotification(token, oldNotification.bytes) == null)
                check(state.ingestDeviceSession(token, oldNotification) == null)
                check(state.deviceSessionSnapshot().identity == null)
                check(state.connectionAttemptIsCurrent(replacement))
                state.disconnectConnectionAttempt()
                owned
            }
        }.get(30, TimeUnit.SECONDS)
        // The DTO survives native handle disposal and the handoff back to the caller.
        check(checkNotNull(snapshot.voltage).value.value > 0)
        check(snapshot.speed != null)
    } finally {
        worker.shutdownNow()
        check(worker.awaitTermination(5, TimeUnit.SECONDS))
    }
}
