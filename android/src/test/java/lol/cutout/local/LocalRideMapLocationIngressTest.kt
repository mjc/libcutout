package lol.cutout.local

import uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto
import uniffi.cutout_mobile_ffi.MobileRideMapCore
import uniffi.cutout_mobile_ffi.MobileRideMapLocationAuthorizationDto
import uniffi.cutout_mobile_ffi.MobileRideMapLocationEnvironmentDto
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalRideMapLocationIngressTest {
    @Test
    fun callbackAdmittedBeforeStopAndRestartKeepsItsOriginalRecordingIdentity() {
        val core = MobileRideMapCore()
        try {
            val started = core.startGpsOnly(1_000uL)
            val callback = core.admitLocationCallback(2_000uL, 1_700_000_002_000uL, listOf(sample(1)))
            assertEquals(started.recordingToken, callback.recordingToken())

            core.stop(3_000uL)
            core.save()
            val replacement = core.startGpsOnly(4_000uL)
            assertFalse(replacement.recordingToken == started.recordingToken)
            assertTrue(callback.finish().isEmpty())

            val current = core.admitLocationCallback(5_000uL, 1_700_000_005_000uL, listOf(sample(4)))
            assertEquals(replacement.recordingToken, current.recordingToken())
            assertEquals(1, current.finish().size)
        } finally {
            core.close()
        }
    }

    @Test
    fun fullLocationQueueBackpressuresTheNextAdmissionWithoutDroppingSamples() {
        val core = MobileRideMapCore()
        try {
            core.startGpsOnly(1_000uL)
            val callbacks = (0 until 64).map { index ->
                core.admitLocationCallback(2_000uL + index.toULong() * 1_000uL, 1_700_000_002_000uL + index.toULong() * 1_000uL, listOf(sample(index)))
            }
            val started = CountDownLatch(1)
            val admitted = CountDownLatch(1)
            val next = AtomicReference<uniffi.cutout_mobile_ffi.MobileRideMapLocationCallback?>()
            val waiter = Thread {
                started.countDown()
                next.set(core.admitLocationCallback(100_000uL, 1_700_000_100_000uL, listOf(sample(100))))
                admitted.countDown()
            }
            waiter.start()
            assertTrue(started.await(1, TimeUnit.SECONDS))
            assertFalse(admitted.await(50, TimeUnit.MILLISECONDS))

            assertEquals(1, callbacks.first().finish().size)
            assertTrue(admitted.await(1, TimeUnit.SECONDS))
            waiter.join(1_000)
            callbacks.drop(1).forEach { it.finish() }
            assertEquals(1, checkNotNull(next.get()).finish().size)
        } finally {
            core.close()
        }
    }

    @Test
    fun staleLocationDemandReceiptIsRejectedAfterNewerEnvironment() {
        val core = MobileRideMapCore()
        try {
            val controller = core.newLocationDemandController()
            val earlier = controller.observeEnvironment(
                MobileRideMapLocationEnvironmentDto(
                    MobileRideMapLocationAuthorizationDto.ALWAYS,
                    true,
                    false,
                ),
            )
            val later = controller.observeEnvironment(
                MobileRideMapLocationEnvironmentDto(
                    MobileRideMapLocationAuthorizationDto.DENIED,
                    true,
                    false,
                ),
            )

            assertFalse(earlier.isCurrent())
            assertTrue(later.isCurrent())
        } finally {
            core.close()
        }
    }

    private fun sample(index: Int) = MobilePhoneLocationSampleDto(
        wallClockUnixMs = 1_700_000_000_000uL + index.toULong() * 1_000uL,
        sourceTimestampUnixSeconds = null,
        latitudeDegrees = 40.0 + index * 0.00002,
        longitudeDegrees = -105.0,
        altitudeMeters = 1_600.0,
        horizontalAccuracyMeters = 3.0,
        verticalAccuracyMeters = null,
        speedMetersPerSecond = 2.0,
        speedAccuracyMetersPerSecond = null,
        courseDegrees = null,
        courseAccuracyDegrees = null,
    )
}
