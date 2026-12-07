import CutoutMobile
import CutoutMobileFFI
import Foundation
import MapKit
import SwiftUI

struct RideMapHistoryContentView: View {
    @Environment(\.musicCompactPlayerFrame) private var musicCompactPlayerFrame
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let isRecording: Bool
    let isPaused: Bool
    let rides: [MobileRideMapHistorySummaryDto]
    var weeklyWindowRides: [MobileRideMapHistorySummaryDto] = []
    var weeklyBuckets: [MobileRideHistoryWeeklyBucketDto] = []
    var personalRecords: MobileRideHistoryPersonalRecordsDto? = nil
    var weeklyNowWallClockMs: UInt64? = nil
    var periodRollups: [MobileRideHistoryPeriodDto: MobileRideHistoryRollupDto] = [:]
    @Binding var searchText: String
    let canLoadMore: Bool
    let displayPoints: [MobileRideMapRouteDisplayPoint]
    /// Rust's bounded projection supplies the camera; the default keeps older route-shell
    /// callers source-compatible until they pass the projection metadata through.
    var cameraRegion: MobileRideMapCameraRegion? = nil
    var defaultCameraSpan: MKCoordinateSpan = RideMapPresentationState.defaultLocalSpan
    let endpointMetadata: MobileRideMapRouteEndpointMetadata
    let segments: [MobileRideMapSegmentDisplayMetadata]
    let projectionVersion: UInt64
    let pointsTruncated: Bool
    let segmentsOmittedByBudget: Bool
    let isLoading: Bool
    let isRouteLoading: Bool
    let historyError: MobileRideMapError?
    let routeError: MobileRideMapError?
    let selectedRideID: String?
    let dateFilter: RideHistoryModel.DateFilter
    let vehicleFilter: String?
    let includeShortRides: Bool
    let vehicleFilterOptions: [String]
    let select: (String) -> Void
    let load: () -> Void
    let loadMore: () -> Void
    let returnToLive: () -> Void
    let setDateFilter: (RideHistoryModel.DateFilter) -> Void
    let setVehicleFilter: (String?) -> Void
    let setIncludeShortRides: @MainActor @Sendable (Bool) -> Void
    let clearFilters: () -> Void
    let currentVehicleIdentity: String?
    let currentVehicleName: String?
    let vehicleName: (String?) -> String?
    let cameraDidChange: (MKCoordinateRegion) -> Void
    let cameraSpanDidChange: (MKCoordinateSpan) -> Void
    let previouslyFittedCameraID: String?
    let cameraFitDidApply: (String) -> Void
    var thumbnailsByRideID: [String: [MobileRouteThumbnailPointDto]] = [:]
    var detailAggregatesByRideID: [String: MobileRideDetailTelemetryAggregatesDto] = [:]
    var onLoadThumbnails: () -> Void = {}

    @Binding var mapPosition: MapCameraPosition
    @Binding var isApplyingCamera: Bool
    @State private var rollupPeriod: MobileRideHistoryPeriodDto = .last30Days
    @State private var selectedWeekBucket: MobileRideHistoryWeeklyBucketDto?

    private var vehicleOptions: [RideMapVehicleOption] {
        Self.uniqueVehicleIdentities(
            vehicleFilterOptions + [vehicleFilter].compactMap { $0 }
        )
        .map { RideMapVehicleOption(identity: $0, label: vehicleLabel(for: $0)) }
        .sorted {
            $0.label.localizedCaseInsensitiveCompare($1.label)
                == .orderedAscending
        }
    }

    private var selectedRide: MobileRideMapHistorySummaryDto? {
        guard let selectedRideID else { return nil }
        return rides.first { $0.rideID == selectedRideID }
            ?? weeklyWindowRides.first { $0.rideID == selectedRideID }
    }

    private var isSelectedRouteLoading: Bool {
        Self.selectedRouteIsLoading(
            routeLoading: isRouteLoading,
            hasSelectedRide: selectedRide != nil
        )
    }

