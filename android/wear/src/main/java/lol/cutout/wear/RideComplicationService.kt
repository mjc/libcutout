package lol.cutout.wear

import androidx.wear.watchface.complications.data.ComplicationType
import androidx.wear.watchface.complications.data.PlainComplicationText
import androidx.wear.watchface.complications.data.ShortTextComplicationData
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService.ComplicationRequestListener
import androidx.wear.watchface.complications.datasource.ComplicationRequest
import androidx.wear.watchface.complications.datasource.ComplicationDataTimeline
import androidx.wear.watchface.complications.datasource.TimeInterval
import androidx.wear.watchface.complications.datasource.TimelineEntry
import androidx.wear.watchface.complications.data.TimeRange
import java.time.Instant

class RideComplicationService : ComplicationDataSourceService() {
    override fun getPreviewData(type: ComplicationType) = fallbackData()

    override fun onComplicationRequest(
        request: ComplicationRequest,
        listener: ComplicationRequestListener,
    ) {
        if (request.complicationType != ComplicationType.SHORT_TEXT) {
            listener.onComplicationData(null)
            return
        }
        val state = WearRideState.read(this)
        val start = Instant.now()
        val remaining = state.remainingLifetimeMs()
        if (remaining == 0L || state.speedMmPerSecond == null || state.speedDisplayText == null) {
            listener.onComplicationData(fallbackData())
            return
        }
        val end = start.plusMillis(remaining)
        listener.onComplicationDataTimeline(
            ComplicationDataTimeline(
                defaultComplicationData = fallbackData(),
                timelineEntries = listOf(
                    TimelineEntry(
                        validity = TimeInterval(start, end),
                        complicationData = speedData(state),
                    ),
                ),
            ),
        )
    }

    private fun fallbackData() = ShortTextComplicationData.Builder(
        text = PlainComplicationText.Builder("--").build(),
        contentDescription = PlainComplicationText.Builder("CutOut speed unavailable").build(),
    ).setValidTimeRange(TimeRange.ALWAYS).build()

    private fun speedData(state: WearRideState) = ShortTextComplicationData.Builder(
        text = PlainComplicationText.Builder(state.speedText()).build(),
        contentDescription = PlainComplicationText.Builder(
            "CutOut speed ${state.speedText()} ${state.speedUnit()}, margin ${state.marginSeverity}",
        ).build(),
    ).setTitle(PlainComplicationText.Builder(state.speedUnit()).build())
        .setValidTimeRange(TimeRange.ALWAYS).build()
}
