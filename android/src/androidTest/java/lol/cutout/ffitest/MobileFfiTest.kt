package lol.cutout.ffitest

import android.os.Bundle
import android.os.Process
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.runBlocking
import lol.cutout.smoke.checkCaptureHistoryBoundary
import lol.cutout.smoke.checkControllerGeometryBoundary
import lol.cutout.smoke.checkSessionAndCameraBoundary
import lol.cutout.smoke.checkEucCaptureReplay
import lol.cutout.smoke.checkNativeGattQueue
import lol.cutout.smoke.checkProductionSessionReplay
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Test
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorChemistryDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorModeDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorPreferencesDto
import uniffi.cutout_mobile_ffi.MobileBatteryEstimatorSubsystemStatusDto
import uniffi.cutout_mobile_ffi.MobileChargingCostDto
import uniffi.cutout_mobile_ffi.MobileChargingInputDto
import uniffi.cutout_mobile_ffi.MobileChargingSpotDto
import uniffi.cutout_mobile_ffi.MobileChargingStatusDto
import uniffi.cutout_mobile_ffi.MobileHeadroomTrendDto
import uniffi.cutout_mobile_ffi.MobileMapCoordinateDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobileRideDatabaseException
import uniffi.cutout_mobile_ffi.MobileRideDisplayPreferencesDto
import uniffi.cutout_mobile_ffi.MobileRideFaceStyleDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoordinateDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteDisplayPointDto
import uniffi.cutout_mobile_ffi.MobileRideMapRoutePresenceDto
import uniffi.cutout_mobile_ffi.MobileRideMapRoutePrivacyClassDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionDto
import uniffi.cutout_mobile_ffi.MobileRideMapSegmentDisplayMetadataDto
import uniffi.cutout_mobile_ffi.MobileRidePaletteDto
import uniffi.cutout_mobile_ffi.MobileRideSegmentStartReasonDto
import uniffi.cutout_mobile_ffi.MobileRideSessionPeaksDto
import uniffi.cutout_mobile_ffi.MobileRideSpeedIntensityTierDto
import uniffi.cutout_mobile_ffi.MobileRideTelemetryTileKindDto
import uniffi.cutout_mobile_ffi.MobileSessionInputDto
import uniffi.cutout_mobile_ffi.MobileSessionInputKindDto
import uniffi.cutout_mobile_ffi.MobileSpeedColoredRouteSegmentDto
import uniffi.cutout_mobile_ffi.MobileTransportWriteLimitDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileMelkLightingCommandStatusDto
import uniffi.cutout_mobile_ffi.mobileDefaultRideDisplayPreferences
import uniffi.cutout_mobile_ffi.mobileMelkCommandStatus
import uniffi.cutout_mobile_ffi.mobileMelkMusicEffects
import uniffi.cutout_mobile_ffi.mobileMapChargingSpotsGeojson
import uniffi.cutout_mobile_ffi.mobileMapPointGeojson
import uniffi.cutout_mobile_ffi.mobileMapRouteEndpointsGeojson
import uniffi.cutout_mobile_ffi.mobileMapRouteProjectionGeojson
import uniffi.cutout_mobile_ffi.mobileMapRouteSingletonsGeojson
import uniffi.cutout_mobile_ffi.mobileMapSpeedSegmentsGeojson
import uniffi.cutout_mobile_ffi.mobileSettingFormatFixed
import uniffi.cutout_mobile_ffi.mobileSettingKphToMmPerS
import uniffi.cutout_mobile_ffi.mobileSettingParseFixed
import uniffi.cutout_mobile_ffi.mobileSettingSliderMaximum
import uniffi.cutout_mobile_ffi.mobileSettingSliderProgress
import uniffi.cutout_mobile_ffi.mobileSettingSliderValue
import uniffi.cutout_mobile_ffi.mobileSettingStepNumber
import uniffi.cutout_mobile_ffi.openRideDatabase

open class MobileFfiTest {
    @Before
    open fun reportProcess() {
        val status = Bundle()
        status.putString("cutoutPid", Process.myPid().toString())
        InstrumentationRegistry.getInstrumentation().sendStatus(2, status)
    }

    @Test
    fun sessionAndCameraBoundary() = withStorage(::checkSessionAndCameraBoundary)

    @Test
    fun persistenceReopenAndTypedFailures() = withStorage(::checkCaptureHistoryBoundary)

    @Test
    fun controllerGeometryIsolationAndReopen() = withStorage(::checkControllerGeometryBoundary)

