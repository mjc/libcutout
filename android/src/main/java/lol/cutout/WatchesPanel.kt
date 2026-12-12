package lol.cutout

import android.content.Context
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.google.android.gms.wearable.CapabilityClient
import com.google.android.gms.wearable.Wearable

/** Report reachable CutOut companions separately from phone pairing and vehicle telemetry. */
internal class WatchesPanel(
    context: Context,
    private val app: CutoutApplication,
    openAlarms: () -> Unit,
) : ScrollView(context) {
    private val ui = CutoutUi(context)
    private val page = ui.column()
    private val wear = companion(R.string.watches_wear, R.string.watches_wear_help)
    private val garmin = companion(R.string.watches_garmin, R.string.watches_garmin_help)
    private var generation = 0L

    init {
        page.setPadding(ui.dp(20), ui.dp(12), ui.dp(20), ui.dp(24))
        addView(page)
        page.addView(ui.navigationRow(context.getString(R.string.phone_alarm_title), CutoutSymbol.BELL, openAlarms).apply {
            tag = "watches.alarms"
            background = ui.rounded(18, outlined = false)
        })
        page.addView(ui.space(20))
        page.addView(ui.action(context.getString(R.string.watches_refresh)) { refresh() })
    }

    private fun companion(name: Int, instructions: Int): TextView {
        val card = ui.column().apply {
            setPadding(ui.dp(18), ui.dp(16), ui.dp(18), ui.dp(16))
            background = ui.rounded(18, outlined = false)
        }
        page.addView(card, LinearLayout.LayoutParams(-1, -2))
        page.addView(ui.space(16))
        card.addView(ui.text(context.getString(name), 20f, true).apply { isAccessibilityHeading = true })
        card.addView(ui.space(6))
        val state = ui.text("", 16f, true).apply { accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE }
        card.addView(state)
        card.addView(ui.space(10))
        card.addView(ui.text(context.getString(instructions), 15f, color = ui.muted))
        return state
    }

    fun refresh() {
        val request = ++generation
        garmin.setText(if (app.garminConnected) R.string.connected else R.string.watches_missing)
        wear.setText(R.string.watches_checking)
        Wearable.getCapabilityClient(context)
            .getCapability("cutout_ride_v1", CapabilityClient.FILTER_REACHABLE)
            .addOnCompleteListener { result ->
                if (request != generation) return@addOnCompleteListener
                wear.setText(when {
                    !result.isSuccessful -> R.string.watches_check_failed
                    result.result.nodes.isEmpty() -> R.string.watches_missing
                    else -> R.string.connected
                })
            }
    }

    override fun onDetachedFromWindow() {
        generation++
        super.onDetachedFromWindow()
    }
}
