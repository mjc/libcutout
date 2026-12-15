import CutoutMobile
import CutoutMobileFFI
import MapKit
import SwiftUI

struct RideMapVehicleOption: Hashable, Identifiable {
    let identity: String
    let label: String

    var id: String { identity }
}

enum RideMapHistoryRouteState: Equatable {
    case loading
    case error
    case empty
    case emptyViewport
    case ready
}

struct RideMapHistoryFilterBar: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let dateTitle: String
    let vehicleTitle: String
    let vehicleOptions: [RideMapVehicleOption]
    let hasActiveFilters: Bool
    let includeShortRides: Bool
    let setDateFilter: (RideHistoryModel.DateFilter) -> Void
    let setVehicleFilter: (String?) -> Void
    let setIncludeShortRides: @MainActor @Sendable (Bool) -> Void
    let clearFilters: () -> Void

    var body: some View {
        Group {
            // Text size chooses the arrangement; filter values never add or remove rows.
            if dynamicTypeSize.isAccessibilitySize {
                VStack(spacing: 0) {
                    HStack(spacing: 0) {
                        dateMenu
                        clearButton
                    }
                    Divider().padding(.horizontal, 12)
                    vehicleMenu
                }
            } else {
                HStack(spacing: 0) {
                    dateMenu
                    Divider().frame(height: 20)
                    vehicleMenu
                    Divider().frame(height: 20)
                    clearButton
                }
            }
        }
        .buttonStyle(.plain)
        .menuStyle(.button)
        .menuIndicator(.hidden)
        .background(RideHorizonTheme.cardSurface, in: RoundedRectangle(cornerRadius: 14))
        .overlay {
            RoundedRectangle(cornerRadius: 14)
                .strokeBorder(RideHorizonTheme.divider.opacity(0.5), lineWidth: 1)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-map.history-filters")
    }

    private var dateMenu: some View {
        Menu {
            Button(localizedAppText("ride_map.history_last_30_days")) {
                setDateFilter(.last30Days)
            }
            Button(localizedAppText("ride_map.history_all_time")) {
                setDateFilter(.allTime)
            }
            Divider()
            Toggle(
                localizedAppText("ride_map.history_show_short_rides"),
                isOn: Binding(
                    get: { includeShortRides },
                    set: setIncludeShortRides
                )
            )
            .accessibilityIdentifier("ride-map.history-show-short-rides")
        } label: {
            filterLabel(title: dateTitle)
        }
        .frame(maxWidth: .infinity, minHeight: 44)
        .accessibilityIdentifier("ride-map.history-date-filter")
    }

    private var vehicleMenu: some View {
        Menu {
            Button(localizedAppText("ride_map.history_all_vehicles")) {
                setVehicleFilter(nil)
            }
            ForEach(vehicleOptions) { vehicle in
                Button(vehicle.label) { setVehicleFilter(vehicle.identity) }
            }
        } label: {
            filterLabel(title: vehicleTitle)
        }
        .frame(maxWidth: .infinity, minHeight: 44)
        .accessibilityIdentifier("ride-map.history-vehicle-filter")
    }

    private var clearButton: some View {
        Button(action: clearFilters) {
            Image(systemName: "xmark")
                .font(.subheadline.weight(.semibold))
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .foregroundStyle(hasActiveFilters ? RideHorizonTheme.peach : RideHorizonTheme.mutedInk)
        .disabled(!hasActiveFilters)
        .accessibilityLabel(localizedAppText("ride_map.history_clear_filters"))
        .accessibilityIdentifier("ride-map.history-clear-filters")
        .help(localizedAppText("ride_map.history_clear_filters"))
    }

    private func filterLabel(title: String) -> some View {
        HStack(spacing: 6) {
            Text(title)
                .lineLimit(
                    dynamicTypeSize.isAccessibilitySize ? 2 : 1,
                    reservesSpace: dynamicTypeSize.isAccessibilitySize
                )
                .truncationMode(.tail)
                .frame(maxWidth: .infinity, alignment: .leading)
            Image(systemName: "chevron.down")
                .font(.caption2.weight(.semibold))
                .foregroundStyle(RideHorizonTheme.mutedInk)
                .accessibilityHidden(true)
        }
        .font(.subheadline.weight(.semibold))
        .foregroundStyle(RideHorizonTheme.ink)
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .frame(minHeight: 44)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
    }
}

struct RideMapHistoryRouteSection: View {
    let displayPoints: [MobileRideMapRouteDisplayPoint]
    let routeID: String
    let projectionVersion: UInt64
    let endpointMetadata: MobileRideMapRouteEndpointMetadata
    let cameraRegion: MobileRideMapCameraRegion?
    let segments: [MobileRideMapSegmentDisplayMetadata]
    let mapHeight: CGFloat
    let state: RideMapHistoryRouteState
    let pointsTruncated: Bool
    let segmentsOmittedByBudget: Bool
    @Binding var mapPosition: MapCameraPosition
    @Binding var isApplyingCamera: Bool
    @State private var fittedRouteID: String?
    let cameraDidChange: (MKCoordinateRegion) -> Void
    let cameraSpanDidChange: (MKCoordinateSpan) -> Void
    let defaultCameraSpan: MKCoordinateSpan
    let previouslyFittedCameraID: String?
    let cameraFitDidApply: (String) -> Void

    var body: some View {
        VStack(spacing: 0) {
            ZStack {
                RideMapCanvasView(
                    points: displayPoints,
                    routeID: routeID,
                    projectionVersion: projectionVersion,
                    showsStartMarker: true,
                    showsEndMarker: true,
                    showsCurrentMarker: false,
                    endpointMetadata: endpointMetadata,
                    cameraRegion: cameraRegion,
                    segments: segments,
                    contextRoutes: [],
                    fitsRouteOnChange: true,
                    cameraFitID: RideMapCanvasView.cameraFitID(routeID: routeID),
                    interactionModes: .zoom,
                    mapPosition: $mapPosition,
                    isApplyingCamera: $isApplyingCamera,
                    cameraDidChange: cameraDidChange,
                    cameraSpanDidChange: cameraSpanDidChange,
                    defaultCameraSpan: defaultCameraSpan,
                    previouslyFittedCameraID: previouslyFittedCameraID,
                    cameraFitDidApply: cameraFitDidApply
                )

                if state == .loading {
                    RideMapHistoryLoadingSurface(identifier: "ride-map.history-map-loading")
                } else if state == .error {
                    Label(
                        localizedAppText("ride_map.route_load_failed"),
                        systemImage: "exclamationmark.triangle"
                    )
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.peach)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(RideHorizonTheme.cardSurface, in: Capsule())
                    .accessibilityIdentifier("ride-map.history-map-error")
                } else if state == .empty {
                    ContentUnavailableView(
                        localizedAppText("ride_map.no_points"),
                        systemImage: "location.slash"
                    )
                    .accessibilityIdentifier("ride-map.history-map-empty")
                }
            }
            .frame(height: mapHeight)
            .frame(maxWidth: .infinity)

            if pointsTruncated || segmentsOmittedByBudget {
                Text(localizedAppText("ride_map.history_map_preview"))
                    .font(.caption)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("ride-map.history-preview")
            }
        }
    }
}

