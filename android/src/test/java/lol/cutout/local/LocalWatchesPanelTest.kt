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
@Config(sdk = [35])
class LocalWatchesPanelTest {
    @Test
    fun failedRefreshAndRetryKeepLastKnownCompanionAssociation() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val wear = mutableListOf<(Result<Boolean>) -> Unit>()
        val panel = WatchesPanel(app, openAlarms = {},
            checkWearOs = { wear.add(it) },
            hasNotificationPermission = { true })
        panel.refresh()
        wear.removeAt(0)(Result.success(true))
        panel.refresh()
        wear.removeAt(0)(Result.failure(IllegalStateException("Check failed")))
        assertEquals(app.getString(R.string.connected), panel.findViewWithTag<TextView>("watches.wear.status").text)
        assertEquals(View.VISIBLE, panel.findViewWithTag<View>("watches.wear.error").visibility)
        panel.refresh()
        assertEquals(app.getString(R.string.connected), panel.findViewWithTag<TextView>("watches.wear.status").text)
        assertEquals(View.VISIBLE, panel.findViewWithTag<View>("watches.wear.checking").visibility)
        wear.removeAt(0)(Result.success(true))
        assertEquals(View.GONE, panel.findViewWithTag<View>("watches.wear.error").visibility)
    }
    @Test
    fun unavailableWearApiUsesLocalizedMessageAndClearsReachability() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        var response: Result<Boolean> = Result.success(true)
        val panel = WatchesPanel(app, openAlarms = {},
            checkWearOs = { it(response) },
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
    fun arbitrarySdkErrorsNeverReachWearRow() {
        val app = ApplicationProvider.getApplicationContext<CutoutApplication>()
        val failure = Result.failure<Boolean>(IllegalStateException("ConnectionResult{internal SDK details}"))
        val panel = WatchesPanel(app, openAlarms = {},
            checkWearOs = { it(failure) },
            hasNotificationPermission = { true })
        panel.refresh()
        assertEquals(app.getString(R.string.watches_check_failed),
            panel.findViewWithTag<TextView>("watches.wear.error").text.toString())
    }

}
