package lol.cutout.local

import lol.cutout.RideVideoRouteSample
import lol.cutout.rideVideoCursorMatchesRetainedPoint
import lol.cutout.rideVideoRouteSegments
import lol.cutout.shareRouteProjectionCoversRide
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RideRoutePrivacyTest {
    @Test
    fun shareRouteRequiresWholeRideScopeAndCanonicalEndpoints() {
        assertTrue(
            shareRouteProjectionCoversRide(
                hasPoints = true,
                sourcePointCount = 12u,
                candidatePointCount = 12u,
                canonicalStartVisible = true,
                canonicalEndVisible = true,
                firstSequence = 0u,
                canonicalStartSequence = 0u,
                lastSequence = 11u,
                canonicalEndSequence = 11u,
            ),
        )
        assertFalse(
            shareRouteProjectionCoversRide(
                hasPoints = true,
                sourcePointCount = 12u,
                candidatePointCount = 11u,
                canonicalStartVisible = true,
                canonicalEndVisible = true,
                firstSequence = 0u,
                canonicalStartSequence = 0u,
                lastSequence = 11u,
                canonicalEndSequence = 11u,
            ),
        )
        assertFalse(
            shareRouteProjectionCoversRide(
                hasPoints = true,
                sourcePointCount = 12u,
                candidatePointCount = 12u,
                canonicalStartVisible = true,
                canonicalEndVisible = true,
                firstSequence = 1u,
                canonicalStartSequence = 0u,
                lastSequence = 11u,
                canonicalEndSequence = 11u,
            ),
        )
    }

    @Test
    fun videoCursorMarkerAppearsOnlyAtAnExactRetainedCoordinate() {
        val route = rideVideoRouteSegments(
            listOf(
                RideVideoRouteSample(40.0, -105.0, false),
                RideVideoRouteSample(40.1, -105.1, true),
            ),
        )

        assertTrue(rideVideoCursorMatchesRetainedPoint(400_000_000, -1_050_000_000, route))
        assertFalse(rideVideoCursorMatchesRetainedPoint(400_010_000, -1_050_000_000, route))
    }
}