struct RideMapHistorySearchField: View {
    @Binding var searchText: String
    var isSearchFocused: FocusState<Bool>.Binding? = nil
    @FocusState private var localFocus: Bool

    var body: some View {
        HorizonInputBox {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .accessibilityHidden(true)
                TextField(localizedAppText("ride_map.history_search"), text: $searchText)
                    .textFieldStyle(.plain)
                    .submitLabel(.search)
                    .focused(isSearchFocused ?? $localFocus)
                    .accessibilityIdentifier("ride-map.history-search")
                if !searchText.isEmpty {
                    Button {
                        searchText = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                            .frame(minWidth: 32, minHeight: 32)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(localizedAppText("ride_map.history_clear_search"))
                    .accessibilityIdentifier("ride-map.history-search-clear")
                }
            }
            .font(.subheadline)
            .padding(.horizontal, 2)
            .frame(minHeight: 48)
        }
    }
}

struct RideMapHistoryRecordingStatus: View {
    let isPaused: Bool
    let returnToLive: () -> Void

    var body: some View {
        Button(action: returnToLive) {
            HStack(spacing: 10) {
                Circle()
                    .fill(isPaused ? RideHorizonTheme.peach : RideHorizonTheme.mint)
                    .frame(width: 8, height: 8)
                    .accessibilityHidden(true)
                Text(localizedAppText(isPaused ? "ride_map.history_paused" : "ride_map.history_recording_continues"))
                    .font(.subheadline.weight(.semibold))
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .accessibilityHidden(true)
            }
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(RideHorizonTheme.ink)
        .accessibilityHint(localizedAppText("ride_map.return_live"))
        .accessibilityIdentifier("ride-map.return-live")
    }
}

struct RideMapHistoryListSection: View {
    let rides: [MobileRideMapHistorySummaryDto]
    let canLoadMore: Bool
    let selectedRideID: String?
    var thumbnailsByRideID: [String: [MobileRouteThumbnailPointDto]] = [:]
    var emptyMessage: String? = nil
    let select: (String) -> Void
    let loadMore: () -> Void

