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
import java.time.Instant;

public final class RideTileService extends TileService {
    @Override
    public ListenableFuture<TileBuilders.Tile> onTileRequest(RequestBuilders.TileRequest request) {
        WearRideState state = WearRideState.Companion.read(this);
        String status = !state.getConnected() ? "DISCONNECTED" : !state.fresh() ? "STALE" : "LIVE RIDE";
        LayoutElementBuilders.Column root = new LayoutElementBuilders.Column.Builder()
                .addContent(text(status, 12f))
                .addContent(text(state.speedText() + " mph", 28f))
                .addContent(text("Battery " + (state.getBatteryPercent() == null ? "--" : state.getBatteryPercent() + "%"), 14f))
                .addContent(text("Margin " + (state.getHeadroomPermille() == null ? "--" : (state.getHeadroomPermille() / 10) + "%"), 14f))
                .build();
        LayoutElementBuilders.Layout layout = new LayoutElementBuilders.Layout.Builder().setRoot(root).build();
        long now = System.currentTimeMillis();
        // Keep the metric-free fallback visible after live telemetry expires.
        long validFor = state.fresh()
                ? Math.max(1L, state.remainingLifetimeMs())
                : 60L * 60L * 1_000L;
        TimelineBuilders.TimeInterval validity = new TimelineBuilders.TimeInterval.Builder()
                .setStartMillis(now)
                .setEndMillis(now + validFor)
                .build();
        TimelineBuilders.Timeline timeline = new TimelineBuilders.Timeline.Builder()
                .addTimelineEntry(new TimelineBuilders.TimelineEntry.Builder()
                        .setLayout(layout).setValidity(validity).build())
                .build();
        return Futures.immediateFuture(new TileBuilders.Tile.Builder()
                .setResourcesVersion("1")
                .setTileTimeline(timeline)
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
}
