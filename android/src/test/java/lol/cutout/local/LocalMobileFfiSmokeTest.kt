package lol.cutout.local

import androidx.test.core.app.ApplicationProvider
import java.io.File
import java.nio.ByteBuffer
import lol.cutout.CutoutApplication
import lol.cutout.ffitest.MobileFfiTest
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.cutout_mobile_ffi.BatteryCurrent
import uniffi.cutout_mobile_ffi.BatteryCurrentReading
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowInputDto
import uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto
import uniffi.cutout_mobile_ffi.MobileRideDetailListeningEventInputDto
import uniffi.cutout_mobile_ffi.MobileRideDetailSampleInputDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineHandle
import uniffi.cutout_mobile_ffi.MobileRideDisplayUnitDto
import uniffi.cutout_mobile_ffi.MobileRideEfficiencyScopeDto
import uniffi.cutout_mobile_ffi.MobileRideEfficiencyStatusDto
import uniffi.cutout_mobile_ffi.MobileRideEfficiencyTrackerHandle
import uniffi.cutout_mobile_ffi.MobileRideMapCore
import uniffi.cutout_mobile_ffi.MobileRideMeasurementDto
import uniffi.cutout_mobile_ffi.MobileRideReplayClockHandle
import uniffi.cutout_mobile_ffi.MobileRideReplayRateDto
import uniffi.cutout_mobile_ffi.MobileRideSourceDto
import uniffi.cutout_mobile_ffi.MobileRideSpeedEvidenceDto
import uniffi.cutout_mobile_ffi.MobileRiderPowerSourceDto
import uniffi.cutout_mobile_ffi.MobileShareRoutePointDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.RideOperatingState
import uniffi.cutout_mobile_ffi.Voltage
import uniffi.cutout_mobile_ffi.VoltageReading
import uniffi.cutout_mobile_ffi.mobileAnalyzeRideMeasurements
import uniffi.cutout_mobile_ffi.mobileBuildRideDetailTimeline
import uniffi.cutout_mobile_ffi.mobileProjectRideDetailCursor
import uniffi.cutout_mobile_ffi.mobileRidePhotoLimits
import uniffi.cutout_mobile_ffi.mobileShareRouteRadiiM
import uniffi.cutout_mobile_ffi.mobileSharedRideRoute
import uniffi.cutout_mobile_ffi.openRideDatabase
import uniffi.cutout_mobile_ffi.rideDistanceDisplayForUnits
import uniffi.cutout_mobile_ffi.rideSpeedDisplayForUnits