    private var isSelectedRouteError: Bool {
        selectedRide != nil && displayPoints.isEmpty && routeError != nil
    }

    private var isSelectedRouteEmpty: Bool {
        guard let selectedRide else { return false }
        return !isLoading && routeError == nil && selectedRide.summary.pointCount == 0
    }

    private var selectedRouteState: RideMapHistoryRouteState {
        if isSelectedRouteLoading {
            return .loading
        }
        if isSelectedRouteError {
            return .error
        }
        if isSelectedRouteEmpty {
            return .empty
        }
        return .ready
    }

    private var hasActiveFilters: Bool {
        Self.hasActiveFilters(
            searchText: searchText,
            dateFilter: dateFilter,
            vehicleFilter: vehicleFilter,
            includeShortRides: includeShortRides,
            hasSelectedWeek: selectedWeekBucket != nil
        )
    }

    private var dateFilterTitle: String {
        switch dateFilter {
        case .last30Days:
            localizedAppText("ride_map.history_last_30_days")
        case .allTime:
            localizedAppText("ride_map.history_all_time")
        }
    }

    @MainActor
    static func uniqueVehicleIdentities(_ identities: [String]) -> [String] {
        Array(Set(identities)).sorted()
    }

    @MainActor
    static func selectedRouteIsLoading(routeLoading: Bool, hasSelectedRide: Bool) -> Bool {
        routeLoading && hasSelectedRide
    }

    @MainActor
    static func shouldShowRefreshStatus(isLoading: Bool, rideCount: Int) -> Bool {
        isLoading && rideCount > 0
    }

    @MainActor
    static func shouldShowRollupCard(historyError: MobileRideMapError?, isLoading: Bool) -> Bool {
        historyError == nil && !isLoading
    }

    enum RetainedRefreshStatus: Equatable {
        case hidden
        case loading
        case retryableError
    }

    @MainActor
    static func retainedRefreshStatus(
        isLoading: Bool,
        hasResults: Bool,
        hasHistoryError: Bool,
        hasRouteError: Bool,
        hasSelectedRide: Bool
    ) -> RetainedRefreshStatus {
        guard hasResults else { return .hidden }
        if hasHistoryError || (hasSelectedRide && hasRouteError) {
            return .retryableError
        }
        return isLoading ? .loading : .hidden
    }

    @MainActor
    static func hasActiveFilters(
        searchText: String,
        dateFilter: RideHistoryModel.DateFilter,
        vehicleFilter: String?,
        includeShortRides: Bool,
        hasSelectedWeek: Bool = false
    ) -> Bool {
        !normalizedSearchText(searchText).isEmpty
            || dateFilter != .last30Days
            || vehicleFilter != nil
            || includeShortRides
            || hasSelectedWeek
    }

    @MainActor
    static func normalizedSearchText(_ searchText: String) -> String {
        RideHistoryModel.normalizedSearchText(searchText) ?? ""
    }

