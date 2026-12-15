import CutoutMobile
import CutoutMobileFFI
import Foundation
import SwiftUI

struct RideMapSummaryView: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    let snapshot: MobileRideMapSnapshotDto?
    let speed: SpeedReadout
    let vehicleName: String?
    var climbText: String? = nil

    enum IndicatorState: Equatable {
        case associatedFresh
        case associatedWithoutTelemetry
        case associatedStale
        case gpsOnly
        case terminal
        case unavailable

        static func state(for snapshot: MobileRideMapSnapshotDto?) -> Self {
            guard let snapshot else { return .unavailable }
            switch snapshot.state {
            case .active, .paused:
                switch snapshot.telemetryState {
                case .associatedFresh: return .associatedFresh
                case .associatedNoTelemetry: return .associatedWithoutTelemetry
                case .associatedStale: return .associatedStale
                case .gpsOnly: return .gpsOnly
                case .unknown: return .unavailable
                }
            case .draft, .stopped, .saved, .discarded, .interrupted, .imported:
                return .terminal
            }
        }

        @MainActor
        var accessibilityValue: String {
            switch self {
            case .associatedFresh:
                localizedAppText("ride_map.wheel_data.receiving")
            case .associatedWithoutTelemetry:
                localizedAppText("ride_map.wheel_data.waiting")
            case .associatedStale, .unavailable:
                localizedAppText("ride_map.wheel_data.unavailable")
            case .gpsOnly, .terminal:
                ""
            }
        }
    }

    @MainActor
    static func speedText(for speed: SpeedReadout) -> String {
        guard speed.millimetersPerSecond != nil else {
            return localizedAppText("ride_map.speed_unavailable")
        }
        return "\(speed.displayValue) \(speed.displayUnit)"
    }

    @MainActor
    static func vehicleLabel(for identity: String?) -> String {
        RideMapMetricFormatting.vehicleLabel(
            identity: identity,
            resolve: { _ in nil },
            noIdentityFallback: localizedAppText("ride_map.gps_only")
        )
    }

    var body: some View {
        if let snapshot {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Circle()
                        .fill(
                            snapshot.state == .active
                                ? RideHorizonTheme.mint : indicatorColor(for: Self.IndicatorState.state(for: snapshot))
                        )
                        .frame(width: 8, height: 8)
                        .accessibilityHidden(true)
                    Text(
                        "\(snapshot.state == .paused ? localizedAppText("ride_map.history_paused") : "Recording") · \(vehicleName ?? Self.vehicleLabel(for: snapshot.associatedVehicle))"
                    )
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.mint)
                    .fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 8)
                    Text(RideMapMetricFormatting.elapsedTimeText(for: snapshot.summary))
                        .font(.headline.weight(.bold).monospacedDigit())
                        .foregroundStyle(RideHorizonTheme.ink)
                }
                .accessibilityElement(children: .combine)
                .accessibilityValue(Self.IndicatorState.state(for: snapshot).accessibilityValue)
                metricRow(for: snapshot)
            }
            .padding(.horizontal, 20)
            .padding(.top, 12)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("ride-map.summary")
        } else {
            // The lifecycle title above owns the no-active state. Keeping the
            // summary slot empty avoids repeating the same message in the card.
            EmptyView()
        }
    }

    private func distanceText(for snapshot: MobileRideMapSnapshotDto) -> String {
        RideMapMetricFormatting.distanceText(for: snapshot.summary)
    }

    private func indicatorColor(for state: IndicatorState) -> Color {
        switch state {
        case .associatedFresh:
            RideHorizonTheme.mint
        case .associatedWithoutTelemetry, .associatedStale:
            RideHorizonTheme.peach
        case .gpsOnly, .terminal, .unavailable:
            RideHorizonTheme.mutedInk
        }
    }

    @ViewBuilder
    private func metricRow(for snapshot: MobileRideMapSnapshotDto) -> some View {
        if dynamicTypeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: 12) { metrics(for: snapshot) }
        } else {
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .firstTextBaseline, spacing: 12) { metrics(for: snapshot) }
                VStack(alignment: .leading, spacing: 12) { metrics(for: snapshot) }
            }
        }
    }

    @ViewBuilder
    private func metrics(for snapshot: MobileRideMapSnapshotDto) -> some View {
        RideMapMetric(
            value: distanceText(for: snapshot),
            label: localizedAppText("ride_map.metric_distance"),
            ink: RideHorizonTheme.peach,
            mutedInk: RideHorizonTheme.mutedInk
        )
        RideMapMetric(
            value: speed.millimetersPerSecond == nil ? speed.displayValue : Self.speedText(for: speed),
            label: localizedAppText(
                snapshot.liveSpeed?.source == .phoneGps ? "euc.metric.gps_speed" : "ride_map.metric_average_speed"),
            spokenValue: Self.speedText(for: speed),
            ink: RideHorizonTheme.ink,
            mutedInk: RideHorizonTheme.mutedInk
        )
        RideMapMetric(
            value: climbText ?? RideMapMetricFormatting.movingTimeText(for: snapshot.summary),
            label: localizedAppText(climbText == nil ? "ride_map.metric_moving_time" : "ride_map.metric_climb"),
            spokenValue: climbText ?? RideMapMetricFormatting.movingTimeSpokenValue(for: snapshot.summary),
            ink: RideHorizonTheme.ink,
            mutedInk: RideHorizonTheme.mutedInk
        )
    }
}

private struct RideMapMetric: View {
    let value: String
    let label: String
    var spokenValue: String? = nil
    let ink: Color
    let mutedInk: Color

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(value)
                .font(.title2.weight(.bold).monospacedDigit())
                .foregroundStyle(ink)
                .fixedSize(horizontal: false, vertical: true)
            Text(label)
                .font(.caption.weight(.medium))
                .foregroundStyle(mutedInk)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(spokenValue ?? value)
    }
}
