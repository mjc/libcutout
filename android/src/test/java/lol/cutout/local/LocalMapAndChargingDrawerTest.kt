package lol.cutout.local

import android.app.Activity
import android.content.Context
import android.content.DialogInterface
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.LayerDrawable
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.TextView
import lol.cutout.AndroidChargingClient
import lol.cutout.ChargingMapPanel
import lol.cutout.CutoutUi
import lol.cutout.R
import lol.cutout.RideMapPanel
import lol.cutout.RideMapRuntime
import lol.cutout.ChargingMapPanel
import lol.cutout.RideMapSurface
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
import org.robolectric.shadows.ShadowDialog
import org.robolectric.shadows.ShadowSystemClock
import uniffi.cutout_mobile_ffi.MobileChargingConnectorDto
import uniffi.cutout_mobile_ffi.MobileChargingCostDto
import uniffi.cutout_mobile_ffi.MobileChargingInputDto
import uniffi.cutout_mobile_ffi.MobileChargingSpotDto
import uniffi.cutout_mobile_ffi.MobileChargingSupplyDto
import uniffi.cutout_mobile_ffi.MobileGeoBoundsDto
import uniffi.cutout_mobile_ffi.MobileMapCoordinateDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto
import uniffi.cutout_mobile_ffi.MobileRideEventDto
import uniffi.cutout_mobile_ffi.MobileRideLifecycleStateDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreOutcomeDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSnapshotDto
import uniffi.cutout_mobile_ffi.MobileRideMapRouteProjectionDto
import java.time.Duration
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalMapAndChargingDrawerTest {
    @Test
    fun conflictSummariesKeepPowerAndAccessDifferencesVisibleWhenOutletCountsMatch() {
        val host = Robolectric.buildActivity(Activity::class.java).setup().visible()
        val activity = host.get()
        val runtime = RideMapRuntime(activity)
        val client = AndroidChargingClient(activity, runtime)
        val panel = ChargingMapPanel(activity, client, FakeMapSurface(activity), {})
        try {
            val local = MobileChargingInputDto(
                coordinate = MobileMapCoordinateDto(40.0, -105.0),
                accessNote = "West wall", cost = MobileChargingCostDto.FREE,
                name = "Creekside", venue = null, hours = "Dawn to dusk", terms = null, price = null,
                supplies = listOf(MobileChargingSupplyDto(120u, listOf(MobileChargingConnectorDto.Nema515), 2u)),
            )
            val remote = local.copy(
                supplies = listOf(MobileChargingSupplyDto(240u, listOf(MobileChargingConnectorDto.Unknown), 2u)),
                hours = "Closed at dusk",
            )
            val yourEdit = panel.compactConflictSummary(local)
            val community = panel.compactConflictSummary(remote)
            assertTrue(yourEdit.contains("120 V"))
            assertTrue(community.contains("240 V"))
            assertTrue(yourEdit.contains("Dawn to dusk"))
            assertTrue(community.contains("Closed at dusk"))
            assertTrue(yourEdit.contains("Creekside"))
            assertFalse(yourEdit == community)
        } finally {
            panel.dispose()
            client.close()
            runtime.close()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun liveMapRecordingControlsMeetFiftySixDpTargetAndPreserveActionsAndDialogs() {
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = host.get()
        val runtime = RideMapRuntime(activity)
        val charging = AndroidChargingClient(activity, runtime)
        val panel = RideMapPanel(
            activity,
            runtime,
            charging,
            onRequestLocation = {},
            onExport = {},
            mapSurfaceFactory = { FakeMapSurface(it) },
        )
        activity.setContentView(panel)
        val ui = CutoutUi(activity)
        val minTargetPx = ui.dp(56)
        val minGapPx = ui.dp(12)
        try {
            assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
            shadowOf(activity.mainLooper).idle()
            layoutPanel(panel)

            val start = checkNotNull(panel.findViewWithTag<Button>("ride_map_action_start"))
            assertTrue("Start button must be at least 56dp tall", start.height >= minTargetPx)
            assertTrue("Start minimumHeight must be at least 56dp", start.minimumHeight >= minTargetPx)

            assertTrue(start.performClick())
            val active = await<MobileRideMapCoreSnapshotDto?> { done -> runtime.withCore({ it.currentSnapshot(now()) }, done) }
            assertEquals(MobileRideLifecycleStateDto.ACTIVE, active?.state)
            shadowOf(activity.mainLooper).idle()
            layoutPanel(panel)

            val pause = checkNotNull(panel.findViewWithTag<Button>("ride_map_action_pause"))
            val stopWhileActive = checkNotNull(panel.findViewWithTag<Button>("ride_map_action_stop"))
            assertTrue("Pause button must be at least 56dp tall", pause.height >= minTargetPx)
            assertTrue("Stop button must be at least 56dp tall", stopWhileActive.height >= minTargetPx)
            assertTrue("Pause and Stop must have generous spacing", stopWhileActive.left - pause.right >= minGapPx)

            assertTrue(pause.performClick())
            val paused = await<MobileRideMapCoreSnapshotDto?> { done -> runtime.withCore({ it.currentSnapshot(now()) }, done) }
            assertEquals(MobileRideLifecycleStateDto.PAUSED, paused?.state)
            shadowOf(activity.mainLooper).idle()
            layoutPanel(panel)

            val resume = checkNotNull(panel.findViewWithTag<Button>("ride_map_action_resume"))
            val stopWhilePaused = checkNotNull(panel.findViewWithTag<Button>("ride_map_action_stop"))
            assertTrue("Resume button must be at least 56dp tall", resume.height >= minTargetPx)
            assertTrue("Stop button must be at least 56dp tall", stopWhilePaused.height >= minTargetPx)

            assertTrue(stopWhilePaused.performClick())
            val stopped = await<MobileRideMapCoreSnapshotDto?> { done -> runtime.withCore({ it.currentSnapshot(now()) }, done) }
            assertEquals(MobileRideLifecycleStateDto.STOPPED, stopped?.state)
            shadowOf(activity.mainLooper).idle()
            layoutPanel(panel)

            val save = checkNotNull(panel.findViewWithTag<Button>("ride_map_action_save"))
            val backToMap = checkNotNull(panel.findViewWithTag<Button>("ride_map_action_back_to_map"))
            val discard = checkNotNull(panel.findViewWithTag<Button>("ride_map_action_discard"))
            assertTrue("Save button must be at least 56dp tall", save.height >= minTargetPx)
            assertTrue("Back to Map button must be at least 56dp tall", backToMap.height >= minTargetPx)
            assertTrue("Discard button must be at least 56dp tall", discard.height >= minTargetPx)
            assertTrue("Finish ride actions must have generous vertical spacing", backToMap.top - save.bottom >= minGapPx && discard.top - backToMap.bottom >= minGapPx)

            assertTrue(discard.performClick())
            val confirmation = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            assertTrue(confirmation.isShowing)
            confirmation.getButton(DialogInterface.BUTTON_POSITIVE).performClick()
            shadowOf(activity.mainLooper).idle()
            assertNull(await<MobileRideMapCoreSnapshotDto?> { done -> runtime.withCore({ it.currentSnapshot(now()) }, done) })
        } finally {
            cleanupRide(runtime)
            shadowOf(activity.mainLooper).idle()
            panel.onHostDestroy()
            charging.close()
            runtime.close()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun chargingPinOrListRowOpensDetailInOneTapAndPreservesSelectionAndOfflineDraft() {
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = host.get()
        val runtime = RideMapRuntime(activity)
        val charging = AndroidChargingClient(activity, runtime)
        var mapSurface: FakeMapSurface? = null
        val panel = RideMapPanel(
            activity,
            runtime,
            charging,
            onRequestLocation = {},
            onExport = {},
            mapSurfaceFactory = { FakeMapSurface(it).also { surface -> mapSurface = surface } },
        )
        activity.setContentView(panel)
        var createdSpotId: String? = null
        var createdRevision = 0uL
        try {
            assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
            val receipt = await<uniffi.cutout_mobile_ffi.MobileChargingWriteReceiptDto> { done ->
                charging.withDatabase({ db ->
                    db.saveChargingSpot(
                        MobileChargingInputDto(
                            coordinate = MobileMapCoordinateDto(40.7128, -74.0060),
                            accessNote = "Beside the west picnic shelter",
                            cost = MobileChargingCostDto.FREE,
                            name = "Creekside plaza",
                            venue = null,
                            hours = null,
                            terms = null,
                            price = null,
                            supplies = listOf(
                                MobileChargingSupplyDto(
                                    voltageVolts = 120u,
                                    connectors = listOf(MobileChargingConnectorDto.Nema515),
                                    outletCount = 2u,
                                ),
                            ),
                        ),
                    )
                }, done)
            }
            createdSpotId = receipt.id
            createdRevision = receipt.localRevision

            assertTrue(panel.findViewWithTag<Button>("ride_map_mode_charging").performClick())
            panel.setActive(true)
            shadowOf(activity.mainLooper).idle()
            mapSurface?.onViewportChanged?.invoke(MobileGeoBoundsDto(40.70, 40.73, -74.02, -73.99))
            await<Unit> { done -> charging.withDatabase({ }, done) }
            shadowOf(activity.mainLooper).idle()
            layoutPanel(panel)

            val drawer = checkNotNull(panel.findViewWithTag<View>("charging_bottom_drawer"))
            val row = checkNotNull(drawer.findViewWithTag<View>("charging_spot_row_${receipt.id}"))
            val rowText = collectText(row).joinToString(" ")
            assertTrue("Row should show spot name", rowText.contains("Creekside plaza"))
            assertTrue("Row should show outlet count", rowText.contains("2 outlets"))

            // One tap on map pin opens Detail directly and centers map without intermediate popup.
            mapSurface?.onChargingSpotSelected?.invoke(receipt.id)
            await<Unit> { done -> charging.withDatabase({ }, done) }
            shadowOf(activity.mainLooper).idle()
            assertNull("No intermediate popup card should block one-tap detail", mapSurface?.lastPopup)
            assertNotNull("Map must center cleanly on selected spot", mapSurface?.lastCenteredPoint)

            val detailDialog = checkNotNull(ShadowDialog.getLatestDialog())
            assertTrue(detailDialog.isShowing)
            val detailDecor = checkNotNull(detailDialog.window?.decorView)
            val detailTexts = collectText(detailDecor).joinToString(" ")
            assertTrue(detailTexts.contains("Beside the west picnic shelter"))
            assertTrue(detailTexts.contains(activity.getString(R.string.charging_last_report_unknown)))
            assertNotNull(detailDecor.findViewWithTag<Button>("charging_detail_edit"))

            // System Back dismisses detail while preserving selection in drawer.
            assertTrue(panel.handleBack())
            shadowOf(activity.mainLooper).idle()
            assertFalse(detailDialog.isShowing)
            val restoredRow = checkNotNull(panel.findViewWithTag<View>("charging_spot_row_${receipt.id}"))
            assertTrue("Selected spot row should remain selected on return", restoredRow.isSelected)

            // Editor draft survives cancel and reopen + saveUiState/restoreUiState.
            val addButton = checkNotNull(panel.findViewWithTag<Button>("charging_drawer_add_spot"))
            assertTrue(addButton.performClick())
            shadowOf(activity.mainLooper).idle()
            val editorDialog = checkNotNull(ShadowDialog.getLatestDialog())
            val editorDecor = checkNotNull(editorDialog.window?.decorView)
            editorDecor.findViewWithTag<EditText>("charging_editor_name").setText("Offline Draft Spot")
            editorDecor.findViewWithTag<EditText>("charging_editor_access_note").setText("Behind oak tree")
            assertTrue(editorDecor.findViewWithTag<Button>("charging_editor_cancel").performClick())
            shadowOf(activity.mainLooper).idle()

            assertTrue(addButton.performClick())
            shadowOf(activity.mainLooper).idle()
            val reopenedDecor = checkNotNull(checkNotNull(ShadowDialog.getLatestDialog()).window?.decorView)
            assertEquals("Offline Draft Spot", reopenedDecor.findViewWithTag<EditText>("charging_editor_name").text.toString())
            assertEquals("Behind oak tree", reopenedDecor.findViewWithTag<EditText>("charging_editor_access_note").text.toString())
            assertEquals(View.VISIBLE, reopenedDecor.findViewWithTag<View>("charging_editor_draft_banner").visibility)

            val savedBundle = panel.saveUiState()
            assertTrue(reopenedDecor.findViewWithTag<Button>("charging_editor_cancel").performClick())
            shadowOf(activity.mainLooper).idle()

            val restoredPanel = RideMapPanel(
                activity,
                runtime,
                charging,
                onRequestLocation = {},
                onExport = {},
                mapSurfaceFactory = { FakeMapSurface(it) },
            )
            restoredPanel.restoreUiState(savedBundle)
            shadowOf(activity.mainLooper).idle()
            val restoredEditorDecor = checkNotNull(checkNotNull(ShadowDialog.getLatestDialog()).window?.decorView)
            assertEquals("Offline Draft Spot", restoredEditorDecor.findViewWithTag<EditText>("charging_editor_name").text.toString())
            assertEquals("Behind oak tree", restoredEditorDecor.findViewWithTag<EditText>("charging_editor_access_note").text.toString())
            restoredPanel.onHostDestroy()
        } finally {
            createdSpotId?.let { id ->
                try {
                    await<Unit> { done ->
                        charging.withDatabase({ db -> db.withdrawChargingSpot(id, createdRevision); Unit }, done)
                    }
                } catch (_: Exception) {
                    // Best-effort cleanup.
                }
            }
            cleanupRide(runtime)
            shadowOf(activity.mainLooper).idle()
            panel.onHostDestroy()
            charging.close()
            runtime.close()
            host.pause().stop().destroy()
        }
    }

    @Test
    fun liveMapShowsOpaqueBottomDrawerAndFiftySixDpRecenterAboveDrawer() {
        for (dark in listOf(false, true)) {
            val host = Robolectric.buildActivity(Activity::class.java).setup()
            val activity = host.get()
            val context = configuredContext(activity, dark)
            val runtime = RideMapRuntime(context)
            val charging = AndroidChargingClient(context, runtime)
            val panel = RideMapPanel(
                context,
                runtime,
                charging,
                onRequestLocation = {},
                onExport = {},
                mapSurfaceFactory = { FakeMapSurface(it) },
            )
            activity.setContentView(panel)
            val ui = CutoutUi(context)
            val minTargetPx = ui.dp(56)
            try {
                assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
                shadowOf(activity.mainLooper).idle()

                await<MobileRideMapCoreSnapshotDto> { done -> runtime.startGpsRide(completed = done) }
                val baseWallMs = System.currentTimeMillis()
                await<List<MobileRideMapCoreOutcomeDto>> { done ->
                    runtime.submitLocationCallback(
                        samples = listOf(sample(40.7128, -74.0060, baseWallMs.toULong())),
                        completed = done,
                    )
                }
                ShadowSystemClock.advanceBy(Duration.ofSeconds(10))
                await<List<MobileRideMapCoreOutcomeDto>> { done ->
                    runtime.submitLocationCallback(
                        samples = listOf(sample(40.7138, -74.0050, (baseWallMs + 10_000L).toULong())),
                        completed = done,
                    )
                }
                shadowOf(activity.mainLooper).idle()
                await<Unit> { done -> runtime.withCore({ }, done) }
                shadowOf(activity.mainLooper).idle()
                layoutPanel(panel)

                val slot = checkNotNull(panel.findViewWithTag<View>("ride_map_surface_slot"))
                val drawer = checkNotNull(panel.findViewWithTag<View>("ride_map_live_drawer"))
                val recenter = checkNotNull(panel.findViewWithTag<ImageButton>("ride_map_recenter"))

                assertEquals(View.VISIBLE, slot.visibility)
                assertEquals(panel.width, slot.width)
                assertEquals(panel.height, slot.bottom)

                assertEquals(View.VISIBLE, drawer.visibility)
                assertEquals(panel.width, drawer.width)
                assertEquals(panel.height, drawer.bottom)
                assertOpaqueTopRoundedDrawer(drawer)

                assertEquals(View.VISIBLE, recenter.visibility)
                assertTrue("Recenter button must be at least 56dp wide", recenter.width >= minTargetPx)
                assertTrue("Recenter button must be at least 56dp tall", recenter.height >= minTargetPx)
                assertTrue("Recenter must sit cleanly above the bottom drawer", recenter.bottom <= drawer.top)
                assertTrue("Recenter must anchor at bottom-end", recenter.right > panel.width / 2)
                assertOpaqueSurface(recenter.background)
            } finally {
                cleanupRide(runtime)
                shadowOf(activity.mainLooper).idle()
                panel.onHostDestroy()
                charging.close()
                runtime.close()
                host.pause().stop().destroy()
            }
        }
    }

    @Test
    fun idleLiveMapShowsMapSurfaceBehindDrawerAndRecoversAcrossSubmodeSwitches() {
        for (dark in listOf(false, true)) {
            val host = Robolectric.buildActivity(Activity::class.java).setup()
            val activity = host.get()
            val context = configuredContext(activity, dark)
            val runtime = RideMapRuntime(context)
            val charging = AndroidChargingClient(context, runtime)
            var mapSurface: FakeMapSurface? = null
            val panel = RideMapPanel(
                context,
                runtime,
                charging,
                onRequestLocation = {},
                onExport = {},
                mapSurfaceFactory = { FakeMapSurface(it).also { surface -> mapSurface = surface } },
            )
            activity.setContentView(panel)
            panel.onHostStart()
            panel.onHostResume()
            panel.setActive(true)
            try {
                assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
                shadowOf(activity.mainLooper).idle()
                layoutPanel(panel)

                val slot = checkNotNull(panel.findViewWithTag<View>("ride_map_surface_slot"))
                val drawer = checkNotNull(panel.findViewWithTag<View>("ride_map_live_drawer"))
                val recenter = checkNotNull(panel.findViewWithTag<ImageButton>("ride_map_recenter"))

                assertEquals("Idle Live must show the map canvas instead of a blank void", View.VISIBLE, slot.visibility)
                assertEquals(panel.width, slot.width)
                assertEquals(panel.height, slot.bottom)
                assertTrue("Map canvas must extend well above the idle bottom drawer", slot.height > drawer.height)
                assertEquals(View.VISIBLE, drawer.visibility)
                assertEquals(panel.height, drawer.bottom)
                assertEquals(View.VISIBLE, recenter.visibility)
                assertTrue("Recenter must sit above the idle bottom drawer", recenter.bottom <= drawer.top)
                assertFalse("Recenter starts disabled before a route or location fix arrives", recenter.isEnabled)

                val fixSample = sample(40.0150, -105.2705, System.currentTimeMillis().toULong())
                panel.updatePhoneLocation(fixSample)
                shadowOf(activity.mainLooper).idle()
                assertEquals(LatLng(40.0150, -105.2705), mapSurface?.lastCurrentLocation)
                assertTrue("Recenter must enable once a location fix is available", recenter.isEnabled)
                assertTrue(recenter.performClick())
                assertEquals(LatLng(40.0150, -105.2705), mapSurface?.lastCenteredPoint)

                assertTrue(panel.findViewWithTag<Button>("ride_map_mode_history").performClick())
                shadowOf(activity.mainLooper).idle()
                layoutPanel(panel)

                assertTrue(panel.findViewWithTag<Button>("ride_map_mode_charging").performClick())
                shadowOf(activity.mainLooper).idle()
                layoutPanel(panel)
                assertEquals(View.VISIBLE, slot.visibility)

                assertTrue(panel.findViewWithTag<Button>("ride_map_mode_live").performClick())
                shadowOf(activity.mainLooper).idle()
                layoutPanel(panel)
                assertEquals(View.VISIBLE, slot.visibility)
                assertEquals(panel.height, slot.bottom)
                assertTrue(slot.height > drawer.height)
            } finally {
                cleanupRide(runtime)
                shadowOf(activity.mainLooper).idle()
                panel.onHostDestroy()
                charging.close()
                runtime.close()
                host.pause().stop().destroy()
            }
        }
    }

    @Test
    fun chargingMapDrawerControlsAreFiftySixDpAndRecenterSitsAboveOpaqueDrawer() {
        for (dark in listOf(false, true)) {
            val host = Robolectric.buildActivity(Activity::class.java).setup()
            val activity = host.get()
            val context = configuredContext(activity, dark)
            val runtime = RideMapRuntime(context)
            val charging = AndroidChargingClient(context, runtime)
            val panel = RideMapPanel(
                context,
                runtime,
                charging,
                onRequestLocation = {},
                onExport = {},
                mapSurfaceFactory = { FakeMapSurface(it) },
            )
            activity.setContentView(panel)
            val ui = CutoutUi(context)
            val minTargetPx = ui.dp(56)
            val minGapPx = ui.dp(12)
            try {
                assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
                shadowOf(activity.mainLooper).idle()
                assertTrue(panel.findViewWithTag<Button>("ride_map_mode_charging").performClick())
                shadowOf(activity.mainLooper).idle()
                layoutPanel(panel)

                val drawer = checkNotNull(panel.findViewWithTag<View>("charging_bottom_drawer"))
                val addSpot = checkNotNull(panel.findViewWithTag<Button>("charging_drawer_add_spot"))
                val filter = checkNotNull(panel.findViewWithTag<Button>("charging_drawer_filter"))
                val recenter = checkNotNull(panel.findViewWithTag<ImageButton>("ride_map_recenter"))

                assertEquals(View.VISIBLE, drawer.visibility)
                assertEquals(panel.height, drawer.bottom)
                assertOpaqueTopRoundedDrawer(drawer)

                assertTrue("Charging Add spot must be at least 56dp tall", addSpot.height >= minTargetPx)
                assertTrue("Charging Filters must be at least 56dp tall", filter.height >= minTargetPx)
                assertTrue("Charging drawer actions must have generous spacing", filter.left - addSpot.right >= minGapPx)

                assertEquals(View.VISIBLE, recenter.visibility)
                assertTrue("Charging recenter must be at least 56dp wide", recenter.width >= minTargetPx)
                assertTrue("Charging recenter must be at least 56dp tall", recenter.height >= minTargetPx)
                assertTrue("Charging recenter must sit above the charging drawer", recenter.bottom <= drawer.top)
                assertOpaqueSurface(recenter.background)
            } finally {
                cleanupRide(runtime)
                shadowOf(activity.mainLooper).idle()
                panel.onHostDestroy()
                charging.close()
                runtime.close()
                host.pause().stop().destroy()
            }
        }
    }

    @Test
    fun chargingPersistentRecordingBannerShowsWhenActiveOrPausedAndJumpsToLiveMap() {
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = host.get()
        val runtime = RideMapRuntime(activity)
        val charging = AndroidChargingClient(activity, runtime)
        val panel = RideMapPanel(
            activity,
            runtime,
            charging,
            onRequestLocation = {},
            onExport = {},
            mapSurfaceFactory = { FakeMapSurface(it) },
        )
        activity.setContentView(panel)
        try {
            assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
            shadowOf(activity.mainLooper).idle()

            val chargingTab = checkNotNull(panel.findViewWithTag<Button>("ride_map_mode_charging"))
            val liveTab = checkNotNull(panel.findViewWithTag<Button>("ride_map_mode_live"))
            val chargingPage = checkNotNull(panel.findViewWithTag<ChargingMapPanel>("ride_map_charging_page"))
            val banner = checkNotNull(chargingPage.findViewWithTag<View>("charging_recording_banner"))

            assertTrue(chargingTab.performClick())
            shadowOf(activity.mainLooper).idle()
            layoutPanel(panel)
            assertEquals("Banner must stay hidden when idle", View.GONE, banner.visibility)

            await<MobileRideMapCoreSnapshotDto> { done -> runtime.startGpsRide(completed = done) }
            val baseWallMs = System.currentTimeMillis()
            await<List<MobileRideMapCoreOutcomeDto>> { done ->
                runtime.submitLocationCallback(
                    samples = listOf(sample(40.7128, -74.0060, baseWallMs.toULong())),
                    completed = done,
                )
            }
            ShadowSystemClock.advanceBy(Duration.ofSeconds(15))
            await<List<MobileRideMapCoreOutcomeDto>> { done ->
                runtime.submitLocationCallback(
                    samples = listOf(sample(40.7160, -74.0060, (baseWallMs + 15_000L).toULong())),
                    completed = done,
                )
            }
            shadowOf(activity.mainLooper).idle()
            await<Unit> { done -> runtime.withCore({ }, done) }
            shadowOf(activity.mainLooper).idle()
            layoutPanel(panel)

            assertEquals("Banner must appear while recording in Charging mode", View.VISIBLE, banner.visibility)
            val activeText = collectText(banner).joinToString(" ")
            assertTrue("Banner should display active status", activeText.contains(activity.getString(R.string.live_map_recording)))
            assertTrue("Banner should display distance unit", activeText.contains(activity.getString(R.string.distance_unit)))
            assertOpaqueSurface(banner.background)

            await<MobileRideMapCoreSnapshotDto> { done -> runtime.pause(done) }
            shadowOf(activity.mainLooper).idle()
            layoutPanel(panel)
            assertEquals("Banner must remain visible while paused", View.VISIBLE, banner.visibility)
            val pausedText = collectText(banner).joinToString(" ")
            assertTrue("Banner should display paused status", pausedText.contains(activity.getString(R.string.live_map_paused)))

            assertTrue(banner.performClick())
            shadowOf(activity.mainLooper).idle()
            layoutPanel(panel)
            assertTrue("Tapping banner must switch back to Live Map tab", liveTab.isSelected)
            assertEquals(View.GONE, chargingPage.visibility)
            val currentAfterJump = await<MobileRideMapCoreSnapshotDto?> { done -> runtime.withCore({ it.currentSnapshot(now()) }, done) }
            assertEquals("Jumping to Live Map must not interrupt the recording", MobileRideLifecycleStateDto.PAUSED, currentAfterJump?.state)

            assertTrue(chargingTab.performClick())
            shadowOf(activity.mainLooper).idle()
            await<MobileRideMapCoreSnapshotDto> { done -> runtime.stop(done) }
            shadowOf(activity.mainLooper).idle()
            assertEquals("Banner must hide once recording stops", View.GONE, banner.visibility)
        } finally {
            cleanupRide(runtime)
            shadowOf(activity.mainLooper).idle()
            panel.onHostDestroy()
            charging.close()
            runtime.close()
            host.pause().stop().destroy()
        }
    }

    private fun cleanupRide(runtime: RideMapRuntime) {
        val current = try {
            await<MobileRideMapCoreSnapshotDto?> { done -> runtime.withCore({ it.currentSnapshot(now()) }, done) }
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
            await<MobileRideMapCoreSnapshotDto?> { done -> runtime.withCore({ it.currentSnapshot(now()) }, done) }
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

    private fun assertOpaqueTopRoundedDrawer(drawer: View) {
        val drawable = drawer.background as? GradientDrawable
            ?: error("Drawer background must be an opaque GradientDrawable, got ${drawer.background}")
        val fillColor = drawable.color?.defaultColor ?: error("Drawer background must have an explicit solid color")
        assertEquals("Drawer fill must be fully opaque (alpha 255)", 255, Color.alpha(fillColor))
        val radii = requireNotNull(drawable.cornerRadii) { "Drawer must specify top corner radii" }
        assertTrue("Top corners must be rounded", radii[0] > 0f && radii[2] > 0f)
        assertEquals("Bottom corners must sit flush at 0", 0f, radii[4], 0.01f)
        assertEquals("Bottom corners must sit flush at 0", 0f, radii[6], 0.01f)
    }

    private fun assertOpaqueSurface(drawable: Drawable?) {
        val base = when (drawable) {
            is LayerDrawable -> drawable.getDrawable(0)
            else -> drawable
        } as? GradientDrawable ?: error("Expected GradientDrawable surface, got $drawable")
        val fillColor = base.color?.defaultColor ?: error("Surface must have a solid fill color")
        assertEquals("Surface fill must be fully opaque (alpha 255)", 255, Color.alpha(fillColor))
    }

    private fun collectText(view: View): List<String> = buildList {
        if (view is TextView && !view.text.isNullOrBlank()) add(view.text.toString())
        if (view is ViewGroup) {
            for (index in 0 until view.childCount) addAll(collectText(view.getChildAt(index)))
        }
    }

    private fun layoutPanel(panel: View) {
        val density = panel.resources.displayMetrics.density
        val width = (393 * density).toInt()
        val height = (852 * density).toInt()
        panel.measure(
            View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY),
        )
        panel.layout(0, 0, width, height)
    }

    private fun configuredContext(context: Context, dark: Boolean): Context {
        val configuration = Configuration(context.resources.configuration)
        val nightMask = Configuration.UI_MODE_NIGHT_MASK
        configuration.uiMode = (configuration.uiMode and nightMask.inv()) or
            (if (dark) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO)
        return context.createConfigurationContext(configuration)
    }

    private fun sample(
        lat: Double,
        lon: Double,
        wallClockMs: ULong,
    ): MobilePhoneLocationSampleDto = MobilePhoneLocationSampleDto(
        wallClockUnixMs = wallClockMs,
        sourceTimestampUnixSeconds = null,
        latitudeDegrees = lat,
        longitudeDegrees = lon,
        altitudeMeters = 12.0,
        horizontalAccuracyMeters = 4.0,
        verticalAccuracyMeters = 5.0,
        speedMetersPerSecond = 8.0,
        speedAccuracyMetersPerSecond = 0.2,
        courseDegrees = 45.0,
        courseAccuracyDegrees = 2.0,
    )

    private fun now(): ULong = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()

    private fun <T> await(start: ((Result<T>) -> Unit) -> Unit): T {
        val latch = CountDownLatch(1)
        val result = AtomicReference<Result<T>?>()
        start { result.set(it); latch.countDown() }
        assertTrue("Live map callback did not settle", awaitWithMainLooper(latch, 15, TimeUnit.SECONDS))
        return checkNotNull(result.get()).getOrThrow()
    }

    private class FakeMapSurface(context: Context) : FrameLayout(context), RideMapSurface {
        var lastPopup: View? = null
        var lastCenteredPoint: LatLng? = null
        var lastCurrentLocation: LatLng? = null
        override val view: View get() = this
        override var onViewportChanged: ((MobileGeoBoundsDto) -> Unit)? = null
        override var onChargingSpotSelected: ((String) -> Unit)? = null
        override fun show(projection: MobileRideMapRouteProjectionDto) = Unit
        override fun showCurrentLocation(latitude: Double, longitude: Double) {
            lastCurrentLocation = LatLng(latitude, longitude)
        }
        override fun centerOn(latitude: Double, longitude: Double) {
            lastCenteredPoint = LatLng(latitude, longitude)
        }
        override fun clearRoute() = Unit
        override fun currentMapCenter(): LatLng? = LatLng(40.7128, -74.0060)
        override fun currentCameraPosition(): CameraPosition? = null
        override fun restoreCameraPosition(position: CameraPosition?) = Unit
        override fun showChargingSpots(spots: List<MobileChargingSpotDto>, selectedId: String?) = Unit
        override fun showChargingPopup(view: View?) { lastPopup = view }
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
