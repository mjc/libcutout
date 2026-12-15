package lol.cutout.local

import lol.cutout.PevSession
import lol.cutout.ffitest.RideDashboardProjectionTest
import lol.cutout.smoke.eucReplayGatt
import lol.cutout.smoke.eucReplayInputs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileConnectionAttemptTokenDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileDeviceSessionSnapshotDto
import uniffi.cutout_mobile_ffi.MobileGattFingerprintDto
import uniffi.cutout_mobile_ffi.MobileGattRoleDto
import uniffi.cutout_mobile_ffi.MobileSessionInputKindDto
import uniffi.cutout_mobile_ffi.MobileSessionOutputDto
import uniffi.cutout_mobile_ffi.MobileTelemetrySnapshotDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.UUID

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalRideDashboardProjectionTest : RideDashboardProjectionTest()

private class SessionProjectionRecorder {
    var session: MobileDeviceSessionSnapshotDto? = null
    var telemetry: MobileTelemetrySnapshotDto? = null
    val outputs = mutableListOf<MobileSessionOutputDto>()
}

private class ManualSessionClock(var nowMs: ULong)

private data class PevSessionHarness(
    val session: PevSession,
    val token: MobileConnectionAttemptTokenDto,
    val characteristic: ByteArray,
    val service: ByteArray,
    val clock: ManualSessionClock,
    val projection: SessionProjectionRecorder,
)

private fun openVeteranSession(
    state: CutoutSessionStateHandle,
    platformIdentifier: String,
    gatt: List<MobileGattFingerprintDto> = eucReplayGatt(),
): PevSessionHarness {
    val token = state.beginConnectionAttempt(platformIdentifier, 0UL).token
        ?: throw AssertionError("Rust did not create a connection attempt")
    state.connectionLinkEstablished(token)
    state.observeConnectionGatt(token, gatt)
    val fingerprint = gatt.single()
    val projection = SessionProjectionRecorder()
    val clock = ManualSessionClock(0UL)
    val session = PevSession(state, token, { clock.nowMs }, { projection.outputs += it }) {
            snapshot, telemetry, _ ->
        projection.session = snapshot
        projection.telemetry = telemetry
    }
    return PevSessionHarness(
        session = session,
        token = token,
        characteristic = fingerprint.characteristic,
        service = fingerprint.service,
        clock = clock,
        projection = projection,
    )
}

private fun sourceVerifiedVeteranGatt(): List<MobileGattFingerprintDto> =
    eucReplayGatt().map { it.copy(verification = MobileVerificationStatusDto.SOURCE_VERIFIED) }

private fun replayAeroCapture(harness: PevSessionHarness) {
    eucReplayInputs()
        .filter { it.kind == MobileSessionInputKindDto.NOTIFICATION }
        .forEach { input ->
            harness.clock.nowMs = input.monotonicMs.milliseconds
            harness.session.notification(input.channel, input.bytes)
        }
}

private fun veteranModelFrame(modelId: Int): ByteArray = ByteArray(42).apply {
    byteArrayOf(0xdc.toByte(), 0x5a, 0x5c, 38).copyInto(this)
    val encodedModelId = modelId * 1_000
    this[28] = (encodedModelId shr 8).toByte()
    this[29] = encodedModelId.toByte()
}

private fun jbdFingerprint(): MobileGattFingerprintDto = MobileGattFingerprintDto(
    service = uuidBytes("0000ff00-0000-1000-8000-00805f9b34fb"),
    characteristic = uuidBytes("0000ff01-0000-1000-8000-00805f9b34fb"),
    roles = listOf(MobileGattRoleDto.NOTIFY),
    verification = MobileVerificationStatusDto.SOURCE_VERIFIED,
)

private fun uuidBytes(value: String): ByteArray {
    val uuid = UUID.fromString(value)
    return ByteBuffer.allocate(Long.SIZE_BYTES * 2)
        .order(ByteOrder.BIG_ENDIAN)
        .putLong(uuid.mostSignificantBits)
        .putLong(uuid.leastSignificantBits)
        .array()
}

