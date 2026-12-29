package lol.cutout.ffitest

import android.app.Activity
import android.content.Intent
import android.view.View
import android.widget.Switch
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import lol.cutout.CutoutApplication
import lol.cutout.MainActivity
import lol.cutout.R
import org.junit.Test

open class ProductionAppTest {
    @Test
    fun launcherOpensDevicePickerAndGeneralSetupWithoutAConnectedPev() = withActivity { activity ->
        val decor = activity.window.decorView
        check(visibleText(activity, activity.getString(R.string.picker_title)))
        listOf(R.string.devices, R.string.map, R.string.more).forEach { tab ->
            check(decor.findViewWithTag<View>("navigation.$tab") != null)
        }
        check(decor.findViewWithTag<View>("navigation.${R.string.ride}") == null)
        check(decor.findViewWithTag<View>("navigation.${R.string.configuration}") == null)
        check(decor.findViewWithTag<View>("picker_auto_connect") != null)
        check(decor.findViewWithTag<View>("picker_record_on_connect") != null)
        check(decor.findViewWithTag<View>("picker_setup") == null)

        clickDescription(activity, activity.getString(R.string.more))
        check(decor.findViewWithTag<View>("more.search") != null)
        check(checkNotNull(decor.findViewWithTag<View>("more.on_this_phone")).isShown)
        check(decor.findViewWithTag<View>("more.on_this_phone").findViewWithTag<View>("settings_record_on_connect") == null)
        listOf(
            "more.lighting",
            "more.camera",
            "more.watches",
            "more.garage",
            "more.music",
            "more.captures",
            "more.permissions",
            "more.account",
            "more.privacy_support",
        ).forEach { tag ->
            check(checkNotNull(decor.findViewWithTag<View>(tag)).isShown)
        }

        check(checkNotNull(decor.findViewWithTag<View>("more.on_this_phone")).performClick())
        check(checkNotNull(decor.findViewWithTag<Switch>("phone.preferences.record_on_connect")).isShown)
        check(checkNotNull(decor.findViewWithTag<View>("phone.preferences.alarms")).isShown)
        check(checkNotNull(decor.findViewWithTag<View>("phone.preferences.ride_display")).isShown)
        check(viewTree(decor).first { it.isShown && it.isClickable && it.contentDescription?.toString() == activity.getString(R.string.back) }.performClick())
        check(checkNotNull(decor.findViewWithTag<View>("more.on_this_phone")).isShown)

        check(checkNotNull(decor.findViewWithTag<View>("more.permissions")).performClick())
        check(checkNotNull(decor.findViewWithTag<View>("permissions.screen")).isShown)
        check(viewTree(decor).first { it.tag == "nested.back" && it.isShown }.performClick())
        check(checkNotNull(decor.findViewWithTag<View>("more.permissions")).isShown)

        check(checkNotNull(decor.findViewWithTag<View>("navigation.${R.string.devices}")).performClick())
        check(visibleText(activity, activity.getString(R.string.picker_title)))
    }

    @Test
    fun rideRendersRustCaptureAndRetainsInstrumentsAcrossTelemetryUpdates() {
        val replay = productionReplayPresentation()
        withActivity { activity ->
            activity.render(replay)
            clickDescription(activity, activity.getString(R.string.configuration))
            check(activity.window.decorView.findViewWithTag<View>("settings.open-pack")?.isShown == true)
            clickDescription(activity, activity.getString(R.string.ride))
            val speed = checkNotNull(activity.window.decorView.findViewWithTag<TextView>("ride.hero.speed"))
            val before = speed.text.toString()
            check(before.isNotBlank() && before != activity.getString(R.string.unavailable))
            check(visibleText(activity, checkNotNull(replay.session?.identity?.model)))
            activity.render(replay.copy())
            check(activity.window.decorView.findViewWithTag<TextView>("ride.hero.speed") === speed)
            check(speed.text.toString() == before)
            check(activity.window.decorView.findViewWithTag<View>("ride.horizon.more_readings") != null)
        }
    }

    private fun withActivity(block: (MainActivity) -> Unit) {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val activity = instrumentation.startActivitySync(Intent(context, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) as MainActivity
        try {
            // Keep native discovery callbacks out of the deterministic presentation fixture.
            (activity.application as CutoutApplication).bluetooth.observe(null)
            (activity.application as CutoutApplication).bluetooth.stopScan()
            instrumentation.runOnMainSync { block(activity) }
        } finally { instrumentation.runOnMainSync { activity.finish() } }
    }

    private fun clickDescription(activity: Activity, text: String) {
        val target = viewTree(activity.window.decorView).single {
            it.isShown && it.isClickable && it.contentDescription?.toString() == text
        }
        check(target.performClick())
    }
    private fun visibleText(activity: Activity, text: String): Boolean =
        viewTree(activity.window.decorView).filterIsInstance<TextView>().any { it.isShown && it.text.toString() == text }
}
