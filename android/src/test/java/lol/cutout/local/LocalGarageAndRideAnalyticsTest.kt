package lol.cutout.local

import lol.cutout.ffitest.viewTree

import lol.cutout.ffitest.fixtureLink
import android.app.Activity
import android.content.Context
import android.content.DialogInterface
import android.database.sqlite.SQLiteDatabase
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.SystemClock
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.SeekBar
import android.widget.TextView
import java.nio.ByteBuffer
import java.time.Duration
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import lol.cutout.BlePresentation
import lol.cutout.CutoutUi
import lol.cutout.DevicePickerPanel
import lol.cutout.NearbyPev
import lol.cutout.R
import lol.cutout.RideDetailTimelineView
import lol.cutout.RideHistoryController
import lol.cutout.RideHistoryPanel
import lol.cutout.RideMapRuntime
import lol.cutout.RideMapSurface
import lol.cutout.buildTimelineRenderGeometry
import lol.cutout.ffitest.productionReplayPresentation
import lol.cutout.formatGarageReadingAge
import lol.cutout.garageObservationForPresentation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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
import org.robolectric.shadows.ShadowAlertDialog
import org.robolectric.shadows.ShadowPopupMenu
import org.robolectric.shadows.ShadowSystemClock
import uniffi.cutout_mobile_ffi.BatteryLevel
import uniffi.cutout_mobile_ffi.BatteryLevelReading
import uniffi.cutout_mobile_ffi.DiscoveryServiceUuid
import uniffi.cutout_mobile_ffi.MobileChargingSpotDto
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.CutoutSessionStateHandle
import uniffi.cutout_mobile_ffi.MobileGarageRecordOutcomeDto
import uniffi.cutout_mobile_ffi.MobileGarageCommand
import uniffi.cutout_mobile_ffi.MobileGarageVehicleDto
import uniffi.cutout_mobile_ffi.MobileGarageVehicleUpsertDto
import uniffi.cutout_mobile_ffi.MobileGeoBoundsDto
import uniffi.cutout_mobile_ffi.MobileMonotonicMillisDto
import uniffi.cutout_mobile_ffi.MobileMusicCapabilitiesDto
import uniffi.cutout_mobile_ffi.MobileMusicHistoryPolicyDto
import uniffi.cutout_mobile_ffi.MobileMusicItemDto
import uniffi.cutout_mobile_ffi.MobileMusicPlaybackStateDto
import uniffi.cutout_mobile_ffi.MobileMusicProviderDto
import uniffi.cutout_mobile_ffi.MobileMusicRideEventKindDto
import uniffi.cutout_mobile_ffi.MobileMusicSnapshotDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto
import uniffi.cutout_mobile_ffi.MobileRideDetailListeningEventInputDto
import uniffi.cutout_mobile_ffi.MobileRideDetailSampleInputDto
import uniffi.cutout_mobile_ffi.MobileRideEventDto
import uniffi.cutout_mobile_ffi.MobileRideHistoryPeriodDto
import uniffi.cutout_mobile_ffi.MobileRideLifecycleStateDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreOutcomeDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSnapshotDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionDto
import uniffi.cutout_mobile_ffi.MobileValueQualityDto
import uniffi.cutout_mobile_ffi.MobileValueSourceDto
import uniffi.cutout_mobile_ffi.MobileVehicleKindDto
import uniffi.cutout_mobile_ffi.MobileVerificationStatusDto
import uniffi.cutout_mobile_ffi.Voltage
import uniffi.cutout_mobile_ffi.VoltageReading
import uniffi.cutout_mobile_ffi.mobileBuildRideDetailTimeline
import uniffi.cutout_mobile_ffi.mobileDiscoveryCandidateFromAdvertisement
import uniffi.cutout_mobile_ffi.mobileRideMapLimits
import uniffi.cutout_mobile_ffi.mobileRideReplayBounds

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalGarageAndRideAnalyticsTest {

    @Test
    fun savedGarageCardsRenderMetadataFixedSlotAndRenameRemoveThroughSqlite() {
        val activityController = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = activityController.get()
        val runtime = RideMapRuntime(activity)
        val vehicleId = "AA:BB:CC:DD:EE:01"
        try {
            assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
            val nowMs = 1_800_000_000_000L
            await<Unit> { done ->
                runtime.withDatabase({ db ->
                    db.removeGarageVehicle(vehicleId)
                    db.upsertGarageVehicle(
                        MobileGarageVehicleUpsertDto(
                            platformIdentifier = vehicleId,
                            displayName = "InMotion V14",
                            nickname = null,
                            vehicleKind = MobileVehicleKindDto.ELECTRIC_UNICYCLE,
                            lastConnectedAtMs = (nowMs - 2 * 3_600_000L).toULong(),
                            lastBatteryPercent = 77u,
                            lastVoltageMv = 118_400u,
                            lastOdometerMm = 920_000_000u,
                            batteryObservedAtMs = (nowMs - 2 * 3_600_000L).toULong(),
                        ),
                    )
                    db.renameGarageVehicle(vehicleId, "Trail Rig")
                }, done)
            }

            var panelRef: DevicePickerPanel? = null
            val panel = DevicePickerPanel(
                context = activity,
                onScan = {},
                onOpenSettings = {},
                onConnect = {},
                onRenameGarageVehicle = { id, nickname ->
                    val updated = await<List<MobileGarageVehicleDto>> { done ->
                        runtime.withDatabase({ db ->
                            db.renameGarageVehicle(id, nickname)
                            db.listGarageVehicles()
                        }, done)
                    }
                    panelRef?.setGarageVehicles(updated)
                },
                onRemoveGarageVehicle = { id ->
                    val updated = await<List<MobileGarageVehicleDto>> { done ->
                        runtime.withDatabase({ db ->
                            db.removeGarageVehicle(id)
                            db.listGarageVehicles()
                        }, done)
                    }
                    panelRef?.setGarageVehicles(updated)
                },
                nowWallClockMs = { nowMs },
            )
            panelRef = panel
            activity.setContentView(panel)
            val initialGarage = await<List<MobileGarageVehicleDto>> { done ->
                runtime.withDatabase({ it.listGarageVehicles() }, done)
            }
            panel.setGarageVehicles(initialGarage)
            panel.render(BlePresentation(), permitted = true, enabled = true, hasScanned = false)
            layoutAtPhoneSize(activity, panel)

            val ui = CutoutUi(activity)
            val garageNav = tagged<View>(panel, "picker_garage_nav")
            val scanNav = tagged<View>(panel, "picker_scan_nav")
            val garageSection = tagged<View>(panel, "picker_garage_section")
            assertEquals(View.VISIBLE, garageNav.visibility)
            assertEquals(View.VISIBLE, scanNav.visibility)
            assertEquals(View.GONE, garageSection.visibility)
            assertTrue("Garage nav must appear above Find another vehicle", garageNav.top < scanNav.top)

            assertTrue(garageNav.performClick())
            layoutAtPhoneSize(activity, panel)
            assertEquals(View.VISIBLE, garageSection.visibility)

            assertEquals("Trail Rig", tagged<TextView>(panel, "picker_garage_name:$vehicleId").text.toString())
            val batteryText = tagged<TextView>(panel, "picker_garage_battery:$vehicleId").text.toString()
            assertTrue("Expected 77% in '$batteryText'", batteryText.contains("77%"))
            assertTrue("Expected 118.4 V in '$batteryText'", batteryText.contains("118.4 V"))
            assertTrue("Expected reading age 'Saved 2h ago' in '$batteryText'", batteryText.contains("Saved 2h ago"))
            val odoView = tagged<TextView>(panel, "picker_garage_odometer:$vehicleId")
            assertEquals(View.VISIBLE, odoView.visibility)
            assertTrue("Expected odometer text in '${odoView.text}'", odoView.text.toString().startsWith("Odo "))

            val garageRow = tagged<View>(panel, "picker_garage_row:$vehicleId")
            assertTrue(garageRow.isClickable)
            assertTrue(garageRow.height >= ui.dp(56))

            val replay = productionReplayPresentation()
            val replaySession = checkNotNull(replay.session)
            val connectingPresentation = replay.copy(
                link = fixtureLink(replaySession.copy(
                    connection = replaySession.connection.copy(
                        token = replaySession.connection.token?.copy(platformIdentifier = vehicleId),
                        readiness = MobileConnectionReadinessDto.PENDING,
                    ),
                )),
            )
            panel.render(connectingPresentation, permitted = true, enabled = true, hasScanned = true)
            layoutAtPhoneSize(activity, panel)
            assertTrue(garageRow.isClickable)
            assertTrue(garageRow.height >= ui.dp(56))

            val connectingSession = checkNotNull(connectingPresentation.session)
            val failedPresentation = connectingPresentation.copy(
                problem = true,
                link = fixtureLink(connectingSession.copy(
                    connection = connectingSession.connection.copy(
                        readiness = MobileConnectionReadinessDto.FAILED,
                    ),
                )),
            )
            panel.render(failedPresentation, permitted = true, enabled = true, hasScanned = true)
            layoutAtPhoneSize(activity, panel)
            assertTrue(garageRow.isClickable)
            assertTrue(garageRow.height >= ui.dp(56))

            // Rename via Saved Vehicle edit sheet -> SQLite round-trip.
            assertTrue(tagged<View>(panel, "picker_garage_menu:$vehicleId").performClick())
            val renameDialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            assertTrue(renameDialog.isShowing)
            val renameWindow = checkNotNull(renameDialog.window)
            val renameInput = checkNotNull(
                findTag(renameWindow.decorView, "picker_garage_rename_input") as? EditText,
            )
            renameInput.setText("Commuter")
            assertTrue(checkNotNull(findTag(renameWindow.decorView, "picker_garage_edit_save")).performClick())
            shadowOf(activity.mainLooper).idle()
            val afterRename = await<List<MobileGarageVehicleDto>> { done ->
                runtime.withDatabase({ it.listGarageVehicles() }, done)
            }
            assertEquals("Commuter", afterRename.first { it.platformIdentifier == vehicleId }.nickname)
            assertEquals("Commuter", tagged<TextView>(panel, "picker_garage_name:$vehicleId").text.toString())

            // Remove via Saved Vehicle edit sheet -> confirmation dialog -> SQLite round-trip.
            assertTrue(tagged<View>(panel, "picker_garage_menu:$vehicleId").performClick())
            val editForRemoveDialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            assertTrue(editForRemoveDialog.isShowing)
            val editForRemoveWindow = checkNotNull(editForRemoveDialog.window)
            assertTrue(checkNotNull(findTag(editForRemoveWindow.decorView, "picker_garage_edit_remove")).performClick())
            val removeDialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            assertTrue(removeDialog.isShowing)
            removeDialog.getButton(DialogInterface.BUTTON_POSITIVE).performClick()
            shadowOf(activity.mainLooper).idle()
            val afterRemove = await<List<MobileGarageVehicleDto>> { done ->
                runtime.withDatabase({ it.listGarageVehicles() }, done)
            }
            assertTrue(afterRemove.none { it.platformIdentifier == vehicleId })
            if (afterRemove.isEmpty()) {
                assertEquals(View.GONE, garageSection.visibility)
            }
        } finally {
            runCatching {
                await<Unit> { done -> runtime.withDatabase({ it.removeGarageVehicle(vehicleId) }, done) }
            }
            runtime.close()
            activityController.pause().stop().destroy()
        }
    }

    @Test
    fun rideHistoryPeriodSwitcherUpdatesRollupStatsViaRust() {
        val activityController = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = activityController.get()
        val runtime = RideMapRuntime(activity)
        var currentNowMs = System.currentTimeMillis()
        val controller = RideHistoryController(runtime) { currentNowMs }
        val mapSurface = RecordingRideMapSurface(activity)
        val panel = RideHistoryPanel(activity, controller, runtime, mapSurface) {}
        controller.onChanged = { panel.render() }
        activity.setContentView(panel)
        try {
            assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
            cleanupRide(runtime)

            await<MobileRideMapCoreSnapshotDto> { done -> runtime.startGpsRide(completed = done) }
            val baseWallMs = System.currentTimeMillis()
            await<List<MobileRideMapCoreOutcomeDto>> { done ->
                runtime.submitLocationCallback(
                    samples = listOf(locationSample(40.0000, -105.0000, baseWallMs.toULong())),
                    receiptWallClockUnixMs = baseWallMs.toULong(),
                    completed = done,
                )
            }
            ShadowSystemClock.advanceBy(Duration.ofSeconds(10))
            await<List<MobileRideMapCoreOutcomeDto>> { done ->
                runtime.submitLocationCallback(
                    samples = listOf(locationSample(40.0005, -105.0000, (baseWallMs + 10_000L).toULong())),
                    receiptWallClockUnixMs = (baseWallMs + 10_000L).toULong(),
                    completed = done,
                )
            }
            await<MobileRideMapCoreSnapshotDto> { done -> runtime.stop(done) }
            await<MobileRideMapCoreSnapshotDto> { done -> runtime.save(done) }

            val dayMs = 24L * 60L * 60L * 1_000L
            // Set wall clock to 15 days after recorded rides: 7D sees 0 rides, 30D sees >= 1 ride.
            currentNowMs = baseWallMs + 15L * dayMs
            val firstLoad = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading) firstLoad.countDown()
            }
            controller.setIncludeShortRides(true)
            assertTrue(awaitWithMainLooper(firstLoad, 10, TimeUnit.SECONDS))
            layoutAtPhoneSize(activity, panel)

            val countView = tagged<TextView>(panel, "ride_history_rollup_count")
            val distView = tagged<TextView>(panel, "ride_history_rollup_distance")
            val longestView = tagged<TextView>(panel, "ride_history_rollup_longest")
            val peakView = tagged<TextView>(panel, "ride_history_rollup_peak_speed")
            val avgView = tagged<TextView>(panel, "ride_history_rollup_avg_speed")
            val unavailable = activity.getString(R.string.unavailable)

            val thirtyDayCount = countView.text.toString().toInt()
            assertTrue("Expected at least 1 ride in 30D rollup, got $thirtyDayCount", thirtyDayCount >= 1)
            assertTrue(distView.text.toString() != unavailable)
            assertTrue(longestView.text.toString() != unavailable)
            // RideRecord persists average speed, not peak speed; Peak speed must stay unavailable.
            assertEquals(unavailable, peakView.text.toString())
            assertTrue(avgView.text.toString() != unavailable)

            // Switch to 7D -> rides from 15d ago fall outside 7D window.
            tagged<Button>(panel, "ride_history_period_7d").performClick()
            assertEquals("0", countView.text.toString())
            assertEquals(unavailable, distView.text.toString())
            assertEquals(unavailable, longestView.text.toString())
            assertEquals(unavailable, avgView.text.toString())

            // Advance clock to 40 days after recorded rides -> 30D has 0 rides, All has >= 1 ride.
            currentNowMs = baseWallMs + 40L * dayMs
            val fortyDayLoad = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading) fortyDayLoad.countDown()
            }
            controller.refresh()
            assertTrue(awaitWithMainLooper(fortyDayLoad, 10, TimeUnit.SECONDS))
            tagged<Button>(panel, "ride_history_period_30d").performClick()
            assertEquals("0", countView.text.toString())
            assertEquals(unavailable, distView.text.toString())

            tagged<Button>(panel, "ride_history_period_all").performClick()
            val allTimeCount = countView.text.toString().toInt()
            assertTrue("Expected All rollup count >= $thirtyDayCount, got $allTimeCount", allTimeCount >= thirtyDayCount)
            assertTrue(distView.text.toString() != unavailable)
            assertTrue(longestView.text.toString() != unavailable)
            assertTrue(avgView.text.toString() != unavailable)
        } finally {
            cleanupRide(runtime)
            panel.dispose()
            runtime.close()
            activityController.pause().stop().destroy()
        }
    }

    @Test
    fun syncedRideDetailTimelinePreservesGapsUpdatesMapCursorAndHighlightsListeningHistory() {
        // Part A: Gap-preserving geometry & Canvas render + SeekBar scrubbing across Speed/Headroom/Battery.
        val activityController = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = activityController.get()
        try {
            val samples = listOf(
                MobileRideDetailSampleInputDto(0uL, 400_000_000, -105_000_000, 5_000, 820u, 96u, 0u),
                MobileRideDetailSampleInputDto(2_000uL, 400_001_000, -105_000_100, 8_000, 640u, 95u, 0u),
                // Pause / dropout gap > 5_000 ms and segment break.
                MobileRideDetailSampleInputDto(12_000uL, 400_009_000, -105_000_900, 6_000, 720u, 92u, 1u),
            )
            val timeline = mobileBuildRideDetailTimeline(samples)
            val events = listOf(
                MobileRideDetailListeningEventInputDto(0uL, "First Track", "Artist A"),
                MobileRideDetailListeningEventInputDto(8_000uL, "Second Track", "Artist B"),
                MobileRideDetailListeningEventInputDto(14_000uL, "After Ride Point", "Artist C"),
            )
            val replayBounds = mobileRideReplayBounds(timeline, events, 20_000uL)
            assertEquals(14_000uL, replayBounds.effectiveDurationMs)
            assertEquals(14_000uL, replayBounds.cursorElapsedMs)
            val normalBounds = mobileRideReplayBounds(timeline, emptyList(), 9_000uL)
            assertEquals(12_000uL, normalBounds.effectiveDurationMs)
            assertEquals(9_000uL, normalBounds.cursorElapsedMs)
            val historyOnlyBounds = mobileRideReplayBounds(
                mobileBuildRideDetailTimeline(emptyList()),
                listOf(events.last()),
                20_000uL,
            )
            assertEquals(14_000uL, historyOnlyBounds.effectiveDurationMs)
            assertEquals(14_000uL, historyOnlyBounds.cursorElapsedMs)
            val emptyBounds = mobileRideReplayBounds(
                mobileBuildRideDetailTimeline(emptyList()),
                emptyList(),
                20_000uL,
            )
            assertEquals(0uL, emptyBounds.effectiveDurationMs)
            assertEquals(0uL, emptyBounds.cursorElapsedMs)
            val geometry = buildTimelineRenderGeometry(timeline, 10f, 10f, 310f, 110f)
            assertEquals(2, geometry.speedSegments.size)
            assertEquals(2, geometry.headroomSegments.size)
            assertEquals(2, geometry.batterySegments.size)
            assertEquals(1, geometry.gapRects.size)

            val timelineView = RideDetailTimelineView(activity)
            val cursorUpdates = mutableListOf<Pair<Int?, Int?>>()
            var cursorUpdatedAtMs = 0L
            timelineView.onCursorChanged = { cursor ->
                cursorUpdatedAtMs = SystemClock.elapsedRealtime()
                cursorUpdates += cursor.latitudeE7 to cursor.longitudeE7
            }
            timelineView.setTimeline(timeline, events)
            activity.setContentView(timelineView)
            layoutAtPhoneSize(activity, timelineView)
            val bitmap = Bitmap.createBitmap(timelineView.width.coerceAtLeast(1), timelineView.height.coerceAtLeast(1), Bitmap.Config.ARGB_8888)
            try {
                timelineView.draw(Canvas(bitmap))
            } finally {
                bitmap.recycle()
            }

            val seekBar = tagged<SeekBar>(timelineView, "ride_detail_timeline_seekbar")
            val chart = tagged<View>(timelineView, "ride_detail_timeline_canvas")
            assertFalse(chart.isFocusable)
            assertTrue(seekBar.isFocusable)
            assertEquals(View.IMPORTANT_FOR_ACCESSIBILITY_YES, seekBar.importantForAccessibility)
            assertEquals(View.IMPORTANT_FOR_ACCESSIBILITY_NO, chart.importantForAccessibility)
            val speedText = tagged<TextView>(timelineView, "ride_detail_cursor_speed")
            val headroomText = tagged<TextView>(timelineView, "ride_detail_cursor_headroom")
            val batteryText = tagged<TextView>(timelineView, "ride_detail_cursor_battery")
            val gapBadge = tagged<TextView>(timelineView, "ride_detail_cursor_gap")
            val unavailable = activity.getString(R.string.unavailable)

            // Scrub into connected segment (t = 2_000 ms).
            seekBar.progress = 2_000
            assertEquals(View.GONE, gapBadge.visibility)
            assertTrue(speedText.text.toString() != activity.getString(R.string.ride_detail_cursor_gap))
            assertEquals("64%", headroomText.text.toString())
            assertEquals("95%", batteryText.text.toString())
            assertEquals(400_001_000 to -105_000_100, cursorUpdates.last())

            // Scrub into the pause/dropout gap (t = 9_000 ms).
            seekBar.progress = 9_000
            assertEquals(View.VISIBLE, gapBadge.visibility)
            assertEquals(activity.getString(R.string.ride_detail_cursor_gap), speedText.text.toString())
            assertEquals(unavailable, headroomText.text.toString())
            assertEquals(unavailable, batteryText.text.toString())

            // Playback uses the same projected cursor and can be paused and scrubbed without
            // touching the live music player (this view has no provider transport dependency).
            val playPause = tagged<android.widget.Button>(timelineView, "ride_replay_toggle")
            val rate = tagged<android.widget.Spinner>(timelineView, "ride_replay_rate")
            assertTrue(playPause.performClick())
            ShadowSystemClock.advanceBy(Duration.ofMillis(700))
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
            assertTrue("Playback should advance the shared timeline cursor", checkNotNull(timelineView.currentCursor()).cursorElapsedMs > 9_000uL)
            assertTrue(playPause.performClick())
            val pausedAt = checkNotNull(timelineView.currentCursor()).cursorElapsedMs
            ShadowSystemClock.advanceBy(Duration.ofMillis(700))
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
            assertEquals("Paused replay must hold its cursor", pausedAt, timelineView.currentCursor()?.cursorElapsedMs)
            rate.setSelection(2)
            assertTrue(playPause.performClick())
            val resumedAtMs = cursorUpdatedAtMs
            ShadowSystemClock.advanceBy(Duration.ofMillis(500))
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
            // Layout and draw callbacks can advance Robolectric's clock while the looper drains.
            val frameDeltaMs = cursorUpdatedAtMs - resumedAtMs
            assertTrue(frameDeltaMs >= 500L)
            assertEquals(pausedAt + 2uL * frameDeltaMs.toULong(), timelineView.currentCursor()?.cursorElapsedMs)
            seekBar.progress = 2_000
            assertEquals("Seeking during replay pauses and updates the same cursor", 2_000uL, timelineView.currentCursor()?.cursorElapsedMs)
            assertTrue(playPause.performClick())
            // Stop between scheduled callbacks. Keep the actual position, not the previous frame.
            ShadowSystemClock.advanceBy(Duration.ofMillis(35))
            timelineView.onVisibilityAggregated(false)
            assertEquals(2_070uL, timelineView.currentCursor()?.cursorElapsedMs)
            timelineView.onVisibilityAggregated(true)
            ShadowSystemClock.advanceBy(Duration.ofSeconds(2))
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
            assertEquals(2_070uL, timelineView.currentCursor()?.cursorElapsedMs)
            assertTrue(playPause.performClick())
            timelineView.setTimeline(mobileBuildRideDetailTimeline(emptyList()))
            assertFalse(playPause.isEnabled)
            ShadowSystemClock.advanceBy(Duration.ofSeconds(2))
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
            assertEquals(0uL, timelineView.currentCursor()?.cursorElapsedMs)
            assertNull(timelineView.currentCursor()?.activeListeningEventIndex)
        } finally {
            activityController.pause().stop().destroy()
        }

        // Part B: Full RideHistoryPanel + real RideMapRuntime DB with pause gap & listening history sync.
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        val hostActivity = host.get()
        val runtime = RideMapRuntime(hostActivity)
        val controller = RideHistoryController(runtime)
        val mapSurface = RecordingRideMapSurface(hostActivity)
        val panel = RideHistoryPanel(hostActivity, controller, runtime, mapSurface) {}
        hostActivity.setContentView(panel)
        try {
            assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
            cleanupRide(runtime)

            val startWallMs = System.currentTimeMillis()
            await<MobileRideMapCoreSnapshotDto> { done ->
                runtime.startGpsRide(MobileMusicHistoryPolicyDto.HUMAN_READABLE, done)
            }
            await<List<MobileRideMapCoreOutcomeDto>> { done ->
                runtime.submitLocationCallback(
                    samples = listOf(locationSample(40.0000, -105.0000, startWallMs.toULong())),
                    receiptWallClockUnixMs = startWallMs.toULong(),
                    completed = done,
                )
            }
            await<Unit> { done ->
                runtime.withCore({ core ->
                    core.recordMusicEvent(
                        snapshot = MobileMusicSnapshotDto(
                            provider = MobileMusicProviderDto.APPLE_MUSIC,
                            sessionId = "test-session",
                            state = MobileMusicPlaybackStateDto.PLAYING,
                            item = MobileMusicItemDto("track-1", "Intro Track", "Rider A"),
                            positionMilliseconds = 0uL,
                            durationMilliseconds = 180_000uL,
                            observedAtMs = SystemClock.elapsedRealtime().toULong(),
                            capabilities = MobileMusicCapabilitiesDto(false, true, true, true, false),
                        ),
                        kind = MobileMusicRideEventKindDto.PLAY,
                        monotonicAtMs = SystemClock.elapsedRealtime().toULong(),
                        wallClockAtMs = startWallMs.toULong(),
                        clockUncertaintyMs = 0uL,
                    )
                }, done)
            }
            ShadowSystemClock.advanceBy(Duration.ofSeconds(2))
            await<List<MobileRideMapCoreOutcomeDto>> { done ->
                runtime.submitLocationCallback(
                    samples = listOf(locationSample(40.0001, -105.0000, (startWallMs + 2_000L).toULong())),
                    receiptWallClockUnixMs = (startWallMs + 2_000L).toULong(),
                    completed = done,
                )
            }
            // Pause for 10 seconds to create a real segment + gap break, then resume.
            await<MobileRideMapCoreSnapshotDto> { done -> runtime.pause(done) }
            ShadowSystemClock.advanceBy(Duration.ofSeconds(10))
            await<MobileRideMapCoreSnapshotDto> { done -> runtime.resume(done) }
            await<Unit> { done ->
                runtime.withCore({ core ->
                    core.recordMusicEvent(
                        snapshot = MobileMusicSnapshotDto(
                            provider = MobileMusicProviderDto.APPLE_MUSIC,
                            sessionId = "test-session",
                            state = MobileMusicPlaybackStateDto.PLAYING,
                            item = MobileMusicItemDto("track-2", "Drop Track", "Rider B"),
                            positionMilliseconds = 0uL,
                            durationMilliseconds = 180_000uL,
                            observedAtMs = SystemClock.elapsedRealtime().toULong(),
                            capabilities = MobileMusicCapabilitiesDto(false, true, true, true, false),
                        ),
                        kind = MobileMusicRideEventKindDto.ITEM_CHANGED,
                        monotonicAtMs = SystemClock.elapsedRealtime().toULong(),
                        wallClockAtMs = (startWallMs + 11_000L).toULong(),
                        clockUncertaintyMs = 0uL,
                    )
                }, done)
            }
            await<List<MobileRideMapCoreOutcomeDto>> { done ->
                runtime.submitLocationCallback(
                    samples = listOf(locationSample(40.0006, -105.0004, (startWallMs + 12_000L).toULong())),
                    receiptWallClockUnixMs = (startWallMs + 12_000L).toULong(),
                    completed = done,
                )
            }
            await<MobileRideMapCoreSnapshotDto> { done -> runtime.stop(done) }
            val savedSnapshot = await<MobileRideMapCoreSnapshotDto> { done -> runtime.save(done) }
            val savedUuid = UUID.fromString(savedSnapshot.rideId)
            val savedIdBytes = ByteBuffer.allocate(16)
                .putLong(savedUuid.mostSignificantBits)
                .putLong(savedUuid.leastSignificantBits)
                .array()

            val listLoaded = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading) listLoaded.countDown()
            }
            controller.setIncludeShortRides(true)
            assertTrue(awaitWithMainLooper(listLoaded, 10, TimeUnit.SECONDS))
            val ride = controller.state.rides.first { it.id.bytes.contentEquals(savedIdBytes) }

            val detailLoaded = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (controller.state.selected != null && !controller.state.loading) detailLoaded.countDown()
            }
            controller.select(ride)
            assertTrue(awaitWithMainLooper(detailLoaded, 10, TimeUnit.SECONDS))
            assertEquals("Unexpected detail error: ${controller.state.error}", null, controller.state.error)
            val loadedTimeline = checkNotNull(controller.state.detailTimeline) { "detailTimeline was null" }
            assertTrue("Expected non-empty detailTimeline points, ride points=${ride.summary.pointCount}", loadedTimeline.points.isNotEmpty())
            layoutAtPhoneSize(hostActivity, panel)

            val timelineView = tagged<RideDetailTimelineView>(panel, "ride_detail_timeline")
            val seekBar = tagged<SeekBar>(timelineView, "ride_detail_timeline_seekbar")
            val gapBadge = tagged<TextView>(timelineView, "ride_detail_cursor_gap")
            val event0 = tagged<View>(panel, "ride_map_music_event_0")
            val event1 = tagged<View>(panel, "ride_map_music_event_1")

            assertTrue("Expected initial cursor on track 0", event0.isSelected)
            assertFalse(event1.isSelected)
            assertNotNull(mapSurface.detailCursorMarker)

            // Scrub into the pause gap (between 2s and 12s).
            val lastElapsedMs = checkNotNull(timelineView.currentTimeline()).points.last().elapsedMs
            val gapTimestamp = ((lastElapsedMs.toLong() + 2_000L) / 2L)
                .coerceAtLeast(5_000L)
                .toInt()
            seekBar.progress = gapTimestamp
            assertEquals(View.VISIBLE, gapBadge.visibility)
            assertEquals(
                hostActivity.getString(R.string.ride_detail_cursor_gap),
                tagged<TextView>(timelineView, "ride_detail_cursor_speed").text.toString(),
            )

            // Scrub to end -> highlights track 1 and updates map cursor marker to last point.
            seekBar.progress = seekBar.max
            assertTrue("Expected track 1 highlighted at end of ride", event1.isSelected)
            assertFalse(event0.isSelected)
            val endMarker = checkNotNull(mapSurface.detailCursorMarker)
            assertEquals(40.0006, endMarker.latitude, 0.0002)
            assertEquals(-105.0004, endMarker.longitude, 0.0002)

            // Tap listening track 0 -> seeks cursor back to start, updates map marker, highlights track 0.
            assertTrue(event0.performClick())
            assertTrue(event0.isSelected)
            assertFalse(event1.isSelected)
            val startMarker = checkNotNull(mapSurface.detailCursorMarker)
            assertEquals(40.0000, startMarker.latitude, 0.0005)
            assertEquals(-105.0000, startMarker.longitude, 0.0005)
        } finally {
            cleanupRide(runtime)
            panel.dispose()
            runtime.close()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun fullRideTimelineHandlesOverTwoThousandPointsAndDelayedFirstFixLegacyOrigin() {
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = host.get()
        val runtime = RideMapRuntime(activity)
        try {
            assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
            cleanupRide(runtime)

            // Part A: Ride with 2,200 route points (>2,000 legacy cap) projects bounded full-ride timeline.
            val startWallMs = System.currentTimeMillis()
            await<MobileRideMapCoreSnapshotDto> { done ->
                runtime.startGpsRide(MobileMusicHistoryPolicyDto.HUMAN_READABLE, done)
            }
            val pointCount = 2_200
            val samples = (0 until pointCount).map { idx ->
                val sampleWall = (startWallMs + idx * 1_000L).toULong()
                locationSample(40.0 + idx * 0.0001, -105.0, sampleWall)
            }
            ShadowSystemClock.advanceBy(Duration.ofSeconds(pointCount.toLong()))
            val receiptMono = SystemClock.elapsedRealtime().toULong()
            val receiptWall = (startWallMs + pointCount * 1_000L).toULong()
            await<List<MobileRideMapCoreOutcomeDto>> { done ->
                runtime.submitLocationCallback(
                    samples = samples,
                    receiptMonotonicMs = receiptMono,
                    receiptWallClockUnixMs = receiptWall,
                    completed = done,
                )
            }
            await<MobileRideMapCoreSnapshotDto> { done -> runtime.stop(done) }
            val savedLong = await<MobileRideMapCoreSnapshotDto> { done -> runtime.save(done) }
            val longRideIdBytes = uuidBytes(savedLong.rideId)

            // Part B: Delayed-first-fix legacy ride (monotonic_created_at_ms = NULL, first GPS fix 60s after start).
            ShadowSystemClock.advanceBy(Duration.ofSeconds(10))
            val legacyStartWallMs = startWallMs + 3_000_000L
            await<MobileRideMapCoreSnapshotDto> { done ->
                runtime.startGpsRide(MobileMusicHistoryPolicyDto.HUMAN_READABLE, done)
            }
            ShadowSystemClock.advanceBy(Duration.ofSeconds(60))
            val firstFixWallMs = (legacyStartWallMs + 60_000L).toULong()
            await<List<MobileRideMapCoreOutcomeDto>> { done ->
                runtime.submitLocationCallback(
                    samples = listOf(locationSample(40.1000, -105.1000, firstFixWallMs)),
                    receiptMonotonicMs = SystemClock.elapsedRealtime().toULong(),
                    receiptWallClockUnixMs = firstFixWallMs,
                    completed = done,
                )
            }
            await<Unit> { done ->
                runtime.withCore({ core ->
                    core.recordMusicEvent(
                        snapshot = MobileMusicSnapshotDto(
                            provider = MobileMusicProviderDto.APPLE_MUSIC,
                            sessionId = "legacy-session",
                            state = MobileMusicPlaybackStateDto.PLAYING,
                            item = MobileMusicItemDto("legacy-1", "First Fix Track", "Artist One"),
                            positionMilliseconds = 0uL,
                            durationMilliseconds = 180_000uL,
                            observedAtMs = SystemClock.elapsedRealtime().toULong(),
                            capabilities = MobileMusicCapabilitiesDto(false, true, true, true, false),
                        ),
                        kind = MobileMusicRideEventKindDto.PLAY,
                        monotonicAtMs = SystemClock.elapsedRealtime().toULong(),
                        wallClockAtMs = firstFixWallMs,
                        clockUncertaintyMs = 0uL,
                    )
                }, done)
            }
            ShadowSystemClock.advanceBy(Duration.ofSeconds(10))
            val secondFixWallMs = (legacyStartWallMs + 70_000L).toULong()
            await<List<MobileRideMapCoreOutcomeDto>> { done ->
                runtime.submitLocationCallback(
                    samples = listOf(locationSample(40.1005, -105.1000, secondFixWallMs)),
                    receiptMonotonicMs = SystemClock.elapsedRealtime().toULong(),
                    receiptWallClockUnixMs = secondFixWallMs,
                    completed = done,
                )
            }
            await<Unit> { done ->
                runtime.withCore({ core ->
                    core.recordMusicEvent(
                        snapshot = MobileMusicSnapshotDto(
                            provider = MobileMusicProviderDto.APPLE_MUSIC,
                            sessionId = "legacy-session",
                            state = MobileMusicPlaybackStateDto.PLAYING,
                            item = MobileMusicItemDto("legacy-2", "Ten Seconds Track", "Artist Two"),
                            positionMilliseconds = 0uL,
                            durationMilliseconds = 180_000uL,
                            observedAtMs = SystemClock.elapsedRealtime().toULong(),
                            capabilities = MobileMusicCapabilitiesDto(false, true, true, true, false),
                        ),
                        kind = MobileMusicRideEventKindDto.ITEM_CHANGED,
                        monotonicAtMs = SystemClock.elapsedRealtime().toULong(),
                        wallClockAtMs = secondFixWallMs,
                        clockUncertaintyMs = 0uL,
                    )
                }, done)
            }
            await<MobileRideMapCoreSnapshotDto> { done -> runtime.stop(done) }
            val savedLegacy = await<MobileRideMapCoreSnapshotDto> { done -> runtime.save(done) }
            val legacyRideIdBytes = uuidBytes(savedLegacy.rideId)

            // Convert the saved delayed-first-fix ride into a legacy row by clearing monotonic_created_at_ms
            // and setting created_at_ms 60 seconds earlier than the first fix.
            val dbFile = activity.applicationContext.getDatabasePath("ride.sqlite")
            SQLiteDatabase.openDatabase(
                dbFile.absolutePath,
                null,
                SQLiteDatabase.OPEN_READWRITE or SQLiteDatabase.ENABLE_WRITE_AHEAD_LOGGING,
            ).use { sqlDb ->
                sqlDb.execSQL(
                    "UPDATE rides SET monotonic_created_at_ms = NULL, created_at_ms = ? WHERE id = ?",
                    arrayOf<Any>(legacyStartWallMs, savedLegacy.rideId),
                )
            }

            val controller = RideHistoryController(runtime) { legacyStartWallMs + 100_000L }
            val mapSurface = RecordingRideMapSurface(activity)
            val panel = RideHistoryPanel(activity, controller, runtime, mapSurface) {}
            activity.setContentView(panel)
            try {
                val listLoaded = CountDownLatch(1)
                controller.onChanged = {
                    panel.render()
                    if (!controller.state.loading) listLoaded.countDown()
                }
                controller.setIncludeShortRides(true)
                assertTrue(awaitWithMainLooper(listLoaded, 10, TimeUnit.SECONDS))

                val longRide = controller.state.rides.first { it.id.bytes.contentEquals(longRideIdBytes) }
                assertTrue(
                    "Expected >= $pointCount recorded points, got ${longRide.summary.pointCount}",
                    longRide.summary.pointCount >= pointCount.toULong(),
                )
                val longDetailLoaded = CountDownLatch(1)
                controller.onChanged = {
                    panel.render()
                    if (controller.state.selected?.id?.bytes?.contentEquals(longRideIdBytes) == true &&
                        !controller.state.loading
                    ) {
                        longDetailLoaded.countDown()
                    }
                }
                controller.select(longRide)
                assertTrue(awaitWithMainLooper(longDetailLoaded, 10, TimeUnit.SECONDS))
                val longPhotos = tagged<View>(panel, "ride_photo_section")
                panel.render()
                assertTrue(longPhotos === tagged<View>(panel, "ride_photo_section"))
                val longTimeline = checkNotNull(controller.state.detailTimeline)
                assertTrue("Expected bounded timeline <= 600 points, got ${longTimeline.points.size}", longTimeline.points.size <= 600)
                assertTrue(
                    "Expected full-ride duration >= 2_199_000 ms (no 2,000-point truncation), got ${longTimeline.totalDurationMs}",
                    longTimeline.totalDurationMs >= 2_199_000uL,
                )

                val legacyRide = controller.state.rides.first { it.id.bytes.contentEquals(legacyRideIdBytes) }
                val legacyDetailLoaded = CountDownLatch(1)
                controller.onChanged = {
                    panel.render()
                    if (controller.state.selected?.id?.bytes?.contentEquals(legacyRideIdBytes) == true &&
                        !controller.state.loading
                    ) {
                        legacyDetailLoaded.countDown()
                    }
                }
                controller.select(legacyRide)
                assertTrue(awaitWithMainLooper(legacyDetailLoaded, 10, TimeUnit.SECONDS))
                assertTrue(longPhotos !== tagged<View>(panel, "ride_photo_section"))
                tagged<View>(panel, "ride_photo_add")
                tagged<View>(panel, "ride_video_import_button")
                assertEquals(
                    "Legacy delayed-first-fix ride should align originWallClockMs to first fix",
                    firstFixWallMs,
                    controller.state.detailAnchorWallClockMs,
                )
                layoutAtPhoneSize(activity, panel)

                val timelineView = tagged<RideDetailTimelineView>(panel, "ride_detail_timeline")
                val seekBar = tagged<SeekBar>(timelineView, "ride_detail_timeline_seekbar")
                val event0 = tagged<View>(panel, "ride_map_music_event_0")
                val event1 = tagged<View>(panel, "ride_map_music_event_1")
                seekBar.progress = 0
                assertTrue("First Fix Track should highlight at elapsed 0", event0.isSelected)
                assertFalse(event1.isSelected)

                seekBar.progress = seekBar.max
                assertTrue("Ten Seconds Track should highlight at end of 10s timeline", event1.isSelected)
                assertFalse(event0.isSelected)
            } finally {
                panel.dispose()
            }
        } finally {
            cleanupRide(runtime)
            runtime.close()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun fullDatabaseRollupAggregatesAcrossMultiplePagesAndRespectsFilters() {
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = host.get()
        val runtime = RideMapRuntime(activity)
        try {
            assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
            cleanupRide(runtime)

            val pageLimit = mobileRideMapLimits().historyPageLimit.toInt()
            val addedRides = pageLimit + 5
            val baseWallMs = System.currentTimeMillis()
            var currentNowMs = baseWallMs + addedRides * 20_000L + 10_000L
            val controller = RideHistoryController(runtime) { currentNowMs }
            val mapSurface = RecordingRideMapSurface(activity)
            val panel = RideHistoryPanel(activity, controller, runtime, mapSurface) {}
            activity.setContentView(panel)
            try {
                val baselineLatch = CountDownLatch(1)
                controller.onChanged = {
                    if (!controller.state.loading) baselineLatch.countDown()
                }
                controller.setIncludeShortRides(true)
                assertTrue(awaitWithMainLooper(baselineLatch, 10, TimeUnit.SECONDS))
                val initialAllCount = controller.state.rollups[MobileRideHistoryPeriodDto.ALL_TIME]?.rideCount ?: 0u

                for (i in 0 until addedRides) {
                    val rideStartWall = (baseWallMs + i * 20_000L).toULong()
                    await<MobileRideMapCoreSnapshotDto> { done -> runtime.startGpsRide(completed = done) }
                    ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
                    await<List<MobileRideMapCoreOutcomeDto>> { done ->
                        runtime.submitLocationCallback(
                            samples = listOf(
                                locationSample(40.0, -105.0, rideStartWall),
                                locationSample(40.0005, -105.0, rideStartWall + 5_000uL),
                            ),
                            receiptMonotonicMs = SystemClock.elapsedRealtime().toULong(),
                            receiptWallClockUnixMs = rideStartWall + 5_000uL,
                            completed = done,
                        )
                    }
                    await<MobileRideMapCoreSnapshotDto> { done -> runtime.stop(done) }
                    await<MobileRideMapCoreSnapshotDto> { done -> runtime.save(done) }
                }

                val loaded = CountDownLatch(1)
                controller.onChanged = {
                    panel.render()
                    if (!controller.state.loading) loaded.countDown()
                }
                controller.refresh()
                assertTrue(awaitWithMainLooper(loaded, 15, TimeUnit.SECONDS))
                layoutAtPhoneSize(activity, panel)

                val expectedTotal = initialAllCount + addedRides.toUInt()
                assertEquals(pageLimit, controller.state.rides.size)
                assertNotNull("Expected pagination cursor when total rides ($expectedTotal) > page limit ($pageLimit)", controller.state.nextCursor)
                assertEquals(
                    expectedTotal,
                    controller.state.rollups[MobileRideHistoryPeriodDto.ALL_TIME]?.rideCount,
                )
                tagged<Button>(panel, "ride_history_period_all").performClick()
                assertEquals(expectedTotal.toString(), tagged<TextView>(panel, "ride_history_rollup_count").text.toString())

                // Verify active search filter narrows the DB rollup cleanly.
                val filtered = CountDownLatch(1)
                controller.onChanged = {
                    panel.render()
                    if (!controller.state.loading) filtered.countDown()
                }
                controller.setSearch("nonexistent-wheel-query")
                assertTrue(awaitWithMainLooper(filtered, 10, TimeUnit.SECONDS))
                assertEquals("0", tagged<TextView>(panel, "ride_history_rollup_count").text.toString())
            } finally {
                panel.dispose()
            }
        } finally {
            cleanupRide(runtime)
            runtime.close()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun garageFlushAndReconnectWorkWithoutAnActivityOrPicker() {
        val runtime = (org.robolectric.RuntimeEnvironment.getApplication() as LocalTestApplication).rides
        val replay = productionReplayPresentation()
        val session = checkNotNull(replay.session)
        val id = UUID.randomUUID().toString()
        val board = replay.copy(
            link = fixtureLink(session.copy(
                connection = session.connection.copy(
                    readiness = MobileConnectionReadinessDto.VERIFIED,
                    token = checkNotNull(session.connection.token).copy(platformIdentifier = id),
                ),
            )),
            telemetry = checkNotNull(replay.telemetry).copy(
                atMs = MobileMonotonicMillisDto(1_000uL),
                batteryLevelReported = BatteryLevelReading(
                    BatteryLevel(0u), MobileValueSourceDto.REPORTED, MobileValueQualityDto.KNOWN,
                    MobileVerificationStatusDto.HARDWARE_VERIFIED,
                ),
                batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(1_000uL),
                voltage = null,
            ),
        )
        fun stored() = await<List<MobileGarageVehicleDto>> { done ->
            runtime.withDatabase({ it.listGarageVehicles() }, done)
        }.single { it.platformIdentifier == id }
        try {
            CutoutSessionStateHandle().use { state ->
                runtime.recordGarageSnapshot(board, state, 10_000uL, 1_000uL)
                runtime.recordGarageSnapshot(BlePresentation(), state, 10_010uL, 1_010uL)
                runtime.recordGarageSnapshot(BlePresentation(), state, 10_020uL, 1_020uL)
                val disconnected = stored()
                assertEquals(0.toUByte(), disconnected.lastBatteryPercent)
                assertEquals(10_000uL, disconnected.batteryObservedAtMs)
                assertEquals(10_010uL, disconnected.lastConnectedAtMs)
                runtime.recordGarageSnapshot(board, state, 10_030uL, 1_030uL)
                assertEquals(10_030uL, stored().lastConnectedAtMs)
                var rows = emptyList<MobileGarageVehicleDto>()
                runtime.observeGarageChanges { rows = it }.use {
                    await<Boolean> { done -> runtime.submitGarage(MobileGarageCommand.Rename(id, "  Wheel  "), done) }
                    assertEquals("Wheel", rows.single { it.platformIdentifier == id }.nickname)
                    await<Boolean> { done -> runtime.submitGarage(MobileGarageCommand.Remove(id), done) }
                    runtime.recordGarageSnapshot(BlePresentation(), state, 10_040uL, 1_040uL)
                    await<Boolean> { done -> runtime.submitGarage(MobileGarageCommand.Refresh, done) }
                    assertTrue(rows.none { it.platformIdentifier == id })
                }
            }
        } finally {
            await<Unit> { done -> runtime.withDatabase({ it.removeGarageVehicle(id) }, done) }
        }
    }

    @Test
    fun garageReadingAgeHandlesZeroAndNullWithoutFallbackOrRenderTimeRestamping() {
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = host.get()
        val runtime = RideMapRuntime(activity)
        val vescId = "VV:EE:SS:CC:00:01"
        try {
            assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
            val nowMs = 1_800_000_000_000L
            val savedEarlier = activity.getString(R.string.garage_saved_earlier)
            assertEquals(savedEarlier, formatGarageReadingAge(activity, null, nowMs))
            assertEquals(savedEarlier, formatGarageReadingAge(activity, 0uL, nowMs))

            val nullAgeId = "AA:BB:CC:DD:EE:90"
            val zeroAgeId = "AA:BB:CC:DD:EE:91"
            val panel = DevicePickerPanel(
                context = activity,
                onScan = {},
                onOpenSettings = {},
                onConnect = {},
                nowWallClockMs = { nowMs },
            )
            activity.setContentView(panel)
            panel.setGarageVehicles(
                listOf(
                    MobileGarageVehicleDto(
                        platformIdentifier = nullAgeId,
                        displayName = "Null Observed Wheel",
                        nickname = null,
                        vehicleKind = MobileVehicleKindDto.ELECTRIC_UNICYCLE,
                        lastConnectedAtMs = nowMs.toULong(),
                        lastBatteryPercent = 65u,
                        lastVoltageMv = null,
                        lastOdometerMm = null,
                        batteryObservedAtMs = null,
                    ),
                    MobileGarageVehicleDto(
                        platformIdentifier = zeroAgeId,
                        displayName = "Zero Observed Wheel",
                        nickname = null,
                        vehicleKind = MobileVehicleKindDto.ONEWHEEL,
                        lastConnectedAtMs = nowMs.toULong(),
                        lastBatteryPercent = null,
                        lastVoltageMv = 62_400u,
                        lastOdometerMm = null,
                        batteryObservedAtMs = 0uL,
                    ),
                ),
            )
            panel.render(BlePresentation(), permitted = true, enabled = true, hasScanned = false)
            layoutAtPhoneSize(activity, panel)

            val nullAgeText = tagged<TextView>(panel, "picker_garage_battery:$nullAgeId").text.toString()
            val zeroAgeText = tagged<TextView>(panel, "picker_garage_battery:$zeroAgeId").text.toString()
            assertTrue("Expected 'Saved earlier' without lastConnectedAtMs fallback, got '$nullAgeText'", nullAgeText.contains(savedEarlier))
            assertFalse("Must not fall back to lastConnectedAtMs", nullAgeText.contains(activity.getString(R.string.garage_saved_just_now)))
            assertTrue("Expected 'Saved earlier' for 0uL timestamp, got '$zeroAgeText'", zeroAgeText.contains(savedEarlier))

            // Verify Rust garage snapshot tracking does not restamp on re-render or disconnect,
            // and stamps batteryObservedAtMs for voltage-only vehicles when fresh voltage arrives.
            val replay = productionReplayPresentation()
            val replaySession = checkNotNull(replay.session)
            val baseToken = checkNotNull(replaySession.connection.token)
            val voltageOnlySample = replay.copy(
                link = fixtureLink(replaySession.copy(
                    connection = replaySession.connection.copy(
                        token = baseToken.copy(platformIdentifier = vescId),
                        readiness = MobileConnectionReadinessDto.VERIFIED,
                    ),
                    identity = checkNotNull(replaySession.identity).copy(
                        vehicleKind = MobileVehicleKindDto.ESKATE,
                    ),
                )),
                telemetry = checkNotNull(replay.telemetry).copy(
                    atMs = MobileMonotonicMillisDto(1_000uL),
                    batteryLevelReported = null,
                    batteryLevelEstimated = null,
                    voltage = VoltageReading(
                        Voltage(50_400),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                ),
            )

            val obs1 = checkNotNull(garageObservationForPresentation(voltageOnlySample, 10_000uL, 1_500uL))
            val obs2 = checkNotNull(garageObservationForPresentation(voltageOnlySample, 45_000uL, 2_000uL))
            val (outcomes, savedVehicles) = await<Pair<List<MobileGarageRecordOutcomeDto>, List<MobileGarageVehicleDto>>> { done ->
                runtime.withDatabase({ db ->
                    runCatching { db.removeGarageVehicle(vescId) }
                    runCatching { db.removeGarageVehicle("coalesce-wheel") }
                    val recorder = db.garageSnapshotRecorder()
                    val o1 = recorder.recordObservation(obs1)
                    // Re-rendering retained snapshot later (same telemetry atMs = 1_000uL) must NOT restamp batteryObservedAtMs.
                    val o2 = recorder.recordObservation(obs2)
                    // Disconnect later must update lastConnectedAtMs without restamping batteryObservedAtMs.
                    val o3 = recorder.disconnect(90_000uL, 5_000uL)
                    listOf(o1, o2, o3) to db.listGarageVehicles()
                }, done)
            }
            val (out1, out2, out3) = Triple(outcomes[0], outcomes[1], outcomes[2])
            val rec1 = (out1 as? MobileGarageRecordOutcomeDto.Recorded)?.record
            assertNotNull(rec1)
            assertEquals(10_000uL, rec1?.batteryObservedAtMs)
            assertEquals(50_400u, rec1?.lastVoltageMv)
            assertEquals(null, rec1?.lastBatteryPercent)
            assertEquals(MobileGarageRecordOutcomeDto.Unchanged, out2)
            val rec3 = (out3 as? MobileGarageRecordOutcomeDto.Recorded)?.record
            assertNotNull(rec3)
            assertEquals(10_000uL, rec3?.batteryObservedAtMs)
            assertEquals(90_000uL, rec3?.lastConnectedAtMs)
            val savedVesc = savedVehicles.first { it.platformIdentifier == vescId }
            assertEquals(null, savedVesc.lastBatteryPercent)
            assertEquals(50_400u, savedVesc.lastVoltageMv)
            assertEquals(10_000uL, savedVesc.batteryObservedAtMs)
            assertEquals(90_000uL, savedVesc.lastConnectedAtMs)

            // Coalesced voltage + speed delta must keep unchanged battery %, and subsequent speed-only delta
            // must not advance batteryObservedAtMs or wipe voltage.
            val bothInitial = replay.copy(
                link = fixtureLink(replaySession.copy(
                    connection = replaySession.connection.copy(
                        token = baseToken.copy(platformIdentifier = "coalesce-wheel"),
                        readiness = MobileConnectionReadinessDto.VERIFIED,
                    ),
                )),
                telemetry = checkNotNull(replay.telemetry).copy(
                    atMs = MobileMonotonicMillisDto(2_000uL),
                    voltageObservedAtMs = MobileMonotonicMillisDto(2_000uL),
                    batteryLevelReportedObservedAtMs = MobileMonotonicMillisDto(1_900uL),
                    batteryLevelReported = BatteryLevelReading(
                        BatteryLevel(80u),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                    voltage = VoltageReading(
                        Voltage(84_000),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                ),
            )
            val battery = checkNotNull(garageObservationForPresentation(bothInitial, 100_000uL, 2_200uL))
            assertEquals(1_900uL, battery.batteryObservedAtMs)
            val expired = bothInitial.copy(
                telemetry = checkNotNull(bothInitial.telemetry).copy(
                    atMs = MobileMonotonicMillisDto(4_000uL),
                    batteryLevelEstimated = null,
                ),
            )
            val stale = checkNotNull(garageObservationForPresentation(expired, 102_000uL, 4_000uL))
            assertNull(stale.batteryPercent)
            assertFalse(stale.batteryFresh)
            val coalescedVoltageAndSpeed = bothInitial.copy(
                telemetry = checkNotNull(bothInitial.telemetry).copy(
                    atMs = MobileMonotonicMillisDto(2_800uL),
                    voltageObservedAtMs = MobileMonotonicMillisDto(2_600uL),
                    voltage = VoltageReading(
                        Voltage(83_500),
                        MobileValueSourceDto.REPORTED,
                        MobileValueQualityDto.KNOWN,
                        MobileVerificationStatusDto.HARDWARE_VERIFIED,
                    ),
                ),
            )
            val speedOnlyAfterVoltage = coalescedVoltageAndSpeed.copy(
                telemetry = checkNotNull(coalescedVoltageAndSpeed.telemetry).copy(
                    atMs = MobileMonotonicMillisDto(3_000uL),
                ),
            )
            val coalesceOutcomes = await<List<MobileGarageRecordOutcomeDto>> { done ->
                runtime.withDatabase({ db ->
                    val recorder = db.garageSnapshotRecorder()
                    val c1 = recorder.recordObservation(checkNotNull(garageObservationForPresentation(bothInitial, 100_000uL, 2_200uL)))
                    val c2 = recorder.recordObservation(checkNotNull(garageObservationForPresentation(coalescedVoltageAndSpeed, 110_000uL, 2_900uL)))
                    val c3 = recorder.recordObservation(checkNotNull(garageObservationForPresentation(speedOnlyAfterVoltage, 120_000uL, 3_100uL)))
                    val c4 = recorder.disconnect(125_000uL, 4_000uL)
                    listOf(c1, c2, c3, c4)
                }, done)
            }
            val cRec1 = (coalesceOutcomes[0] as? MobileGarageRecordOutcomeDto.Recorded)?.record
            assertEquals(80.toUByte(), cRec1?.lastBatteryPercent)
            assertEquals(84_000u, cRec1?.lastVoltageMv)
            assertEquals(MobileGarageRecordOutcomeDto.Unchanged, coalesceOutcomes[1])
            assertEquals(MobileGarageRecordOutcomeDto.Unchanged, coalesceOutcomes[2])
            val cRec4 = (coalesceOutcomes[3] as? MobileGarageRecordOutcomeDto.Recorded)?.record
            assertEquals(80.toUByte(), cRec4?.lastBatteryPercent)
            assertEquals(83_500u, cRec4?.lastVoltageMv)
            assertEquals(110_000uL, cRec4?.batteryObservedAtMs)
        } finally {
            try {
                await<Unit> { done ->
                    runtime.withDatabase({ db ->
                        runCatching { db.removeGarageVehicle(vescId) }
                        runCatching { db.removeGarageVehicle("coalesce-wheel") }
                    }, done)
                }
            } catch (_: Exception) {
                // Best-effort shared test database cleanup.
            }
            runtime.close()
            host.pause().stop().destroy()
        }
    }

    private fun uuidBytes(id: String): ByteArray {
        val uuid = UUID.fromString(id)
        return ByteBuffer.allocate(16)
            .putLong(uuid.mostSignificantBits)
            .putLong(uuid.leastSignificantBits)
            .array()
    }

    private fun cleanupRide(runtime: RideMapRuntime) {
        val current = try {
            await<MobileRideMapCoreSnapshotDto?> { done ->
                runtime.withCore({ it.currentSnapshot(SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()) }, done)
            }
        } catch (_: Exception) {
            null
        } ?: return
        if (current.state == MobileRideLifecycleStateDto.ACTIVE || current.state == MobileRideLifecycleStateDto.PAUSED) {
            try {
                await<MobileRideMapCoreSnapshotDto> { done -> runtime.stop(done) }
            } catch (_: Exception) {
                // Best-effort cleanup.
            }
        }
        val afterStop = try {
            await<MobileRideMapCoreSnapshotDto?> { done ->
                runtime.withCore({ it.currentSnapshot(SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()) }, done)
            }
        } catch (_: Exception) {
            null
        }
        if (afterStop != null && MobileRideEventDto.DISCARD in afterStop.allowedActions) {
            try {
                await<MobileRideMapCoreSnapshotDto> { done -> runtime.discard(done) }
            } catch (_: Exception) {
                // Best-effort cleanup.
            }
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
    fun devicePickerDeduplicatesGarageVehiclesFromNearbyRows() {
        val activityController = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = activityController.get()
        val panel = DevicePickerPanel(
            context = activity,
            onScan = {},
            onOpenSettings = {},
            onConnect = {},
        )
        activity.setContentView(panel)

        fun nearbyDevice(id: String, name: String): NearbyPev {
            val parsed = UUID.fromString("6E400001-B5A3-F393-E0A9-E50E24DCCA9E")
            val uuidBytes = ByteBuffer.allocate(16)
                .putLong(parsed.mostSignificantBits)
                .putLong(parsed.leastSignificantBits)
                .array()
            val candidate = mobileDiscoveryCandidateFromAdvertisement(
                id,
                name,
                listOf(DiscoveryServiceUuid(uuidBytes)),
            )
            return NearbyPev(id, candidate.displayName, -58, candidate.isPickerCandidate, candidate, name)
        }

        val savedId = "AA:BB:CC:DD:EE:10"
        val otherId = "AA:BB:CC:DD:EE:20"
        val presentation = BlePresentation(
            devices = listOf(
                nearbyDevice(savedId, "VESC BLE UART"),
                nearbyDevice(otherId, "VESC BLE UART 2"),
            ),
        )
        panel.render(presentation, permitted = true, enabled = true, hasScanned = true)
        layoutAtPhoneSize(activity, panel)
        assertTrue(viewTree(panel).any { it.tag == "picker_row:$savedId" })
        assertTrue(viewTree(panel).any { it.tag == "picker_row:$otherId" })

        val garageVehicle = MobileGarageVehicleDto(
            platformIdentifier = savedId,
            displayName = "VESC BLE UART",
            nickname = "Float Board",
            vehicleKind = MobileVehicleKindDto.ONEWHEEL,
            lastConnectedAtMs = 1_800_000_000_000uL,
            lastBatteryPercent = 82u,
            lastVoltageMv = 60_300u,
            lastOdometerMm = 92_100_000u,
            batteryObservedAtMs = 1_800_000_000_000uL,
        )
        panel.setGarageVehicles(listOf(garageVehicle))
        layoutAtPhoneSize(activity, panel)

        assertTrue(tagged<View>(panel, "picker_garage_nav").performClick())
        layoutAtPhoneSize(activity, panel)
        assertTrue(viewTree(panel).any { it.tag == "picker_garage_row:$savedId" })

        assertTrue(tagged<View>(panel, "nested.back").performClick())
        assertTrue(tagged<View>(panel, "picker_scan_nav").performClick())
        layoutAtPhoneSize(activity, panel)
        assertFalse(viewTree(panel).any { it.tag == "picker_row:$savedId" })
        assertTrue(viewTree(panel).any { it.tag == "picker_row:$otherId" })
        assertEquals(View.GONE, tagged<View>(panel, "picker_recovery").visibility)
    }

    private fun layoutAtPhoneSize(context: Context, view: View) {
        val density = context.resources.displayMetrics.density
        val w = (393 * density).toInt()
        val h = (852 * density).toInt()
        view.measure(
            View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(h, View.MeasureSpec.EXACTLY),
        )
        view.layout(0, 0, w, h)
    }

    private fun <T> await(start: ((Result<T>) -> Unit) -> Unit): T {
        val latch = CountDownLatch(1)
        val result = AtomicReference<Result<T>?>()
        start { result.set(it); latch.countDown() }
        check(awaitWithMainLooper(latch, 15, TimeUnit.SECONDS)) { "Async database callback timed out" }
        return checkNotNull(result.get()).getOrThrow()
    }

    private fun findTag(root: View, tag: String): View? = viewTree(root).firstOrNull { it.tag == tag }

    private inline fun <reified T : View> tagged(root: View, tag: String): T =
        findTag(root, tag) as? T ?: error("Missing ${T::class.java.simpleName} tagged $tag")

    private class RecordingRideMapSurface(context: Context) : FrameLayout(context), RideMapSurface {
        var detailCursorMarker: LatLng? = null
        override val view: View get() = this
        override var onViewportChanged: ((MobileGeoBoundsDto) -> Unit)? = null
        override var onChargingSpotSelected: ((String) -> Unit)? = null
        override fun show(projection: MobileRideMapRouteProjectionDto) = Unit
        override fun showCurrentLocation(latitude: Double, longitude: Double) = Unit
        override fun showDetailCursorMarker(latitude: Double, longitude: Double) {
            detailCursorMarker = LatLng(latitude, longitude)
        }
        override fun clearDetailCursorMarker() {
            detailCursorMarker = null
        }
        override fun clearRoute() {
            clearDetailCursorMarker()
        }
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
