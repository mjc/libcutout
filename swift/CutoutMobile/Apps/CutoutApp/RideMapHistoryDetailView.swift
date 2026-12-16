import CoreLocation
import CutoutMobile
import CutoutMobileFFI
import MapKit
import SwiftUI

struct RideMapHistoryMusicDetail {
    let rideID: String
    let events: [MobileMusicRideEventDto]
    let timelineUnavailable: Bool
    let state: MobileMusicHistoryStateDto?
    let error: MobileRideMapError?
    private let forgetMusicHistory: @MainActor (String) async -> Bool

    init(
        rideID: String,
        events: [MobileMusicRideEventDto],
        timelineUnavailable: Bool = false,
        state: MobileMusicHistoryStateDto? = nil,
        error: MobileRideMapError? = nil,
        forgetMusicHistory: @escaping @MainActor (String) async -> Bool
    ) {
        self.rideID = rideID
        self.events = events
        self.timelineUnavailable = timelineUnavailable
        self.state = state
        self.error = error
        self.forgetMusicHistory = forgetMusicHistory
    }

    var canForget: Bool {
        !events.isEmpty || state == .redacted || state == .humanReadable
    }

    func forget() async -> Bool {
        await forgetMusicHistory(rideID)
    }
}

struct RideMapHistoryDetailView: View {
    @Environment(\.musicCompactPlayerFrame) private var musicCompactPlayerFrame

    let initialHistoryID: String?
    let rides: [MobileRideMapHistorySummaryDto]
    let displayPoints: [MobileRideMapRouteDisplayPoint]
    var detailSpeedColoredSegments: [MobileSpeedColoredRouteSegmentDto] = []
    var routePresence: MobileRideMapRoutePresence = .emptyRide
    let music: RideMapHistoryMusicDetail
    let projectionRideID: String?
    var detailTimeline: MobileRideDetailTimelineDto? = nil
    var detailTimelineOriginWallClockMs: UInt64 = 0
    var detailAggregates: MobileRideDetailTelemetryAggregatesDto? = nil
    /// Rust's bounded projection supplies the camera; the default keeps older route-shell
    /// callers source-compatible until they pass the projection metadata through.
    var cameraRegion: MobileRideMapCameraRegion? = nil
    let endpointMetadata: MobileRideMapRouteEndpointMetadata
    let segments: [MobileRideMapSegmentDisplayMetadata]
    let projectionVersion: UInt64
    var cameraFitVersion: UInt64 = 0
    let pointsTruncated: Bool
    let segmentsOmittedByBudget: Bool
    let canonicalBackgroundGapCount: UInt64
    let historyError: MobileRideMapError?
    let routeError: MobileRideMapError?
    let isLoading: Bool
    let selectedHistoryID: String?
    let ensureSelection: (String?) -> Void
    let retry: () -> Void
    let loadRoutePreview: () -> Void
    let vehicleName: (String?) -> String?
    let cameraDidChange: (MKCoordinateRegion) -> Void
    @Binding var mapPosition: MapCameraPosition
    @Binding var isApplyingCamera: Bool
    let close: () -> Void
    @State private var startedSelectionTaskID: String?
    @State private var cursorElapsedMs: UInt64 = 0
    @State private var timelineProjectionHandle: MobileRideDetailTimelineHandle?
    @State private var mapLayerStyle: RideMapLayerStyle = .standard

    private var coloredRouteSegments: [RideDetailColoredSegment] {
        if !detailSpeedColoredSegments.isEmpty {
            let rustSegments = RideDetailRouteTraceBuilder.segments(
                from: detailSpeedColoredSegments
            )
            if !rustSegments.isEmpty {
                return rustSegments
            }
        }
        if displayPoints.contains(where: { $0.speedIntensity != .unknown }) {
            let fullResSegments = RideDetailRouteTraceBuilder.segments(
                from: displayPoints,
                segments: segments
            )
            if !fullResSegments.isEmpty {
                return fullResSegments
            }
        }
        guard let detailTimeline, !detailTimeline.points.isEmpty else { return [] }
        let gapSegmentIDs = Set(
            segments.compactMap { segment in
                segment.startReason.isBackgroundGap
                    ? UInt32(clamping: segment.segmentId)
                    : nil
            }
        )
        return RideDetailRouteTraceBuilder.segments(
            from: detailTimeline.points,
            backgroundGapSegmentIDs: gapSegmentIDs
        )
    }

