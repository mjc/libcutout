package lol.cutout.local

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.DeviceConnectionIntentDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobileDetectionActionDto
import uniffi.cutout_mobile_ffi.MobileDetectionEventDto
import uniffi.cutout_mobile_ffi.MobileDisconnectActionDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobileProtocolProbeActionDto
import uniffi.cutout_mobile_ffi.MobileProtocolProbeEventDto
import uniffi.cutout_mobile_ffi.MobileTransportWriteLimitDto
import uniffi.cutout_mobile_ffi.vescIdentificationRequests

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ConnectionAttemptDetectionContractTest {
    private val vescReply = byteArrayOf(
        2, 20, 157.toByte(), 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97,
        115, 104, 0, 38, 208.toByte(), 3,
    )

    private fun bluetooth16(short: Int): ByteArray = byteArrayOf(
        0x00, 0x00, ((short shr 8) and 0xff).toByte(), (short and 0xff).toByte(),
        0x00, 0x00, 0x10, 0x00, 0x80.toByte(), 0x00, 0x00, 0x80.toByte(),
        0x5f, 0x9b.toByte(), 0x34, 0xfb.toByte(),
    )

    private val nusService = byteArrayOf(
        0x6e, 0x40, 0x00, 0x01, 0xb5.toByte(), 0xa3.toByte(), 0xf3.toByte(), 0x93.toByte(),
        0xe0.toByte(), 0xa9.toByte(), 0xe5.toByte(), 0x0e, 0x24, 0xdc.toByte(), 0xca.toByte(),
        0x9e.toByte(),
    )

    private val vescNotify = byteArrayOf(
        0x6e, 0x40, 0x00, 0x03, 0xb5.toByte(), 0xa3.toByte(), 0xf3.toByte(), 0x93.toByte(),
        0xe0.toByte(), 0xa9.toByte(), 0xe5.toByte(), 0x0e, 0x24, 0xdc.toByte(), 0xca.toByte(),
        0x9e.toByte(),
    )

    private val decoyService = byteArrayOf(
        0xaa.toByte(), 0xbb.toByte(), 0xcc.toByte(), 0x01,
        0x00, 0x00, 0x10, 0x00, 0x80.toByte(), 0x00, 0x00, 0x80.toByte(),
        0x5f, 0x9b.toByte(), 0x34, 0xfb.toByte(),
    )

    @Test
    fun silentVescProbeReprobesUntilDeadlineAndIgnoresStaleAttempts() {
        CutoutSessionStateHandle().use { state ->
            val token = checkNotNull(state.beginConnectionAttempt("vesc-a", 100UL).token)
            state.connectionLinkEstablished(token)

            val waiting = state.nextProtocolProbeAction(
                token = token,
                event = MobileProtocolProbeEventDto.WINDOW_STARTED,
                vescNotifyActive = false,
                hasDiscoverySubscriptions = true,
                nowMs = 100UL,
                maxWriteLen = MobileTransportWriteLimitDto(20U),
            )
            assertEquals(MobileProtocolProbeActionDto.Wait(2_000UL), waiting)

            val reprobe = state.nextProtocolProbeAction(
                token = token,
                event = MobileProtocolProbeEventDto.SILENCE_TIMEOUT,
                vescNotifyActive = true,
                hasDiscoverySubscriptions = true,
                nowMs = 2_100UL,
                maxWriteLen = MobileTransportWriteLimitDto(20U),
            )
            assertTrue(reprobe is MobileProtocolProbeActionDto.SendVescIdentification)
            reprobe as MobileProtocolProbeActionDto.SendVescIdentification
            val expectedRequests = vescIdentificationRequests(
                MobileMonotonicMillisDto(2_100UL),
                MobileTransportWriteLimitDto(20U),
            )
            assertTrue(expectedRequests.isNotEmpty())
            assertEquals(expectedRequests.size, reprobe.requests.size)
            expectedRequests.zip(reprobe.requests).forEach { (expected, actual) ->
                assertEquals(expected.kind, actual.kind)
                org.junit.Assert.assertArrayEquals(expected.channel, actual.channel)
                org.junit.Assert.assertArrayEquals(expected.bytes, actual.bytes)
                assertEquals(expected.writeMode, actual.writeMode)
                assertEquals(expected.operationId, actual.operationId)
                assertEquals(expected.applicationQuery, actual.applicationQuery)
                assertEquals(expected.phoneDrive, actual.phoneDrive)
                assertEquals(expected.ingest, actual.ingest)
                assertEquals(expected.faultHistoryReadback, actual.faultHistoryReadback)
                assertEquals(expected.bmsSnapshot, actual.bmsSnapshot)
                assertEquals(expected.rawTelemetry, actual.rawTelemetry)
                assertEquals(expected.vescRealtimeTelemetry, actual.vescRealtimeTelemetry)
                assertEquals(expected.veteranProtocolModelId, actual.veteranProtocolModelId)
            }
            assertEquals(2_000UL, reprobe.recheckAfterMs)

            val clamped = state.nextProtocolProbeAction(
                token = token,
                event = MobileProtocolProbeEventDto.SILENCE_TIMEOUT,
                vescNotifyActive = true,
                hasDiscoverySubscriptions = true,
                nowMs = 14_500UL,
                maxWriteLen = MobileTransportWriteLimitDto(20U),
            )
            assertTrue(clamped is MobileProtocolProbeActionDto.SendVescIdentification)
            assertEquals(600UL, (clamped as MobileProtocolProbeActionDto.SendVescIdentification).recheckAfterMs)

            val deadline = state.nextProtocolProbeAction(
                token = token,
                event = MobileProtocolProbeEventDto.SILENCE_TIMEOUT,
                vescNotifyActive = true,
                hasDiscoverySubscriptions = true,
                nowMs = 15_100UL,
                maxWriteLen = MobileTransportWriteLimitDto(20U),
            )
            assertEquals(
                MobileProtocolProbeActionDto.AdvanceDetection(MobileDetectionEventDto.DEADLINE),
                deadline,
            )

            val replacement = checkNotNull(state.beginConnectionAttempt("vesc-b", 15_200UL).token)
            val stale = state.nextProtocolProbeAction(
                token = token,
                event = MobileProtocolProbeEventDto.SILENCE_TIMEOUT,
                vescNotifyActive = true,
                hasDiscoverySubscriptions = true,
                nowMs = 17_200UL,
                maxWriteLen = null,
            )
            assertEquals(MobileProtocolProbeActionDto.Ignored, stale)
            assertEquals(replacement, state.connectionAttemptSnapshot().token)
        }
    }

    @Test
    fun serviceDisambiguationSelectsBackfireVescAndEucServices() {
        CutoutSessionStateHandle().use { state ->
            val old = checkNotNull(state.beginConnectionAttempt("old", 0UL).token)
            val token = checkNotNull(state.beginConnectionAttempt("vesc", 10UL).token)
            state.connectionLinkEstablished(token)

            val f1f0 = bluetooth16(0xf1f0)
            val f1f2 = bluetooth16(0xf1f2)
            val fff0 = bluetooth16(0xfff0)

            assertNull(state.selectCharacteristicService(old, vescNotify, listOf(nusService)))
            assertEquals(1U, state.selectCharacteristicService(token, f1f2, listOf(fff0, f1f0)))
            assertNull(state.selectCharacteristicService(token, f1f2, listOf(fff0)))

            state.observeConnectionNotification(token, vescReply)
            assertEquals(1U, state.selectCharacteristicService(token, vescNotify, listOf(decoyService, nusService)))
            assertEquals(0U, state.selectCharacteristicService(token, vescNotify, listOf(nusService, decoyService)))
            assertNull(state.selectCharacteristicService(token, vescNotify, listOf(decoyService, bluetooth16(0xffe0))))
        }
    }

    @Test
    fun unresolvedDisconnectRoutingSeparatesCaptureOnlyAndRecovery() {
        CutoutSessionStateHandle().use { captureState ->
            captureState.setDeviceConnectionIntent(DeviceConnectionIntentDto.USE)
            val token = checkNotNull(captureState.beginConnectionAttempt("first-use", 1UL).token)
            captureState.connectionLinkEstablished(token)

            val routing = captureState.connectionLinkDownWithRouting(token)
            assertEquals(MobileDisconnectActionDto.ENTER_CAPTURE_ONLY, routing.action)
            assertEquals(MobileConnectionReadinessDto.RECORD_ONLY, routing.snapshot.readiness)
        }

        CutoutSessionStateHandle().use { retryState ->
            retryState.setDeviceConnectionIntent(DeviceConnectionIntentDto.RECONNECT)
            val token = checkNotNull(retryState.beginConnectionAttempt("restore", 1UL).token)
            retryState.connectionLinkEstablished(token)

            val routing = retryState.connectionLinkDownWithRouting(token)
            assertEquals(MobileDisconnectActionDto.TERMINATE_AND_RECOVER, routing.action)
            assertEquals(
                MobileDetectionActionDto.RETRY,
                retryState.resolveUnresolvedDetection(token, 2UL).action,
            )

            retryState.beginConnectionAttempt("replacement", 3UL)
            assertEquals(
                MobileDisconnectActionDto.IGNORED,
                retryState.connectionLinkDownWithRouting(token).action,
            )
            assertEquals(
                MobileDetectionActionDto.IGNORED,
                retryState.resolveUnresolvedDetection(token, 4UL).action,
            )
        }
    }
}