    @Test
    fun eucCaptureReplayAndConnectionReplacement() = checkEucCaptureReplay()

    @Test
    fun nativeGattQueueAndReceipts() = checkNativeGattQueue()

    @Test
    fun productionSessionReplayAndStaleCallbacks() = checkProductionSessionReplay()

    @Test
    fun numericSettingHelpersRoundTripThroughFfi() {
        assertEquals("0.05", mobileSettingFormatFixed(5, 2U))
        assertEquals("-12.0", mobileSettingFormatFixed(-120, 1U))
        assertEquals(-120, mobileSettingParseFixed(" -12.0 ", 1U))
        assertNull(mobileSettingParseFixed("1.25", 1U))

        assertEquals(34.toUShort(), mobileSettingSliderMaximum(0, 100, 3U))
        assertEquals(5.toUShort(), mobileSettingSliderProgress(0, 100, 10U, 50))
        assertEquals(50, mobileSettingSliderValue(0, 100, 10U, 5.toUShort()))
        assertEquals(50, mobileSettingStepNumber(50, 1_000, 10U, 50U, null, true))
        assertEquals(20, mobileSettingStepNumber(0, 100, 10U, 3U, 18, true))
        assertEquals(500, mobileSettingKphToMmPerS(18, 1U))
    }

    @Test
    fun melkStatusAndMusicEffectsRoundTripThroughFfi() {
        assertEquals(MobileMelkLightingCommandStatusDto.IDLE, mobileMelkCommandStatus(0.toUByte()))
        assertEquals(MobileMelkLightingCommandStatusDto.REQUESTED, mobileMelkCommandStatus(1.toUByte()))
        assertEquals(MobileMelkLightingCommandStatusDto.CONFIRMED, mobileMelkCommandStatus(2.toUByte()))
        assertEquals(MobileMelkLightingCommandStatusDto.UNCONFIRMED, mobileMelkCommandStatus(99.toUByte()))

        val effects = mobileMelkMusicEffects()
        assertEquals(8, effects.size)
        assertTrue(effects.all { it.key.startsWith("lighting.music.effect.") })
    }