    var body: some View {
        VStack(spacing: 0) {
            if dynamicTypeSize.isAccessibilitySize == false {
                filterControls
            }
            GeometryReader { viewport in
                let visibleHeight = RideViewportLayout.visibleHeight(
                    in: viewport, musicPlayerFrame: musicCompactPlayerFrame)
                VStack(spacing: 0) {
                    ScrollView(.vertical, showsIndicators: false) {
                        VStack(spacing: 0) {
                            if dynamicTypeSize.isAccessibilitySize {
                                filterControls
                            }
                            if Self.shouldShowRollupCard(historyError: historyError, isLoading: isLoading) {
                                RideHistoryPeriodRollupCard(
                                    rollups: periodRollups,
                                    period: $rollupPeriod
                                )
                                .padding(.horizontal, 16)
                                .padding(.bottom, 10)
                            }
                            if isLoading && rides.isEmpty && weeklyWindowRides.isEmpty && !hasWeeklyActivity {
                                ProgressView(localizedAppText("ride_map.history_loading"))
                                    .tint(PevColors.yellow)
                                    .frame(maxWidth: .infinity, alignment: .top)
                                    .padding(24)
                            } else if rides.isEmpty && weeklyWindowRides.isEmpty && !hasWeeklyActivity,
                                historyError != nil
                            {
                                RideMapHistoryErrorState(load: load)
                            } else if rides.isEmpty && weeklyWindowRides.isEmpty && !hasWeeklyActivity {
                                RideMapHistoryEmptyState(
                                    canLoadMore: canLoadMore,
                                    includeShortRides: includeShortRides,
                                    loadMore: loadMore
                                )
                            } else {
                                if !weeklyBuckets.isEmpty {
                                    RideHistoryWeeklyChartView(
                                        buckets: weeklyBuckets,
                                        selectedWeek: $selectedWeekBucket
                                    )
                                    .padding(.horizontal, 16)
                                    .padding(.bottom, 10)
                                } else {
                                    RideHistoryWeeklyChartView(
                                        items: rollupItems,
                                        selectedWeek: $selectedWeekBucket,
                                        nowWallClockMs: effectiveNowWallClockMs
                                    )
                                    .padding(.horizontal, 16)
                                    .padding(.bottom, 10)
                                }

                                if rides.isEmpty && selectedWeekBucket == nil {
                                    RideMapHistoryEmptyState(
                                        canLoadMore: canLoadMore,
                                        includeShortRides: includeShortRides,
                                        loadMore: loadMore
                                    )
                                } else {
                                    if selectedWeekBucket == nil, let personalRecords {
                                        RideHistoryPersonalRecordsBar(
                                            records: personalRecords,
                                            onSelectRide: select
                                        )
                                        .padding(.horizontal, 16)
                                        .padding(.bottom, 10)
                                    } else {
                                        RideHistoryPersonalRecordsBar(
                                            candidates: prCandidates,
                                            onSelectRide: select
                                        )
                                        .padding(.horizontal, 16)
                                        .padding(.bottom, 10)
                                    }

                                    RideMapHistoryRouteSection(
                                        displayPoints: displayPoints,
                                        routeID: selectedRideID ?? "history",
                                        projectionVersion: projectionVersion,
                                        endpointMetadata: endpointMetadata,
                                        cameraRegion: cameraRegion,
                                        segments: segments,
                                        mapHeight: RideViewportLayout.mapHeight(for: visibleHeight),
                                        state: selectedRouteState,
                                        pointsTruncated: pointsTruncated,
                                        segmentsOmittedByBudget: segmentsOmittedByBudget,
                                        mapPosition: $mapPosition,
                                        isApplyingCamera: $isApplyingCamera,
                                        cameraDidChange: cameraDidChange,
                                        cameraSpanDidChange: cameraSpanDidChange,
                                        defaultCameraSpan: defaultCameraSpan,
                                        previouslyFittedCameraID: previouslyFittedCameraID,
                                        cameraFitDidApply: cameraFitDidApply
                                    )
                                    RideMapHistoryListSection(
                                        rides: visibleRides,
                                        canLoadMore: selectedWeekBucket == nil && canLoadMore,
                                        selectedRideID: selectedRideID,
                                        thumbnailsByRideID: thumbnailsByRideID,
                                        emptyMessage: selectedWeekBucket != nil
                                            ? pevLocalizedText("ride_analytics.weekly.empty_week")
                                            : nil,
                                        select: select,
                                        loadMore: loadMore
                                    )
                                }
                            }
                        }
                    }
                    .scrollDismissesKeyboard(.interactively)
                }
                .safeAreaBar(edge: .bottom, alignment: .trailing, spacing: 0) {
                    if dynamicTypeSize.isAccessibilitySize {
                        retainedRefreshStatusView(accessibilityLayout: true)
                    }
                }
                .frame(height: visibleHeight, alignment: .top)
                .overlay(alignment: .topTrailing) {
                    if dynamicTypeSize.isAccessibilitySize == false {
                        retainedRefreshStatusView(accessibilityLayout: false)
                    }
                }
                .clipped()
                .contentShape(Rectangle())
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("ride-map.history-viewport")
            }
        }
        .onChange(of: rollupPeriod) { _, updatedPeriod in
            if updatedPeriod == .allTime, dateFilter != .allTime {
                setDateFilter(.allTime)
            }
        }
        .onChange(of: dateFilter, initial: true) { _, updatedFilter in
            selectedWeekBucket = nil
            switch updatedFilter {
            case .last30Days:
                if rollupPeriod == .allTime {
                    rollupPeriod = .last30Days
                }
            case .allTime:
                if rollupPeriod == .last30Days {
                    rollupPeriod = .allTime
                }
            }
        }
        .onChange(of: searchText) { _, _ in
            selectedWeekBucket = nil
        }
        .onChange(of: vehicleFilter) { _, _ in
            selectedWeekBucket = nil
        }
        .onChange(of: includeShortRides) { _, _ in
            selectedWeekBucket = nil
        }
        .task(id: [weeklyNowWallClockMs.map(String.init) ?? ""] + rides.map(\.rideID) + weeklyWindowRides.map(\.rideID))
        {
            onLoadThumbnails()
        }
    }

