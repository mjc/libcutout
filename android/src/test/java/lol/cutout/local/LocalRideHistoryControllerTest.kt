package lol.cutout.local

import android.app.Activity
import lol.cutout.ffitest.FakeRideMapSurface
import lol.cutout.ffitest.collectViewTexts
import lol.cutout.ffitest.testLocationSample
import android.content.Context
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.Switch
import android.widget.TextView
import lol.cutout.R
import lol.cutout.RideHistoryController
import lol.cutout.RideHistoryPanel
import lol.cutout.RideMapRuntime
import lol.cutout.ffitest.RideHistoryControllerTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowAlertDialog
import org.robolectric.shadows.ShadowSystemClock
import uniffi.cutout_mobile_ffi.MobileRideMapCoreOutcomeDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSnapshotDto
import java.time.Duration
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi")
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

    private fun collectText(view: View): List<String> = collectViewTexts(view)

    private fun sample(lat: Double, lon: Double, wallMs: ULong) = testLocationSample(
        lat, lon, wallMs,
        altitudeMeters = 10.0,
        horizontalAccuracyMeters = 3.0,
        verticalAccuracyMeters = 4.0,
        courseDegrees = 0.0,
    )

    private fun cleanupRide(runtime: RideMapRuntime) = lol.cutout.local.cleanupRide(runtime)

    private fun now(): ULong = elapsedNowMs()

    private fun <T> await(start: ((Result<T>) -> Unit) -> Unit): T = awaitMain(start = start)

    private class Surface(context: Context) : FakeRideMapSurface(context)
}
