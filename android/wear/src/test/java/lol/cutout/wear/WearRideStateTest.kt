package lol.cutout.wear

import org.junit.Assert.assertEquals
import org.junit.Test

class WearRideStateTest {
    private val ride = WearRideState(
        connected = true, stale = false, speedMmPerSecond = 5_000, batteryPercent = 80,
        dutyPermille = 300, headroomPermille = 700, publishedAtEpochMs = 10_000L,
        validUntilEpochMs = 12_000L, receivedAtElapsedMs = 4_000L,
    )

    @Test fun cachedReadingExpiresAcrossSleepWithoutAnExpiryCallback() {
        assertEquals(1_500L, ride.remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, ride.remainingLifetimeMs(30_500L, 24_500L))
        assertEquals(0L, ride.remainingLifetimeMs(10_500L, 6_000L))
        assertEquals(0L, ride.remainingLifetimeMs(12_000L, 4_500L))
    }

    @Test fun earlierSampleDeadlineWinsAndInvalidClocksFailClosed() {
        val short = ride.copy(validUntilEpochMs = 10_600L)
        assertEquals(100L, short.remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, short.remainingLifetimeMs(10_600L, 4_600L))
        assertEquals(0L, ride.remainingLifetimeMs(9_999L, 4_500L))
        assertEquals(0L, ride.remainingLifetimeMs(10_500L, 3_999L))
    }

    @Test fun retainedTileValuesNeverMakeAnOfflineDialLive() {
        assertEquals(0L, ride.copy(connected = false).remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, ride.copy(stale = true).remainingLifetimeMs(10_500L, 4_500L))
    }
    @Test fun monotonicDeadlineExpiresEvenWhenWallClockMovesBack() {
        val pinned = ride.copy(validUntilElapsedMs = 4_600L)
        assertEquals(100L, pinned.remainingLifetimeMs(1L, 4_500L))
        assertEquals(0L, pinned.remainingLifetimeMs(1L, 4_600L))
        assertEquals(0L, pinned.remainingLifetimeMs(1L, 3_999L))
        assertEquals(0L, pinned.remainingLifetimeMs(1L, 6_000L))
    }

    @Test fun missingSpeedUnitIsNeverInventedAndMeasuredZeroRemainsVisible() {
        assertEquals("--", ride.speedText())
        assertEquals("", ride.speedUnit())
        val zero = ride.copy(speedMmPerSecond = 0, speedDisplayText = "0")
        assertEquals("0", zero.speedText())
        assertEquals("", zero.speedUnit())
        assertEquals("km/h", zero.copy(speedDisplayUnit = "km/h").speedUnit())
    }

}