    private var timelineOriginWallClockMs: UInt64 {
        if detailTimelineOriginWallClockMs > 0 {
            return detailTimelineOriginWallClockMs
        }
        return selectedRide?.createdAtMilliseconds ?? 0
    }

    private var timelineListeningEvents: [MobileRideDetailListeningEventInputDto] {
        RideDetailTimelineBuilder.listeningEventInputs(
            from: music.events,
            originWallClockMs: timelineOriginWallClockMs
        )
    }

    private var detailCursor: MobileRideDetailCursorDto? {
        guard let detailTimeline, !detailTimeline.points.isEmpty else { return nil }
        return timelineProjectionHandle?.cursorAt(elapsedMs: cursorElapsedMs)
            ?? RideDetailSyncedTimelineView.projectCursor(
                timeline: detailTimeline,
                listeningEvents: timelineListeningEvents,
                cursorElapsedMs: cursorElapsedMs
            )
    }

    private var scrubCursorCoordinate: CLLocationCoordinate2D? {
        guard let detailCursor,
            let latE7 = detailCursor.latitudeE7,
            let lonE7 = detailCursor.longitudeE7
        else { return nil }
        return CLLocationCoordinate2D(
            latitude: Double(latE7) / 10_000_000.0,
            longitude: Double(lonE7) / 10_000_000.0
        )
    }

    private var selectedRide: MobileRideMapHistorySummaryDto? {
        guard let activeHistoryID else { return nil }
        return rides.first(where: { $0.rideID == activeHistoryID })
    }