    var body: some View {
        RideMapHistoryListView(
            rides: rides,
            canLoadMore: canLoadMore,
            selectedRideID: selectedRideID,
            thumbnailsByRideID: thumbnailsByRideID,
            emptyMessage: emptyMessage,
            select: select,
            loadMore: loadMore
        )
        .padding(.horizontal, 16)
        .padding(.bottom, 8)
    }
}

struct RideMapHistoryEmptyState: View {
    let canLoadMore: Bool
    let includeShortRides: Bool
    var hasActiveFilters: Bool = false
    let loadMore: () -> Void
    var clearSearch: () -> Void = {}
    var openLiveMap: () -> Void = {}

    var body: some View {
        let cardShape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        let buttonShape = RoundedRectangle(cornerRadius: 16, style: .continuous)

        VStack(alignment: .leading, spacing: 14) {
            Text(
                localizedAppText(
                    hasActiveFilters
                        ? "ride_map.history_no_matches_title"
                        : "ride_map.history_empty_title"
                )
            )
            .font(.title2.weight(.bold))
            .accessibilityAddTraits(.isHeader)

            VStack(alignment: .leading, spacing: 6) {
                Text(
                    localizedAppText(
                        hasActiveFilters
                            ? "ride_map.history_no_matches_detail"
                            : "ride_map.history_empty_body"
                    )
                )
                .font(.subheadline)
                .foregroundStyle(RideHorizonTheme.ink)
                .fixedSize(horizontal: false, vertical: true)

                if !hasActiveFilters && !includeShortRides {
                    Text(localizedAppText("ride_map.history_empty_short_rides_hint"))
                        .font(.caption)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RideHorizonTheme.cardSurface, in: cardShape)
            .overlay {
                cardShape.strokeBorder(RideHorizonTheme.divider.opacity(0.5), lineWidth: 1)
            }

            if hasActiveFilters {
                Button(action: clearSearch) {
                    Text(localizedAppText("ride_map.history_clear_search"))
                        .font(.headline.weight(.bold))
                        .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                        .frame(maxWidth: .infinity, minHeight: RideMapControlsView.minimumActionHeight)
                        .padding(.horizontal, 16)
                        .background(RideMapHorizonColors.warmApricotFill, in: buttonShape)
                        .contentShape(buttonShape)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("ride-map.history-clear-search")
            } else {
                Button(action: openLiveMap) {
                    Text(localizedAppText("ride_map.history_open_live_map"))
                        .font(.headline.weight(.bold))
                        .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                        .frame(maxWidth: .infinity, minHeight: RideMapControlsView.minimumActionHeight)
                        .padding(.horizontal, 16)
                        .background(RideMapHorizonColors.warmApricotFill, in: buttonShape)
                        .contentShape(buttonShape)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("ride-map.history-open-live-map")
            }

            if canLoadMore {
                Button(localizedAppText("ride_map.history_load_more"), action: loadMore)
                    .buttonStyle(.bordered)
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("ride-map.history-load-more")
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-map.history-empty")
    }
}

struct RideMapHistoryErrorState: View {
    let load: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Image(systemName: "exclamationmark.triangle")
                .font(.largeTitle)
                .foregroundStyle(RideHorizonTheme.peach)
                .accessibilityHidden(true)
            Text(localizedAppText("ride_map.history_error_title"))
                .font(.title2.weight(.semibold))
            Text(localizedAppText("ride_map.history_error_detail"))
                .foregroundStyle(RideHorizonTheme.mutedInk)
            Button(localizedAppText("ride_map.history_retry"), action: load)
                .buttonStyle(HorizonPeachActionStyle())
                .tint(RideHorizonTheme.peach)
                .accessibilityIdentifier("ride-map.history-retry")
        }
        .padding(24)
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-map.history-error-state")
    }
}

struct RideMapHistoryLoadingSurface: View {
    let identifier: String

    var body: some View {
        HStack(spacing: 8) {
            ProgressView()
                .tint(RideHorizonTheme.peach)
            Text(localizedAppText("ride_map.history_loading"))
                .font(.subheadline.weight(.semibold))
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .modifier(RideMapLoadingSurface())
        .accessibilityIdentifier(identifier)
    }
}