private fun jbdSummaryFrame(): ByteArray {
    val frame = ByteArray(34)
    frame[0] = 0xdd.toByte()
    frame[1] = 0x03
    frame[2] = 0
    frame[3] = 27
    frame[4] = (5_040 shr 8).toByte()
    frame[5] = 5_040.toByte()
    frame[23] = 85.toByte()
    frame[25] = 14
    val sum = frame.slice(2 until 31).sumOf { it.toUByte().toInt() }
    val checksum = (0x1_0000 - sum) and 0xffff
    frame[31] = (checksum shr 8).toByte()
    frame[32] = checksum.toByte()
    frame[33] = 0x77
    return frame
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalPackCapacitySessionTest {
    @Test
    fun verifiedAeroCaptureProjectsAdvertisedCapacityThroughProductionPevSession() {
        CutoutSessionStateHandle().use { state ->
            val harness = openVeteranSession(state, "NF2557")
            replayAeroCapture(harness)

            assertTrue(harness.session.isCurrent)
            assertEquals("NOSFET Aero", harness.projection.session?.identity?.model)
            assertEquals(1_110u, harness.projection.telemetry?.packCapacityWh)
        }
    }

    @Test
    fun conflatedShermanModelIdsKeepDifferentAdvertisedGenerationsUnavailable() {
        CutoutSessionStateHandle().use { state ->
            val harness = openVeteranSession(state, "sherman", sourceVerifiedVeteranGatt())
            val frame = veteranModelFrame(0)
            harness.clock.nowMs = 1UL
            harness.session.notification(harness.characteristic, harness.service, frame)
            harness.session.identify(complete = true)
            harness.clock.nowMs = 2UL
            harness.session.notification(harness.characteristic, harness.service, frame)

            assertEquals(
                MobileConnectionReadinessDto.VERIFIED,
                harness.projection.session?.connection?.readiness,
            )
            assertEquals(null, harness.projection.telemetry?.packCapacityWh)
        }
    }

    @Test
    fun unsupportedFirmwareAndRetiredAttemptCannotCarryAeroCapacityAcrossSwitch() {
        CutoutSessionStateHandle().use { state ->
            val aero = openVeteranSession(state, "NF2557")
            replayAeroCapture(aero)
            assertEquals(1_110u, aero.projection.telemetry?.packCapacityWh)

            state.disconnectConnectionAttempt()
            assertFalse(aero.session.isCurrent)
            val unsupported = openVeteranSession(
                state,
                "unknown-veteran",
                sourceVerifiedVeteranGatt(),
            )
            val frame = veteranModelFrame(41)
            unsupported.clock.nowMs = 1UL
            unsupported.session.notification(unsupported.characteristic, unsupported.service, frame)
            unsupported.session.identify(complete = true)
            unsupported.clock.nowMs = 2UL
            unsupported.session.notification(unsupported.characteristic, unsupported.service, frame)

            val priorNotification = eucReplayInputs().first {
                it.kind == MobileSessionInputKindDto.NOTIFICATION
            }
            aero.session.notification(
                priorNotification.channel,
                priorNotification.bytes,
            )

            assertTrue(unsupported.session.isCurrent)
            assertEquals(null, unsupported.projection.telemetry?.packCapacityWh)
        }
    }

    @Test
    fun standaloneBmsSeriesReportDoesNotCreateVehiclePackCapacity() {
        CutoutSessionStateHandle().use { state ->
            val token = state.beginConnectionAttempt("standalone-jbd", 0UL).token
                ?: throw AssertionError("Rust did not create a connection attempt")
            state.connectionLinkEstablished(token)
            val fingerprint = jbdFingerprint()
            state.observeConnectionGatt(token, listOf(fingerprint))
            val clock = ManualSessionClock(1UL)
            val projection = SessionProjectionRecorder()
            val session = PevSession(state, token, { clock.nowMs }, { projection.outputs += it }) {
                    snapshot, telemetry, _ ->
                projection.session = snapshot
                projection.telemetry = telemetry
            }
            session.notification(
                fingerprint.characteristic,
                fingerprint.service,
                jbdSummaryFrame(),
            )

            val bms = projection.outputs.mapNotNull { it.bmsSnapshot }.lastOrNull()
            assertNotNull(bms)
            assertEquals(14.toUShort(), bms?.topology?.seriesGroupCount)
            assertEquals(null, projection.telemetry?.packCapacityWh)
        }
    }
}
