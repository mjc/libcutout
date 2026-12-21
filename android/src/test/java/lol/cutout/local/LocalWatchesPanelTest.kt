package lol.cutout.local

import android.view.View
import android.widget.TextView
import androidx.test.core.app.ApplicationProvider
import lol.cutout.CutoutApplication
import lol.cutout.R
import lol.cutout.WatchesPanel
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = LocalTestApplication::class)
class LocalWatchesPanelTest {
    @Test
    fun failedRefreshAndRetryKeepLastKnownCompanionAssociation() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val wear = mutableListOf<(Result<Boolean>) -> Unit>()
        val garmin = mutableListOf<(Result<Boolean>) -> Unit>()
        val panel = WatchesPanel(app, app, openAlarms = {},
            checkWearOs = { wear.add(it) }, checkGarmin = { garmin.add(it) },
            hasNotificationPermission = { true })
        panel.refresh()
        wear.removeAt(0)(Result.success(true))
        garmin.removeAt(0)(Result.success(true))
        panel.refresh()
        wear.removeAt(0)(Result.failure(IllegalStateException("Check failed")))
        garmin.removeAt(0)(Result.failure(IllegalStateException("Check failed")))
        listOf("wear", "garmin").forEach { companion ->
            assertEquals(app.getString(R.string.connected), panel.findViewWithTag<TextView>("watches.$companion.status").text)
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("watches.$companion.error").visibility)
        }
        panel.refresh()
        listOf("wear", "garmin").forEach { companion ->
            assertEquals(app.getString(R.string.connected), panel.findViewWithTag<TextView>("watches.$companion.status").text)
            assertEquals(View.VISIBLE, panel.findViewWithTag<View>("watches.$companion.checking").visibility)
        }
        wear.removeAt(0)(Result.success(true))
        garmin.removeAt(0)(Result.success(true))
        assertEquals(View.GONE, panel.findViewWithTag<View>("watches.wear.error").visibility)
        assertEquals(View.GONE, panel.findViewWithTag<View>("watches.garmin.error").visibility)
    }
}
