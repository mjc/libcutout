package lol.cutout.local

import android.content.Intent
import android.view.View
import lol.cutout.CutoutApplication
import lol.cutout.MainActivity
import lol.cutout.R
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w393dp-h852dp-night-xhdpi", application = LocalTestApplication::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LocalGarageNavigationTest {
    @Test
    fun watchAlarmSettingsReturnThroughTheOpeningPage() {
        val context = androidx.test.core.app.ApplicationProvider.getApplicationContext<CutoutApplication>()
        for ((origin, shortcut) in listOf(R.string.more to "more.watches", R.string.setup to "setup.watches")) {
            val host = Robolectric.buildActivity(MainActivity::class.java,
                Intent(context, MainActivity::class.java).putExtra("page", origin)).setup().visible()
            try {
                val decor = host.get().window.decorView
                fun visible(tag: Any) = checkNotNull(decor.findViewWithTag<View>(tag)).also { assertTrue(it.isShown) }
                assertTrue(visible(shortcut).performClick())
                visible(R.string.watches_title)
                assertTrue(visible("watches.alarms").performClick())
                visible(R.string.phone_alarm_title)
                assertTrue(visible("nested.back").performClick())
                visible("watches.alarms")
                assertTrue(visible("nested.back").performClick())
                visible(shortcut)
            } finally { host.pause().stop().destroy() }
        }
    }

    @Test
    fun garageIsReachableFromMoreAndUsesTheExistingDevicePicker() {
        val context = androidx.test.core.app.ApplicationProvider.getApplicationContext<CutoutApplication>()
        val host = Robolectric.buildActivity(MainActivity::class.java,
            Intent(context, MainActivity::class.java).putExtra("page", R.string.more)).setup().visible()
        try {
            val decor = host.get().window.decorView
            val garage = checkNotNull(decor.findViewWithTag<View>("more.garage"))
            assertTrue(garage.isShown)
            assertTrue(garage.performClick())

            val picker = checkNotNull(decor.findViewWithTag<View>(R.string.devices))
            assertTrue(picker.isShown)
            assertFalse(garage.isShown)
        } finally { host.pause().stop().destroy() }
    }
}