    private var hasWeeklyActivity: Bool {
        weeklyBuckets.contains { $0.rideCount > 0 }
    }

    private var effectiveWeeklyRides: [MobileRideMapHistorySummaryDto] {
        weeklyWindowRides
    }

    private var effectiveNowWallClockMs: UInt64 {
        if let weeklyNowWallClockMs, weeklyNowWallClockMs > 0 {
            return weeklyNowWallClockMs
        }
        return UInt64(max(0, Date().timeIntervalSince1970 * 1_000))
    }

    private var rollupItems: [MobileRideHistoryRollupInputDto] {
        effectiveWeeklyRides.map { ride in
            let distanceMm = UInt64(max(0, (ride.summary.distanceMeters * 1_000).rounded()))
            let aggregates = detailAggregatesByRideID[ride.rideID]
            return MobileRideHistoryRollupInputDto(
                startedAtMs: ride.createdAtMilliseconds,
                distanceMm: distanceMm,
                durationMs: ride.summary.durationMilliseconds,
                maxSpeedMmPerS: aggregates?.maxSpeedMmPerS
            )
        }
    }

    private var visibleRides: [MobileRideMapHistorySummaryDto] {
        guard let selectedWeekBucket else { return rides }
        return RideHistoryWeeklyChartView.filterRides(
            effectiveWeeklyRides,
            bucket: selectedWeekBucket,
            startedAtMs: \.createdAtMilliseconds
        )
    }

    private var prCandidates: [MobileRideHistoryRecordCandidateDto] {
        let sourceRides = visibleRides
        let allHaveAggregates =
            !sourceRides.isEmpty
            && sourceRides.allSatisfy { detailAggregatesByRideID[$0.rideID] != nil }
        return sourceRides.map { ride in
            let distanceMm = UInt64(max(0, (ride.summary.distanceMeters * 1_000).rounded()))
            let aggregates = allHaveAggregates ? detailAggregatesByRideID[ride.rideID] : nil
            return MobileRideHistoryRecordCandidateDto(
                rideId: ride.rideID,
                vehicleKind: nil,
                distanceMm: distanceMm,
                maxSpeedMmPerS: aggregates?.maxSpeedMmPerS,
                elevationGainMm: aggregates?.elevationGainMm
            )
        }
    }