    @Test
    fun deviceSessionCockpitTrackingAndResets() {
        val emptyPeaks = MobileRideSessionPeaksDto(null, null, null, null, null, null, null, null)
        val channel = byteArrayOf(0, 0, -1, -31, 0, 0, 16, 0, -128, 0, 0, -128, 95, -101, 52, -5)
        val frame1 = veteranAeroFrame(
            centivolts = 10_876, speedDeciKmh = 360, temperatureCentiC = 4_200, pwmDecipermille = 3_000)
        val frame2 = veteranAeroFrame(
            centivolts = 10_795, speedDeciKmh = 540, temperatureCentiC = 4_750, pwmDecipermille = 8_200)

        CutoutSessionStateHandle().use { state ->
            assertEquals(emptyPeaks, state.deviceCockpitSessionPeaks())
            assertTrue(state.deviceCockpitHeadroomTrace(1_000UL, 3_000UL, 200.toUShort()).points.isEmpty())

            val token1 = checkNotNull(state.beginConnectionAttempt("NF2557-A", 0UL).token)
            state.connectionLinkEstablished(token1)
            state.observeConnectionNotification(token1, frame1)
            state.resolveDeviceSession(token1, false, 1UL)
            val linkUp = checkNotNull(
                state.ingestDeviceSession(
                    token1,
                    MobileSessionInputDto(
                        MobileSessionInputKindDto.LINK_UP,
                        MobileMonotonicMillisDto(1UL),
                        MobileTransportWriteLimitDto(20U),
                        ByteArray(0),
                        ByteArray(0),
                    ),
                ),
            )
            assertNull(linkUp.result.error)
            assertEquals(emptyPeaks, state.deviceCockpitSessionPeaks())

            val step1 = checkNotNull(
                state.ingestDeviceSession(
                    token1,
                    MobileSessionInputDto(
                        MobileSessionInputKindDto.NOTIFICATION,
                        MobileMonotonicMillisDto(1_000UL),
                        null,
                        channel,
                        frame1,
                    ),
                ),
            )
            assertNull(step1.result.error)

            val trace1 = state.deviceCockpitHeadroomTrace(1_100UL, 3_000UL, 200.toUShort())
            assertFalse(trace1.isStale)
            assertEquals(700.toUShort(), trace1.latestHeadroomPermille)
            assertEquals(MobileHeadroomTrendDto.STEADY, trace1.trend)
            assertEquals(1, trace1.points.size)
            assertFalse(trace1.points[0].connectedToPrevious)

            val peaks1 = state.deviceCockpitSessionPeaks()
            assertEquals(10_000, peaks1.maxSpeedMmPerS)
            assertEquals(700.toUShort(), peaks1.minHeadroomPermille)
            assertEquals(300.toUShort(), peaks1.peakPwmPermille)
            assertEquals(47.toUByte(), peaks1.startBatteryPercent)
            assertEquals(47.toUByte(), peaks1.latestBatteryPercent)
            assertEquals(0.toUByte(), peaks1.batteryUsedPercent)
            assertEquals(42_000, peaks1.maxTemperatureMillicelsius)

            // 2.0s dropout gap breaks line continuity and transitions trend to NEAR_LIMIT.
            val step2 = checkNotNull(
                state.ingestDeviceSession(
                    token1,
                    MobileSessionInputDto(
                        MobileSessionInputKindDto.NOTIFICATION,
                        MobileMonotonicMillisDto(3_000UL),
                        null,
                        channel,
                        frame2,
                    ),
                ),
            )
            assertNull(step2.result.error)

            val trace2 = state.deviceCockpitHeadroomTrace(3_100UL, 3_000UL, 200.toUShort())
            assertFalse(trace2.isStale)
            assertEquals(180.toUShort(), trace2.latestHeadroomPermille)
            assertEquals(MobileHeadroomTrendDto.NEAR_LIMIT, trace2.trend)
            assertEquals(2, trace2.points.size)
            assertFalse(trace2.points[1].connectedToPrevious)

            val staleTrace = state.deviceCockpitHeadroomTrace(7_000UL, 3_000UL, 200.toUShort())
            assertTrue(staleTrace.isStale)
            assertNull(staleTrace.latestHeadroomPermille)
            assertEquals(MobileHeadroomTrendDto.UNAVAILABLE, staleTrace.trend)

            val peaks2 = state.deviceCockpitSessionPeaks()
            assertEquals(15_000, peaks2.maxSpeedMmPerS)
            assertEquals(180.toUShort(), peaks2.minHeadroomPermille)
            assertEquals(820.toUShort(), peaks2.peakPwmPermille)
            assertEquals(47.toUByte(), peaks2.startBatteryPercent)
            assertEquals(44.toUByte(), peaks2.latestBatteryPercent)
            assertEquals(3.toUByte(), peaks2.batteryUsedPercent)
            assertEquals(47_500, peaks2.maxTemperatureMillicelsius)

            state.resetDeviceCockpit()
            assertEquals(emptyPeaks, state.deviceCockpitSessionPeaks())
            assertTrue(state.deviceCockpitHeadroomTrace(3_100UL, 3_000UL, 200.toUShort()).points.isEmpty())

            // Active attempt continues tracking after explicit reset; replacement attempt resets it.
            state.ingestDeviceSession(
                token1,
                MobileSessionInputDto(
                    MobileSessionInputKindDto.NOTIFICATION,
                    MobileMonotonicMillisDto(4_000UL),
                    null,
                    channel,
                    frame1,
                ),
            )
            assertEquals(10_000, state.deviceCockpitSessionPeaks().maxSpeedMmPerS)

            val token2 = checkNotNull(state.beginConnectionAttempt("NF2557-B", 4_100UL).token)
            assertEquals(emptyPeaks, state.deviceCockpitSessionPeaks())
            assertTrue(state.deviceCockpitHeadroomTrace(4_100UL, 3_000UL, 200.toUShort()).points.isEmpty())
            assertNull(
                state.ingestDeviceSession(
                    token1,
                    MobileSessionInputDto(
                        MobileSessionInputKindDto.NOTIFICATION,
                        MobileMonotonicMillisDto(4_150UL),
                        null,
                        channel,
                        frame2,
                    ),
                ),
            )
            assertEquals(emptyPeaks, state.deviceCockpitSessionPeaks())

            state.connectionLinkEstablished(token2)
            state.observeConnectionNotification(token2, frame1)
            state.resolveDeviceSession(token2, false, 4_151UL)
            state.ingestDeviceSession(
                token2,
                MobileSessionInputDto(
                    MobileSessionInputKindDto.LINK_UP,
                    MobileMonotonicMillisDto(4_151UL),
                    MobileTransportWriteLimitDto(20U),
                    ByteArray(0),
                    ByteArray(0),
                ),
            )
            state.ingestDeviceSession(
                token2,
                MobileSessionInputDto(
                    MobileSessionInputKindDto.NOTIFICATION,
                    MobileMonotonicMillisDto(4_200UL),
                    null,
                    channel,
                    frame1,
                ),
            )
            assertEquals(700.toUShort(), state.deviceCockpitHeadroomTrace(4_250UL, 3_000UL, 200.toUShort()).latestHeadroomPermille)

            state.disconnectConnectionAttempt()
            assertEquals(emptyPeaks, state.deviceCockpitSessionPeaks())
            assertTrue(state.deviceCockpitHeadroomTrace(4_250UL, 3_000UL, 200.toUShort()).points.isEmpty())
        }
    }

