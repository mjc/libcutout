package lol.cutout.wear

import androidx.wear.watchface.complications.data.ComplicationType
import androidx.wear.watchface.complications.data.PlainComplicationText
import androidx.wear.watchface.complications.data.ShortTextComplicationData
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService.ComplicationRequestListener
import androidx.wear.watchface.complications.datasource.ComplicationRequest
import androidx.wear.watchface.complications.data.TimeRange
import java.time.Instant

class RideComplicationService : ComplicationDataSourceService() {
    override fun getPreviewData(type: ComplicationType) = data(WearRideState.read(this))

    override fun onComplicationRequest(
        request: ComplicationRequest,
        listener: ComplicationRequestListener,
    ) {
        if (request.complicationType != ComplicationType.SHORT_TEXT) {
            listener.onComplicationData(null)
            return
        }
        listener.onComplicationData(data(WearRideState.read(this)))
    }

    private fun data(state: WearRideState) = ShortTextComplicationData.Builder(
        text = PlainComplicationText.Builder(
            if (!state.fresh()) "--" else "${state.speedText()} mph",
        ).build(),
        contentDescription = PlainComplicationText.Builder(
            if (!state.connected) "CutOut disconnected" else if (!state.fresh()) "CutOut telemetry stale" else "CutOut speed",
        ).build(),
    ).setValidTimeRange(TimeRange.between(
        Instant.now(),
        Instant.now().plusMillis(
            if (state.fresh()) state.remainingLifetimeMs().coerceAtLeast(1L)
            else 60L * 60L * 1_000L,
        ),
    )).build()
}
