import CutoutMobile
import CutoutMobileFFI
import SwiftUI

struct RideMapHistoryListView: View {
    let rides: [MobileRideMapHistorySummaryDto]
    let canLoadMore: Bool
    let selectedRideID: String?
    var thumbnailsByRideID: [String: [MobileRouteThumbnailPointDto]] = [:]
    var emptyMessage: String? = nil
    let select: (String) -> Void
    let loadMore: () -> Void

    var body: some View {
        let monthSections = RideHistoryMonthGrouping.group(
            rides,
            createdAtMs: \.createdAtMilliseconds,
            distanceMm: { UInt64(max(0, ($0.summary.distanceMeters * 1_000).rounded())) },
            durationMs: \.summary.durationMilliseconds
        )

        VStack(spacing: 0) {
            if rides.isEmpty, let emptyMessage {
                Text(emptyMessage)
                    .font(.subheadline)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.vertical, 12)
                    .accessibilityIdentifier("ride-map.history-week-empty")
            } else {
                LazyVStack(spacing: 0) {
                    ForEach(monthSections) { section in
                        ForEach(section.rides, id: \.rideID) { ride in
                            RideMapHistoryRow(
                                rideID: ride.rideID,
                                isSelected: ride.rideID == selectedRideID,
                                title: RideMapMetricFormatting.vehicleLabel(
                                    identity: ride.associatedVehicle ?? ride.candidateVehicle,
                                    resolve: { _ in ride.vehicleDisplayName },
                                    noIdentityFallback: localizedAppText("ride_map.gps_only")
                                ),
                                vehicle: RideMapMetricFormatting.vehicleLabel(
                                    identity: ride.associatedVehicle ?? ride.candidateVehicle,
                                    resolve: { _ in ride.vehicleDisplayName },
                                    noIdentityFallback: localizedAppText("ride_map.gps_only")
                                ),
                                subtitle:
                                    "\(rideTitle(for: ride)) · \(RideMapMetricFormatting.elapsedTimeText(for: ride.summary))",
                                distance: distanceText(for: ride.summary),
                                elapsedTime: RideMapMetricFormatting.elapsedTimeText(for: ride.summary),
                                elapsedTimeSpokenValue: RideMapMetricFormatting.elapsedTimeSpokenValue(
                                    for: ride.summary),
                                movingTime: RideMapMetricFormatting.movingTimeText(for: ride.summary),
                                movingTimeSpokenValue: RideMapMetricFormatting.movingTimeSpokenValue(for: ride.summary),
                                thumbnailPoints: thumbnailsByRideID[ride.rideID],
                                select: { select(ride.rideID) }
                            )
                            .id(ride.rideID)
                        }
                    }
                }
                .scrollTargetLayout()
            }
            if canLoadMore {
                Button(action: loadMore) {
                    Text(localizedAppText("ride_map.history_load_more"))
                        .frame(minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.bordered)
                .accessibilityIdentifier("ride-map.history-load-more")
                .padding(.vertical, 8)
            }
        }
    }

    private func distanceText(for summary: MobileRideMapSummaryDto) -> String {
        RideMapMetricFormatting.distanceText(for: summary)
    }

    static func selectionAccessibilityValue(isSelected: Bool) -> String {
        localizedAppText(isSelected ? "ride_map.history_selected" : "ride_map.history_not_selected")
    }

    private func rideTitle(for ride: MobileRideMapHistorySummaryDto) -> String {
        RideMapMetricFormatting.recordedAtText(for: ride.createdAtMilliseconds)
    }
}

struct RideMapHistoryRow: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let rideID: String
    let isSelected: Bool
    let title: String
    var subtitle: String = ""
    let vehicle: String
    let distance: String
    var elapsedTime: String = "--"
    var elapsedTimeSpokenValue: String? = nil
    let movingTime: String
    var movingTimeSpokenValue: String? = nil
    var thumbnailPoints: [MobileRouteThumbnailPointDto]? = nil
    let select: () -> Void

    var body: some View {
        Button(action: select) {
            HStack(alignment: .center, spacing: 12) {
                RideRouteThumbnailView(points: thumbnailPoints ?? [])
                    .frame(width: 48, height: 48)
                VStack(alignment: .leading, spacing: 6) {
                    Text(title)
                        .font(.headline)
                        .fixedSize(horizontal: false, vertical: true)
                    Text(subtitle.isEmpty ? vehicle : subtitle)
                        .font(.subheadline)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                        .fixedSize(horizontal: false, vertical: true)
                    if dynamicTypeSize.isAccessibilitySize {
                        measurements
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if !dynamicTypeSize.isAccessibilitySize {
                    measurements
                        .multilineTextAlignment(.trailing)
                }
            }
            .padding(.horizontal, 0)
            .padding(.vertical, 9)
            .frame(maxWidth: .infinity, minHeight: 64, alignment: .leading)
            .background(RideHorizonTheme.canvas)
            .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(RideHorizonTheme.ink)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
        .accessibilityValue(RideMapHistoryListView.selectionAccessibilityValue(isSelected: isSelected))
        .accessibilityIdentifier("ride-map.history-\(rideID)")
    }

    private var measurements: some View {
        VStack(alignment: dynamicTypeSize.isAccessibilitySize ? .leading : .trailing, spacing: 6) {
            Text(distance).font(.subheadline.weight(.bold)).foregroundStyle(RideHorizonTheme.ink)
        }
        .monospacedDigit()
        .fixedSize(horizontal: false, vertical: true)
    }
}