    @Test
    fun mapGeojsonBuildersHandleEmptyInvalidGapsMetadataSpotsAndSpeedTiers() {
        val emptyCollection = "{\"type\":\"FeatureCollection\",\"features\":[]}"

        // Point GeoJSON validates coordinates.
        assertEquals(emptyCollection, mobileMapPointGeojson(91.0, 0.0))
        assertEquals(emptyCollection, mobileMapPointGeojson(Double.NaN, -105.0))
        assertEquals(emptyCollection, mobileMapPointGeojson(40.0, 181.0))
        assertEquals(emptyCollection, mobileMapPointGeojson(40.0, Double.POSITIVE_INFINITY))
        val validPoint = JSONObject(mobileMapPointGeojson(40.0, -105.0))
        assertEquals(1, validPoint.getJSONArray("features").length())
        val pointCoords = validPoint.getJSONArray("features").getJSONObject(0)
            .getJSONObject("geometry").getJSONArray("coordinates")
        assertEquals(-105.0, pointCoords.getDouble(0), 0.0)
        assertEquals(40.0, pointCoords.getDouble(1), 0.0)

        fun displayPoint(
            seq: ULong,
            segmentId: ULong,
            lat: Double,
            lon: Double,
            connected: Boolean,
        ) = MobileRideMapRouteDisplayPointDto(
            sequence = seq,
            segmentId = segmentId,
            latitudeDegrees = lat,
            longitudeDegrees = lon,
            privacyClass = MobileRideMapRoutePrivacyClassDto.PRECISE,
            speedIntensity = MobileRideSpeedIntensityTierDto.UNKNOWN,
            connectedToPrevious = connected,
        )

        val emptyProjection = MobileRideMapRouteProjectionDto(
            points = emptyList(),
            segments = emptyList(),
            sourceRevision = 0UL,
            sourcePointCount = 0UL,
            sourceSegmentCount = 0UL,
            candidatePointCount = 0UL,
            candidateSegmentCount = 0UL,
            displayedSegmentCount = 0UL,
            backgroundGapCount = 0UL,
            canonicalStartSequence = null,
            canonicalEndSequence = null,
            canonicalStartVisible = false,
            canonicalEndVisible = false,
            cameraRegion = null,
            canonicalCameraRegion = null,
            routePresence = MobileRideMapRoutePresenceDto.EMPTY_RIDE,
            speedColoredSegments = emptyList(),
        )
        assertEquals(emptyCollection, mobileMapRouteProjectionGeojson(emptyProjection, false))
        assertEquals(emptyCollection, mobileMapRouteSingletonsGeojson(emptyProjection, false))
        assertEquals(emptyCollection, mobileMapRouteEndpointsGeojson(emptyList()))
        assertEquals(emptyCollection, mobileMapSpeedSegmentsGeojson(emptyList()))

        val routeProjection = MobileRideMapRouteProjectionDto(
            points = listOf(
                displayPoint(0UL, 7UL, 40.0, -105.0, false),
                displayPoint(1UL, 7UL, 41.0, -104.0, true),
                // Disconnected singleton within segment 7.
                displayPoint(2UL, 7UL, 42.0, -103.0, false),
                // Background-gap singleton in segment 8.
                displayPoint(3UL, 8UL, 43.0, -102.0, false),
                // Background-gap connected line in segment 9.
                displayPoint(4UL, 9UL, 44.0, -101.0, false),
                displayPoint(5UL, 9UL, 45.0, -100.0, true),
                // Closed loop in segment 10 (identical start/end emits 1 endpoint).
                displayPoint(6UL, 10UL, 46.0, -99.0, false),
                displayPoint(7UL, 10UL, 46.5, -98.5, true),
                displayPoint(8UL, 10UL, 46.0, -99.0, true),
            ),
            segments = listOf(
                MobileRideMapSegmentDisplayMetadataDto(
                    segmentId = 7UL,
                    startReason = MobileRideSegmentStartReasonDto.RESUME,
                    visiblePointCount = 3UL,
                    canonicalPointCount = 3UL,
                    firstVisibleSequence = 0UL,
                    lastVisibleSequence = 2UL,
                ),
                MobileRideMapSegmentDisplayMetadataDto(
                    segmentId = 8UL,
                    startReason = MobileRideSegmentStartReasonDto.BACKGROUND_GAP,
                    visiblePointCount = 1UL,
                    canonicalPointCount = 1UL,
                    firstVisibleSequence = 3UL,
                    lastVisibleSequence = 3UL,
                ),
                MobileRideMapSegmentDisplayMetadataDto(
                    segmentId = 9UL,
                    startReason = MobileRideSegmentStartReasonDto.BACKGROUND_GAP,
                    visiblePointCount = 2UL,
                    canonicalPointCount = 2UL,
                    firstVisibleSequence = 4UL,
                    lastVisibleSequence = 5UL,
                ),
                MobileRideMapSegmentDisplayMetadataDto(
                    segmentId = 10UL,
                    startReason = MobileRideSegmentStartReasonDto.STATIONARY,
                    visiblePointCount = 3UL,
                    canonicalPointCount = 3UL,
                    firstVisibleSequence = 6UL,
                    lastVisibleSequence = 8UL,
                ),
            ),
            sourceRevision = 1UL,
            sourcePointCount = 9UL,
            sourceSegmentCount = 4UL,
            candidatePointCount = 9UL,
            candidateSegmentCount = 4UL,
            displayedSegmentCount = 4UL,
            backgroundGapCount = 2UL,
            canonicalStartSequence = 0UL,
            canonicalEndSequence = 8UL,
            canonicalStartVisible = true,
            canonicalEndVisible = true,
            cameraRegion = null,
            canonicalCameraRegion = null,
            routePresence = MobileRideMapRoutePresenceDto.VISIBLE,
            speedColoredSegments = emptyList(),
        )

        val primaryLines = JSONObject(mobileMapRouteProjectionGeojson(routeProjection, false)).getJSONArray("features")
        assertEquals(2, primaryLines.length())
        assertEquals(2, primaryLines.getJSONObject(0).getJSONObject("geometry").getJSONArray("coordinates").length())
        assertEquals(3, primaryLines.getJSONObject(1).getJSONObject("geometry").getJSONArray("coordinates").length())

        val gapLines = JSONObject(mobileMapRouteProjectionGeojson(routeProjection, true)).getJSONArray("features")
        assertEquals(1, gapLines.length())
        assertEquals(2, gapLines.getJSONObject(0).getJSONObject("geometry").getJSONArray("coordinates").length())

        val primarySingletons = JSONObject(mobileMapRouteSingletonsGeojson(routeProjection, false)).getJSONArray("features")
        assertEquals(1, primarySingletons.length())
        val primaryProps = primarySingletons.getJSONObject(0).getJSONObject("properties")
        assertEquals("7", primaryProps.getString("segmentId"))
        assertEquals("RESUME", primaryProps.getString("startReason"))

        val gapSingletons = JSONObject(mobileMapRouteSingletonsGeojson(routeProjection, true)).getJSONArray("features")
        assertEquals(1, gapSingletons.length())
        val gapProps = gapSingletons.getJSONObject(0).getJSONObject("properties")
        assertEquals("8", gapProps.getString("segmentId"))
        assertEquals("BACKGROUND_GAP", gapProps.getString("startReason"))

        // Segment 7 (2 distinct endpoints), segment 8 (singleton -> omitted), segment 9 (2), segment 10 (loop -> 1).
        val endpoints = JSONObject(mobileMapRouteEndpointsGeojson(routeProjection.points)).getJSONArray("features")
        assertEquals(5, endpoints.length())

        // Speed segments cover all tiers and omit invalid/short runs.
        val speedSegments = listOf(
            MobileSpeedColoredRouteSegmentDto(
                tier = MobileRideSpeedIntensityTierDto.CRUISE,
                isBackgroundGap = false,
                points = listOf(
                    MobileRideMapCoordinateDto(40.0, -105.0),
                    MobileRideMapCoordinateDto(40.1, -104.9),
                ),
            ),
            MobileSpeedColoredRouteSegmentDto(
                tier = MobileRideSpeedIntensityTierDto.FAST,
                isBackgroundGap = false,
                points = listOf(
                    MobileRideMapCoordinateDto(40.1, -104.9),
                    MobileRideMapCoordinateDto(Double.NaN, -104.8),
                    MobileRideMapCoordinateDto(40.2, -104.7),
                ),
            ),
            MobileSpeedColoredRouteSegmentDto(
                tier = MobileRideSpeedIntensityTierDto.SEND,
                isBackgroundGap = true,
                points = listOf(
                    MobileRideMapCoordinateDto(40.2, -104.7),
                    MobileRideMapCoordinateDto(40.3, -104.6),
                ),
            ),
            MobileSpeedColoredRouteSegmentDto(
                tier = MobileRideSpeedIntensityTierDto.UNKNOWN,
                isBackgroundGap = false,
                points = listOf(
                    MobileRideMapCoordinateDto(40.3, -104.6),
                    MobileRideMapCoordinateDto(40.4, -104.5),
                ),
            ),
        )
        val speedFeatures = JSONObject(mobileMapSpeedSegmentsGeojson(speedSegments)).getJSONArray("features")
        assertEquals(3, speedFeatures.length())

        // Charging spots omit missing inputs and invalid coordinates and mark selected spot.
        fun spot(id: String, lat: Double?, lon: Double?) = MobileChargingSpotDto(
            id = id,
            input = if (lat != null && lon != null) {
                MobileChargingInputDto(
                    coordinate = MobileMapCoordinateDto(lat, lon),
                    accessNote = "",
                    cost = MobileChargingCostDto.FREE,
                    name = null,
                    venue = null,
                    hours = null,
                    terms = null,
                    price = null,
                    supplies = emptyList(),
                )
            } else {
                null
            },
            owned = false,
            status = MobileChargingStatusDto.PUBLISHED,
            localRevision = 0UL,
            remoteId = null,
            remoteRevision = 0UL,
            changeSequence = 0UL,
            verifiedAtMs = null,
            vote = null,
            voteRevision = 0UL,
            votesUp = 0UL,
            votesDown = 0UL,
            pendingOperations = 0U,
            pendingVote = false,
        )

        val spots = listOf(
            spot("spot-a", 40.0, -105.0),
            spot("spot-b", 40.5, -104.5),
            spot("spot-missing-input", null, null),
            spot("spot-invalid", 91.0, -105.0),
        )
        val selectedFeatures = JSONObject(mobileMapChargingSpotsGeojson(spots, "spot-b")).getJSONArray("features")
        assertEquals(2, selectedFeatures.length())
        assertEquals("spot-a", selectedFeatures.getJSONObject(0).getJSONObject("properties").getString("spotId"))
        assertFalse(selectedFeatures.getJSONObject(0).getJSONObject("properties").getBoolean("selected"))
        assertEquals("spot-b", selectedFeatures.getJSONObject(1).getJSONObject("properties").getString("spotId"))
        assertTrue(selectedFeatures.getJSONObject(1).getJSONObject("properties").getBoolean("selected"))

        val unselectedFeatures = JSONObject(mobileMapChargingSpotsGeojson(spots, null)).getJSONArray("features")
        assertEquals(2, unselectedFeatures.length())
        assertFalse(unselectedFeatures.getJSONObject(0).getJSONObject("properties").getBoolean("selected"))
        assertFalse(unselectedFeatures.getJSONObject(1).getJSONObject("properties").getBoolean("selected"))
        assertEquals(emptyCollection, mobileMapChargingSpotsGeojson(listOf(spot("bad", 91.0, 0.0)), null))
    }

