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
            HStack(alignment: .firstTextBaseline) {
                Text(localizedAppText("ride_map.history_recent"))
                    .font(.title3.weight(.bold))
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 8)
                Text("\(rides.count)")
                    .font(.caption.weight(.bold).monospacedDigit())
                    .foregroundStyle(PevColors.muted)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(PevColors.pageBackground, in: Capsule())
                    .accessibilityHidden(true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.bottom, 12)

            if rides.isEmpty, let emptyMessage {
                Text(emptyMessage)
                    .font(.subheadline)
                    .foregroundStyle(PevColors.muted)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.vertical, 12)
                    .accessibilityIdentifier("ride-map.history-week-empty")
            } else {
                LazyVStack(spacing: 8) {
                    ForEach(monthSections) { section in
                        RideHistoryMonthSectionHeader(
                            title: section.title,
                            rideCount: section.rides.count,
                            totalDistanceMm: section.totalDistanceMm
                        )
                        ForEach(section.rides, id: \.rideID) { ride in
                            RideMapHistoryRow(
                                rideID: ride.rideID,
                                isSelected: ride.rideID == selectedRideID,
                                title: rideTitle(for: ride),
                                vehicle: RideMapMetricFormatting.vehicleLabel(
                                    identity: ride.associatedVehicle ?? ride.candidateVehicle,
                                    resolve: { _ in ride.vehicleDisplayName },
                                    noIdentityFallback: localizedAppText("ride_map.gps_only")
                                ),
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
                if let thumbnailPoints, !thumbnailPoints.isEmpty {
                    RideRouteThumbnailView(points: thumbnailPoints)
                        .frame(width: 56, height: 42)
                }
                VStack(alignment: .leading, spacing: 6) {
                    Text(title)
                        .font(.headline)
                        .fixedSize(horizontal: false, vertical: true)
                    Text(vehicle)
                        .font(.subheadline)
                        .foregroundStyle(PevColors.muted)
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
                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(PevColors.muted)
                    .accessibilityHidden(true)
            }
            .padding(12)
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .background(
                isSelected ? PevColors.cardFill : PevColors.pageBackground,
                in: RoundedRectangle(cornerRadius: 12)
            )
            .overlay {
                RoundedRectangle(cornerRadius: 12)
                    .strokeBorder(isSelected ? PevColors.brand : PevColors.cardStroke.opacity(0.5), lineWidth: 1)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(PevColors.primaryText)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
        .accessibilityValue(RideMapHistoryListView.selectionAccessibilityValue(isSelected: isSelected))
        .accessibilityIdentifier("ride-map.history-\(rideID)")
    }

    private var measurements: some View {
        VStack(alignment: dynamicTypeSize.isAccessibilitySize ? .leading : .trailing, spacing: 6) {
            Text(distance).font(.subheadline.weight(.semibold))
            Text(localizedAppText("ride_map.elapsed_time", elapsedTime))
                .font(.caption).foregroundStyle(PevColors.muted)
                .accessibilityLabel(localizedAppText("ride_map.elapsed_time", elapsedTimeSpokenValue ?? elapsedTime))
            Text(localizedAppText("ride_map.moving_time", movingTime))
                .font(.caption).foregroundStyle(PevColors.muted)
                .accessibilityLabel(localizedAppText("ride_map.moving_time", movingTimeSpokenValue ?? movingTime))
        }
        .monospacedDigit()
        .fixedSize(horizontal: false, vertical: true)
    }
}
