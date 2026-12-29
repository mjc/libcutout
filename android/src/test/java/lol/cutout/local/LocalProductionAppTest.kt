package lol.cutout.local

import lol.cutout.ffitest.fixtureLink
import android.app.Activity
import android.content.Intent
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import androidx.test.core.app.ApplicationProvider
import lol.cutout.CutoutApplication
import lol.cutout.MainActivity
import lol.cutout.R
import lol.cutout.ffitest.ProductionAppTest
import lol.cutout.ffitest.productionReplayPresentation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowSystemClock
import uniffi.cutout_mobile_ffi.MobileConnectionReadinessDto
import uniffi.cutout_mobile_ffi.MobilePhoneLocationSampleDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreOutcomeDto
import uniffi.cutout_mobile_ffi.MobileRideMapCoreSnapshotDto
import java.time.Duration
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalProductionAppTest : ProductionAppTest() {
    @Test
    override fun launcherOpensDevicePickerAndGeneralSetupWithoutAConnectedPev() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            val decor = activity.window.decorView
            assertTrue(visibleText(activity, activity.getString(R.string.picker_title)))
            listOf(R.string.devices, R.string.map, R.string.more).forEach { tab ->
                assertNotNull(decor.findViewWithTag<View>("navigation.$tab"))
            }
            assertNull(decor.findViewWithTag<View>("navigation.${R.string.ride}"))
            assertNull(decor.findViewWithTag<View>("navigation.${R.string.configuration}"))
            assertNotNull(decor.findViewWithTag<View>("picker_auto_connect"))
            assertNotNull(decor.findViewWithTag<View>("picker_record_on_connect"))
            assertNull(decor.findViewWithTag<View>("picker_setup"))

            clickDescription(activity, activity.getString(R.string.more))
            shadowOf(activity.mainLooper).idle()
            assertNotNull(decor.findViewWithTag<View>("more.search"))
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.on_this_phone")).isShown)
            assertNull(decor.findViewWithTag<View>("more.on_this_phone").findViewWithTag<View>("settings_record_on_connect"))
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.lighting")).isShown)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.camera")).isShown)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.watches")).isShown)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.garage")).isShown)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.music")).isShown)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.captures")).isShown)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.permissions")).isShown)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.account")).isShown)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.privacy_support")).isShown)

            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.on_this_phone")).performClick())
            shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<Switch>("phone.preferences.record_on_connect")).isShown)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("phone.preferences.alarms")).isShown)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("phone.preferences.ride_display")).isShown)
            assertTrue(children(decor).first { it.isShown && it.isClickable && it.contentDescription?.toString() == activity.getString(R.string.back) }.performClick())
            shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.on_this_phone")).isShown)

            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.permissions")).performClick())
            assertTrue(checkNotNull(decor.findViewWithTag<View>("permissions.screen")).isShown)
            assertTrue(children(decor).first { it.tag == "nested.back" && it.isShown }.performClick())
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.permissions")).isShown)

            assertTrue(checkNotNull(decor.findViewWithTag<View>("navigation.${R.string.devices}")).performClick())
            assertTrue(visibleText(activity, activity.getString(R.string.picker_title)))
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun unverifiedConnectionStatesKeepDevicesTabAndVerifiedOpensRide() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            val client = context.bluetooth
            client.observe(null)
            client.stopScan()
            shadowOf(activity.mainLooper).idle()
            val decor = activity.window.decorView
            val base = productionReplayPresentation()
            val session = checkNotNull(base.session)
            checkNotNull(session.connection.token)

            for (readiness in listOf(
                MobileConnectionReadinessDto.PENDING,
                MobileConnectionReadinessDto.FAILED,
                MobileConnectionReadinessDto.RECORD_ONLY,
                MobileConnectionReadinessDto.CONFLICTED,
                MobileConnectionReadinessDto.DISCONNECTED,
            )) {
                activity.render(
                    base.copy(
                        link = fixtureLink(session.copy(
                            connection = session.connection.copy(readiness = readiness),
                        )),
                    ),
                )
                shadowOf(activity.mainLooper).idle()
                assertNotNull("Expected Devices tab for $readiness", decor.findViewWithTag<View>("navigation.${R.string.devices}"))
                assertNull("Unexpected Ride tab for $readiness", decor.findViewWithTag<View>("navigation.${R.string.ride}"))
                assertNull("Unexpected Tune tab for $readiness", decor.findViewWithTag<View>("navigation.${R.string.configuration}"))
                assertTrue(checkNotNull(decor.findViewWithTag<View>(R.string.devices)).isShown)
            }

            // Even after navigating to More while FAILED, the bottom-left tab stays Devices.
            clickDescription(activity, activity.getString(R.string.more))
            shadowOf(activity.mainLooper).idle()
            assertNotNull(decor.findViewWithTag<View>("navigation.${R.string.devices}"))
            assertNull(decor.findViewWithTag<View>("navigation.${R.string.ride}"))
            assertNull(decor.findViewWithTag<View>("navigation.${R.string.configuration}"))
            assertTrue(checkNotNull(decor.findViewWithTag<View>("navigation.${R.string.devices}")).performClick())
            shadowOf(activity.mainLooper).idle()

            activity.render(
                base.copy(
                    link = fixtureLink(session.copy(
                        connection = session.connection.copy(readiness = MobileConnectionReadinessDto.VERIFIED),
                    )),
                ),
            )
            shadowOf(activity.mainLooper).idle()
            assertNull(decor.findViewWithTag<View>("navigation.${R.string.devices}"))
            assertNotNull(decor.findViewWithTag<View>("navigation.${R.string.ride}"))
            assertNotNull(decor.findViewWithTag<View>("navigation.${R.string.configuration}"))
            assertTrue(checkNotNull(decor.findViewWithTag<View>(R.string.ride)).isShown)

            activity.render(
                base.copy(
                    link = fixtureLink(session.copy(
                        connection = session.connection.copy(readiness = MobileConnectionReadinessDto.FAILED),
                    )),
                ),
            )
            shadowOf(activity.mainLooper).idle()
            assertNotNull(decor.findViewWithTag<View>("navigation.${R.string.devices}"))
            assertNull(decor.findViewWithTag<View>("navigation.${R.string.ride}"))
            assertTrue(checkNotNull(decor.findViewWithTag<View>(R.string.devices)).isShown)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun moreSearchMatchesSynonymsClearsOnMissAndPreservesQueryAndScrollAcrossBack() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val host = Robolectric.buildActivity(
            MainActivity::class.java,
            Intent(context, MainActivity::class.java).putExtra("page", R.string.more),
        ).setup().visible()
        try {
            val activity = host.get()
            val decor = activity.window.decorView
            val search = checkNotNull(decor.findViewWithTag<EditText>("more.search"))
            val scroll = checkNotNull(decor.findViewWithTag<ScrollView>("more.scroll"))

            search.setText("led")
            assertNotNull(decor.findViewWithTag<View>("more.lighting"))
            assertNull(decor.findViewWithTag<View>("more.camera"))

            search.setText("nonexistent-query")
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.search.empty")).isShown)
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.search.empty.clear")).performClick())
            assertEquals("", search.text.toString())
            assertNotNull(decor.findViewWithTag<View>("more.camera"))

            scroll.scrollTo(0, 120)
            search.setText("pcap")
            search.requestFocus()
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.captures")).performClick())
            assertTrue(children(decor).first { it.tag == "nested.back" && it.isShown }.performClick())

            shadowOf(activity.mainLooper).idle()
            assertTrue(search.hasFocus())
            assertEquals("pcap", checkNotNull(decor.findViewWithTag<EditText>("more.search")).text.toString())
            assertNotNull(decor.findViewWithTag<View>("more.captures"))

            for (term in listOf("support", "feedback", "unknown device")) {
                search.setText(term)
                assertNotNull(decor.findViewWithTag<View>("more.report_bug"))
            }
            for (term in listOf("autostart", "record", "connect", "ride")) {
                search.setText(term)
                assertTrue(
                    "Expected more.on_this_phone for query '$term'",
                    checkNotNull(decor.findViewWithTag<View>("more.on_this_phone")).isShown,
                )
            }
            assertTrue(checkNotNull(decor.findViewWithTag<View>("more.on_this_phone")).performClick())
            shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(decor.findViewWithTag<Switch>("phone.preferences.record_on_connect")).isShown)
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun lastSavedRideShortcutOpensRideDetailDirectlyAndBackReturnsToDevices() {
        val context = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val runtime = context.rides
        assertTrue(await<Boolean> { done -> runtime.withCore({ it.isReady() }, done) })

        await<MobileRideMapCoreSnapshotDto> { done -> runtime.startGpsRide(completed = done) }
        val baseMs = System.currentTimeMillis()
        await<List<MobileRideMapCoreOutcomeDto>> { done ->
            runtime.submitLocationCallback(
                samples = listOf(locationSample(40.0000, -105.0000, baseMs.toULong())),
                receiptWallClockUnixMs = baseMs.toULong(),
                completed = done,
            )
        }
        ShadowSystemClock.advanceBy(Duration.ofSeconds(12))
        await<List<MobileRideMapCoreOutcomeDto>> { done ->
            runtime.submitLocationCallback(
                samples = listOf(locationSample(40.0010, -105.0000, (baseMs + 12_000L).toULong())),
                receiptWallClockUnixMs = (baseMs + 12_000L).toULong(),
                completed = done,
            )
        }
        await<MobileRideMapCoreSnapshotDto> { done -> runtime.stop(done) }
        await<MobileRideMapCoreSnapshotDto> { done -> runtime.save(done) }

        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            val decor = activity.window.decorView
            shadowOf(activity.mainLooper).idle()
            await<Unit> { done -> runtime.withDatabase({ }, done) }
            shadowOf(activity.mainLooper).idle()

            val lastRide = checkNotNull(decor.findViewWithTag<View>("picker_last_ride_card"))
            assertEquals(View.VISIBLE, lastRide.visibility)
            assertTrue(lastRide.performClick())
            shadowOf(activity.mainLooper).idle()
            await<Unit> { done -> runtime.withDatabase({ }, done) }
            shadowOf(activity.mainLooper).idle()

            val detailBack = decor.findViewWithTag<View>("ride_detail_back_button")
            assertNotNull("Expected Ride Detail to open directly from Last saved ride", detailBack)
            assertTrue(detailBack!!.isShown)

            assertTrue(children(decor).none { it.tag == "nested.back" && it.isShown })
            val backField = MainActivity::class.java.getDeclaredMethod("navigateBack").apply {
                isAccessible = true
            }
            backField.invoke(activity)
            shadowOf(activity.mainLooper).idle()
            assertTrue(visibleText(activity, activity.getString(R.string.picker_title)))
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun tuneShowsPackRouteWhenAvailable() {
        val replay = productionReplayPresentation()
        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            val decor = activity.window.decorView
            activity.render(replay)
            clickDescription(activity, activity.getString(R.string.configuration))
            shadowOf(activity.mainLooper).idle()

            val openPack = checkNotNull(decor.findViewWithTag<View>("settings.open-pack"))
            assertNotNull(openPack)
        } finally {
            host.pause().stop().destroy()
        }
    }

    private fun locationSample(lat: Double, lon: Double, wallMs: ULong) = MobilePhoneLocationSampleDto(
        wallClockUnixMs = wallMs,
        sourceTimestampUnixSeconds = null,
        latitudeDegrees = lat,
        longitudeDegrees = lon,
        altitudeMeters = 10.0,
        horizontalAccuracyMeters = 4.0,
        verticalAccuracyMeters = 5.0,
        speedMetersPerSecond = 6.0,
        speedAccuracyMetersPerSecond = 0.2,
        courseDegrees = 45.0,
        courseAccuracyDegrees = 2.0,
    )

    private fun <T> await(start: ((Result<T>) -> Unit) -> Unit): T {
        val latch = CountDownLatch(1)
        var outcome: Result<T>? = null
        start { result ->
            outcome = result
            latch.countDown()
        }
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
        while (!latch.await(10, TimeUnit.MILLISECONDS)) {
            shadowOf(android.os.Looper.getMainLooper()).idle()
            check(System.nanoTime() < deadline) { "Timed out waiting for async callback" }
        }
        shadowOf(android.os.Looper.getMainLooper()).idle()
        return checkNotNull(outcome).getOrThrow()
    }

    private fun children(view: View): Sequence<View> = sequence {
        yield(view)
        if (view is ViewGroup) for (index in 0 until view.childCount) yieldAll(children(view.getChildAt(index)))
    }

    private fun clickDescription(activity: Activity, text: String) {
        val target = children(activity.window.decorView).single {
            it.isShown && it.isClickable && it.contentDescription?.toString() == text
        }
        assertTrue(target.performClick())
    }

    private fun visibleText(activity: Activity, text: String): Boolean =
        children(activity.window.decorView).filterIsInstance<TextView>().any { it.isShown && it.text.toString() == text }
}