    @Test
    fun rideDisplayPreferencesBoundsAndTargetScoping() = withStorage { storage ->
        openRideDatabase(File(storage, "ride.sqlite").path).use { database ->
            try {
                val baseDefaults = mobileDefaultRideDisplayPreferences(MobileVehicleKindDto.ELECTRIC_UNICYCLE)

                for (invalidTarget in listOf("", "   \n\t ", "a".repeat(513))) {
                    try {
                        database.rideDisplayPreferences(invalidTarget, MobileVehicleKindDto.ELECTRIC_UNICYCLE)
                        fail("Expected StorageFailure for invalid read target")
                    } catch (_: MobileRideDatabaseException.StorageFailure) {
                    }
                    try {
                        database.saveRideDisplayPreferences(invalidTarget, baseDefaults)
                        fail("Expected StorageFailure for invalid write target")
                    } catch (_: MobileRideDatabaseException.StorageFailure) {
                    }
                }

                val clampCases = listOf(
                    0 to 50,
                    49 to 50,
                    50 to 50,
                    250 to 250,
                    500 to 500,
                    501 to 500,
                    999 to 500,
                )
                for ((inputAlarm, expectedAlarm) in clampCases) {
                    val deviceId = "clamp-$inputAlarm"
                    val saved = database.saveRideDisplayPreferences(
                        deviceId,
                        baseDefaults.copy(alarmHeadroomPermille = inputAlarm.toUShort()),
                    )
                    assertEquals(expectedAlarm.toUShort(), saved.alarmHeadroomPermille)
                    assertEquals(
                        expectedAlarm.toUShort(),
                        database.rideDisplayPreferences(deviceId, MobileVehicleKindDto.ELECTRIC_UNICYCLE).alarmHeadroomPermille,
                    )
                }

                val maxTarget = "b".repeat(512)
                val savedMaxTarget = database.saveRideDisplayPreferences("  $maxTarget  ", baseDefaults)
                assertEquals(
                    savedMaxTarget,
                    database.rideDisplayPreferences(maxTarget, MobileVehicleKindDto.ELECTRIC_UNICYCLE),
                )

                val savedDefault = database.saveRideDisplayPreferences(
                    "  default  ",
                    MobileRideDisplayPreferencesDto(
                        faceStyle = MobileRideFaceStyleDto.HORIZON,
                        palette = MobileRidePaletteDto.GRAPHITE_SIGNAL,
                        tiles = listOf(MobileRideTelemetryTileKindDto.PACK_VOLTAGE, MobileRideTelemetryTileKindDto.POWER),
                        showSessionStrip = false,
                        showEstimatedRange = false,
                        useMetricUnits = true,
                        alarmHeadroomPermille = 10u,
                    ),
                )
                assertEquals(50.toUShort(), savedDefault.alarmHeadroomPermille)
                assertEquals(
                    savedDefault,
                    database.rideDisplayPreferences("default", MobileVehicleKindDto.ELECTRIC_UNICYCLE),
                )
                assertEquals(
                    savedDefault,
                    database.rideDisplayPreferences("  unseen-wheel  ", MobileVehicleKindDto.ONEWHEEL),
                )

                val savedWheel = database.saveRideDisplayPreferences(
                    "  wheel-a\t",
                    baseDefaults.copy(
                        palette = MobileRidePaletteDto.SYSTEM_ADAPTIVE,
                        showEstimatedRange = false,
                        alarmHeadroomPermille = 750u,
                    ),
                )
                assertEquals(500.toUShort(), savedWheel.alarmHeadroomPermille)
                assertEquals(
                    savedWheel,
                    database.rideDisplayPreferences("wheel-a", MobileVehicleKindDto.ELECTRIC_UNICYCLE),
                )
                assertEquals(
                    savedDefault,
                    database.rideDisplayPreferences("  default  ", MobileVehicleKindDto.ELECTRIC_UNICYCLE),
                )
                assertEquals(
                    savedDefault,
                    database.rideDisplayPreferences("wheel-b", MobileVehicleKindDto.ELECTRIC_UNICYCLE),
                )
            } finally {
                database.shutdown()
            }
        }
    }

