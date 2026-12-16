package lol.cutout.local

import lol.cutout.RideVideoGauges
import lol.cutout.RideVideoRouteSample
import lol.cutout.rideVideoRouteSegments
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
}