    @ViewBuilder
    private func retainedRefreshStatusView(accessibilityLayout: Bool) -> some View {
        switch Self.retainedRefreshStatus(
            isLoading: isLoading,
            hasResults: !rides.isEmpty,
            hasHistoryError: historyError != nil,
            hasRouteError: routeError != nil,
            hasSelectedRide: selectedRide != nil
        ) {
        case .hidden:
            EmptyView()
        case .loading:
            ProgressView()
                .tint(PevColors.yellow)
                .padding(10)
                .background(PevColors.cardFill, in: Circle())
                .padding(12)
                .accessibilityLabel(localizedAppText("ride_map.history_loading"))
                .accessibilityIdentifier("ride-map.history-refreshing")
        case .retryableError:
            if accessibilityLayout {
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .center, spacing: 8) {
                        if selectedRouteState != .error {
                            accessibilityRefreshFailureMessage
                        }
                        accessibilityRetryButton
                    }
                    VStack(alignment: .trailing, spacing: 8) {
                        if selectedRouteState != .error {
                            accessibilityRefreshFailureMessage
                        }
                        accessibilityRetryButton
                    }
                }
                .padding(10)
                .background(PevColors.cardFill, in: RoundedRectangle(cornerRadius: 12))
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .trailing)
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("ride-map.history-refresh-error")
            } else {
                VStack(alignment: .trailing, spacing: 8) {
                    if selectedRouteState != .error {
                        Label(
                            localizedAppText("ride_map.command_failed"),
                            systemImage: "exclamationmark.triangle"
                        )
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.orange)
                        .fixedSize(horizontal: false, vertical: true)
                    }
                    retryButton
                }
                .padding(10)
                .background(PevColors.cardFill, in: RoundedRectangle(cornerRadius: 12))
                .padding(12)
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("ride-map.history-refresh-error")
            }
        }
    }

    private var retryButton: some View {
        Button(localizedAppText("ride_map.history_retry"), action: load)
            .buttonStyle(.borderedProminent)
            .tint(PevColors.yellow)
            .frame(minHeight: 44)
            .accessibilityIdentifier("ride-map.history-refresh-retry")
    }

    private var accessibilityRetryButton: some View {
        retryButton.fixedSize(horizontal: true, vertical: false)
    }

    private var accessibilityRefreshFailureMessage: some View {
        Text(
            localizedAppText(
                historyError == nil
                    ? "ride_map.command_failed"
                    : "ride_map.history_refresh_failed"
            )
        )
        .font(.caption.weight(.semibold))
        .foregroundStyle(.orange)
        .fixedSize(horizontal: false, vertical: true)
    }

    private var filterControls: some View {
        VStack(spacing: 8) {
            if isRecording || isPaused {
                RideMapHistoryRecordingStatus(isPaused: isPaused, returnToLive: returnToLive)
            }
            RideMapHistorySearchField(searchText: $searchText)
            RideMapHistoryFilterBar(
                dateTitle: dateFilterTitle,
                vehicleTitle: vehicleFilter.map(vehicleLabel) ?? localizedAppText("ride_map.history_all_vehicles"),
                vehicleOptions: vehicleOptions,
                hasActiveFilters: hasActiveFilters,
                includeShortRides: includeShortRides,
                setDateFilter: setDateFilter,
                setVehicleFilter: setVehicleFilter,
                setIncludeShortRides: setIncludeShortRides,
                clearFilters: {
                    selectedWeekBucket = nil
                    clearFilters()
                }
            )
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 8)
    }

    private func vehicleLabel(for identity: String) -> String {
        Self.resolvedVehicleLabel(
            identity: identity,
            currentIdentity: currentVehicleIdentity,
            currentName: currentVehicleName,
            resolve: vehicleName
        )
    }

    @MainActor
    static func resolvedVehicleLabel(
        identity: String,
        currentIdentity: String?,
        currentName: String?,
        resolve: (String) -> String?
    ) -> String {
        RideMapMetricFormatting.vehicleLabel(
            identity: identity,
            resolve: { resolvedIdentity in
                resolve(resolvedIdentity)
                    ?? (resolvedIdentity == currentIdentity ? currentName : nil)
            },
            noIdentityFallback: localizedAppText("ride_map.vehicle_name_unavailable")
        )
    }

}
