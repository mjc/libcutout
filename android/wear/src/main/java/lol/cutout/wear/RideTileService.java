package lol.cutout.wear;

import androidx.wear.protolayout.DimensionBuilders;
import androidx.wear.protolayout.LayoutElementBuilders;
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
        if (state.fresh()) {
            long liveUntil = now + Math.max(1L, state.remainingLifetimeMs());
            timeline.addTimelineEntry(entry(liveLayout(state), now, liveUntil));
            timeline.addTimelineEntry(entry(fallbackLayout("STALE"), liveUntil, Long.MAX_VALUE));
        } else {
            timeline.addTimelineEntry(entry(
                    fallbackLayout(state.getConnected() ? "STALE" : "DISCONNECTED"),
                    now,
                    Long.MAX_VALUE));
        }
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

    private static LayoutElementBuilders.Text text(String value, float size) {
        return new LayoutElementBuilders.Text.Builder().setText(value)
                .setFontStyle(new LayoutElementBuilders.FontStyle.Builder()
                        .setSize(DimensionBuilders.sp(size)).build())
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

    private static LayoutElementBuilders.Layout liveLayout(WearRideState state) {
        LayoutElementBuilders.Column root = new LayoutElementBuilders.Column.Builder()
                .addContent(text("LIVE RIDE", 12f))
                .addContent(text(state.speedText() + " mph", 28f))
                .addContent(text("Battery " + (state.getBatteryPercent() == null
                        ? "--" : state.getBatteryPercent() + "%"), 14f))
                .addContent(text("Margin " + (state.getHeadroomPermille() == null
                        ? "--" : (state.getHeadroomPermille() / 10) + "%"), 14f))
                .build();
        return new LayoutElementBuilders.Layout.Builder().setRoot(root).build();
    }

    private static LayoutElementBuilders.Layout fallbackLayout(String status) {
        LayoutElementBuilders.Column root = new LayoutElementBuilders.Column.Builder()
                .addContent(text(status, 12f))
                .addContent(text("-- mph", 28f))
                .addContent(text("Battery --", 14f))
                .addContent(text("Margin --", 14f))
                .build();
        return new LayoutElementBuilders.Layout.Builder().setRoot(root).build();
    }
}