    @Test
    fun batteryEstimatorPreferencesDefaultOffRoundTripAndIsolation() = withStorage { storage ->
        openRideDatabase(File(storage, "battery-estimator.sqlite").path).use { database ->
            try {
                val defaults = database.batteryEstimatorPreferences("vesc-a")
                assertFalse(defaults.enabled)
                assertEquals(MobileBatteryEstimatorModeDto.ESR, defaults.mode)
                assertNull(defaults.chemistryOverride)
                assertNull(defaults.esrOverrideMilliohms)
                assertTrue(defaults.ocvLearningEnabled)

                val saved = MobileBatteryEstimatorPreferencesDto(
                    enabled = true,
                    mode = MobileBatteryEstimatorModeDto.COULOMB,
                    chemistryOverride = MobileBatteryEstimatorChemistryDto.LI_PO,
                    esrOverrideMilliohms = 120U,
                    ocvLearningEnabled = true,
                    updatedAtMs = 1_700_000_000_000UL,
                )
                database.saveBatteryEstimatorPreferences("vesc-a", saved)

                assertEquals(saved, database.batteryEstimatorPreferences("vesc-a"))
                assertEquals(defaults, database.batteryEstimatorPreferences("vesc-b"))

                assertTrue(database.deleteBatteryEstimatorPreferences("vesc-a"))
                assertFalse(database.deleteBatteryEstimatorPreferences("vesc-a"))
                assertEquals(defaults, database.batteryEstimatorPreferences("vesc-a"))

                assertFalse(database.clearBatteryEstimatorState("vesc-a"))
            } finally {
                database.shutdown()
            }
        }
    }