/**
 * Unified host JVM/Robolectric FFI smoke suite.
 *
 * Inherits all 6 shared smoke checks and 7 pure Rust-FFI contract tests from [MobileFfiTest],
 * and adds the 6 host-only FFI checks formerly run by standalone `kotlinc`.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class LocalMobileFfiSmokeTest : MobileFfiTest() {
    @Before
    override fun reportProcess() {
        // Release any shared database left open by an earlier Robolectric test in this JVM
        // so isolated temp-directory database tests never collide on AlreadyOpenForDifferentPath.
        val appDb = ApplicationProvider.getApplicationContext<CutoutApplication>()
            .getDatabasePath("ride.sqlite")
        if (appDb.exists()) {
            openRideDatabase(appDb.absolutePath).use { it.shutdown() }
        }
    }

    @Test
    fun routePrivacyTrimsEndpointsAndBuildsGeoJson() {
        val route = listOf(0.0, 0.01, 0.02, 0.03).map { MobileShareRoutePointDto(0.0, it, true) }
        val result = mobileSharedRideRoute(route, mobileShareRouteRadiiM().first(), emptyList())
        check(result.points.map { it.longitudeDegrees } == listOf(0.01, 0.02))
        check(result.points.map { it.connectedToPrevious } == listOf(false, true))
        check(checkNotNull(result.geoJson).contains("MultiLineString"))
        check(mobileSharedRideRoute(route.take(2), 200u, emptyList()).geoJson == null)
    }

    @Test
    fun rideMeasurementsAnalysisAndDatabaseFallback() = withStorage { storage ->
        val path = File(storage, "measurements.sqlite").path
        val samples = (0..4).map { index ->
            MobileRideMeasurementDto(
                elapsedMs = index.toULong() * 250uL, segmentId = 1u, packId = null,
                voltage = null, batteryCurrent = null, operatingState = RideOperatingState.RIDING,
                chargerConnected = null, phaseCurrentMa = -3000, pwmPermille = 550u,
                wheelSpeedMmPerS = if (index == 2) 18_000 else 4_000,
                gpsSpeedMmPerS = if (index == 2) 0 else 4_000,
            )
        }
        val report = mobileAnalyzeRideMeasurements(samples)
        check(report.energy == null && report.qualifiedIntervals == 0uL)
        check(report.rawSpeedEvidence == MobileRideSpeedEvidenceDto.WHEEL_SPIN)
        check(report.rawSpeedMmPerS?.atMs == 500uL && report.corroboratedSpeedMmPerS?.value == 4000u)
        check(report.sustainedDuty?.averagePwmPermille == 550.toUShort())

        val measuredZero = mobileAnalyzeRideMeasurements(
            listOf(0uL, 1_000uL).map { elapsed ->
                MobileRideMeasurementDto(
                    elapsedMs = elapsed,
                    segmentId = 0u,
                    packId = 1u,
                    voltage = VoltageReading(
                        Voltage(50_000),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    batteryCurrent = BatteryCurrentReading(
                        BatteryCurrent.Zero,
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    operatingState = RideOperatingState.STANDING,
                    chargerConnected = false,
                    phaseCurrentMa = 0,
                    pwmPermille = 0u,
                    wheelSpeedMmPerS = 0,
                    gpsSpeedMmPerS = 0,
                )
            },
        )
        check(
            measuredZero.qualifiedIntervals == 1uL &&
                measuredZero.energy?.usedUwh == 0uL &&
                measuredZero.energy?.regeneratedUwh == 0uL &&
                measuredZero.energy?.rechargedUwh == 0uL &&
                measuredZero.energy?.netChangeUwh == 0L &&
                measuredZero.instantaneousPwmPermille?.value == 0u &&
                measuredZero.rawSpeedMmPerS?.value == 0u,
        )

        openRideDatabase(path).use { database ->
            try {
                MobileRideMapCore.withDatabase(database).use { core ->
                    core.restore(0uL)
                    core.startGpsOnly(1_000uL)
                    core.stop(2_000uL)
                    val saved = core.save()
                    val selection = database.createHistorySelection()
                    val token = selection.beginSelectionByIdString(saved.rideId)
                    val bundle = checkNotNull(selection.loadSelectedDetail(token, 64u, 8u))
                    val emptyReport = database.projectRideMeasurements(bundle.ride.id)
                    check(
                        emptyReport.qualifiedIntervals == 0uL &&
                            emptyReport.energy == null &&
                            emptyReport.rawSpeedMmPerS == null,
                    )
                    check(bundle.measurements == emptyReport)
                }
            } finally {
                database.shutdown()
            }
        }
    }

    @Test
    fun ridePhotoAttachmentReopenAndRemoval() = withStorage { storage ->
        val path = File(storage, "photos.sqlite").path
        val limits = mobileRidePhotoLimits()
        check(limits.count == 6u && limits.bytesPerPhoto == 1_048_576u)
        // Exercise the byte boundary. Native image tests cover actual encoding.
        val jpeg = byteArrayOf(-1, -40, -1, -39)
        val (ride, photo) = openRideDatabase(path).use { database ->
            try {
                val id = database.createRide(MobileRideSourceDto.LIVE, 1_000uL)
                id to database.addRidePhoto(id, ByteBuffer.allocateDirect(jpeg.size).apply { put(jpeg); flip() })
            } finally {
                database.shutdown()
            }
        }
        openRideDatabase(path).use { database ->
            try {
                val copy = database.ridePhotos(ride).single()
                check(copy.id == photo && copy.jpeg.contentEquals(jpeg))
                check(database.removeRidePhoto(ride, photo))
                check(database.ridePhotos(ride).isEmpty())
            } finally {
                database.shutdown()
            }
        }
    }

    @Test
    fun independentVehicleRangeSettingsAfterReopen() = withStorage { storage ->
        val path = File(storage, "range.sqlite").path
        val kind = MobileVehicleKindDto.ELECTRIC_UNICYCLE
        openRideDatabase(path).use { database ->
            try {
                val defaults = database.rideDisplayPreferences("wheel-a", kind)
                check(defaults.showEstimatedRange)
                check(!defaults.useMetricUnits)
                val hidden = defaults.copy(showEstimatedRange = false)
                check(database.saveRideDisplayPreferences("wheel-a", hidden) == hidden)
                val visible = defaults.copy(showSessionStrip = false, useMetricUnits = true)
                check(database.saveRideDisplayPreferences("wheel-b", visible) == visible)
            } finally {
                database.shutdown()
            }
        }
        openRideDatabase(path).use { database ->
            try {
                val first = database.rideDisplayPreferences("wheel-a", kind)
                val second = database.rideDisplayPreferences("wheel-b", kind)
                check(!first.showEstimatedRange && first.showSessionStrip)
                check(second.showEstimatedRange && !second.showSessionStrip)
                check(!first.useMetricUnits && second.useMetricUnits)
                val imperial = rideSpeedDisplayForUnits(10_000L, first.useMetricUnits)
                check(imperial.text == "22.4" && imperial.unit == MobileRideDisplayUnitDto.MILES_PER_HOUR)
                val metric = rideSpeedDisplayForUnits(10_000L, second.useMetricUnits)
                check(metric.text == "36.0" && metric.unit == MobileRideDisplayUnitDto.KILOMETRES_PER_HOUR)
                val trip = rideDistanceDisplayForUnits(1_609_344L, second.useMetricUnits)
                check(trip.text == "1.6" && trip.unit == MobileRideDisplayUnitDto.KILOMETRES)
                check(database.rideDisplayPreferences("wheel-a", kind) == first)
            } finally {
                database.shutdown()
            }
        }
    }

    @Test
    fun rollingEfficiencyCapacityPauseAndRecovery() {
        MobileRideEfficiencyTrackerHandle().use { tracker ->
            fun sample(second: Int, power: Long, capacity: UInt?) {
                val at = second.toULong() * 1_000uL
                val current = if (power < 0) BatteryCurrent.CurrentIn((-power / 100).toUInt())
                else BatteryCurrent.CurrentOut((power / 100).toUInt())
                tracker.observeHorizon(
                    input = MobileHorizonPowerFlowInputDto(
                        powerMilliwatts = power,
                        powerSource = MobileRiderPowerSourceDto.REPORTED,
                        powerDomain = MobilePowerMeasurementDomainDto.BATTERY_PACK,
                        powerObservedAtMs = at,
                        batteryCurrent = current,
                        batteryCurrentObservedAtMs = at,
                        voltageObservedAtMs = at,
                        operatingState = RideOperatingState.RIDING,
                        speedMmPerS = 10_000u,
                        speedObservedAtMs = at,
                        nowMs = at,
                    ),
                    scope = MobileRideEfficiencyScopeDto(
                        attempt = null, vehicleKind = MobileVehicleKindDto.ELECTRIC_UNICYCLE,
                        packRevision = 1uL,
                    ),
                    chargeMode = null, batteryPercent = 50u,
                    packCapacityWh = capacity, batteryObservedAtMs = at,
                )
            }

            for (second in 0..30) sample(second, 720_000, null)
            val unknownPack = tracker.projection(30_000uL, false)
            check(unknownPack.status == MobileRideEfficiencyStatusDto.READY)
            check(unknownPack.whPerKmTenths == 200u && unknownPack.whPerMileTenths == 322u)
            check(unknownPack.estimatedRangeMeters == null)

            sample(31, 720_000, 900u)
            check(tracker.projection(31_000uL, false).estimatedRangeMeters == 22_500u)
            tracker.pause()
            check(tracker.projection(32_000uL, false).status == MobileRideEfficiencyStatusDto.UNAVAILABLE)
            for (second in 33..64) sample(second, -720_000, 900u)
            val balanced = tracker.projection(64_000uL, false)
            check(balanced.whPerKmTenths == 0u && balanced.estimatedRangeMeters == null)
            sample(65, -720_000, 900u)
            val recovery = tracker.projection(65_000uL, false)
            check(recovery.status == MobileRideEfficiencyStatusDto.RECOVERING)
            check(recovery.estimatedRangeMeters == null)
            tracker.reset()
            sample(0, 720_000, 900u)
            check(tracker.projection(0uL, false).status == MobileRideEfficiencyStatusDto.LEARNING)
        }
    }

    @Test
    fun rideReplayTimingGapCursorAndListeningMarker() {
        fun point(t: ULong, segment: UInt) =
            MobileRideDetailSampleInputDto(t, 400_000_000, -105_000_000, 4_000, null, null, segment)
        val timeline = mobileBuildRideDetailTimeline(
            listOf(point(0uL, 0u), point(1_000uL, 0u), point(8_000uL, 1u)),
        )
        val events = listOf(MobileRideDetailListeningEventInputDto(1_500uL, "Saved title", "Artist"))
        MobileRideDetailTimelineHandle(timeline, events).use { projection ->
            MobileRideReplayClockHandle(timeline.totalDurationMs).use { clock ->
                check(!clock.tick(0uL).playing)
                clock.play(100uL)
                check(clock.setRate(MobileRideReplayRateDto.DOUBLE, 600uL).elapsedMs == 500uL)
                val paused = clock.pause(1_600uL)
                check(!paused.playing && paused.elapsedMs == 2_500uL)
                check(clock.tick(10_000uL) == paused)
                val gap = projection.cursorAt(paused.elapsedMs)
                check(gap.inGap && gap.speedMmPerS == null && gap.activeListeningEventIndex == 0u)
                check(gap == mobileProjectRideDetailCursor(timeline, events, 2_500uL))
                check(projection.videoFrameCount() == 120u)
                check(projection.videoFrameTimeUs(15u) == 1_000_000uL)
                check(projection.videoFrameTimeUs(120u) == null)
                val silent = checkNotNull(projection.videoFrame(3_500_000uL, -1_000L))
                check(silent.inGap && silent.speedMmPerS == null && silent.activeListeningEventIndex == null)
                check(projection.videoFrame(8_000_001uL, 0L) == null)
                val earlier = projection.cursorAt(clock.seek(1_000uL, 10_000uL).elapsedMs)
                check(!earlier.inGap && earlier.activeListeningEventIndex == null && earlier.speedMmPerS == 4_000)
                clock.play(10_000uL)
                val end = clock.tick(14_000uL)
                check(!end.playing && end.elapsedMs == timeline.totalDurationMs)
            }
        }
    }
}
