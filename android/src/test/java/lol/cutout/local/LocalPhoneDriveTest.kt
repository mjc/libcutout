package lol.cutout.local

import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import android.widget.EditText
import lol.cutout.CutoutApplication
import lol.cutout.MainActivity
import lol.cutout.R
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
import org.robolectric.shadows.ShadowDialog
import uniffi.cutout_mobile_ffi.MobilePhoneDriveAvailabilityDto
import uniffi.cutout_mobile_ffi.MobilePhoneDriveInputPhaseDto

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalPhoneDriveTest {
    @Test
    fun skateboardGearLoadsLimitsAndHoldsCancelAcrossRegionsAndPages() {
        val controller = Robolectric.buildActivity(MainActivity::class.java).setup().visible()
        val activity = controller.get()
        val root = activity.window.decorView
        val app = activity.application as CutoutApplication
        app.bluetooth.observe(null)
        val demo = activity.demoControllerForTest()
        fun idle() = shadowOf(activity.mainLooper).idleFor(32, java.util.concurrent.TimeUnit.MILLISECONDS)
        fun click(parent: View, tag: String) {
            val view = requireNotNull(parent.findViewWithTag<View>(tag)) { tag }
            assertTrue(tag, view.performClick())
            idle()
        }
        fun settings(): View {
            click(root, "ride.phone-control.settings")
            return requireNotNull(ShadowDialog.getLatestDialog()?.window?.decorView)
        }
        fun snapshot() = requireNotNull(demo.sessionState()).use { it.phoneDriveSnapshot() }
        fun touch(tag: String, action: Int, yFraction: Float = 0.5f) {
            val view = requireNotNull(root.findViewWithTag<View>(tag)) { tag }
            val location = IntArray(2)
            view.getLocationOnScreen(location)
            val now = SystemClock.uptimeMillis()
            val event = MotionEvent.obtain(now, now, action, location[0] + view.width / 2f,
                location[1] + view.height * yFraction, 0)
            try {
                assertTrue(activity.dispatchTouchEvent(event))
            } finally {
                event.recycle()
            }
        }
        try {
            controller.windowFocusChanged(true)
            click(root, "picker_demo_nav")
            click(root, "demo_profile_eskate")
            // Advance the animated backdrop explicitly once the activity window is attached.
            org.robolectric.shadows.ShadowChoreographer.setPaused(true)
            demo.pauseTicker()
            demo.setParked(true)
            NativeSurfaceCapture.save(root, "skate-ride")
            assertNull(root.findViewWithTag<View>("drive.BRAKE"))
            val sheet = settings()
            click(sheet, "drive.mode.BUTTONS")
            val brake = requireNotNull(sheet.findViewWithTag<EditText>("drive.brake.amps"))
            brake.setText("0")
            click(sheet, "drive.activate")
            assertTrue(ShadowDialog.getLatestDialog().isShowing)
            NativeSurfaceCapture.save(sheet, "skate-invalid")
            brake.setText("2.125")
            click(sheet, "drive.activate")
            controller.windowFocusChanged(true)
            idle()
            NativeSurfaceCapture.save(root, "skate-buttons")
            assertTrue(snapshot().availability is MobilePhoneDriveAvailabilityDto.Active)
            touch("drive.THROTTLE", MotionEvent.ACTION_DOWN)
            assertTrue(snapshot().phase is MobilePhoneDriveInputPhaseDto.Pressed)
            touch("drive.BRAKE", MotionEvent.ACTION_MOVE)
            assertTrue(snapshot().phase is MobilePhoneDriveInputPhaseDto.Cancelled)
            touch("drive.BRAKE", MotionEvent.ACTION_UP)
            assertEquals(MobilePhoneDriveInputPhaseDto.Idle, snapshot().phase)

            val reopened = settings()
            assertEquals("2.125", requireNotNull(reopened.findViewWithTag<EditText>("drive.brake.amps")).text.toString())
            click(reopened, "drive.mode.AREA")
            NativeSurfaceCapture.save(reopened, "skate-settings")
            click(reopened, "drive.activate")
            controller.windowFocusChanged(true)
            idle()
            NativeSurfaceCapture.save(root, "skate-area")
            touch("drive.BRAKE", MotionEvent.ACTION_DOWN, 0.08f)
            assertTrue(snapshot().phase is MobilePhoneDriveInputPhaseDto.Pressed)
            val left = requireNotNull(root.findViewWithTag<View>("drive.BRAKE"))
            val right = requireNotNull(root.findViewWithTag<View>("drive.THROTTLE"))
            assertTrue(left.isSelected && !right.isSelected)
            shadowOf(activity.mainLooper).idleFor(140, java.util.concurrent.TimeUnit.MILLISECONDS)
            NativeSurfaceCapture.save(root, "skate-braking")
            touch("drive.BRAKE", MotionEvent.ACTION_UP)
            assertFalse(left.isSelected || right.isSelected)
            touch("drive.THROTTLE", MotionEvent.ACTION_DOWN)
            assertTrue(right.isSelected && !left.isSelected)
            touch("drive.BRAKE", MotionEvent.ACTION_MOVE)
            touch("drive.THROTTLE", MotionEvent.ACTION_MOVE)
            assertFalse(left.isSelected || right.isSelected)
            touch("drive.THROTTLE", MotionEvent.ACTION_UP)

            // The second finger lands on the dock, outside the Ride panel.
            touch("drive.BRAKE", MotionEvent.ACTION_DOWN)
            val now = SystemClock.uptimeMillis()
            val pointers = arrayOf(left, requireNotNull(root.findViewWithTag<View>("navigation.${R.string.configuration}")))
            val properties = Array(2) { i -> MotionEvent.PointerProperties().apply {
                id = i
                toolType = MotionEvent.TOOL_TYPE_FINGER
            } }
            val coords = Array(2) { i -> MotionEvent.PointerCoords().apply {
                val location = IntArray(2)
                pointers[i].getLocationOnScreen(location)
                x = location[0] + pointers[i].width / 2f
                y = location[1] + pointers[i].height / 2f
            } }
            val second = MotionEvent.obtain(now, now,
                MotionEvent.ACTION_POINTER_DOWN or (1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT),
                2, properties, coords, 0, 0, 1f, 1f, 0, 0, android.view.InputDevice.SOURCE_TOUCHSCREEN, 0)
            try {
                assertTrue(activity.dispatchTouchEvent(second))
                assertTrue(snapshot().phase is MobilePhoneDriveInputPhaseDto.Cancelled)
                assertFalse(left.isSelected || right.isSelected)
                second.action = MotionEvent.ACTION_POINTER_UP or (1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT)
                assertTrue(activity.dispatchTouchEvent(second))
            } finally {
                second.recycle()
            }
            touch("drive.BRAKE", MotionEvent.ACTION_UP)
            assertEquals(MobilePhoneDriveInputPhaseDto.Idle, snapshot().phase)
            click(root, "navigation.${R.string.configuration}")
            assertFalse(snapshot().availability is MobilePhoneDriveAvailabilityDto.Active)
            click(root, "navigation.${R.string.ride}")
            assertNull(root.findViewWithTag<View>("drive.BRAKE"))
        } finally {
            controller.pause().stop().destroy()
        }
    }
}