    @Test
    fun batteryEstimatorSessionEligibilityAndRevisionedObserver() = runBlocking {
        CutoutSessionStateHandle().use { state ->
            val observer = state.createBatteryEstimatorObserver()
            try {
                val initial = checkNotNull(
                    observer.next(
                        afterGeneration = null,
                        afterSummaryRevision = null,
                        afterDetailsRevision = null,
                        nowMs = 0UL,
                    ),
                )
                assertFalse(initial.summary.eligibility.showInSettings)
                assertFalse(initial.summary.active)
                assertEquals(MobileBatteryEstimatorSubsystemStatusDto.UNSUPPORTED, initial.summary.esrStatus)
                assertEquals(MobileBatteryEstimatorSubsystemStatusDto.UNSUPPORTED, initial.summary.coulombStatus)
                assertEquals(MobileBatteryEstimatorSubsystemStatusDto.UNSUPPORTED, initial.summary.ocvStatus)

                val preferences = MobileBatteryEstimatorPreferencesDto(
                    enabled = true,
                    mode = MobileBatteryEstimatorModeDto.COULOMB,
                    chemistryOverride = MobileBatteryEstimatorChemistryDto.LI_PO,
                    esrOverrideMilliohms = 120U,
                    ocvLearningEnabled = true,
                    updatedAtMs = 1_700_000_000_000UL,
                )
                state.applyDeviceBatteryEstimatorPreferences(preferences)
                val updated = checkNotNull(
                    observer.next(
                        afterGeneration = initial.generation,
                        afterSummaryRevision = initial.summaryRevision,
                        afterDetailsRevision = initial.detailsRevision,
                        nowMs = 0UL,
                    ),
                )
                assertTrue(updated.summary.enabled)
                assertFalse(updated.summary.active)
                assertEquals(MobileBatteryEstimatorModeDto.COULOMB, updated.summary.activeMode)
                assertEquals(MobileBatteryEstimatorSubsystemStatusDto.UNSUPPORTED, updated.summary.esrStatus)
                assertEquals(initial.summaryRevision + 1UL, updated.summaryRevision)
                assertEquals(initial.detailsRevision, updated.detailsRevision)
                assertEquals(
                    preferences.copy(updatedAtMs = 0UL),
                    state.deviceBatteryEstimatorPreferences(),
                )

                state.resetDeviceBatteryEstimator()
                assertFalse(state.anchorDeviceBatteryEstimatorFullCharge())

                observer.cancel()
                assertEquals(
                    null,
                    observer.next(
                        afterGeneration = null,
                        afterSummaryRevision = null,
                        afterDetailsRevision = null,
                        nowMs = 0UL,
                    ),
                )
            } finally {
                observer.cancel()
            }
        }
    }

    private fun veteranAeroFrame(
        centivolts: Int,
        speedDeciKmh: Int,
        temperatureCentiC: Int,
        pwmDecipermille: Int,
    ): ByteArray = ByteArray(42).apply {
        this[0] = 0xdc.toByte()
        this[1] = 0x5a
        this[2] = 0x5c
        this[3] = 38
        this[4] = (centivolts ushr 8).toByte()
        this[5] = centivolts.toByte()
        this[6] = (speedDeciKmh ushr 8).toByte()
        this[7] = speedDeciKmh.toByte()
        this[18] = (temperatureCentiC ushr 8).toByte()
        this[19] = temperatureCentiC.toByte()
        this[28] = 0xa7.toByte()
        this[29] = 0xf8.toByte()
        this[34] = (pwmDecipermille ushr 8).toByte()
        this[35] = pwmDecipermille.toByte()
    }

    protected fun withStorage(test: (File) -> Unit) {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val storage = Files.createTempDirectory(context.cacheDir.toPath(), "cutout-ffi-").toFile()
        try {
            test(storage)
        } finally {
            check(storage.deleteRecursively())
        }
    }
}
