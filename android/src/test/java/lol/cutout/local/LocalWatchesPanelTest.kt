package lol.cutout.local

import android.view.View
import android.widget.TextView
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.api.ApiException
import com.google.android.gms.common.api.CommonStatusCodes
import com.google.android.gms.common.api.Status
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
    @Test
    fun unavailableWearApiUsesLocalizedMessageAndClearsReachability() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        var response: Result<Boolean> = Result.success(true)
        val panel = WatchesPanel(app, app, openAlarms = {},
            checkWearOs = { it(response) }, checkGarmin = { it(Result.success(false)) },
            hasNotificationPermission = { true })
        panel.refresh()
        for (failure in listOf(
            ApiException(Status(ConnectionResult.API_UNAVAILABLE)),
            ApiException(Status(CommonStatusCodes.API_NOT_CONNECTED)),
            IllegalStateException("17: Wearable.API is not available. ConnectionResult{private SDK detail}"),
        )) {
            response = Result.failure(failure)
            panel.refresh()
            assertEquals(app.getString(R.string.watches_wear_unavailable),
                panel.findViewWithTag<TextView>("watches.wear.error").text.toString())
            assertEquals(app.getString(R.string.watches_not_connected),
                panel.findViewWithTag<TextView>("watches.wear.status").text.toString())
        }
    }

    @Test
    fun arbitrarySdkErrorsNeverReachEitherCompanionRow() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val failure = Result.failure<Boolean>(IllegalStateException("ConnectionResult{internal SDK details}"))
        val panel = WatchesPanel(app, app, openAlarms = {},
            checkWearOs = { it(failure) }, checkGarmin = { it(failure) },
            hasNotificationPermission = { true })
        panel.refresh()
        for (companion in listOf("wear", "garmin")) {
            assertEquals(app.getString(R.string.watches_check_failed),
                panel.findViewWithTag<TextView>("watches.$companion.error").text.toString())
        }
    }

}
