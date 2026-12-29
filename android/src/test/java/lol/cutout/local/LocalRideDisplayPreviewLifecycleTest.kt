package lol.cutout.local

import android.app.Activity
import android.view.View
import android.widget.Switch
import lol.cutout.DemoModeController
import lol.cutout.MainActivity
import lol.cutout.R
import uniffi.cutout_mobile_ffi.mobileRidePreviewSpeed
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowAlertDialog
import org.robolectric.shadows.ShadowLooper
import uniffi.cutout_mobile_ffi.MobileDemoVehicleProfileDto

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalRideDisplayPreviewLifecycleTest {
    @Test
    fun demoDisplayWithoutSuppliedDraftIsImmediatelyEditableInMemory() {
        val app = org.robolectric.RuntimeEnvironment.getApplication() as lol.cutout.CutoutApplication
        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            var saved = false
            val dialog = lol.cutout.RideDisplaySettingsDialog.show(
                context = host.get(),
                app = app,
                store = uniffi.cutout_mobile_ffi.MobileRideDisplayStore().apply {
                    select("isolated-demo-display", uniffi.cutout_mobile_ffi.MobileVehicleKindDto.ONEWHEEL, false)
                },
                vehicleKind = uniffi.cutout_mobile_ffi.MobileVehicleKindDto.ONEWHEEL,
                onPreferencesSaved = { saved = true },
            )
            val decor = checkNotNull(dialog.window).decorView
            val toggle = checkNotNull(decor.findViewWithTag<Switch>("ride.display.session_strip"))
            assertTrue("Demo defaults must be ready without a SQLite load", toggle.isEnabled)
            toggle.isChecked = !toggle.isChecked
            dialog.cancel()
            assertTrue("Back must apply the in-memory draft", saved)
            assertFalse(dialog.isShowing)
        } finally {
            host.pause().stop().destroy()
            ShadowLooper.idleMainLooper()
        }
    }

    @Test
    fun previewExpiryFollowsTheOlderObservationAcrossUnrelatedPackets() {
        assertEquals(501L, mobileRidePreviewSpeed(7500, 2500uL, 1000uL, 2500uL, false)?.expiresInMs)
        assertEquals(1L, mobileRidePreviewSpeed(7500, 3000uL, 1000uL, 3000uL, false)?.expiresInMs)
        assertNull(mobileRidePreviewSpeed(7500, 3001uL, 1000uL, 3001uL, false))
        assertNull(mobileRidePreviewSpeed(7500, 1000uL, 3001uL, 3001uL, false))
        assertNull(mobileRidePreviewSpeed(7500, 1000uL, 1100uL, 1000uL, false))
        assertNull(checkNotNull(mobileRidePreviewSpeed(0, 1000uL, 1000uL, 1000uL, true)).expiresInMs)
    }

    @Test
    fun displayCardTracksUnitsAndDropoutWithoutReplacingItsViewAndStopsOnDismiss() {
        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            activity.startDemoMode(MobileDemoVehicleProfileDto.ELECTRIC_UNICYCLE)
            shadowOf(activity.mainLooper).idle()
            val root = activity.window.decorView
            checkNotNull(root.findViewWithTag<View>("navigation.${R.string.configuration}")).performClick()
            shadowOf(activity.mainLooper).idle()
            checkNotNull(root.findViewWithTag<View>("settings.open-ride-display")).performClick()
            shadowOf(activity.mainLooper).idle()
            val dialog = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            val decor = checkNotNull(dialog.window).decorView
            val speed = checkNotNull(decor.findViewWithTag<android.widget.TextView>("ride.display.preview.speed"))
            assertTrue(checkNotNull(decor.findViewWithTag<View>("ride.display.additional")).performClick())
            val units = checkNotNull(decor.findViewWithTag<Switch>("ride.display.metric_units"))
            val previous = speed.text.toString()
            units.isChecked = !units.isChecked
            assertFalse(previous == speed.text.toString())
            activity.demoControllerForTest().triggerDropout()
            shadowOf(activity.mainLooper).idleFor(java.time.Duration.ofMillis(100))
            assertTrue(speed.text.toString().contains(activity.getString(R.string.unavailable)))
            assertTrue(speed === decor.findViewWithTag<View>("ride.display.preview.speed"))
            dialog.dismiss()
            val dismissedText = speed.text.toString()
            shadowOf(activity.mainLooper).idleFor(java.time.Duration.ofMillis(300))
            assertEquals(dismissedText, speed.text.toString())
        } finally {
            host.pause().stop().destroy()
        }
    }

    @Test
    fun morePhoneSettingsReturnsFromDrivePreviewWithTheSameDraftAndCommitsOnBack() {
        val host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            val activity = host.get()
            val root = activity.window.decorView
            val looper = shadowOf(activity.mainLooper)
            fun tap(tag: String, parent: View = root) {
                val control = checkNotNull(parent.findViewWithTag<View>(tag)) { tag }
                assertTrue(tag, control.isShown && control.performClick())
                looper.idle()
            }
            fun editor() = checkNotNull(ShadowAlertDialog.getLatestAlertDialog().window).decorView
            fun sessionStrip() = checkNotNull(editor().findViewWithTag<Switch>("ride.display.session_strip"))
            activity.startDemoMode(MobileDemoVehicleProfileDto.ELECTRIC_SCOOTER)
            looper.idle()
            tap("navigation.${R.string.more}")
            tap("more.on_this_phone")
            tap("phone.preferences.ride_display")
            assertTrue(checkNotNull(editor().findViewWithTag<View>("ride.display.drive_note")).isShown)
            assertNull(editor().findViewWithTag<View>("ride.display.alarm_seekbar"))
            val updated = !sessionStrip().isChecked
            sessionStrip().isChecked = updated
            tap("ride.display.preview", editor())
            tap("ride.display.preview.close")
            assertEquals(updated, sessionStrip().isChecked)
            tap("nested.back", editor())
            tap("phone.preferences.ride_display")
            assertEquals(updated, sessionStrip().isChecked)
            ShadowAlertDialog.getLatestAlertDialog().dismiss()
        } finally {
            host.pause().stop().destroy()
            ShadowLooper.idleMainLooper()
        }
    }

    @Test
    fun savingAndResumingKeepsPreviewAndRecreationRestoresItsDraft() {
        var host = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        try {
            var activity = host.get()
            activity.startDemoMode(MobileDemoVehicleProfileDto.ELECTRIC_UNICYCLE)
            shadowOf(activity.mainLooper).idle()

            val root = activity.window.decorView
            assertTrue(checkNotNull(root.findViewWithTag<View>("navigation.${R.string.configuration}")).performClick())
            shadowOf(activity.mainLooper).idle()
            assertTrue(checkNotNull(root.findViewWithTag<View>("settings.open-ride-display")).performClick())
            shadowOf(activity.mainLooper).idle()

            val settings = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            val settingsView = checkNotNull(settings.window?.decorView)
            assertTrue(checkNotNull(settingsView.findViewWithTag<View>("ride.display.additional")).performClick())
            val metricUnits = checkNotNull(settingsView.findViewWithTag<Switch>("ride.display.metric_units"))
            metricUnits.isChecked = true
            val previewButton = checkNotNull(settingsView.findViewWithTag<View>("ride.display.preview"))
            assertTrue(previewButton.isEnabled)
            previewButton.performClick()
            assertFalse(settings.isShowing)

            val demo = activity.demoControllerForTest()
            demo.pauseTicker()
            demo.triggerDropout()
            val savedDemoElapsedMs = demo.currentElapsedMs()
            assertTrue(checkNotNull(demo.currentState()).inDropout)

            fun previewCloseButton(currentActivity: MainActivity): View = checkNotNull(
                currentActivity.window.decorView.findViewWithTag("ride.display.preview.close"),
            )

            assertTrue(previewCloseButton(activity).isShown)
            assertTrue(activity.demoControllerForTest().isActive)

            val savedState = android.os.Bundle()
            host.saveInstanceState(savedState)
            assertTrue(savedState.getBoolean("ride-display-preview.present"))
            assertTrue("Saving instance state should keep the active preview", previewCloseButton(activity).isShown)
            assertTrue("Saving instance state should keep the demo session", activity.demoControllerForTest().isActive)

            host.pause().stop()
            host.start().resume()
            activity.demoControllerForTest().pauseTicker()
            ShadowLooper.idleMainLooper()
            assertTrue("Resuming the same Activity should preserve the preview", previewCloseButton(activity).isShown)

            val elapsedBeforeRecreation = activity.demoControllerForTest().currentElapsedMs()
            host = host.recreate()
            activity = host.get()
            activity.demoControllerForTest().pauseTicker()
            ShadowLooper.idleMainLooper()
            assertTrue("Recreation should restore the demo session", activity.demoControllerForTest().isActive)
            val elapsedAfterRecreation = activity.demoControllerForTest().currentElapsedMs()
            assertTrue("Recreation should not move the demo clock backwards", elapsedAfterRecreation >= elapsedBeforeRecreation)
            assertTrue(
                "Activity startup may deliver one normal demo tick, but must not advance the restored clock by a dropout window",
                elapsedAfterRecreation - elapsedBeforeRecreation <= DemoModeController.DEFAULT_TICK_INTERVAL_MS.toULong(),
            )
            assertTrue("The saved dropout state should not have jumped by a dropout window", elapsedAfterRecreation - savedDemoElapsedMs < 2_500UL)
            assertTrue(checkNotNull(activity.demoControllerForTest().currentState()).inDropout)
            assertNull(
                "The recreated Activity should return to the settings editor",
                activity.window.decorView.findViewWithTag<View>("ride.display.preview.close"),
            )

            val restoredSettings = checkNotNull(ShadowAlertDialog.getLatestAlertDialog())
            assertTrue(restoredSettings.isShowing)
            val restoredMetricUnits = checkNotNull(
                restoredSettings.window?.decorView?.findViewWithTag<Switch>("ride.display.metric_units"),
            )
            assertTrue("The unsaved display draft should survive recreation", restoredMetricUnits.isChecked)
        } finally {
            host.pause().stop().destroy()
            ShadowLooper.idleMainLooper()
        }
    }

    @Test
    fun restoringDropoutDoesNotAdvanceTheSavedDemoClock() {
        val host = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = host.get()
        val original = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        val restored = DemoModeController(tickIntervalMs = 60_000L, onUpdate = {})
        try {
            original.start(MobileDemoVehicleProfileDto.ELECTRIC_SKATEBOARD)
            original.pauseTicker()
            original.stepTo(10_000uL)
            original.triggerDropout(8_000uL)
            val savedElapsedMs = original.currentElapsedMs()
            val window = checkNotNull(original.activeDropoutWindow())
            assertTrue(checkNotNull(original.currentState()).inDropout)

            restored.start(MobileDemoVehicleProfileDto.ELECTRIC_SKATEBOARD)
            restored.pauseTicker()
            restored.stepTo(savedElapsedMs)
            val elapsedBeforeRestore = restored.currentElapsedMs()
            restored.restoreDropout(window)

            assertEquals(elapsedBeforeRestore, restored.currentElapsedMs())
            assertEquals(savedElapsedMs, checkNotNull(restored.currentState()).frame.elapsedMs.toULong())
            assertEquals(window, restored.activeDropoutWindow())
            assertTrue(checkNotNull(restored.currentState()).inDropout)
        } finally {
            original.close()
            restored.close()
            host.pause().stop().destroy()
            shadowOf(activity.mainLooper).idle()
        }
    }
}
