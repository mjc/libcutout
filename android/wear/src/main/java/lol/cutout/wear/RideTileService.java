package lol.cutout.wear;

import androidx.wear.protolayout.ColorBuilders;
import androidx.wear.protolayout.DimensionBuilders;
import androidx.wear.protolayout.LayoutElementBuilders;
import androidx.wear.protolayout.ModifiersBuilders;
import androidx.wear.protolayout.TimelineBuilders;
import androidx.wear.tiles.RequestBuilders;
import androidx.wear.protolayout.ResourceBuilders;
import androidx.wear.tiles.TileBuilders;
import androidx.wear.tiles.TileService;
import com.google.common.util.concurrent.Futures;
import com.google.common.util.concurrent.ListenableFuture;

public final class RideTileService extends TileService {
    @Override
    public ListenableFuture<TileBuilders.Tile> onTileRequest(RequestBuilders.TileRequest request) {
        WearRideState state = WearRideState.Companion.read(this);
        long now = System.currentTimeMillis();
        TimelineBuilders.Timeline.Builder timeline = new TimelineBuilders.Timeline.Builder();
        // Tile timeline transitions can be delayed or throttled past the telemetry expiry.
        // Always label this immutable tile snapshot as the last observed reading instead.
        timeline.addTimelineEntry(entry(lastObservedLayout(state), now, Long.MAX_VALUE));
        return Futures.immediateFuture(new TileBuilders.Tile.Builder()
                .setResourcesVersion("1")
                .setTileTimeline(timeline.build())
                .setFreshnessIntervalMillis(1_000L)
                .build());
    }

    @Override
    public ListenableFuture<ResourceBuilders.Resources> onTileResourcesRequest(RequestBuilders.ResourcesRequest request) {
        return Futures.immediateFuture(new ResourceBuilders.Resources.Builder().setVersion("1").build());
    }

    private static LayoutElementBuilders.Text text(String value, float size, int argbColor) {
        return new LayoutElementBuilders.Text.Builder().setText(value)
                .setFontStyle(new LayoutElementBuilders.FontStyle.Builder()
                        .setSize(DimensionBuilders.sp(size))
                        .setColor(ColorBuilders.argb(argbColor))
                        .build())
                .build();
    }

    private static TimelineBuilders.TimelineEntry entry(
            LayoutElementBuilders.Layout layout,
            long start,
            long end) {
        TimelineBuilders.TimeInterval validity = new TimelineBuilders.TimeInterval.Builder()
                .setStartMillis(start)
                .setEndMillis(end)
                .build();
        return new TimelineBuilders.TimelineEntry.Builder()
                .setLayout(layout)
                .setValidity(validity)
                .build();
    }

    private LayoutElementBuilders.Layout lastObservedLayout(WearRideState state) {
        final int canvas = 0xFF121019;
        final int gold = 0xFFFFAC76;
        final int green = 0xFF69E7D0;
        final int blue = 0xFF91D9FF;
        final int white = 0xFFFFF6EC;
        final int gray = 0xFFC4BCCF;
        String status = state.getPublishedAtEpochMs() > 0L
                ? getString(R.string.last_observed, android.text.format.DateFormat.getTimeFormat(this)
                        .format(new java.util.Date(state.getPublishedAtEpochMs())))
                : getString(state.getConnected() ? R.string.waiting_for_data : R.string.offline);
        String speedLabel = state.getSpeedDisplayText() == null
                ? "--"
                : state.speedText() + (state.speedUnit().isEmpty() ? "" : " " + state.speedUnit());
        LayoutElementBuilders.Column column = new LayoutElementBuilders.Column.Builder()
                .addContent(text("CutOut", 14f, gold))
                .addContent(text(status, 11f, gray))
                .addContent(text(speedLabel, 28f, white))
                .addContent(text(getString(R.string.battery) + " " + (state.getBatteryPercent() == null
                        ? "--" : state.getBatteryPercent() + "%"), 14f, green))
                .addContent(text(getString(R.string.margin) + " " + (state.getHeadroomPermille() == null
                        ? "--" : (state.getHeadroomPermille() / 10) + "%"), 14f, blue))
                .build();
        LayoutElementBuilders.Box root = new LayoutElementBuilders.Box.Builder()
                .setWidth(DimensionBuilders.expand())
                .setHeight(DimensionBuilders.expand())
                .setHorizontalAlignment(LayoutElementBuilders.HORIZONTAL_ALIGN_CENTER)
                .setVerticalAlignment(LayoutElementBuilders.VERTICAL_ALIGN_CENTER)
                .setModifiers(new ModifiersBuilders.Modifiers.Builder()
                        .setBackground(new ModifiersBuilders.Background.Builder()
                                .setColor(ColorBuilders.argb(canvas))
                                .build())
                        .build())
                .addContent(column)
                .build();
        return new LayoutElementBuilders.Layout.Builder().setRoot(root).build();
    }
}
