package lol.cutout.local

import lol.cutout.ffitest.RideMapPanelLayoutTest
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.cutout_mobile_ffi.MobileChargingCostDto
import uniffi.cutout_mobile_ffi.MobileChargingInputDto
import uniffi.cutout_mobile_ffi.MobileChargingSpotDto
import uniffi.cutout_mobile_ffi.MobileChargingStatusDto
import uniffi.cutout_mobile_ffi.MobileMapCoordinateDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoordinateDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteDisplayPointDto
import uniffi.cutout_mobile_ffi.MobileRideMapRoutePresenceDto
import uniffi.cutout_mobile_ffi.MobileRideMapRoutePrivacyClassDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionDto
import uniffi.cutout_mobile_ffi.MobileRideMapSegmentDisplayMetadataDto
import uniffi.cutout_mobile_ffi.MobileRideSegmentStartReasonDto
import uniffi.cutout_mobile_ffi.MobileRideSpeedIntensityTierDto
import uniffi.cutout_mobile_ffi.MobileSpeedColoredRouteSegmentDto
import uniffi.cutout_mobile_ffi.mobileMapChargingSpotsGeojson
import uniffi.cutout_mobile_ffi.mobileMapPointGeojson
import uniffi.cutout_mobile_ffi.mobileMapRouteEndpointsGeojson
import uniffi.cutout_mobile_ffi.mobileMapRouteProjectionGeojson
import uniffi.cutout_mobile_ffi.mobileMapRouteSingletonsGeojson
import uniffi.cutout_mobile_ffi.mobileMapSpeedSegmentsGeojson

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalRideMapPanelLayoutTest : RideMapPanelLayoutTest() {
    @org.junit.Test
    fun stoppedRideTimeKeepsCanonicalAvailabilityAndPartialCoverage() {
        org.junit.Assert.assertEquals(lol.cutout.RideMetricFormatting.duration(0uL), lol.cutout.formatRideMapElapsed(uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto.Complete(0uL)))
        val complete = uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto.Complete(61_000uL)
        val partial = uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto.Partial(61_000uL)
        org.junit.Assert.assertEquals(lol.cutout.RideMetricFormatting.duration(61_000uL), lol.cutout.formatRideMapElapsed(complete))
        org.junit.Assert.assertEquals("≥ ${lol.cutout.RideMetricFormatting.duration(61_000uL)}", lol.cutout.formatRideMapElapsed(partial))
        org.junit.Assert.assertEquals("—", lol.cutout.formatRideMapElapsed(uniffi.cutout_mobile_ffi.MobileRideElapsedTimeDto.Unavailable))
    }

    @org.junit.Test
    fun rustGeoJsonBuildersFilterInvalidCoordinatesAndPreserveContinuityAndSingletonProperties() {
        val projection = MobileRideMapRouteProjectionDto(
            points = listOf(
                point(0uL, 0uL, 40.0, -105.0, connected = false),
                point(1uL, 0uL, 40.001, -105.0, connected = true),
                point(2uL, 0uL, Double.NaN, -105.0, connected = true),
                point(3uL, 0uL, 40.003, -105.0, connected = true),
                point(4uL, 0uL, 40.004, -105.0, connected = true),
                point(5uL, 1uL, 40.005, -105.0, connected = false),
                point(6uL, 1uL, 40.006, -105.0, connected = true),
                point(7uL, 2uL, 40.007, -105.0, connected = false),
            ),
            cameraRegion = null,
            canonicalCameraRegion = null,
            sourceRevision = 1uL,
            sourcePointCount = 8uL,
            sourceSegmentCount = 3uL,
            candidatePointCount = 8uL,
            candidateSegmentCount = 3uL,
            displayedSegmentCount = 3uL,
            backgroundGapCount = 1uL,
            canonicalStartSequence = 0uL,
            canonicalEndSequence = 7uL,
            canonicalStartVisible = true,
            canonicalEndVisible = true,
            segments = listOf(
                segment(0uL, MobileRideSegmentStartReasonDto.INITIAL, 5uL),
                segment(1uL, MobileRideSegmentStartReasonDto.BACKGROUND_GAP, 2uL),
                segment(2uL, MobileRideSegmentStartReasonDto.RESUME, 1uL),
            ),
            routePresence = MobileRideMapRoutePresenceDto.VISIBLE,
        )

        val normal = mobileMapRouteProjectionGeojson(projection, backgroundGap = false)
        val gap = mobileMapRouteProjectionGeojson(projection, backgroundGap = true)
        val singletons = mobileMapRouteSingletonsGeojson(projection, backgroundGap = false)
        val endpoints = mobileMapRouteEndpointsGeojson(projection.points)
        check(normal.contains("[[-105,40],[-105,40.001]]")) { normal }
        check(normal.contains("[[-105,40.003],[-105,40.004]]")) { "Invalid coordinates must split connected runs: $normal" }
        check(!normal.contains("NaN")) { normal }
        check(gap.contains("[[-105,40.005],[-105,40.006]]")) { gap }
        check(singletons.contains("\"segmentId\":\"2\",\"startReason\":\"RESUME\"")) { singletons }
        check(endpoints.contains("\"type\":\"Point\"")) { endpoints }
        check(mobileMapPointGeojson(Double.NaN, -105.0) == "{\"type\":\"FeatureCollection\",\"features\":[]}")
        check(mobileMapPointGeojson(91.0, -105.0) == "{\"type\":\"FeatureCollection\",\"features\":[]}")
    }

    @org.junit.Test
    fun rustGeoJsonBuildersSerializeSpeedAndSelectedChargingSpotFeatures() {
        val speed = mobileMapSpeedSegmentsGeojson(
            listOf(
                MobileSpeedColoredRouteSegmentDto(
                    tier = MobileRideSpeedIntensityTierDto.FAST,
                    isBackgroundGap = false,
                    points = listOf(
                        MobileRideMapCoordinateDto(40.0, -105.0),
                        MobileRideMapCoordinateDto(40.001, -105.0),
                    ),
                ),
            ),
        )
        check(speed.contains("\"type\":\"LineString\"")) { speed }
        check(mobileMapSpeedSegmentsGeojson(emptyList()) == "{\"type\":\"FeatureCollection\",\"features\":[]}")

        val spots = listOf(
            chargingSpot("selected", 40.0, -105.0),
            chargingSpot("other", 41.0, -104.0),
        )
        val charging = mobileMapChargingSpotsGeojson(spots, selectedId = "selected")
        check(charging.contains("\"spotId\":\"selected\",\"selected\":true")) { charging }
        check(charging.contains("\"spotId\":\"other\",\"selected\":false")) { charging }
    }

    private fun point(sequence: ULong, segmentId: ULong, latitude: Double, longitude: Double, connected: Boolean) =
        MobileRideMapRouteDisplayPointDto(
            sequence = sequence,
            segmentId = segmentId,
            latitudeDegrees = latitude,
            longitudeDegrees = longitude,
            privacyClass = MobileRideMapRoutePrivacyClassDto.PRECISE,
            speedIntensity = MobileRideSpeedIntensityTierDto.UNKNOWN,
            connectedToPrevious = connected,
        )

    private fun segment(id: ULong, reason: MobileRideSegmentStartReasonDto, count: ULong) =
        MobileRideMapSegmentDisplayMetadataDto(id, reason, count, count, null, null)

    private fun chargingSpot(id: String, latitude: Double, longitude: Double) = MobileChargingSpotDto(
        id = id,
        input = MobileChargingInputDto(
            coordinate = MobileMapCoordinateDto(latitude, longitude),
            accessNote = "Public access",
            cost = MobileChargingCostDto.FREE,
            name = null,
            venue = null,
            hours = null,
            terms = null,
            price = null,
            supplies = emptyList(),
        ),
        owned = false,
        status = MobileChargingStatusDto.PUBLISHED,
        localRevision = 1uL,
        remoteId = null,
        remoteRevision = 1uL,
        changeSequence = 1uL,
        verifiedAtMs = null,
        vote = null,
        voteRevision = 0uL,
        votesUp = 0uL,
        votesDown = 0uL,
        pendingOperations = 0u,
        pendingVote = false,
    )
}
