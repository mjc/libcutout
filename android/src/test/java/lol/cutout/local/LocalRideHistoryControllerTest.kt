package lol.cutout.local

import android.app.Activity
import android.content.Context
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.Switch
import android.widget.TextView
import lol.cutout.R
import lol.cutout.RideHistoryController
import lol.cutout.RideHistoryPanel
import lol.cutout.RideMapRuntime
import lol.cutout.RideMapSurface
import lol.cutout.ffitest.RideHistoryControllerTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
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
import org.robolectric.shadows.ShadowSystemClock
import uniffi.cutout_mobile_ffi.MobileChargingSpotDto
import uniffi.cutout_mobile_ffi.MobileGeoBoundsDto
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
class LocalRideHistoryControllerTest : RideHistoryControllerTest() {
    override fun awaitCallback(latch: CountDownLatch, timeout: Long, unit: TimeUnit): Boolean =
        awaitWithMainLooper(latch, timeout, unit)

    @Test
    fun emptyLibraryVsSearchMissAndDetailOmitsRawDiagnosticsWithShareToggle() {
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = host.get()
        val runtime = RideMapRuntime(activity)
        val controller = RideHistoryController(runtime)
        val mapSurface = Surface(activity)
        var openLiveMapCalls = 0
        val panel = RideHistoryPanel(
            activity,
            controller,
            runtime,
            mapSurface,
            onExport = {},
            onOpenLiveMap = { openLiveMapCalls++ },
        )
        controller.onChanged = { panel.render() }
        activity.setContentView(panel)
        try {
            assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })
            val initialLatch = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading) initialLatch.countDown()
            }
            controller.refresh()
            assertTrue(awaitWithMainLooper(initialLatch, 10, TimeUnit.SECONDS))

            if (controller.state.rides.isEmpty()) {
                assertNotNull(panel.findViewWithTag<View>("ride_history_empty_card"))
                val openLive = checkNotNull(panel.findViewWithTag<Button>("ride_history_open_live_map"))
                assertTrue(openLive.performClick())
                assertEquals(1, openLiveMapCalls)
            }

            // Record one short ride so search miss + detail can be verified deterministically.
            val startMs = System.currentTimeMillis()
            await<MobileRideMapCoreSnapshotDto> { done -> runtime.startGpsRide(completed = done) }
            await<List<MobileRideMapCoreOutcomeDto>> { done ->
                runtime.submitLocationCallback(
                    samples = listOf(sample(40.0000, -105.0000, startMs.toULong())),
                    receiptWallClockUnixMs = startMs.toULong(),
                    completed = done,
                )
            }
            ShadowSystemClock.advanceBy(Duration.ofSeconds(10))
            await<List<MobileRideMapCoreOutcomeDto>> { done ->
                runtime.submitLocationCallback(
                    samples = listOf(sample(40.0008, -105.0000, (startMs + 10_000L).toULong())),
                    receiptWallClockUnixMs = (startMs + 10_000L).toULong(),
                    completed = done,
                )
            }
            await<MobileRideMapCoreSnapshotDto> { done -> runtime.stop(done) }
            await<MobileRideMapCoreSnapshotDto> { done -> runtime.save(done) }

            val missLatch = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading) missLatch.countDown()
            }
            controller.setSearch("__nonexistent_ride_query_xyz__")
            assertTrue(awaitWithMainLooper(missLatch, 10, TimeUnit.SECONDS))
            assertNotNull(panel.findViewWithTag<View>("ride_history_no_matches_card"))
            val clearSearch = checkNotNull(panel.findViewWithTag<Button>("ride_history_clear_search"))

            val clearedLatch = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading) clearedLatch.countDown()
            }
            assertTrue(clearSearch.performClick())
            assertTrue(awaitWithMainLooper(clearedLatch, 10, TimeUnit.SECONDS))
            assertEquals("", panel.findViewWithTag<EditText>("ride_map_search").text.toString())

            val shortLatch = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (!controller.state.loading) shortLatch.countDown()
            }
            controller.setIncludeShortRides(true)
            assertTrue(awaitWithMainLooper(shortLatch, 10, TimeUnit.SECONDS))
            val ride = controller.state.rides.first()

            val detailLatch = CountDownLatch(1)
            controller.onChanged = {
                panel.render()
                if (controller.state.selected != null && !controller.state.loading) detailLatch.countDown()
            }
            controller.select(ride)
            assertTrue(awaitWithMainLooper(detailLatch, 10, TimeUnit.SECONDS))
            shadowOf(activity.mainLooper).idle()

            val detailTexts = collectText(panel).joinToString("\n")
            assertFalse(detailTexts.contains("Recorded points:"))
            assertFalse(detailTexts.contains("Shown on map:"))
            assertFalse(detailTexts.contains("Route segments:"))
            assertFalse(detailTexts.contains("Background gaps:"))

            val shareButton = checkNotNull(panel.findViewWithTag<Button>("ride_detail_share_button"))
            assertTrue(shareButton.performClick())
            val shareDialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            assertTrue(shareDialog.isShowing)
            val decor = checkNotNull(shareDialog.window?.decorView)
            val includeRoute = checkNotNull(decor.findViewWithTag<Switch>("ride_detail_share_include_route"))
            assertFalse("Include route should default to off for privacy", includeRoute.isChecked)
            assertTrue(collectText(decor).joinToString(" ").contains(activity.getString(R.string.ride_detail_share_route_warning)))
            assertTrue("The full short ride should be available for review", includeRoute.isEnabled)
            includeRoute.isChecked = true
            val status = checkNotNull(decor.findViewWithTag<TextView>("ride_detail_share_route_preview_status"))
            val preview = checkNotNull(decor.findViewWithTag<View>("ride_detail_share_route_preview"))
            assertEquals(activity.getString(R.string.ride_share_route_unavailable), status.text.toString())
            assertEquals(View.VISIBLE, status.visibility)
            assertEquals(View.GONE, preview.visibility)
            includeRoute.isChecked = false
            assertEquals(View.GONE, status.visibility)
            shareDialog.dismiss()

            assertTrue(panel.handleBack())
            shadowOf(activity.mainLooper).idle()
        } finally {
            cleanupRide(runtime)
            panel.dispose()
            runtime.close()
            host.pause().stop().destroy()
        }
    }

    private fun collectText(view: View): List<String> = buildList {
        if (view is TextView && !view.text.isNullOrBlank()) add(view.text.toString())
        if (view is ViewGroup) {
            for (index in 0 until view.childCount) addAll(collectText(view.getChildAt(index)))
        }
    }

    private fun sample(lat: Double, lon: Double, wallMs: ULong) = MobilePhoneLocationSampleDto(
        wallClockUnixMs = wallMs,
        sourceTimestampUnixSeconds = null,
        latitudeDegrees = lat,
        longitudeDegrees = lon,
        altitudeMeters = 10.0,
        horizontalAccuracyMeters = 3.0,
        verticalAccuracyMeters = 4.0,
        speedMetersPerSecond = 6.0,
        speedAccuracyMetersPerSecond = 0.2,
        courseDegrees = 0.0,
        courseAccuracyDegrees = 2.0,
    )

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

    private fun now(): ULong = SystemClock.elapsedRealtime().coerceAtLeast(0L).toULong()

    private fun <T> await(start: ((Result<T>) -> Unit) -> Unit): T {
        val latch = CountDownLatch(1)
        val result = AtomicReference<Result<T>?>()
        start { result.set(it); latch.countDown() }
        assertTrue(awaitWithMainLooper(latch, 15, TimeUnit.SECONDS))
        return checkNotNull(result.get()).getOrThrow()
    }

    private class Surface(context: Context) : FrameLayout(context), RideMapSurface {
        override val view: View get() = this
        override var onViewportChanged: ((MobileGeoBoundsDto) -> Unit)? = null
        override var onChargingSpotSelected: ((String) -> Unit)? = null
        override fun show(projection: MobileRideMapRouteProjectionDto) = Unit
        override fun showCurrentLocation(latitude: Double, longitude: Double) = Unit
        override fun clearRoute() = Unit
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
