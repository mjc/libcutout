package lol.cutout.local

import android.app.Activity
import android.content.Context
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.SystemClock
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.TextView
import lol.cutout.CutoutApplication
import lol.cutout.CutoutUi
import lol.cutout.DemoModeController
import lol.cutout.HorizonPowerFlowView
import lol.cutout.HorizonTokens
import lol.cutout.HorizonBackdropDrawable
import lol.cutout.MainActivity
import lol.cutout.PersonalRecordChipsView
import lol.cutout.R
import lol.cutout.RideCockpitPalette
import lol.cutout.RideDashboardView
import lol.cutout.RideDetailAggregatesView
import lol.cutout.RideDetailMeasurementsView
import lol.cutout.RideDetailTimelineView
import lol.cutout.RideHistoryController
import lol.cutout.RideHistoryPanel
import lol.cutout.RideMapLayerMode
import lol.cutout.RideMapLayerSwitcherView
import lol.cutout.RideMapRuntime
import lol.cutout.RideMapSurface
import lol.cutout.RouteThumbnailView
import lol.cutout.SpeedColoredRouteSegment
import lol.cutout.WeeklyRideChartView
import lol.cutout.buildSpeedColoredRouteSegments
import lol.cutout.routeSegmentsForStyle
import lol.cutout.buildThumbnailInputPointsFromTimeline
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.geometry.LatLng
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowSystemClock
import uniffi.cutout_mobile_ffi.BatteryCurrent
import uniffi.cutout_mobile_ffi.BatteryCurrentReading
import uniffi.cutout_mobile_ffi.MobileChargingSpotDto
import uniffi.cutout_mobile_ffi.MobileDemoVehicleProfileDto
import uniffi.cutout_mobile_ffi.MobileGarageVehicleDto
import uniffi.cutout_mobile_ffi.MobileGeoBoundsDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowFreshnessDto
import uniffi.cutout_mobile_ffi.MobileHorizonPowerFlowStateDto
import uniffi.cutout_mobile_ffi.MobilePowerMeasurementDomainDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeDto
import uniffi.cutout_mobile_ffi.MobileHorizonFootpadRidgeModeDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoordinateDto
import uniffi.cutout_mobile_ffi.MobileSettingIdDto
import uniffi.cutout_mobile_ffi.MobileSettingStatusDto
import uniffi.cutout_mobile_ffi.MobileSettingValueDto
import uniffi.cutout_mobile_ffi.MobileSpeedColoredRouteSegmentDto
import uniffi.cutout_mobile_ffi.mobileRideMapLimits
import uniffi.cutout_mobile_ffi.MobilePhoneLocationFreshnessDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationReadbackDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationSnapshotDto
import uniffi.cutout_mobile_ffi.MobileRideDetailAggregateSampleDto
import uniffi.cutout_mobile_ffi.MobileRideDetailListeningEventInputDto
import uniffi.cutout_mobile_ffi.MobileRideDetailPointDto
import uniffi.cutout_mobile_ffi.MobileRideDetailTimelineDto
import uniffi.cutout_mobile_ffi.MobileRideEventDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryFilterDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryRecordCandidateDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryRollupInputDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryWeeklyBucketDto
import uniffi.cutout_mobile_ffi.MobileRideLifecycleStateDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreOutcomeDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSnapshotDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteDisplayPointDto
import uniffi.cutout_mobile_ffi.MobileRideMapRoutePresenceDto
import uniffi.cutout_mobile_ffi.MobileRideMapRoutePrivacyClassDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionDto
import uniffi.cutout_mobile_ffi.MobileRideMeasurementDto
import uniffi.cutout_mobile_ffi.RideOperatingState
import uniffi.cutout_mobile_ffi.Voltage
import uniffi.cutout_mobile_ffi.VoltageReading
import uniffi.cutout_mobile_ffi.mobileAnalyzeRideMeasurements
import uniffi.cutout_mobile_ffi.MobileRideMapSegmentDisplayMetadataDto
import uniffi.cutout_mobile_ffi.MobileRideSegmentStartReasonDto
import uniffi.cutout_mobile_ffi.MobileRidePaletteDto
import uniffi.cutout_mobile_ffi.MobileRideRecordDto
import uniffi.cutout_mobile_ffi.MobileRideSpeedIntensityTierDto
import uniffi.cutout_mobile_ffi.MobileRouteThumbnailInputPointDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.Speed
import uniffi.cutout_mobile_ffi.SpeedReading
import uniffi.cutout_mobile_ffi.mobileComputeWeeklyRideSeries
import java.text.SimpleDateFormat
import java.time.Duration
import java.util.Date
import java.util.Locale
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalPhase2AnalyticsAndDemoTest {

    @Test
    fun plainAndDashedRoutesBreakAtDropoutsInsideOneSegment() {
        for (gap in listOf(false, true)) {
            val reason = if (gap) MobileRideSegmentStartReasonDto.BACKGROUND_GAP else MobileRideSegmentStartReasonDto.INITIAL
            val runs = routeSegmentsForStyle(listOf(1, 2, 3, 4), { 1uL }, mapOf(1uL to reason), gap) { it == 2 || it == 4 }
            assertEquals(listOf(listOf(1, 2), listOf(3, 4)), runs)
        }
    }

    @Test
    fun weeklyChartTapFilteringMonthHeadersAndTruthfulPrChips() {
        val activityController = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = activityController.get()
        val runtime = RideMapRuntime(activity)
        var wallClockMs = System.currentTimeMillis()
        val controller = RideHistoryController(runtime) { wallClockMs }
        val mapSurface = RecordingRideMapSurface(activity)
        val panel = RideHistoryPanel(activity, controller, runtime, mapSurface) {}
        activity.setContentView(panel)

        try {
            assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
            cleanupRide(runtime)

            // Record two real rides in the current week so SQLite history, weekly chart, month header,
            // and PR chips are exercised end-to-end against Rust.
            val rideStartWallMs = wallClockMs - 3_600_000L
            recordShortRide(runtime, rideStartWallMs, latDelta = 0.0008)
            ShadowSystemClock.advanceBy(Duration.ofSeconds(2))
            recordShortRide(runtime, rideStartWallMs + 120_000L, latDelta = 0.0004)

            val loaded = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading) loaded.countDown()
            }
            controller.setIncludeShortRides(true)
            assertTrue(awaitWithMainLooper(loaded, 10, TimeUnit.SECONDS))
            layoutAtPhoneSize(activity, panel)

            val weeklyChart = tagged<WeeklyRideChartView>(panel, "ride_history_weekly_chart")
            assertEquals(8, weeklyChart.currentBuckets().size)
            val currentWeekBucket = weeklyChart.currentBuckets()[7]
            assertTrue("Expected at least 2 rides in week 7", currentWeekBucket.rideCount >= 2u)
            assertNull(weeklyChart.selectedBucket())

            // Draw chart in both Dark and Daylight modes to ensure non-empty rendering.
            for (dark in listOf(false, true)) {
                val chartForMode = WeeklyRideChartView(configuredContext(activity, dark))
                chartForMode.setSeries(weeklyChart.currentBuckets(), selectedIndex = 7u)
                layoutAtPhoneSize(activity, chartForMode, heightDp = 160)
                val bitmap = drawToBitmap(chartForMode)
                try {
                    val bg = HorizonTokens.CARD
                    assertTrue(countNonBackgroundPixels(bitmap, bg) > 100)
                } finally {
                    bitmap.recycle()
                }
            }

            // Month header displays MMMM yyyy + ride count + total distance without truncation.
            val monthKey = SimpleDateFormat("yyyy-MM", Locale.US).format(Date(rideStartWallMs))
            val expectedMonthTitle = SimpleDateFormat("MMMM yyyy", Locale.getDefault()).format(Date(rideStartWallMs))
            val monthHeader = tagged<View>(panel, "ride_history_month_header_$monthKey")
            val headerTexts = children(monthHeader).filterIsInstance<TextView>().map { it.text.toString() }.toList()
            assertTrue("Expected month title '$expectedMonthTitle' in $headerTexts", headerTexts.contains(expectedMonthTitle))
            assertTrue(
                "Expected month header summary with ride count & distance in $headerTexts",
                headerTexts.any { it.contains("ride") && it.contains("mi") },
            )

            // Stored GPS points supply speed even before any detail has been opened.
            val prRow = tagged<PersonalRecordChipsView>(panel, "ride_history_pr_chips")
            assertEquals(View.VISIBLE, prRow.visibility)
            assertNotNull(findTag(prRow, "ride_history_pr_longest"))
            assertNotNull(findTag(prRow, "ride_history_pr_fastest"))
            assertNull(findTag(prRow, "ride_history_pr_most_climb"))

            // Standalone PR chip test with full candidate metrics and tap selection.
            var selectedFromPr: String? = null
            val fullPrView = PersonalRecordChipsView(activity).apply {
                onSelectRideId = { selectedFromPr = it }
            }
            fullPrView.updateFromCandidates(
                listOf(
                    MobileRideHistoryRecordCandidateDto("r-long", MobileVehicleKindDto.ELECTRIC_UNICYCLE, 18_000_000uL, 12_000, 120_000uL),
                    MobileRideHistoryRecordCandidateDto("r-fast", MobileVehicleKindDto.ELECTRIC_UNICYCLE, 9_000_000uL, 21_500, 80_000uL),
                    MobileRideHistoryRecordCandidateDto("r-climb", MobileVehicleKindDto.ELECTRIC_UNICYCLE, 7_000_000uL, 11_000, 450_000uL),
                ),
            )
            assertNotNull(findTag(fullPrView, "ride_history_pr_longest"))
            assertNotNull(findTag(fullPrView, "ride_history_pr_fastest"))
            assertNotNull(findTag(fullPrView, "ride_history_pr_most_climb"))
            assertTrue(tagged<Button>(fullPrView, "ride_history_pr_fastest").performClick())
            assertEquals("r-fast", selectedFromPr)

            // Tap week 0 (empty older week) via MotionEvent -> filters visible history list via SQLite to 0 rides.
            val totalBeforeFilter = controller.state.rides.size
            assertTrue(totalBeforeFilter >= 2)
            val canvasView = tagged<View>(weeklyChart, "ride_history_weekly_canvas")
            val bar0 = checkNotNull(weeklyChart.barBounds(0))
            val week0Filtered = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading && controller.state.selectedWeek?.weekIndex == 0.toUByte()) {
                    week0Filtered.countDown()
                }
            }
            dispatchTap(canvasView, bar0.centerX(), bar0.centerY())
            assertTrue(awaitWithMainLooper(week0Filtered, 10, TimeUnit.SECONDS))
            assertEquals(0, controller.state.rides.size)
            assertEquals(0.toUByte(), controller.state.selectedWeek?.weekIndex)
            val clearWeekBtn = tagged<Button>(weeklyChart, "ride_history_weekly_clear")
            assertEquals(View.VISIBLE, clearWeekBtn.visibility)

            // Tap week 0 again -> clears week filter and restores rides from SQLite.
            val week0Cleared = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading && controller.state.selectedWeek == null) {
                    week0Cleared.countDown()
                }
            }
            dispatchTap(canvasView, bar0.centerX(), bar0.centerY())
            assertTrue(awaitWithMainLooper(week0Cleared, 10, TimeUnit.SECONDS))
            assertNull(controller.state.selectedWeek)
            assertEquals(totalBeforeFilter, controller.state.rides.size)
            assertEquals(View.GONE, clearWeekBtn.visibility)

            // AccessibilityNodeProvider exposes all 8 virtual weekly bars and supports ACTION_CLICK.
            val provider = weeklyChart.accessibilityNodeProviderForTest()
            val hostNode = checkNotNull(provider.createAccessibilityNodeInfo(android.view.accessibility.AccessibilityNodeProvider.HOST_VIEW_ID))
            assertEquals(8, hostNode.childCount)
            val week8Node = checkNotNull(provider.createAccessibilityNodeInfo(7))
            assertTrue(week8Node.contentDescription.toString().isNotBlank())
            assertTrue(week8Node.isClickable)
            assertFalse(week8Node.isSelected)
            val week0Bounds = android.graphics.Rect()
            checkNotNull(provider.createAccessibilityNodeInfo(0)).getBoundsInScreen(week0Bounds)
            assertTrue(
                "Empty weekly bar virtual target should span full column",
                week0Bounds.height() >= CutoutUi(activity).dp(48),
            )
            assertTrue(provider.performAction(7, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null))
            assertTrue(checkNotNull(provider.findFocus(AccessibilityNodeInfo.FOCUS_ACCESSIBILITY)).isAccessibilityFocused)
            val week7Selected = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading && controller.state.selectedWeek?.weekIndex == 7.toUByte()) {
                    week7Selected.countDown()
                }
            }
            assertTrue(provider.performAction(7, AccessibilityNodeInfo.ACTION_CLICK, null))
            assertTrue(awaitWithMainLooper(week7Selected, 10, TimeUnit.SECONDS))
            assertEquals(7.toUByte(), controller.state.selectedWeek?.weekIndex)
            val week8SelectedNode = checkNotNull(provider.createAccessibilityNodeInfo(7))
            assertTrue(week8SelectedNode.isSelected)
            val week7Cleared = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading && controller.state.selectedWeek == null) {
                    week7Cleared.countDown()
                }
            }
            assertTrue(provider.performAction(7, AccessibilityNodeInfo.ACTION_CLICK, null))
            assertTrue(awaitWithMainLooper(week7Cleared, 10, TimeUnit.SECONDS))
            assertNull(controller.state.selectedWeek)

            val singularDesc = weeklyChart.accessibilityDescriptionForBar(
                0,
                MobileRideHistoryWeeklyBucketDto(0u, 0uL, 0uL, 1u, 1_609_344uL, 1_000uL),
            )
            val pluralDesc = weeklyChart.accessibilityDescriptionForBar(
                0,
                MobileRideHistoryWeeklyBucketDto(0u, 0uL, 0uL, 3u, 4_828_032uL, 3_000uL),
            )
            assertTrue("Expected singular '1 ride' in '$singularDesc'", singularDesc.contains("1 ride"))
            assertFalse("Unexpected plural '1 rides' in '$singularDesc'", singularDesc.contains("1 rides"))
            assertTrue("Expected plural '3 rides' in '$pluralDesc'", pluralDesc.contains("3 rides"))

            // Tap week 7 -> filters to current week via SQLite, then Clear button clears it.
            val bar7 = checkNotNull(weeklyChart.barBounds(7))
            val week7Tapped = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading && controller.state.selectedWeek?.weekIndex == 7.toUByte()) {
                    week7Tapped.countDown()
                }
            }
            dispatchTap(canvasView, bar7.centerX(), bar7.centerY())
            assertTrue(awaitWithMainLooper(week7Tapped, 10, TimeUnit.SECONDS))
            assertEquals(7.toUByte(), controller.state.selectedWeek?.weekIndex)
            val pageLimit = mobileRideMapLimits().historyPageLimit.toInt()
            val expectedVisible = minOf(currentWeekBucket.rideCount.toInt(), pageLimit)
            assertEquals(expectedVisible, controller.state.rides.size)
            assertEquals(currentWeekBucket.rideCount.toInt() > pageLimit, controller.state.nextCursor != null)
            val week7ButtonCleared = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading && controller.state.selectedWeek == null) {
                    week7ButtonCleared.countDown()
                }
            }
            assertTrue(clearWeekBtn.performClick())
            assertTrue(awaitWithMainLooper(week7ButtonCleared, 10, TimeUnit.SECONDS))
            assertNull(controller.state.selectedWeek)
            assertEquals(totalBeforeFilter, controller.state.rides.size)

            // Also verify 8-week bucketing matches Rust across an 8-week span.
            val nowMs = 1_800_000_000_000uL
            val dayMs = 86_400_000uL
            val series = mobileComputeWeeklyRideSeries(
                nowMs,
                listOf(
                    MobileRideHistoryRollupInputDto(nowMs - 50uL * dayMs, 4_000_000uL, 600_000uL, null),
                    MobileRideHistoryRollupInputDto(nowMs - 1uL * dayMs, 8_000_000uL, 900_000uL, null),
                ),
            )
            assertEquals(8, series.size)
            assertEquals(1u, series[0].rideCount)
            assertEquals(1u, series[7].rideCount)
        } finally {
            cleanupRide(runtime)
            panel.dispose()
            runtime.close()
            activityController.pause().stop().destroy()
            shadowOf(activity.mainLooper).idle()
        }
    }

    @Test
    fun routeThumbnailAggregatesGridAndMapLayerSwitcherRenderTruthfully() {
        val activityController = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = activityController.get()
        val runtime = RideMapRuntime(activity)
        val controller = RideHistoryController(runtime)
        val mapSurface = RecordingRideMapSurface(activity)
        val panel = RideHistoryPanel(activity, controller, runtime, mapSurface) {}

        try {
            // 1. RouteThumbnailView: speed tiers + gap break across segmentId 0 -> 1.
            val thumb = RouteThumbnailView(activity)
            thumb.setPoints(
                listOf(
                    MobileRouteThumbnailInputPointDto(400_000_000, -1_050_000_000, 4_000, 0u),
                    MobileRouteThumbnailInputPointDto(400_010_000, -1_049_990_000, 10_000, 0u),
                    MobileRouteThumbnailInputPointDto(400_020_000, -1_049_980_000, 18_000, 0u),
                    MobileRouteThumbnailInputPointDto(400_050_000, -1_049_950_000, null, 1u),
                    MobileRouteThumbnailInputPointDto(400_060_000, -1_049_940_000, 5_000, 1u),
                ),
                maxPoints = 32u,
            )
            val projected = thumb.projectedPoints()
            assertEquals(5, projected.size)
            assertFalse(projected[0].connectedToPrevious)
            assertTrue(projected[1].connectedToPrevious)
            assertEquals(MobileRideSpeedIntensityTierDto.CRUISE, projected[0].intensity)
            assertEquals(MobileRideSpeedIntensityTierDto.FAST, projected[1].intensity)
            assertEquals(MobileRideSpeedIntensityTierDto.SEND, projected[2].intensity)
            assertFalse("Segment change must break thumbnail continuity", projected[3].connectedToPrevious)
            assertEquals(MobileRideSpeedIntensityTierDto.UNKNOWN, projected[3].intensity)
            assertNotEquals(
                thumb.tierColor(MobileRideSpeedIntensityTierDto.CRUISE),
                thumb.tierColor(MobileRideSpeedIntensityTierDto.SEND),
            )
            layoutAtPhoneSize(activity, thumb, widthDp = 56, heightDp = 44)
            val thumbBitmap = drawToBitmap(thumb)
            try {
                val bg = HorizonTokens.CANVAS
                assertTrue(countNonBackgroundPixels(thumbBitmap, bg) > 20)
            } finally {
                thumbBitmap.recycle()
            }

            // 2. RideDetailAggregatesView: full telemetry + truthful '—' when absent.
            val aggView = RideDetailAggregatesView(activity)
            aggView.setSamples(
                listOf(
                    MobileRideDetailAggregateSampleDto(0uL, 4_000, 810u, 100_000L, 35_000, 94u, -1_800, 280u, 0u),
                    MobileRideDetailAggregateSampleDto(2_000uL, 10_000, 840u, 102_500L, 42_000, 91u, 2_400, 460u, 0u),
                    MobileRideDetailAggregateSampleDto(4_000uL, 16_000, 850u, 101_000L, 40_000, 89u, 1_100, 390u, 0u),
                ),
            )
            val agg = checkNotNull(aggView.currentAggregates())
            assertEquals(1_000, agg.cruiseSharePermille.toInt() + agg.fastSharePermille.toInt() + agg.sendSharePermille.toInt() + agg.unknownSharePermille.toInt())
            assertTrue(tagged<TextView>(aggView, "ride_detail_agg_max_speed").text.toString().contains("mph"))
            assertTrue(tagged<TextView>(aggView, "ride_detail_agg_peak_pwm").text.toString().contains("85%"))
            assertTrue(tagged<TextView>(aggView, "ride_detail_agg_peak_pwm").text.toString().contains("held"))
            assertTrue(tagged<TextView>(aggView, "ride_detail_agg_climb_descent").text.toString().contains("ft"))
            assertEquals("42 °C", tagged<TextView>(aggView, "ride_detail_agg_max_temp").text.toString())
            assertTrue(tagged<TextView>(aggView, "ride_detail_agg_battery").text.toString().contains("94% → 89%"))
            assertTrue(tagged<TextView>(aggView, "ride_detail_agg_max_pitch").text.toString().contains("2.4°"))
            assertTrue(tagged<TextView>(aggView, "ride_detail_agg_max_g").text.toString().contains("0.46 g"))

            val unavailable = activity.getString(R.string.unavailable)
            aggView.setSamples(
                listOf(
                    MobileRideDetailAggregateSampleDto(0uL, 6_000, null, null, null, null, null, null, 0u),
                ),
            )
            assertEquals(unavailable, tagged<TextView>(aggView, "ride_detail_agg_peak_pwm").text.toString())
            assertEquals(unavailable, tagged<TextView>(aggView, "ride_detail_agg_climb_descent").text.toString())
            assertEquals(unavailable, tagged<TextView>(aggView, "ride_detail_agg_max_temp").text.toString())
            assertEquals(unavailable, tagged<TextView>(aggView, "ride_detail_agg_battery").text.toString())
            assertEquals(unavailable, tagged<TextView>(aggView, "ride_detail_agg_max_pitch").text.toString())
            assertEquals(unavailable, tagged<TextView>(aggView, "ride_detail_agg_max_g").text.toString())

            // 2b. RideDetailMeasurementsView: separated energy, recharge stops, sustained duty,
            // wheel-spin distinction in mph & km/h, measured zero vs unavailable '—'.
            fun meas(
                elapsedMs: ULong,
                current: BatteryCurrent?,
                plugged: Boolean = false,
                packId: UInt = 1u,
                phaseMa: Int? = null,
                pwm: UShort? = null,
                wheelSpeed: Int? = null,
                gpsSpeed: Int? = null,
            ) = MobileRideMeasurementDto(
                elapsedMs = elapsedMs,
                segmentId = 0u,
                packId = packId,
                voltage = VoltageReading(
                    Voltage(50_000),
                    MobileValueSourceDto.REPORTED,
                    MobileValueQualityDto.KNOWN,
                    MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                batteryCurrent = current?.let {
                    BatteryCurrentReading(
                        it,
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    )
                },
                operatingState = if (plugged) RideOperatingState.PARKED else RideOperatingState.RIDING,
                chargerConnected = plugged,
                phaseCurrentMa = phaseMa,
                pwmPermille = pwm,
                wheelSpeedMmPerS = wheelSpeed,
                gpsSpeedMmPerS = gpsSpeed,
            )
            val discharge = BatteryCurrent.CurrentOut(72_000u)
            val incoming = BatteryCurrent.CurrentIn(36_000u)
            val measuredReport = mobileAnalyzeRideMeasurements(
                listOf(
                    meas(0uL, discharge, phaseMa = -45_300, pwm = 550u, wheelSpeed = 4_000, gpsSpeed = 4_000),
                    meas(250uL, discharge, phaseMa = -20_000, pwm = 550u, wheelSpeed = 4_000, gpsSpeed = 4_000),
                    meas(500uL, discharge, phaseMa = -20_000, pwm = 550u, wheelSpeed = 4_000, gpsSpeed = 4_000),
                    meas(750uL, discharge, phaseMa = -20_000, pwm = 780u, wheelSpeed = 18_000, gpsSpeed = 0),
                    meas(1_000uL, discharge, phaseMa = -20_000, pwm = 550u, wheelSpeed = 4_000, gpsSpeed = 4_000),
                    meas(2_000uL, incoming, plugged = true),
                    meas(3_000uL, incoming, plugged = true),
                    meas(4_000uL, null),
                    meas(5_000uL, incoming),
                    meas(6_000uL, incoming),
                    meas(7_000uL, incoming, plugged = true),
                    meas(8_000uL, incoming, plugged = true),
                    meas(9_000uL, incoming, plugged = true, packId = 2u),
                ),
            )
            val measView = RideDetailMeasurementsView(activity)
            measView.setMeasurements(measuredReport, useMetric = false)
            assertEquals("1.0 Wh", tagged<TextView>(measView, "ride_detail_meas_used").text.toString())
            assertEquals("0.5 Wh", tagged<TextView>(measView, "ride_detail_meas_regenerated").text.toString())
            assertEquals("1.0 Wh", tagged<TextView>(measView, "ride_detail_meas_recharged").text.toString())
            assertEquals("+0.5 Wh", tagged<TextView>(measView, "ride_detail_meas_net_change").text.toString())
            assertEquals(View.VISIBLE, findTag(measView, "ride_detail_meas_stops_card")!!.visibility)
            assertNotNull(findTag(measView, "ride_detail_meas_stop_2"))
            assertEquals("45.3 A", tagged<TextView>(measView, "ride_detail_meas_phase_peak").text.toString())
            assertEquals("78%", tagged<TextView>(measView, "ride_detail_meas_pwm_peak").text.toString())
            assertEquals("8.9 mph", tagged<TextView>(measView, "ride_detail_meas_verified_speed").text.toString())
            assertEquals("40.3 mph", tagged<TextView>(measView, "ride_detail_meas_raw_speed").text.toString())
            assertTrue(tagged<TextView>(measView, "ride_detail_meas_raw_speed_detail").text.toString().contains("Wheel spin"))
            measView.setMeasurements(measuredReport, useMetric = true)
            assertEquals("14.4 km/h", tagged<TextView>(measView, "ride_detail_meas_verified_speed").text.toString())

            val zeroReport = mobileAnalyzeRideMeasurements(
                listOf(
                    meas(0uL, BatteryCurrent.Zero, phaseMa = 0, pwm = 0u, wheelSpeed = 0, gpsSpeed = 0),
                    meas(1_000uL, BatteryCurrent.Zero, phaseMa = 0, pwm = 0u, wheelSpeed = 0, gpsSpeed = 0),
                ),
            )
            measView.setMeasurements(zeroReport, useMetric = false)
            assertEquals("0.0 Wh", tagged<TextView>(measView, "ride_detail_meas_used").text.toString())
            assertEquals("0.0 Wh", tagged<TextView>(measView, "ride_detail_meas_net_change").text.toString())

            measView.setMeasurements(null)
            assertEquals(unavailable, tagged<TextView>(measView, "ride_detail_meas_used").text.toString())
            assertEquals(unavailable, tagged<TextView>(measView, "ride_detail_meas_phase_peak").text.toString())
            assertEquals(View.GONE, findTag(measView, "ride_detail_meas_stops_card")!!.visibility)

            // 3. Full RideHistoryPanel detail: speed-colored route trace, legend, aggregates, & layer switcher.
            assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
            cleanupRide(runtime)
            val savedRideId = recordShortRide(runtime, System.currentTimeMillis() - 60_000L, latDelta = 0.0006)
            val listLatch = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading) listLatch.countDown()
            }
            controller.setIncludeShortRides(true)
            assertTrue(awaitWithMainLooper(listLatch, 10, TimeUnit.SECONDS))
            val normalizedSavedId = savedRideId.replace("-", "").lowercase()
            val ride = controller.state.rides.first {
                it.id.bytes.joinToString("") { byte -> "%02x".format(byte) } == normalizedSavedId
            }

            val detailLatch = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (controller.state.selected != null && !controller.state.loading) detailLatch.countDown()
            }
            controller.select(ride)
            assertTrue(awaitWithMainLooper(detailLatch, 10, TimeUnit.SECONDS))
            layoutAtPhoneSize(activity, panel)

            assertNotNull(findTag(panel, "ride_detail_speed_legend"))
            assertNotNull(findTag(panel, "ride_detail_aggregates"))
            assertNotNull(findTag(panel, "ride_detail_measurements"))
            assertTrue(
                "Expected speed-colored route segments on RideMapSurface",
                mapSurface.lastSpeedSegments.isNotEmpty(),
            )

            // Hidden detail layer switcher was removed; controller layer state stays driven cleanly without resetting the cursor.
            val initialTimeline = children(panel).filterIsInstance<RideDetailTimelineView>().first()
            initialTimeline.seekToElapsedMs(2_000uL)
            assertEquals(2_000uL, initialTimeline.currentCursor()?.cursorElapsedMs)

            assertNull(findTag(panel, "ride_detail_map_layer_switcher"))
            assertEquals(RideMapLayerMode.STANDARD, mapSurface.currentLayerMode())
            assertEquals(RideMapLayerMode.STANDARD, controller.state.mapLayerMode)
            controller.setMapLayerMode(RideMapLayerMode.SATELLITE)
            assertEquals(RideMapLayerMode.SATELLITE, mapSurface.currentLayerMode())
            assertEquals(RideMapLayerMode.SATELLITE, controller.state.mapLayerMode)
            val afterSatelliteTimeline = children(panel).filterIsInstance<RideDetailTimelineView>().first()
            assertEquals(2_000uL, afterSatelliteTimeline.currentCursor()?.cursorElapsedMs)

            controller.setMapLayerMode(RideMapLayerMode.HYBRID)
            assertEquals(RideMapLayerMode.HYBRID, mapSurface.currentLayerMode())
            val afterHybridTimeline = children(panel).filterIsInstance<RideDetailTimelineView>().first()
            assertEquals(2_000uL, afterHybridTimeline.currentCursor()?.cursorElapsedMs)

            // Navigating back restores Standard layer mode on both the map surface and controller state.
            assertTrue(panel.handleBack())
            assertEquals(RideMapLayerMode.STANDARD, mapSurface.currentLayerMode())
            assertEquals(RideMapLayerMode.STANDARD, controller.state.mapLayerMode)

            // Changing search/date/vehicle filters clears any active week selection.
            controller.toggleWeekFilter(controller.state.weeklyBuckets.lastOrNull())
            assertNotNull(controller.state.selectedWeek)
            controller.setSearch("week-clear")
            assertNull(controller.state.selectedWeek)
            controller.setSearch("")
            shadowOf(activity.mainLooper).idle()

            // A ride that was never opened still participates in the GPS speed record.
            recordShortRide(runtime, System.currentTimeMillis() - 30_000L, latDelta = 0.0009)
            val secondRefreshLatch = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading) secondRefreshLatch.countDown()
            }
            controller.refresh()
            assertTrue(awaitWithMainLooper(secondRefreshLatch, 10, TimeUnit.SECONDS))
            layoutAtPhoneSize(activity, panel)
            assertTrue(controller.state.rides.size >= 2)
            assertNotNull(findTag(panel, "ride_history_pr_longest"))
            assertNotNull(findTag(panel, "ride_history_pr_fastest"))
            assertNull("Partial aggregate coverage must not claim Most climb PR", findTag(panel, "ride_history_pr_most_climb"))
        } finally {
            cleanupRide(runtime)
            panel.dispose()
            runtime.close()
            activityController.pause().stop().destroy()
            shadowOf(activity.mainLooper).idle()
        }
    }

    @Test
    fun demoModeDrivesAllSixProfilesRealPanelsAndStrictSqliteIsolation() {
        val controller = Robolectric.buildActivity(MainActivity::class.java).setup()
        val activity = controller.get()
        controller.visible()
        val app = activity.application as CutoutApplication
        app.bluetooth.observe(null)
        app.bluetooth.stopScan()

        try {
            assertTrue(await<Boolean> { done -> app.rides.withCore({ it.isReady() }, done) })
            val garageBefore = await<List<MobileGarageVehicleDto>> { done ->
                app.rides.withDatabase({ it.listGarageVehicles() }, done)
            }
            val ridesBefore = await<List<MobileRideRecordDto>> { done ->
                app.rides.withDatabase({ db ->
                    db.listRidesFiltered(
                        null,
                        MobileRideHistoryFilterDto(null, null, null, includeShortRides = true),
                        100u,
                    ).rides
                }, done)
            }

            val root = activity.window.decorView
            layoutAtPhoneSize(activity, root)
            val ui = CutoutUi(activity)
            val demoCtrl = activity.demoControllerForTest()

            fun navItemWithDescription(descRes: Int): View = children(root).first {
                it.isClickable && it.contentDescription?.toString() == activity.getString(descRes)
            }

            fun profileButtonTag(profile: MobileDemoVehicleProfileDto): String = when (profile) {
                MobileDemoVehicleProfileDto.ELECTRIC_UNICYCLE -> "demo_profile_euc"
                MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD -> "demo_profile_vesc"
                MobileDemoVehicleProfileDto.ELECTRIC_SKATEBOARD -> "demo_profile_eskate"
                MobileDemoVehicleProfileDto.ELECTRIC_SCOOTER -> "demo_profile_scooter"
                MobileDemoVehicleProfileDto.ELECTRIC_BIKE -> "demo_profile_ebike"
                MobileDemoVehicleProfileDto.ELECTRIC_MOTORCYCLE -> "demo_profile_emoto"
            }

            assertEquals(6, MobileDemoVehicleProfileDto.entries.size)
            fun openDemoChooser() {
                val entry = tagged<View>(root, "picker_demo_nav")
                assertTrue(entry.isShown)
                assertEquals(View.GONE, tagged<View>(root, "picker_demo_section").visibility)
                assertTrue(entry.performClick())
                assertTrue(tagged<View>(root, "picker_demo_section").isShown)
            }
            fun selectProfile(tag: String) {
                assertTrue(tagged<View>(root, tag).performClick())
                // This scenario advances the Rust demo with stepTo/stepBy.
                // A recurring ticker otherwise races those steps during looper drains.
                demoCtrl.pauseTicker()
            }
            openDemoChooser()
            MobileDemoVehicleProfileDto.entries.forEach { profile ->
                assertNotNull(findTag(root, profileButtonTag(profile)))
            }

            // 1. EUC Demo profile: Horizon cockpit, Tune + pack readings with unverified topology,
            // in-memory settings write, dropout, exit.
            selectProfile("demo_profile_euc")
            shadowOf(activity.mainLooper).idle()
            layoutAtPhoneSize(activity, root)

            assertNotNull(findTag(root, "demo_mode_banner"))
            assertNotNull(findTag(root, "ride.cockpit.tile_deck"))
            assertNotNull(findTag(root, "ride.cockpit.session_strip"))

            val rideNav = navItemWithDescription(R.string.ride)
            val tuneNav = navItemWithDescription(R.string.configuration)
            assertEquals(View.VISIBLE, rideNav.visibility)
            assertEquals(View.VISIBLE, tuneNav.visibility)

            val dropoutBtn = tagged<TextView>(root, "demo_trigger_dropout")
            val exitBtn = tagged<TextView>(root, "demo_exit_button")
            assertTrue("Expected a compact dropout control", dropoutBtn.height >= ui.dp(32))
            assertTrue("Expected a compact exit control", exitBtn.height >= ui.dp(32))
            val parkedToggle = tagged<TextView>(root, "demo_mode_parked_toggle")
            assertEquals(activity.getString(R.string.demo_riding), parkedToggle.text.toString())
            assertTrue(parkedToggle.performClick())
            shadowOf(activity.mainLooper).idle()
            assertEquals(activity.getString(R.string.demo_parked), parkedToggle.text.toString())

            // Open Tune -> Battery pack while EUC demo is active. The fake currently reports 45
            // groups with no verified series count, so Pack must preserve readings and avoid
            // inventing cell positions.
            assertTrue(tuneNav.performClick())
            shadowOf(activity.mainLooper).idle()
            layoutAtPhoneSize(activity, root)
            val openPack = tagged<View>(root, "settings.open-pack")
            assertTrue(openPack.isShown)
            assertTrue(openPack.performClick())
            shadowOf(activity.mainLooper).idle()
            layoutAtPhoneSize(activity, root)
            assertTrue(children(root).any { it is TextView && it.text == activity.getString(R.string.pack_unknown_topology) })
            assertNotNull(tagged<View>(root, "pack.return-to-ride"))
            assertNull(findTag(root, "pack.explore-cell-map"))
            assertTrue(tagged<View>(root, "nested.back").performClick())
            shadowOf(activity.mainLooper).idle()

            // Stationary setting write completes in-memory against CutoutSessionStateHandle.
            demoCtrl.setParked(true)
            val eucToken = requireNotNull(demoCtrl.currentState()?.presentation?.session?.connection?.token)
            demoCtrl.submitSetting(
                eucToken,
                MobileSettingIdDto.PEDAL_HARDNESS,
                MobileSettingValueDto.Number(88),
            )
            requireNotNull(demoCtrl.sessionState()).use { eucSession ->
                val updatedHardness = eucSession.settings().settings.first { it.id == MobileSettingIdDto.PEDAL_HARDNESS }
                assertEquals(MobileSettingValueDto.Number(88), updatedHardness.current)
                assertEquals(MobileSettingStatusDto.CONFIRMED, updatedHardness.status)
            }
            demoCtrl.setParked(false)

            // Return to Ride, advance to t = 24_000 ms (high-load surge -> Reduce acceleration warning).
            assertTrue(rideNav.performClick())
            shadowOf(activity.mainLooper).idle()
            demoCtrl.stepTo(24_000uL)
            layoutAtPhoneSize(activity, root)
            val warningBanner = tagged<View>(root, "ride.cockpit.warning")
            assertEquals(View.VISIBLE, warningBanner.visibility)
            assertTrue(warningBanner.contentDescription.toString().contains("Reduce acceleration"))

            // The hero replaces live speed and the prior warning during a dropout.
            assertTrue(dropoutBtn.performClick())
            layoutAtPhoneSize(activity, root)
            val loss = tagged<TextView>(root, "ride.hero.speed.state")
            assertTrue(loss.isShown)
            assertEquals("Signal lost", loss.text.toString())
            assertEquals(View.GONE, warningBanner.visibility)
            assertNull(warningBanner.contentDescription)
            assertEquals(activity.getString(R.string.unavailable), tagged<TextView>(root, "ride.hero.speed").text.toString())

            // Advance past dropout end -> resumes with explicit trace discontinuity.
            demoCtrl.stepBy(3_000uL)
            layoutAtPhoneSize(activity, root)
            assertFalse(tagged<TextView>(root, "ride.hero.speed.state").text.toString() == "Signal lost")
            assertTrue(tagged<TextView>(root, "ride.hero.speed").text.toString() != activity.getString(R.string.unavailable))

            assertTrue(exitBtn.performClick())
            shadowOf(activity.mainLooper).idle()
            assertFalse(demoCtrl.isActive)
            openDemoChooser()

            // 2. VESC Refloat Demo profile: headroom + Tune + VESC debug + exit.
            selectProfile("demo_profile_vesc")
            shadowOf(activity.mainLooper).idle()
            layoutAtPhoneSize(activity, root)
            assertNotNull(findTag(root, "demo_mode_banner"))
            assertEquals(View.VISIBLE, tuneNav.visibility)
            assertTrue(tuneNav.performClick())
            shadowOf(activity.mainLooper).idle()
            layoutAtPhoneSize(activity, root)
            val openDebug = tagged<View>(root, "settings.open-vesc-debug")
            assertTrue(openDebug.isShown)
            assertTrue(openDebug.performClick())
            shadowOf(activity.mainLooper).idle()
            layoutAtPhoneSize(activity, root)
            assertTrue(tagged<TextView>(root, "vesc.debug.row.protocol").isShown)
            assertEquals("VESC", tagged<TextView>(root, "vesc.debug.row.protocol").text.toString())
            assertTrue(rideNav.performClick())
            shadowOf(activity.mainLooper).idle()
            assertTrue(tagged<TextView>(root, "demo_exit_button").performClick())
            shadowOf(activity.mainLooper).idle()
            openDemoChooser()

            // 3. E-Skate Demo profile: Standard VESC (no headroom), inline Drivetrain + Vehicle type in Tune, dropout + exit.
            selectProfile("demo_profile_eskate")
            shadowOf(activity.mainLooper).idle()
            layoutAtPhoneSize(activity, root)
            assertNotNull(findTag(root, "demo_mode_banner"))
            assertNotNull(findTag(root, "ride.cockpit.tile_deck"))

            assertTrue(tuneNav.performClick())
            shadowOf(activity.mainLooper).idle()
            layoutAtPhoneSize(activity, root)
            assertTrue(tagged<View>(root, "settings.choose-vehicle-kind").isShown)
            assertTrue(tagged<View>(root, "vesc.drivetrain.editor").isShown)
            assertEquals("90", tagged<EditText>(root, "vesc.drivetrain.wheel-diameter").text.toString())
            tagged<EditText>(root, "vesc.drivetrain.wheel-diameter").setText("105")
            assertTrue(tagged<View>(root, "vesc.drivetrain.review").performClick())
            assertTrue(tagged<View>(root, "vesc.drivetrain.save").performClick())
            assertEquals("105", demoCtrl.currentState()?.drivetrainDraft?.wheelDiameterMm)

            assertTrue(rideNav.performClick())
            shadowOf(activity.mainLooper).idle()
            assertTrue(tagged<TextView>(root, "demo_trigger_dropout").performClick())
            assertEquals(activity.getString(R.string.unavailable), tagged<TextView>(root, "ride.hero.speed").text.toString())
            assertTrue(tagged<TextView>(root, "demo_exit_button").performClick())
            shadowOf(activity.mainLooper).idle()
            assertFalse(demoCtrl.isActive)

            // 4. Scooter, E-Bike, and E-Moto Demo profiles connect and render their real Tune panels cleanly.
            for (tagName in listOf("demo_profile_scooter", "demo_profile_ebike", "demo_profile_emoto")) {
                openDemoChooser()
                selectProfile(tagName)
                shadowOf(activity.mainLooper).idle()
                layoutAtPhoneSize(activity, root)
                assertNotNull(findTag(root, "demo_mode_banner"))
                assertEquals(View.VISIBLE, tuneNav.visibility)
                assertTrue(tuneNav.performClick())
                shadowOf(activity.mainLooper).idle()
                layoutAtPhoneSize(activity, root)
                if (tagName == "demo_profile_ebike") {
                    assertTrue(tagged<View>(root, "settings.empty-controller-card").isShown)
                    assertTrue(tagged<View>(root, "settings.open-alarms").isShown)
                    assertTrue(tagged<View>(root, "settings.open-ride-display").isShown)
                } else {
                    assertTrue(tagged<View>(root, "vesc.drivetrain.editor").isShown)
                    assertTrue(tagged<View>(root, "settings.open-vesc-debug").isShown)
                }
                assertTrue(rideNav.performClick())
                shadowOf(activity.mainLooper).idle()
                assertTrue(tagged<TextView>(root, "demo_exit_button").performClick())
                shadowOf(activity.mainLooper).idle()
                assertFalse(demoCtrl.isActive)
            }

            // 5. Verify ZERO records written to SQLite garage or rides.
            val garageAfter = await<List<MobileGarageVehicleDto>> { done ->
                app.rides.withDatabase({ it.listGarageVehicles() }, done)
            }
            val ridesAfter = await<List<MobileRideRecordDto>> { done ->
                app.rides.withDatabase({ db ->
                    db.listRidesFiltered(
                        null,
                        MobileRideHistoryFilterDto(null, null, null, includeShortRides = true),
                        100u,
                    ).rides
                }, done)
            }
            assertEquals(garageBefore, garageAfter)
            assertEquals(ridesBefore.map { it.id.bytes.toList() }, ridesAfter.map { it.id.bytes.toList() })
            assertEquals(ridesBefore.map { it.summary }, ridesAfter.map { it.summary })
            val activeRecording = await<MobileRideMapCoreSnapshotDto?> { done ->
                app.rides.withCore({ it.currentSnapshot(SystemClock.elapsedRealtime().toULong()) }, done)
            }
            assertNull("Demo Mode must never start a SQLite ride recording", activeRecording)
        } finally {
            controller.pause().stop().destroy()
            shadowOf(activity.mainLooper).idle()
        }
    }

    @Test
    fun demoChargingToggleIsOnlySupportedForVescBalanceBoard() {
        val demo = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            for (profile in MobileDemoVehicleProfileDto.entries.filterNot {
                it == MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD
            }) {
                demo.start(profile)
                demo.pauseTicker()
                assertFalse(checkNotNull(demo.currentState()).supportsCharging)
                demo.setCharging(true)
                assertFalse("$profile must ignore charging toggles", demo.isCharging())
                assertFalse(checkNotNull(demo.currentState()).charging)
            }

            demo.start(MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD)
            demo.pauseTicker()
            assertTrue(checkNotNull(demo.currentState()).supportsCharging)
            assertFalse(demo.isCharging())
            demo.setCharging(true)
            assertTrue(demo.isCharging())
            assertTrue(checkNotNull(demo.currentState()).charging)
            demo.setCharging(false)
            assertFalse(demo.isCharging())
            assertFalse(checkNotNull(demo.currentState()).charging)

            demo.setCharging(true)
            assertTrue(demo.isCharging())
            demo.stop()
            assertFalse(demo.isCharging())
            assertNull(demo.currentState())
        } finally {
            demo.close()
        }
    }

    @Test
    fun overlappingDemoDropoutsComeFromRustProjectionAndExpireAtTheUnionEnd() {
        val demo = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            demo.start(MobileDemoVehicleProfileDto.ELECTRIC_SKATEBOARD)
            demo.pauseTicker()
            // triggerDropout advances the demo clock by 2_500 ms; use durations that remain active afterward.
            demo.triggerDropout(4_000uL)
            demo.stepTo(500uL)
            demo.triggerDropout(4_000uL)

            val activeWindow = checkNotNull(demo.activeDropoutWindow())
            assertEquals(1uL, activeWindow.startMs)
            assertEquals(4_501uL, activeWindow.endMs)
            assertTrue(checkNotNull(demo.currentState()).inDropout)

            demo.stepTo(activeWindow.endMs)
            assertFalse(checkNotNull(demo.currentState()).inDropout)
            assertNull(demo.activeDropoutWindow())
        } finally {
            demo.close()
        }
    }

    @Test
    fun eskateDemoPowerFlowTransitionsDrawCoastRegenAndRecoversFromDropout() {
        val activityController = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = activityController.get()
        val ride = RideDashboardView(activity, {}, {})
        val demo = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            activity.setContentView(ride)
            activityController.visible()
            layoutAtPhoneSize(activity, ride)
            demo.start(MobileDemoVehicleProfileDto.ELECTRIC_SKATEBOARD)
            demo.pauseTicker()

            val phoneNowBeforeSimulation = SystemClock.elapsedRealtime()

            fun advanceTo(targetMs: ULong) {
                demo.stepTo(targetMs)
                ride.renderDemo(checkNotNull(demo.currentState()))
            }

            fun powerFlow(): HorizonPowerFlowView = checkNotNull(
                privateField<HorizonPowerFlowView?>(ride, "horizonPowerFlowView"),
            ) { "Horizon power-flow instrument is not mounted for the E-Skate drive layout" }

            fun powerState(): MobileHorizonPowerFlowStateDto? =
                privateField<MobileHorizonPowerFlowDto?>(powerFlow(), "projection")?.state

            fun assertSpeedMoving() {
                val speedText = tagged<TextView>(ride, "ride.hero.speed").text.toString()
                assertNotEquals(activity.getString(R.string.unavailable), speedText)
                val speed = speedText.toDoubleOrNull()
                assertNotNull("Expected numeric speed text, got '$speedText'", speed)
                assertTrue("Expected moving speed, got '$speedText'", checkNotNull(speed) > 0.0)
            }

            advanceTo(10_000uL)
            assertTrue(
                "Expected demo time to advance without advancing phone time",
                checkNotNull(demo.currentState()).monotonicNowMs > phoneNowBeforeSimulation.toULong(),
            )
            assertSpeedMoving()
            assertEquals(MobileHorizonPowerFlowStateDto.DRAW, powerState())
            val firstDraw = powerFlow().contentDescription?.toString().orEmpty()
            assertTrue("Expected draw description, got '$firstDraw'", firstDraw.startsWith("Power →, "))
            assertFalse(firstDraw, firstDraw.contains("Regen"))

            advanceTo(45_000uL)
            assertSpeedMoving()
            assertEquals(MobileHorizonPowerFlowStateDto.COASTING, powerState())
            assertEquals("Coasting, 0 W", powerFlow().contentDescription?.toString())

            advanceTo(52_000uL)
            assertSpeedMoving()
            assertEquals(MobileHorizonPowerFlowStateDto.REGEN, powerState())
            val regen = powerFlow().contentDescription?.toString().orEmpty()
            assertTrue("Expected regen description, got '$regen'", regen.startsWith("← Regen, −"))
            assertTrue("Expected a watt reading, got '$regen'", regen.endsWith(" W"))

            advanceTo(56_000uL)
            assertSpeedMoving()
            assertEquals(MobileHorizonPowerFlowStateDto.DRAW, powerState())
            val resumedDraw = powerFlow().contentDescription?.toString().orEmpty()
            assertTrue("Expected resumed draw description, got '$resumedDraw'", resumedDraw.startsWith("Power →, "))
            assertNotEquals(firstDraw, resumedDraw)

            // Bounded dropout/recovery: extend the window past the 5 s freshness bound so the
            // live marker and trail clear, then recover on the next ingested frame.
            demo.triggerDropout(8_000uL)
            ride.renderDemo(checkNotNull(demo.currentState()))
            assertTrue(checkNotNull(demo.currentState()).inDropout)
            demo.stepBy(4_000uL)
            ride.renderDemo(checkNotNull(demo.currentState()))
            assertTrue(checkNotNull(demo.currentState()).inDropout)
            // Signal loss clears the live flow projection; the view must not retain a stale state.
            assertNull("Signal loss should clear the power-flow projection", powerState())
            assertEquals("Power, —, Signal lost", powerFlow().contentDescription?.toString())

            // Lost connection must not leave stale measured zero on the flow rail or in a11y.
            val unavailableProjection = MobileHorizonPowerFlowDto(
                powerMilliwatts = null,
                powerSource = null,
                powerDomain = MobilePowerMeasurementDomainDto.UNKNOWN,
                powerObservedAtMs = null,
                batteryCurrentObservedAtMs = null,
                batteryCurrent = null,
                voltageObservedAtMs = null,
                speedObservedAtMs = null,
                powerFreshness = MobileHorizonPowerFlowFreshnessDto.UNAVAILABLE,
                currentFreshness = MobileHorizonPowerFlowFreshnessDto.UNAVAILABLE,
                displayUnit = null,
                normalizedMagnitudePermille = 0.toUShort(),
                scaleBasisMilliwatts = 0u,
                state = MobileHorizonPowerFlowStateDto.UNAVAILABLE,
            )
            powerFlow().update(unavailableProjection, "0 W", signalLost = true)
            assertEquals("Power, —, Signal lost", powerFlow().contentDescription?.toString())

            demo.stepBy(2_000uL)
            ride.renderDemo(checkNotNull(demo.currentState()))
            assertFalse(checkNotNull(demo.currentState()).inDropout)
            assertEquals(MobileHorizonPowerFlowStateDto.DRAW, powerState())
            assertTrue(powerFlow().contentDescription.toString().startsWith("Power →, "))
            assertSpeedMoving()
        } finally {
            demo.close()
            (ride.parent as? ViewGroup)?.removeView(ride)
            shadowOf(activity.mainLooper).idle()
            activityController.pause().stop().destroy()
        }
    }

    @Test
    fun balanceBoardDemoFootpadRidgeUsesSimulatorClockWhenPhoneTimeAdvancesSeparately() {
        val activityController = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = activityController.get()
        val ride = RideDashboardView(activity, {}, {})
        val demo = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            activity.setContentView(ride)
            activityController.visible()
            layoutAtPhoneSize(activity, ride)
            demo.start(MobileDemoVehicleProfileDto.VESC_BALANCE_BOARD)
            demo.pauseTicker()

            demo.stepTo(10_000uL)
            val state = checkNotNull(demo.currentState())
            val simulationNowMs = state.monotonicNowMs
            ShadowSystemClock.advanceBy(Duration.ofSeconds(15))
            assertEquals(simulationNowMs, checkNotNull(demo.currentState()).monotonicNowMs)

            ride.renderDemo(state)
            layoutAtPhoneSize(activity, ride)
            val backdrop = checkNotNull(privateField<HorizonBackdropDrawable?>(ride, "horizonBackdropDrawable"))
            val ridge = checkNotNull(privateField<MobileHorizonFootpadRidgeDto?>(backdrop, "footpadRidge"))
            assertEquals(MobileHorizonFootpadRidgeModeDto.ANALOG, ridge.mode)
            assertTrue(ridge.leftContact)
            assertTrue(ridge.rightContact)
            assertTrue(ridge.leftGlowPermille > 0.toUShort())
            assertTrue(ridge.rightGlowPermille > 0.toUShort())
        } finally {
            demo.close()
            (ride.parent as? ViewGroup)?.removeView(ride)
            shadowOf(activity.mainLooper).idle()
            activityController.pause().stop().destroy()
        }
    }

    @Test
    fun phase2RoundOneRegressionsAreGuarded() {
        val segmented = buildThumbnailInputPointsFromTimeline(
            listOf(
                MobileRideDetailPointDto(0uL, 400_000_000, -1_050_000_000, 4_000, 900u, 90u, 0u, false),
                MobileRideDetailPointDto(1_000uL, 400_001_000, -1_050_000_000, 5_000, 880u, 90u, 0u, true),
                MobileRideDetailPointDto(10_000uL, 400_010_000, -1_050_000_000, 6_000, 860u, 89u, 0u, false),
                MobileRideDetailPointDto(11_000uL, 400_011_000, -1_050_000_000, 7_000, 850u, 89u, 0u, true),
            ),
        )
        assertEquals(listOf(0u, 0u, 1u, 1u), segmented.map { it.segmentId })

        val controller = Robolectric.buildActivity(MainActivity::class.java).setup()
        val activity = controller.get()
        controller.visible()
        val app = activity.application as CutoutApplication
        app.bluetooth.observe(null)
        app.bluetooth.stopScan()

        try {
            val root = activity.window.decorView
            layoutAtPhoneSize(activity, root)
            assertTrue(tagged<View>(root, "picker_demo_nav").performClick())
            assertTrue(tagged<View>(root, "demo_profile_euc").performClick())
            shadowOf(activity.mainLooper).idle()
            layoutAtPhoneSize(activity, root)

            val demoCtrl = activity.demoControllerForTest()
            demoCtrl.stepTo(2_000uL)
            val rideView = children(root).filterIsInstance<RideDashboardView>().first()
            val gpsTextBefore = findTag(root, "ride.gps.speed")?.let { (it as TextView).text.toString() }
            val sessionStrip = checkNotNull(findTag(root, "ride.cockpit.session_strip"))
            val sessionTextsBefore = children(sessionStrip).filterIsInstance<TextView>().map { it.text.toString() }.toList()

            rideView.renderRecording(null)
            rideView.renderPhoneSpeed(
                MobilePhoneLocationReadbackDto(
                    snapshot = MobilePhoneLocationSnapshotDto(
                        latestSample = null,
                        gpsSpeed = SpeedReading(
                            Speed(22_000),
                            MobileValueSourceDto.REPORTED,
                            MobileValueQualityDto.KNOWN,
                            MobileVerificationStatusDto.HARDWARE_VERIFIED,
                        ),
                    ),
                    receivedAtMonotonicMs = 1_000uL,
                    freshness = MobilePhoneLocationFreshnessDto.FRESH,
                    staleAfterMs = 3_000uL,
                ),
            )
            layoutAtPhoneSize(activity, root)
            val gpsTextAfter = findTag(root, "ride.gps.speed")?.let { (it as TextView).text.toString() }
            val sessionTextsAfter = children(sessionStrip).filterIsInstance<TextView>().map { it.text.toString() }.toList()
            assertEquals(gpsTextBefore, gpsTextAfter)
            assertEquals(sessionTextsBefore, sessionTextsAfter)

            // Subsequent Demo simulator tick must also keep real phone GPS speed isolated.
            demoCtrl.stepBy(250uL)
            layoutAtPhoneSize(activity, root)
            assertEquals(gpsTextBefore, findTag(root, "ride.gps.speed")?.let { (it as TextView).text.toString() })

            assertTrue(tagged<TextView>(root, "demo_exit_button").performClick())
            shadowOf(activity.mainLooper).idle()
        } finally {
            controller.pause().stop().destroy()
            shadowOf(activity.mainLooper).idle()
        }
    }

    @Test
    fun rideDetailTimelineAllowsSeekingToTrailingListeningEventsPastLastGpsPoint() {
        val activityController = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = activityController.get()
        try {
            val timelineView = RideDetailTimelineView(activity)
            val timeline = MobileRideDetailTimelineDto(
                points = listOf(
                    MobileRideDetailPointDto(0uL, 400_000_000, -1_050_000_000, 4_000, 900u, 90u, 0u, false),
                    MobileRideDetailPointDto(10_000uL, 400_005_000, -1_050_000_000, 6_000, 860u, 89u, 0u, true),
                ),
                totalDurationMs = 10_000uL,
                gapCount = 0u,
                gapThresholdMs = 5_000uL,
            )
            val events = listOf(
                MobileRideDetailListeningEventInputDto(2_000uL, "First Track", "Artist A"),
                MobileRideDetailListeningEventInputDto(18_000uL, "Trailing Track", "Artist B"),
            )
            timelineView.setTimeline(timeline, events)
            layoutAtPhoneSize(activity, timelineView, heightDp = 280)

            timelineView.seekToElapsedMs(18_000uL)
            val cursor = checkNotNull(timelineView.currentCursor())
            assertEquals(18_000uL, cursor.cursorElapsedMs)
            assertEquals(1u, cursor.activeListeningEventIndex)
        } finally {
            activityController.pause().stop().destroy()
            shadowOf(activity.mainLooper).idle()
        }
    }

    private fun recordShortRide(runtime: RideMapRuntime, startWallMs: Long, latDelta: Double): String {
        val started = await<MobileRideMapCoreSnapshotDto> { done -> runtime.startGpsRide(completed = done) }
        await<List<MobileRideMapCoreOutcomeDto>> { done ->
            runtime.submitLocationCallback(
                samples = listOf(locationSample(40.0000, -105.0000, startWallMs.toULong())),
                receiptWallClockUnixMs = startWallMs.toULong(),
                completed = done,
            )
        }
        ShadowSystemClock.advanceBy(Duration.ofSeconds(4))
        await<List<MobileRideMapCoreOutcomeDto>> { done ->
            runtime.submitLocationCallback(
                samples = listOf(locationSample(40.0000 + latDelta, -105.0000, (startWallMs + 4_000L).toULong())),
                receiptWallClockUnixMs = (startWallMs + 4_000L).toULong(),
                completed = done,
            )
        }
        await<MobileRideMapCoreSnapshotDto> { done -> runtime.stop(done) }
        await<MobileRideMapCoreSnapshotDto> { done -> runtime.save(done) }
        return started.rideId
    }

    private fun cleanupRide(runtime: RideMapRuntime) {
        val current = runCatching {
            await<MobileRideMapCoreSnapshotDto?> { done ->
                runtime.withCore({ it.currentSnapshot(SystemClock.elapsedRealtime().toULong()) }, done)
            }
        }.getOrNull() ?: return
        if (current.state == MobileRideLifecycleStateDto.ACTIVE || current.state == MobileRideLifecycleStateDto.PAUSED) {
            runCatching { await<MobileRideMapCoreSnapshotDto> { done -> runtime.stop(done) } }
        }
        val afterStop = runCatching {
            await<MobileRideMapCoreSnapshotDto?> { done ->
                runtime.withCore({ it.currentSnapshot(SystemClock.elapsedRealtime().toULong()) }, done)
            }
        }.getOrNull()
        if (afterStop != null && MobileRideEventDto.DISCARD in afterStop.allowedActions) {
            runCatching { await<MobileRideMapCoreSnapshotDto> { done -> runtime.discard(done) } }
        }
    }

    private fun locationSample(lat: Double, lon: Double, wallMs: ULong) = MobilePhoneLocationSampleDto(
        wallClockUnixMs = wallMs,
        sourceTimestampUnixSeconds = null,
        latitudeDegrees = lat,
        longitudeDegrees = lon,
        altitudeMeters = 12.0,
        horizontalAccuracyMeters = 4.0,
        verticalAccuracyMeters = 5.0,
        speedMetersPerSecond = 6.0,
        speedAccuracyMetersPerSecond = 0.2,
        courseDegrees = 45.0,
        courseAccuracyDegrees = 2.0,
    )

    @Test
    fun weeklyBarsCanvasSupportsKeyboardDpadFocusAndEnterActivation() {
        val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
        val nowMs = 1_800_000_000_000uL
        val dayMs = 24uL * 60uL * 60uL * 1_000uL
        val series = uniffi.cutout_mobile_ffi.mobileComputeWeeklyRideSeries(
            nowMs,
            listOf(
                uniffi.cutout_mobile_ffi.MobileRideHistoryRollupInputDto(nowMs - 2uL * dayMs, 5_000_000uL, 600_000uL, null),
                uniffi.cutout_mobile_ffi.MobileRideHistoryRollupInputDto(nowMs - 16uL * dayMs, 8_000_000uL, 900_000uL, null),
            ),
        )
        val chart = WeeklyRideChartView(activity)
        val selections = mutableListOf<Int?>()
        chart.onWeekSelected = { selections += it?.weekIndex?.toInt() }
        chart.setSeries(series)
        activity.setContentView(chart)
        layoutAtPhoneSize(activity, chart, widthDp = 360, heightDp = 180)

        val canvas = chart.canvasViewForTest()
        assertTrue(canvas.isFocusable)
        assertFalse(canvas.isFocusableInTouchMode)
        // Simulate hardware-keyboard navigation exiting touch mode before focusing the chart.
        canvas.isFocusableInTouchMode = true
        assertTrue(canvas.requestFocus())
        assertEquals(7, chart.focusedBarIndexForTest())
        val inputFocusNode = chart.accessibilityNodeProviderForTest().findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
        assertNotNull(inputFocusNode)
        assertTrue(inputFocusNode!!.isFocused)
        assertTrue(drawToBitmap(chart).width > 0)

        assertTrue(canvas.onKeyDown(KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DPAD_LEFT)))
        assertEquals(6, chart.focusedBarIndexForTest())
        assertTrue(canvas.onKeyDown(KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DPAD_LEFT)))
        assertEquals(5, chart.focusedBarIndexForTest())

        assertTrue(canvas.onKeyDown(KeyEvent.KEYCODE_ENTER, KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ENTER)))
        assertEquals(5, chart.selectedBucket()?.weekIndex?.toInt())
        assertEquals(listOf<Int?>(5), selections)

        assertTrue(canvas.onKeyDown(KeyEvent.KEYCODE_SPACE, KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_SPACE)))
        assertNull(chart.selectedBucket())
        assertEquals(listOf<Int?>(5, null), selections)

        assertTrue(canvas.onKeyDown(KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DPAD_RIGHT)))
        assertEquals(6, chart.focusedBarIndexForTest())
    }

    @Test
    fun speedColoredRouteUsesFullResolutionProjectionInsteadOfThinnedTimeline() {
        val points = (0 until 750).map { idx ->
            val tier = when {
                idx == 0 -> MobileRideSpeedIntensityTierDto.UNKNOWN
                idx < 250 -> MobileRideSpeedIntensityTierDto.CRUISE
                idx < 500 -> MobileRideSpeedIntensityTierDto.FAST
                else -> MobileRideSpeedIntensityTierDto.SEND
            }
            MobileRideMapRouteDisplayPointDto(
                sequence = idx.toULong(),
                segmentId = if (idx < 400) 0uL else 1uL,
                latitudeDegrees = 40.0 + idx * 0.0001,
                longitudeDegrees = -105.0,
                privacyClass = MobileRideMapRoutePrivacyClassDto.PRECISE,
                speedIntensity = tier,
                connectedToPrevious = idx > 0 && idx != 400,
            )
        }
        val projection = MobileRideMapRouteProjectionDto(
            points = points,
            cameraRegion = null,
            canonicalCameraRegion = null,
            sourceRevision = 1uL,
            sourcePointCount = 750uL,
            sourceSegmentCount = 2uL,
            candidatePointCount = 750uL,
            candidateSegmentCount = 2uL,
            displayedSegmentCount = 2uL,
            backgroundGapCount = 0uL,
            canonicalStartSequence = 0uL,
            canonicalEndSequence = 749uL,
            canonicalStartVisible = true,
            canonicalEndVisible = true,
            segments = listOf(
                MobileRideMapSegmentDisplayMetadataDto(0uL, MobileRideSegmentStartReasonDto.INITIAL, 400uL, 400uL, 0uL, 399uL),
                MobileRideMapSegmentDisplayMetadataDto(1uL, MobileRideSegmentStartReasonDto.RESUME, 350uL, 350uL, 400uL, 749uL),
            ),
            routePresence = MobileRideMapRoutePresenceDto.VISIBLE,
        )

        val colored = buildSpeedColoredRouteSegments(projection, timeline = null)
        assertTrue("Expected full-resolution speed-colored segments without timeline", colored.isNotEmpty())
        val totalVertices = colored.sumOf { it.points.size }
        assertTrue("Expected >600 full-resolution vertices, got $totalVertices", totalVertices > 600)
        assertTrue(colored.any { it.intensity == MobileRideSpeedIntensityTierDto.CRUISE })
        assertTrue(colored.any { it.intensity == MobileRideSpeedIntensityTierDto.FAST })
        assertTrue(colored.any { it.intensity == MobileRideSpeedIntensityTierDto.SEND })

        // Verify Rust-pregrouped speedColoredSegments are consumed directly and preserve isBackgroundGap.
        val rustGroupedProjection = projection.copy(
            speedColoredSegments = listOf(
                MobileSpeedColoredRouteSegmentDto(
                    tier = MobileRideSpeedIntensityTierDto.FAST,
                    isBackgroundGap = false,
                    points = listOf(
                        MobileRideMapCoordinateDto(40.0, -105.0),
                        MobileRideMapCoordinateDto(40.001, -105.0),
                    ),
                ),
                MobileSpeedColoredRouteSegmentDto(
                    tier = MobileRideSpeedIntensityTierDto.SEND,
                    isBackgroundGap = true,
                    points = listOf(
                        MobileRideMapCoordinateDto(40.002, -105.0),
                        MobileRideMapCoordinateDto(40.003, -105.0),
                    ),
                ),
            ),
        )
        val rustColored = buildSpeedColoredRouteSegments(rustGroupedProjection, timeline = null)
        assertEquals(2, rustColored.size)
        assertEquals(MobileRideSpeedIntensityTierDto.FAST, rustColored[0].intensity)
        assertFalse(rustColored[0].isBackgroundGap)
        assertEquals(2, rustColored[0].points.size)
        assertEquals(MobileRideSpeedIntensityTierDto.SEND, rustColored[1].intensity)
        assertTrue(rustColored[1].isBackgroundGap)
    }

    private fun dispatchTap(view: View, x: Float, y: Float) {
        val downTime = SystemClock.uptimeMillis()
        val down = MotionEvent.obtain(downTime, downTime, MotionEvent.ACTION_DOWN, x, y, 0)
        val up = MotionEvent.obtain(downTime, downTime + 40L, MotionEvent.ACTION_UP, x, y, 0)
        try {
            view.dispatchTouchEvent(down)
            view.dispatchTouchEvent(up)
        } finally {
            down.recycle()
            up.recycle()
        }
    }

    private fun configuredContext(base: Context, dark: Boolean): Context {
        val config = Configuration(base.resources.configuration)
        config.uiMode = (config.uiMode and Configuration.UI_MODE_NIGHT_MASK.inv()) or
            if (dark) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO
        return base.createConfigurationContext(config)
    }

    private fun layoutAtPhoneSize(context: Context, view: View, widthDp: Int = 393, heightDp: Int = 852) {
        val density = context.resources.displayMetrics.density
        val w = (widthDp * density).toInt().coerceAtLeast(1)
        val h = (heightDp * density).toInt().coerceAtLeast(1)
        view.measure(
            View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(h, View.MeasureSpec.EXACTLY),
        )
        view.layout(0, 0, w, h)
    }

    private fun drawToBitmap(view: View): Bitmap {
        val bitmap = Bitmap.createBitmap(view.width.coerceAtLeast(1), view.height.coerceAtLeast(1), Bitmap.Config.ARGB_8888)
        view.draw(Canvas(bitmap))
        return bitmap
    }

    private fun countNonBackgroundPixels(bitmap: Bitmap, backgroundColor: Int): Int {
        var count = 0
        for (y in 0 until bitmap.height step 2) {
            for (x in 0 until bitmap.width step 2) {
                if (bitmap.getPixel(x, y) != backgroundColor) count++
            }
        }
        return count
    }

    private fun <T> await(start: ((Result<T>) -> Unit) -> Unit): T {
        val latch = CountDownLatch(1)
        val result = AtomicReference<Result<T>?>()
        start { result.set(it); latch.countDown() }
        check(awaitWithMainLooper(latch, 15, TimeUnit.SECONDS)) { "Async database callback timed out" }
        return checkNotNull(result.get()).getOrThrow()
    }

    private fun children(view: View): Sequence<View> = sequence {
        yield(view)
        if (view is ViewGroup) for (index in 0 until view.childCount) yieldAll(children(view.getChildAt(index)))
    }

    private fun findTag(root: View, tag: String): View? = children(root).firstOrNull { it.tag == tag }

    private inline fun <reified T : View> tagged(root: View, tag: String): T =
        findTag(root, tag) as? T ?: error("Missing ${T::class.java.simpleName} tagged $tag")

    @Suppress("UNCHECKED_CAST")
    private fun <T> privateField(target: Any, name: String): T =
        target.javaClass.getDeclaredField(name).apply { isAccessible = true }.get(target) as T

    private class RecordingRideMapSurface(context: Context) : FrameLayout(context), RideMapSurface {
        var lastSpeedSegments: List<SpeedColoredRouteSegment> = emptyList()
        private var mode = RideMapLayerMode.STANDARD
        override val view: View get() = this
        override var onViewportChanged: ((MobileGeoBoundsDto) -> Unit)? = null
        override var onChargingSpotSelected: ((String) -> Unit)? = null
        override fun show(projection: MobileRideMapRouteProjectionDto) = Unit
        override fun showSpeedColoredRoute(
            projection: MobileRideMapRouteProjectionDto,
            segments: List<SpeedColoredRouteSegment>,
            fitCamera: Boolean,
        ) {
            lastSpeedSegments = segments
        }
        override fun setLayerMode(mode: RideMapLayerMode) { this.mode = mode }
        override fun currentLayerMode(): RideMapLayerMode = mode
        override fun showCurrentLocation(latitude: Double, longitude: Double) = Unit
        override fun clearRoute() { lastSpeedSegments = emptyList() }
        override fun currentMapCenter(): LatLng? = null
        override fun currentCameraPosition(): CameraPosition? = null
        override fun restoreCameraPosition(position: CameraPosition?) = Unit
        override fun showChargingSpots(spots: List<MobileChargingSpotDto>, selectedId: String?) = Unit
        override fun recenter() = Unit
        override fun setActive(value: Boolean) = Unit
        override fun onHostStart() = Unit
        override fun onHostResume() = Unit
        override fun onHostPause() = Unit
        override fun onHostStop() = Unit
        override fun onHostDestroy() = Unit
        override fun onHostLowMemory() = Unit
    }
}
