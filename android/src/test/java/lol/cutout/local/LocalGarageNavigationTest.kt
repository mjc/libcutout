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
        val host = Robolectric.buildActivity(MainActivity::class.java,
            Intent(context, MainActivity::class.java).putExtra("page", R.string.more)).setup().visible()
        try {
            val decor = host.get().window.decorView
            fun visible(tag: Any) = checkNotNull(decor.findViewWithTag<View>(tag)).also { assertTrue(it.isShown) }
            assertTrue(visible("more.watches").performClick())
            assertTrue(visibleText(host.get(), host.get().getString(R.string.watches_title)))
            assertTrue(visible("watches.alarms").performClick())
            assertTrue(visibleText(host.get(), host.get().getString(R.string.phone_alarm_title)))
            assertTrue(descendants(decor).first { it.tag == "nested.back" && it.isShown }.performClick())
            visible("watches.alarms")
            assertTrue(descendants(decor).first { it.tag == "nested.back" && it.isShown }.performClick())
            visible("more.watches")
        } finally { host.pause().stop().destroy() }
    }

    private fun visibleText(activity: MainActivity, value: String): Boolean =
        descendants(activity.window.decorView).any { it.isShown && it is android.widget.TextView && it.text == value }

    private fun descendants(root: View): List<View> = buildList {
        add(root)
        if (root is android.view.ViewGroup) for (index in 0 until root.childCount) addAll(descendants(root.getChildAt(index)))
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
