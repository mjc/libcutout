package lol.cutout.local

import lol.cutout.RideVideoGauges
import lol.cutout.RideVideoRouteSample
import lol.cutout.rideVideoRouteSegments
import lol.cutout.rideVideoBoundedPresentationTimes
import lol.cutout.rideVideoRelativePresentationUs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RideVideoExportTest {
    @Test
    fun routePreviewBreaksAtTelemetryGapsAndUnavailableCoordinates() {
        val segments = rideVideoRouteSegments(
            listOf(
                RideVideoRouteSample(40.0, -105.0, false),
                RideVideoRouteSample(40.1, -105.1, true),
                RideVideoRouteSample(null, null, true),
                RideVideoRouteSample(40.2, -105.2, true),
                RideVideoRouteSample(40.3, -105.3, true),
                RideVideoRouteSample(null, -105.4, true),
                RideVideoRouteSample(40.4, -105.4, true),
            ),
        )

        assertEquals(2, segments.size)
        assertEquals(2, segments[0].size)
        assertEquals(2, segments[1].size)
    }

    @Test
    fun telemetryGaugeSelectionIsRequiredButRouteIsOptional() {
        assertFalse(RideVideoGauges(false, false, false, true).hasTelemetry)
        assertTrue(RideVideoGauges(true, false, false, true).hasTelemetry)
        assertTrue(RideVideoGauges(false, true, false, false).hasTelemetry)
        assertTrue(RideVideoGauges(false, false, true, false).hasTelemetry)
    }

    @Test
    fun importedFramesKeepVariablePresentationTimesAndUseTheFirstDisplayedFrameAsZero() {
        val sourceTimesUs = listOf(75_000L, 109_000L, 241_000L, 276_000L, 411_000L)

        assertEquals(sourceTimesUs, rideVideoBoundedPresentationTimes(sourceTimesUs, 10))
        val decodeOrder = listOf(75_000L, 241_000L, 109_000L, 109_000L, 411_000L, 276_000L)
        val displayOrder = rideVideoBoundedPresentationTimes(decodeOrder, 10)
        assertEquals(sourceTimesUs, displayOrder)
        assertEquals(
            listOf(0L, 34_000L, 166_000L, 201_000L, 336_000L),
            displayOrder.map { rideVideoRelativePresentationUs(displayOrder.first(), it) },
        )
        assertEquals(166_000L, rideVideoRelativePresentationUs(sourceTimesUs.first(), sourceTimesUs[2]))
        assertEquals(0L, rideVideoRelativePresentationUs(sourceTimesUs.first(), 30_000L))
    }

    @Test
    fun importedFrameSamplingIsBoundedAndRetainsFirstAndLastTimestamps() {
        val timestamps = (0L..10L).map { it * 37L }

        assertEquals(listOf(0L, 111L, 222L, 370L), rideVideoBoundedPresentationTimes(timestamps, 4))
    }
}
