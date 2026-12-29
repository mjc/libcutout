package lol.cutout.local

import uniffi.cutout_mobile_ffi.MobileShareRouteCursorIndex
import uniffi.cutout_mobile_ffi.MobileShareRoutePointDto
import uniffi.cutout_mobile_ffi.MobileShareRouteCoverageDto
import uniffi.cutout_mobile_ffi.mobileShareRouteCoversRide
import uniffi.cutout_mobile_ffi.mobileShareRouteRadiusIsSupported
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RideRoutePrivacyTest {
    @Test
    fun shareRouteRequiresWholeRideScopeAndCanonicalEndpoints() {
        assertTrue(
            mobileShareRouteCoversRide(
                MobileShareRouteCoverageDto(
                    sourcePointCount = 12u,
                    candidatePointCount = 12u,
                    canonicalStartVisible = true,
                    canonicalEndVisible = true,
                    firstSequence = 0u,
                    canonicalStartSequence = 0u,
                    lastSequence = 11u,
                    canonicalEndSequence = 11u,
                ),
            ),
        )
        assertFalse(
            mobileShareRouteCoversRide(
                MobileShareRouteCoverageDto(
                    sourcePointCount = 12u,
                    candidatePointCount = 11u,
                    canonicalStartVisible = true,
                    canonicalEndVisible = true,
                    firstSequence = 0u,
                    canonicalStartSequence = 0u,
                    lastSequence = 11u,
                    canonicalEndSequence = 11u,
                ),
            ),
        )
        assertFalse(
            mobileShareRouteCoversRide(
                MobileShareRouteCoverageDto(
                    sourcePointCount = 12u,
                    candidatePointCount = 12u,
                    canonicalStartVisible = true,
                    canonicalEndVisible = true,
                    firstSequence = 1u,
                    canonicalStartSequence = 0u,
                    lastSequence = 11u,
                    canonicalEndSequence = 11u,
                ),
            ),
        )
    }

    @Test
    fun unsupportedRouteRadiusIsRejectedByRustPolicy() {
        assertTrue(mobileShareRouteRadiusIsSupported(200u))
        assertFalse(mobileShareRouteRadiusIsSupported(201u))
    }

    @Test
    fun videoCursorMarkerAppearsOnlyAtAnExactRetainedCoordinate() {
        val retained = listOf(
            MobileShareRoutePointDto(40.00000004, -105.00000004, false),
            MobileShareRoutePointDto(40.1, -105.1, true),
        )
        MobileShareRouteCursorIndex(retained).use { index ->
            assertTrue(index.containsCursor(400_000_000, -1_050_000_000, false))
            assertFalse(index.containsCursor(400_010_000, -1_050_000_000, false))
            assertFalse(index.containsCursor(400_000_001, -1_050_000_000, false))
            assertFalse(index.containsCursor(400_000_000, -1_050_000_000, true))
        }
    }
}
