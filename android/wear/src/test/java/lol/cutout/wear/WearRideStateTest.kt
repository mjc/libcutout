package lol.cutout.wear

import org.junit.Assert.assertEquals
import org.junit.Test

class WearRideStateTest {
    private val ride = WearRideState(
        connected = true, stale = false, speedMmPerSecond = 5_000, batteryPercent = 80,
        dutyPermille = 300, headroomPermille = 700, publishedAtEpochMs = 10_000L,
        validUntilEpochMs = 12_000L, receivedAtElapsedMs = 4_000L,
        maxAgeMs = 2_000L, maxClockSkewMs = 10_000L,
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
        assertEquals(0L, ride.remainingLifetimeMs(10_500L, 0L))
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

    @Test fun monotonicDeadlineNeverExtendsPastRustFrameLifetime() {
        val short = ride.copy(
            validUntilEpochMs = 10_600L,
            validUntilElapsedMs = 5_900L,
        )
        assertEquals(600L, short.remainingLifetimeMs(10_000L, 4_000L))
        assertEquals(100L, short.remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, short.remainingLifetimeMs(10_600L, 4_600L))
    }

    @Test fun enforcesRustSuppliedAgeAndSkewLimitsWithoutHardcodedPolicy() {
        val tight = ride.copy(
            validUntilEpochMs = 10_500L,
            maxAgeMs = 500L,
            maxClockSkewMs = 200L,
        )
        assertEquals(200L, tight.remainingLifetimeMs(10_300L, 4_300L))
        assertEquals(0L, tight.remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, tight.remainingLifetimeMs(10_300L, 4_500L))

        val extendedPolicy = ride.copy(
            validUntilEpochMs = 13_500L,
            maxAgeMs = 3_500L,
            maxClockSkewMs = 1_000L,
        )
        assertEquals(1_000L, extendedPolicy.remainingLifetimeMs(12_500L, 6_500L))
        assertEquals(0L, extendedPolicy.remainingLifetimeMs(13_500L, 7_500L))

        assertEquals(
            500L,
            WearRideState.remainingFromWallMs(
                wallNow = 9_800L,
                publishedAt = 10_000L,
                validUntil = 10_500L,
                maxAgeMs = 500L,
                maxClockSkewMs = 200L,
            ),
        )
        assertEquals(
            0L,
            WearRideState.remainingFromWallMs(
                wallNow = 9_799L,
                publishedAt = 10_000L,
                validUntil = 10_500L,
                maxAgeMs = 500L,
                maxClockSkewMs = 200L,
            ),
        )
        assertEquals(
            0L,
            WearRideState.remainingFromWallMs(
                wallNow = 9_999L,
                publishedAt = 10_000L,
                validUntil = 10_500L,
                maxAgeMs = 500L,
                maxClockSkewMs = 0L,
            ),
        )
        assertEquals(
            500L,
            WearRideState.remainingFromWallMs(
                wallNow = 10_000L,
                publishedAt = 10_000L,
                validUntil = 10_500L,
                maxAgeMs = 500L,
                maxClockSkewMs = 0L,
            ),
        )
    }

    @Test fun missingMalformedOrOverflowingTimingFailsClosed() {
        assertEquals(0L, ride.copy(maxAgeMs = 0L).remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, ride.copy(maxAgeMs = -1L).remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, ride.copy(maxClockSkewMs = -1L).remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, ride.copy(publishedAtEpochMs = 0L).remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, ride.copy(validUntilEpochMs = 10_000L).remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, ride.copy(validUntilEpochMs = 12_001L).remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, ride.copy(validUntilElapsedMs = -1L).remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, ride.copy(validUntilEpochMs = Long.MAX_VALUE).remainingLifetimeMs(10_500L, 4_500L))
        assertEquals(0L, ride.remainingLifetimeMs(Long.MIN_VALUE, 4_500L))
        assertEquals(
            0L,
            WearRideState.remainingFromWallMs(
                wallNow = Long.MIN_VALUE,
                publishedAt = 10_000L,
                validUntil = 12_000L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
            ),
        )
        assertEquals(
            0L,
            WearRideState.remainingFromWallMs(
                wallNow = 10_000L,
                publishedAt = 10_000L,
                validUntil = 12_000L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = Long.MIN_VALUE,
            ),
        )
    }

    @Test fun writeDeadlineRejectsMissingTimingKeysExpiredAndStalePayloads() {
        assertEquals(
            4_600L,
            WearRideState.resolveWriteDeadlineElapsedMs(
                connected = true,
                stale = false,
                hasValue = true,
                hasRequiredTimingKeys = true,
                wallNow = 9_000L,
                receivedAtElapsedMs = 4_000L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 10_600L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 1_500L,
            ),
        )
        assertEquals(
            0L,
            WearRideState.resolveWriteDeadlineElapsedMs(
                connected = true,
                stale = false,
                hasValue = true,
                hasRequiredTimingKeys = false,
                wallNow = 10_500L,
                receivedAtElapsedMs = 4_000L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 12_000L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
            ),
        )
        assertEquals(
            0L,
            WearRideState.resolveWriteDeadlineElapsedMs(
                connected = true,
                stale = false,
                hasValue = true,
                hasRequiredTimingKeys = true,
                wallNow = 10_500L,
                receivedAtElapsedMs = Long.MAX_VALUE - 10L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 12_000L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
            ),
        )
        assertEquals(
            0L,
            WearRideState.resolveWriteDeadlineElapsedMs(
                connected = true,
                stale = true,
                hasValue = true,
                hasRequiredTimingKeys = true,
                wallNow = 10_500L,
                receivedAtElapsedMs = 4_000L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 12_000L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
            ),
        )
        assertEquals(
            0L,
            WearRideState.resolveWriteDeadlineElapsedMs(
                connected = false,
                stale = false,
                hasValue = true,
                hasRequiredTimingKeys = true,
                wallNow = 10_500L,
                receivedAtElapsedMs = 4_000L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 12_000L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
            ),
        )
        assertEquals(
            0L,
            WearRideState.resolveWriteDeadlineElapsedMs(
                connected = true,
                stale = false,
                hasValue = false,
                hasRequiredTimingKeys = true,
                wallNow = 10_500L,
                receivedAtElapsedMs = 4_000L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 12_000L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
            ),
        )
    }

    @Test fun persistedDeadlineRejectsRebootsAndNeverExtendsOnRead() {
        // Fresh read preserves the original monotonic deadline.
        assertEquals(
            4_600L,
            WearRideState.resolvePersistedDeadlineElapsedMs(
                wallNow = 10_200L,
                nowElapsedMs = 4_200L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 10_600L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
                receivedAtElapsedMs = 4_000L,
                storedDeadlineElapsedMs = 4_600L,
                storedBootCount = 7,
                currentBootCount = 7,
            ),
        )
        // Wall clock rollback cannot push deadline past the originally stored monotonic deadline.
        assertEquals(
            4_600L,
            WearRideState.resolvePersistedDeadlineElapsedMs(
                wallNow = 9_500L,
                nowElapsedMs = 4_400L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 10_600L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
                receivedAtElapsedMs = 4_000L,
                storedDeadlineElapsedMs = 4_600L,
                storedBootCount = 7,
                currentBootCount = 7,
            ),
        )
        // Corrupted stored deadline cannot extend past receivedAt + frameLifetime.
        assertEquals(
            4_600L,
            WearRideState.resolvePersistedDeadlineElapsedMs(
                wallNow = 10_100L,
                nowElapsedMs = 4_100L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 10_600L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
                receivedAtElapsedMs = 4_000L,
                storedDeadlineElapsedMs = 5_900L,
                storedBootCount = 7,
                currentBootCount = 7,
            ),
        )
        // Reboot detected via boot count even when clocks still look plausible.
        assertEquals(
            0L,
            WearRideState.resolvePersistedDeadlineElapsedMs(
                wallNow = 10_200L,
                nowElapsedMs = 4_200L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 10_600L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
                receivedAtElapsedMs = 4_000L,
                storedDeadlineElapsedMs = 4_600L,
                storedBootCount = 7,
                currentBootCount = 8,
            ),
        )
        // Reboot detected via backwards monotonic clock when boot count is unavailable.
        assertEquals(
            0L,
            WearRideState.resolvePersistedDeadlineElapsedMs(
                wallNow = 10_200L,
                nowElapsedMs = 3_999L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 10_600L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
                receivedAtElapsedMs = 4_000L,
                storedDeadlineElapsedMs = 4_600L,
                storedBootCount = -1,
                currentBootCount = -1,
            ),
        )
        // Missing stored deadline fails closed instead of synthesizing a fresh one.
        assertEquals(
            0L,
            WearRideState.resolvePersistedDeadlineElapsedMs(
                wallNow = 10_200L,
                nowElapsedMs = 4_200L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 10_600L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
                receivedAtElapsedMs = 4_000L,
                storedDeadlineElapsedMs = 0L,
                storedBootCount = 7,
                currentBootCount = 7,
            ),
        )
        // Expired wall clock rejects even if monotonic deadline has not elapsed yet.
        assertEquals(
            0L,
            WearRideState.resolvePersistedDeadlineElapsedMs(
                wallNow = 10_600L,
                nowElapsedMs = 4_200L,
                publishedAtEpochMs = 10_000L,
                validUntilEpochMs = 10_600L,
                maxAgeMs = 2_000L,
                maxClockSkewMs = 10_000L,
                receivedAtElapsedMs = 4_000L,
                storedDeadlineElapsedMs = 4_600L,
                storedBootCount = 7,
                currentBootCount = 7,
            ),
        )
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