    private var climbText: String? {
        guard let gainMm = detailAggregates?.elevationGainMm else { return nil }
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: RideUnits.speedUnit)
        return RideDetailPeakTelemetryFormatter.elevationMagnitudeText(
            millimetres: gainMm,
            distanceUnit: distanceUnit
        )
    }

    private var activeHistoryID: String? {
        initialHistoryID ?? selectedHistoryID
    }

    private var selectionTaskID: String { initialHistoryID ?? "" }

    private var isWaitingForInitialProjection: Bool {
        Self.initialProjectionIsLoading(
            activeHistoryID: activeHistoryID,
            projectionRideID: projectionRideID,
            hasSelectedRide: selectedRide != nil,
            isLoading: isLoading,
            hasError: historyError != nil || routeError != nil,
            hasStartedSelectionRequest: startedSelectionTaskID == selectionTaskID
        )
    }

    static func initialProjectionIsLoading(
        activeHistoryID: String?,
        projectionRideID: String?,
        hasSelectedRide: Bool,
        isLoading: Bool,
        hasError: Bool,
        hasStartedSelectionRequest: Bool = true
    ) -> Bool {
        activeHistoryID != nil && projectionRideID != activeHistoryID
            && !hasError && (isLoading || hasSelectedRide || !hasStartedSelectionRequest)
    }

    static func shouldShowRetainedRouteRetry(
        hasMatchingProjection: Bool,
        hasError: Bool
    ) -> Bool {
        hasMatchingProjection && hasError
    }

    private var routeState: RideMapHistoryRouteState {
        if routeError != nil {
            return .error
        }
        if isLoading {
            return .loading
        }
        if routePresence == .emptyViewport {
            return .emptyViewport
        }
        if selectedRide?.summary.pointCount == 0 {
            return .empty
        }
        return .ready
    }

    static func resolvedVehicleLabel(
        associatedVehicle: String?,
        candidateVehicle: String?,
        resolve: (String) -> String?,
        fallback: String
    ) -> String {
        let identity = associatedVehicle ?? candidateVehicle
        return RideMapMetricFormatting.vehicleLabel(
            identity: identity,
            resolve: resolve,
            noIdentityFallback: fallback
        )
    }

    static func averageSpeedText(
        millimetresPerSecond: UInt64?,
        locale: Locale = .current
    ) -> String {
        guard let millimetresPerSecond else {
            return localizedAppText("ride_map.speed_unavailable")
        }
        _ = locale
        guard millimetresPerSecond <= UInt64(Int64.max) else {
            return localizedAppText("ride_map.speed_unavailable")
        }
        let text = RideUnits.speedText(millimetresPerSecond: Int64(millimetresPerSecond))
        return "\(text) \(RideUnits.speedUnit)"
    }

    static func mapHeight(for availableHeight: CGFloat) -> CGFloat {
        guard availableHeight > 0 else { return 0 }
        return min(availableHeight, min(max(availableHeight * 0.58, 240), 520))
    }

    static func routeID(for historyID: String?, cameraFitVersion: UInt64 = 0) -> String {
        "\(historyID ?? "history-detail"):fit-\(cameraFitVersion)"
    }

    static func showsRecordedEnd(for state: MobileRideMapStateDto?) -> Bool {
        switch state {
        case .stopped, .saved, .discarded, .imported:
            true
        default:
            false
        }
    }

    static func showsCurrentMarker(for state: MobileRideMapStateDto?) -> Bool {
        state?.isOpen == true || state == .interrupted
    }

    @MainActor
    static func activeHistoryID(initialHistoryID: String?, selectedHistoryID: String?) -> String? {
        initialHistoryID ?? selectedHistoryID
    }

    var body: some View {
        VStack(spacing: 0) {
            RideMapHistoryDetailHeader(
                title: selectedRide.map { recordedAtText(for: $0.createdAtMilliseconds) },
                close: close
            )

            GeometryReader { proxy in
                let visibleHeight = RideViewportLayout.visibleHeight(
                    in: proxy, musicPlayerFrame: musicCompactPlayerFrame)
                VStack(spacing: 0) {
                    ScrollView(.vertical, showsIndicators: false) {
                        VStack(spacing: 0) {
                            if isWaitingForInitialProjection {
                                RideMapHistoryLoadingSurface(identifier: "ride-map.detail-initial-loading")
                                    .frame(maxWidth: .infinity)
                                    .frame(height: Self.mapHeight(for: visibleHeight))
                            } else if projectionRideID == activeHistoryID {
                                RideMapHistoryDetailMap(
                                    points: displayPoints,
                                    showsRecordedEnd: Self.showsRecordedEnd(for: selectedRide?.state),
                                    showsCurrentMarker: Self.showsCurrentMarker(for: selectedRide?.state),
                                    routeID: Self.routeID(
                                        for: activeHistoryID,
                                        cameraFitVersion: cameraFitVersion
                                    ),
                                    projectionVersion: projectionVersion,
                                    endpointMetadata: endpointMetadata,
                                    cameraRegion: cameraRegion,
                                    segments: segments,
                                    state: routeState,
                                    cameraFitID: Self.routeID(
                                        for: activeHistoryID,
                                        cameraFitVersion: cameraFitVersion
                                    ),
                                    mapPosition: $mapPosition,
                                    isApplyingCamera: $isApplyingCamera,
                                    cameraDidChange: cameraDidChange,
                                    scrubCursorCoordinate: scrubCursorCoordinate,
                                    scrubCursorInGap: detailCursor?.inGap ?? false,
                                    coloredRouteSegments: coloredRouteSegments,
                                    mapLayerStyle: $mapLayerStyle
                                )
                                .frame(height: visibleHeight * 0.42)
                                .overlay(alignment: .bottomTrailing) {
                                    if Self.shouldShowRetainedRouteRetry(
                                        hasMatchingProjection: projectionRideID == activeHistoryID,
                                        hasError: routeError != nil || historyError != nil
                                    ) {
                                        Button(localizedAppText("ride_map.history_retry"), action: retry)
                                            .buttonStyle(HorizonPeachActionStyle())
                                            .tint(RideHorizonTheme.peach)
                                            .padding(12)
                                            .accessibilityIdentifier("ride-map.detail-retained-route-retry")
                                    }
                                }
                            }

                            if projectionRideID != activeHistoryID && !isWaitingForInitialProjection {
                                RideMapHistoryDetailUnavailableState(
                                    hasError: historyError != nil || routeError != nil,
                                    retry: retry
                                )
                            } else if projectionRideID == activeHistoryID, let ride = selectedRide {
                                RideMapHistoryDetailSummary(
                                    distance: distanceText(for: ride.summary),
                                    elapsedTime: RideMapMetricFormatting.elapsedTimeText(for: ride.summary),
                                    elapsedTimeSpokenValue: RideMapMetricFormatting.elapsedTimeSpokenValue(
                                        for: ride.summary),
                                    movingTime: RideMapMetricFormatting.movingTimeText(for: ride.summary),
                                    movingTimeSpokenValue: RideMapMetricFormatting.movingTimeSpokenValue(
                                        for: ride.summary),
                                    averageSpeed: Self.averageSpeedText(
                                        millimetresPerSecond: ride.summary
                                            .averageSpeedMillimetresPerSecond,
                                        locale: .current
                                    ),
                                    climb: climbText,
                                    recordedAt: recordedAtText(for: ride.createdAtMilliseconds),
                                    vehicle: vehicleLabel(for: ride),
                                    telemetryState: ride.telemetryState,
                                    displayPointCount: displayPoints.count,
                                    recordedPointCount: ride.summary.pointCount,
                                    pointsTruncated: pointsTruncated,
                                    segmentCount: ride.segmentCount,
                                    segments: segments,
                                    segmentsOmittedByBudget: segmentsOmittedByBudget,
                                    canonicalBackgroundGapCount: canonicalBackgroundGapCount,
                                    musicTimeline: music.events,
                                    musicTimelineUnavailable: music.timelineUnavailable,
                                    musicHistoryState: music.state,
                                    musicHistoryError: music.error,
                                    musicHistoryCanForget: music.canForget,
                                    forgetMusicHistory: {
                                        await music.forget()
                                    },
                                    state: routeState,
                                    loadRoutePreview: loadRoutePreview,
                                    shareText: Self.shareText(for: ride),
                                    sharePayloadProvider: { includeRoute in
                                        Self.shareText(
                                            for: ride,
                                            includeRoute: includeRoute,
                                            routePoints: displayPoints,
                                            climb: climbText
                                        )
                                    },
                                    mapPosition: $mapPosition,
                                    isApplyingCamera: $isApplyingCamera,
                                    detailTimeline: detailTimeline,
                                    detailAggregates: detailAggregates,
                                    timelineListeningEvents: timelineListeningEvents,
                                    timelineProjectionHandle: timelineProjectionHandle,
                                    videoRoutePoints: displayPoints,
                                    cursorElapsedMs: $cursorElapsedMs,
                                    activeListeningEventIndex: detailCursor?.activeListeningEventIndex.map(Int.init),
                                    onSelectListeningEvent: { _, event in
                                        let targetMs = RideDetailTimelineBuilder.elapsedMs(
                                            for: event,
                                            originWallClockMs: timelineOriginWallClockMs
                                        )
                                        let maxMs = max(
                                            detailTimeline?.totalDurationMs ?? 0,
                                            timelineListeningEvents.map(\.elapsedMs).max() ?? 0
                                        )
                                        cursorElapsedMs = maxMs > 0 ? min(targetMs, maxMs) : targetMs
                                    }
                                )
                                .id(activeHistoryID)
                            } else if !isWaitingForInitialProjection && activeHistoryID != nil && routeState != .loading
                            {
                                RideMapHistoryDetailUnavailableState(
                                    hasError: historyError != nil || routeError != nil,
                                    retry: retry
                                )
                            }
                        }
                    }
                }
                .frame(height: visibleHeight, alignment: .top)
                .clipped()
                .contentShape(Rectangle())
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("ride-map.detail-viewport")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .task(id: selectionTaskID) {
            startedSelectionTaskID = selectionTaskID
            cursorElapsedMs = detailTimeline?.points.first?.elapsedMs ?? 0
            resetTimelineProjection()
            ensureSelection(initialHistoryID)
        }
        .onChange(of: detailTimeline) { _, updatedTimeline in
            cursorElapsedMs = updatedTimeline?.points.first?.elapsedMs ?? 0
            resetTimelineProjection()
        }
        .onChange(of: timelineListeningEvents) { _, _ in
            resetTimelineProjection()
        }
        .onChange(of: activeHistoryID) { _, _ in
            cursorElapsedMs = 0
            resetTimelineProjection()
        }
        .onChange(of: selectedRide == nil) { _, deleted in
            if deleted {
                cursorElapsedMs = 0
                timelineProjectionHandle = nil
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-map.detail")
    }

    private func resetTimelineProjection() {
        guard let detailTimeline else {
            timelineProjectionHandle = nil
            return
        }
        timelineProjectionHandle = MobileRideDetailTimelineHandle(
            timeline: detailTimeline,
            listeningEvents: timelineListeningEvents
        )
    }

    private func distanceText(for summary: MobileRideMapSummaryDto) -> String {
        RideMapMetricFormatting.distanceText(for: summary)
    }

    private func recordedAtText(for milliseconds: UInt64) -> String {
        RideMapMetricFormatting.recordedAtText(for: milliseconds)
    }

    private func vehicleLabel(for ride: MobileRideMapHistorySummaryDto) -> String {
        if let displayName = ride.vehicleDisplayName,
            !displayName.isEmpty
        {
            return displayName
        }
        return Self.resolvedVehicleLabel(
            associatedVehicle: ride.associatedVehicle,
            candidateVehicle: ride.candidateVehicle,
            resolve: { vehicleName($0) },
            fallback: localizedAppText("ride_map.gps_only")
        )
    }

    static func shareText(for ride: MobileRideMapHistorySummaryDto) -> String {
        let distance = RideMapMetricFormatting.distanceText(for: ride.summary)
        let elapsedTime = RideMapMetricFormatting.elapsedTimeSpokenValue(for: ride.summary)
        let movingTime = RideMapMetricFormatting.movingTimeSpokenValue(for: ride.summary)
        let title = localizedAppText("ride_map.detail_title")
        return "\(title)\n\(distance) · \(localizedAppText("ride_map.elapsed_time", elapsedTime)) · "
            + localizedAppText("ride_map.moving_time", movingTime)
    }

    static func shareText(
        for ride: MobileRideMapHistorySummaryDto,
        includeRoute: Bool,
        routePoints: [MobileRideMapRouteDisplayPoint],
        climb: String? = nil
    ) -> String {
        var lines = [shareText(for: ride)]
        if let climb {
            lines.append("\(localizedAppText("ride_map.metric_climb")): \(climb)")
        }
        if includeRoute, let start = routePoints.first, let end = routePoints.last {
            let startText = String(format: "%.4f, %.4f", start.latitudeDegrees, start.longitudeDegrees)
            let endText = String(format: "%.4f, %.4f", end.latitudeDegrees, end.longitudeDegrees)
            lines.append(
                "\(localizedAppText("ride_map.share_route_endpoints")): \(startText) -> \(endText)"
            )
        }
        return lines.joined(separator: "\n")
    }
}
