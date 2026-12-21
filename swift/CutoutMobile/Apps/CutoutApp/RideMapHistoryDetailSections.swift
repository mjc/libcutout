import CoreLocation
import CutoutMobile
import CutoutMobileFFI
import MapKit
import SwiftUI

extension MobileRideMapError {
    /// Keeps storage details out of the spoken music-history failure state.
    var musicHistoryAccessibilityText: String {
        localizedAppText("music.history.unavailable")
    }
}

extension MobileMusicHistoryStateDto {
    fileprivate var detailTitle: String {
        switch self {
        case .missing:
            localizedAppText("music.history.state.missing")
        case .disabled:
            localizedAppText("music.history.state.disabled")
        case .redacted:
            localizedAppText("music.history.state.redacted")
        case .humanReadable:
            localizedAppText("music.history.state.human_readable")
        case .deleted:
            localizedAppText("music.history.state.deleted")
        }
    }

    fileprivate var detailSymbol: String {
        switch self {
        case .missing: "minus.circle"
        case .disabled: "nosign"
        case .redacted: "eye.slash"
        case .humanReadable: "music.note"
        case .deleted: "trash"
        }
    }

}

enum MusicHistoryPresentation: Equatable {
    case unavailable(MobileRideMapError)
    case status(MobileMusicHistoryStateDto)
    case timeline([MobileMusicRideEventDto])

    init(
        events: [MobileMusicRideEventDto],
        state: MobileMusicHistoryStateDto?,
        error: MobileRideMapError?
    ) {
        let events = events.listeningHistoryEvents
        if let error {
            self = .unavailable(error)
        } else if let state, state == .humanReadable, !events.isEmpty {
            self = .timeline(events)
        } else if let state {
            self = .status(state)
        } else if events.isEmpty {
            self = .status(.missing)
        } else {
            self = .timeline(events)
        }
    }
}

struct RideMapHistoryDetailHeader: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    var title: String? = nil
    let close: () -> Void

    init(title: String? = nil, close: @escaping () -> Void) {
        self.title = title
        self.close = close
    }

    var body: some View {
        HStack(spacing: 12) {
            Button(action: close) {
                Image(systemName: "chevron.left")
                    .font(.system(size: 17, weight: .semibold))
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(RideHorizonTheme.ink)
            .accessibilityLabel(localizedAppText("ride_map.detail_back"))

            Text(title ?? localizedAppText("ride_map.detail_title"))
                .font(.headline.weight(.bold))
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)

            Menu {
                Button(localizedAppText("ride_map.detail_back"), action: close)
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 17, weight: .semibold))
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .accessibilityLabel(localizedAppText("captures.more_actions"))
        }
        .padding(.horizontal, 8)
        .frame(minHeight: 52)
        .background(Color(red: 0x12 / 255, green: 0x10 / 255, blue: 0x19 / 255))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-map.detail-header")
    }

    private var titleView: some View {
        Text(title ?? localizedAppText("ride_map.detail_title"))
            .font(.headline.weight(.semibold))
            .lineLimit(1)
            .truncationMode(.tail)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, minHeight: 44)
    }

    private var backButton: some View {
        Button(action: close) {
            Label(localizedAppText("ride_map.detail_back"), systemImage: "chevron.left")
                .labelStyle(.titleAndIcon)
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(RideHorizonTheme.peach)
    }
}

struct RideMapHistoryDetailMap: View {
    let points: [MobileRideMapRouteDisplayPoint]
    let showsRecordedEnd: Bool
    let showsCurrentMarker: Bool
    let routeID: String
    let projectionVersion: UInt64
    let endpointMetadata: MobileRideMapRouteEndpointMetadata
    let cameraRegion: MobileRideMapCameraRegion?
    let segments: [MobileRideMapSegmentDisplayMetadata]
    let state: RideMapHistoryRouteState
    let cameraFitID: String?
    @Binding var mapPosition: MapCameraPosition
    @Binding var isApplyingCamera: Bool
    @State private var fittedRouteID: String?
    let cameraDidChange: (MKCoordinateRegion) -> Void
    var scrubCursorCoordinate: CLLocationCoordinate2D? = nil
    var scrubCursorInGap: Bool = false
    var coloredRouteSegments: [RideDetailColoredSegment] = []
    @Binding var mapLayerStyle: RideMapLayerStyle

    init(
        points: [MobileRideMapRouteDisplayPoint],
        showsRecordedEnd: Bool,
        showsCurrentMarker: Bool,
        routeID: String,
        projectionVersion: UInt64,
        endpointMetadata: MobileRideMapRouteEndpointMetadata,
        cameraRegion: MobileRideMapCameraRegion?,
        segments: [MobileRideMapSegmentDisplayMetadata],
        state: RideMapHistoryRouteState,
        cameraFitID: String?,
        mapPosition: Binding<MapCameraPosition>,
        isApplyingCamera: Binding<Bool>,
        cameraDidChange: @escaping (MKCoordinateRegion) -> Void,
        scrubCursorCoordinate: CLLocationCoordinate2D? = nil,
        scrubCursorInGap: Bool = false,
        coloredRouteSegments: [RideDetailColoredSegment] = [],
        mapLayerStyle: Binding<RideMapLayerStyle> = .constant(.standard)
    ) {
        self.points = points
        self.showsRecordedEnd = showsRecordedEnd
        self.showsCurrentMarker = showsCurrentMarker
        self.routeID = routeID
        self.projectionVersion = projectionVersion
        self.endpointMetadata = endpointMetadata
        self.cameraRegion = cameraRegion
        self.segments = segments
        self.state = state
        self.cameraFitID = cameraFitID
        self._mapPosition = mapPosition
        self._isApplyingCamera = isApplyingCamera
        self.cameraDidChange = cameraDidChange
        self.scrubCursorCoordinate = scrubCursorCoordinate
        self.scrubCursorInGap = scrubCursorInGap
        self.coloredRouteSegments = coloredRouteSegments
        self._mapLayerStyle = mapLayerStyle
    }

    var body: some View {
        ZStack {
            RideMapCanvasView(
                points: points,
                routeID: routeID,
                projectionVersion: projectionVersion,
                showsStartMarker: true,
                showsEndMarker: showsRecordedEnd,
                showsCurrentMarker: showsCurrentMarker,
                endpointMetadata: endpointMetadata,
                cameraRegion: cameraRegion,
                segments: segments,
                contextRoutes: [],
                fitsRouteOnChange: true,
                cameraFitID: cameraFitID,
                mapPosition: $mapPosition,
                isApplyingCamera: $isApplyingCamera,
                cameraDidChange: cameraDidChange,
                scrubCursorCoordinate: scrubCursorCoordinate,
                scrubCursorInGap: scrubCursorInGap,
                coloredRouteSegments: coloredRouteSegments,
                mapLayerStyle: mapLayerStyle
            )

            if state == .loading {
                HStack(spacing: 8) {
                    ProgressView()
                        .tint(RideHorizonTheme.peach)
                    Text(localizedAppText("ride_map.history_loading"))
                        .font(.subheadline.weight(.semibold))
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                .modifier(RideMapLoadingSurface())
                .accessibilityIdentifier("ride-map.detail-loading")
            } else if state == .error {
                ContentUnavailableView(
                    localizedAppText("ride_map.detail_error_title"),
                    systemImage: "exclamationmark.triangle"
                )
                .accessibilityIdentifier("ride-map.detail-map-error")
            } else if state == .empty {
                ContentUnavailableView(
                    localizedAppText("ride_map.no_points"),
                    systemImage: "location.slash"
                )
                .accessibilityIdentifier("ride-map.detail-no-points")
            } else if state == .emptyViewport {
                ContentUnavailableView(
                    localizedAppText("ride_map.detail_viewport_empty"),
                    systemImage: "viewfinder"
                )
                .accessibilityIdentifier("ride-map.detail-viewport-empty")
            }
        }
    }
}

struct RideMapHistoryDetailUnavailableState: View {
    let hasError: Bool
    let retry: () -> Void

    var body: some View {
        VStack(spacing: 12) {
            ContentUnavailableView(
                hasError
                    ? localizedAppText("ride_map.detail_error_title")
                    : localizedAppText("ride_map.history_empty"),
                systemImage: hasError ? "exclamationmark.triangle" : "map"
            )
            if hasError {
                Button(localizedAppText("ride_map.history_retry"), action: retry)
                    .buttonStyle(HorizonPeachActionStyle())
                    .tint(RideHorizonTheme.peach)
                    .accessibilityIdentifier("ride-map.detail-retry")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

struct RideMapHistoryDetailSummary: View {
    let distance: String
    var elapsedTime: String = "--"
    var elapsedTimeSpokenValue: String? = nil
    let movingTime: String
    var movingTimeSpokenValue: String? = nil
    let averageSpeed: String
    var climb: String? = nil
    let recordedAt: String
    let vehicle: String
    let telemetryState: MobileRideMapTelemetryStateDto
    let displayPointCount: Int
    let recordedPointCount: UInt64
    let pointsTruncated: Bool
    let segmentCount: UInt64
    let segments: [MobileRideMapSegmentDisplayMetadata]
    let segmentsOmittedByBudget: Bool
    let canonicalBackgroundGapCount: UInt64
    let musicTimeline: [MobileMusicRideEventDto]
    let musicTimelineUnavailable: Bool
    let musicHistoryState: MobileMusicHistoryStateDto?
    let musicHistoryError: MobileRideMapError?
    let musicHistoryCanForget: Bool
    let forgetMusicHistory: @MainActor () async -> Bool
    let state: RideMapHistoryRouteState
    let loadRoutePreview: () -> Void
    let shareText: String
    let endpointMetadata: MobileRideMapRouteEndpointMetadata
    let shareRadiusM: UInt32
    @Binding var mapPosition: MapCameraPosition
    @Binding var isApplyingCamera: Bool
    let detailTimeline: MobileRideDetailTimelineDto?
    let detailAggregates: MobileRideDetailTelemetryAggregatesDto?
    let detailMeasurements: MobileRideMeasurementsDto?
    let timelineListeningEvents: [MobileRideDetailListeningEventInputDto]
    let timelineProjectionHandle: MobileRideDetailTimelineHandle?
    let videoRoutePoints: [MobileRideMapRouteDisplayPoint]
    @Binding var cursorElapsedMs: UInt64
    let activeListeningEventIndex: Int?
    let onSelectListeningEvent: ((Int, MobileMusicRideEventDto) -> Void)?
    @State private var isMusicHistoryForgetConfirmationPresented = false
    @State private var isMusicHistoryForgetErrorPresented = false
    @State private var isShareReviewPresented = false
    @State private var isVideoExportPresented = false

    init(
        distance: String,
        elapsedTime: String = "--",
        elapsedTimeSpokenValue: String? = nil,
        movingTime: String,
        movingTimeSpokenValue: String? = nil,
        averageSpeed: String,
        climb: String? = nil,
        recordedAt: String,
        vehicle: String,
        telemetryState: MobileRideMapTelemetryStateDto,
        displayPointCount: Int,
        recordedPointCount: UInt64,
        pointsTruncated: Bool,
        segmentCount: UInt64,
        segments: [MobileRideMapSegmentDisplayMetadata],
        segmentsOmittedByBudget: Bool,
        canonicalBackgroundGapCount: UInt64,
        musicTimeline: [MobileMusicRideEventDto],
        musicTimelineUnavailable: Bool,
        musicHistoryState: MobileMusicHistoryStateDto?,
        musicHistoryError: MobileRideMapError?,
        musicHistoryCanForget: Bool,
        forgetMusicHistory: @escaping @MainActor () async -> Bool,
        state: RideMapHistoryRouteState,
        loadRoutePreview: @escaping () -> Void,
        shareText: String,
        endpointMetadata: MobileRideMapRouteEndpointMetadata = .init(),
        shareRadiusM: UInt32 = ShareRoutePrivacySettings.defaultRadius,
        mapPosition: Binding<MapCameraPosition>,
        isApplyingCamera: Binding<Bool>,
        detailTimeline: MobileRideDetailTimelineDto? = nil,
        detailAggregates: MobileRideDetailTelemetryAggregatesDto? = nil,
        detailMeasurements: MobileRideMeasurementsDto? = nil,
        timelineListeningEvents: [MobileRideDetailListeningEventInputDto] = [],
        timelineProjectionHandle: MobileRideDetailTimelineHandle? = nil,
        videoRoutePoints: [MobileRideMapRouteDisplayPoint] = [],
        cursorElapsedMs: Binding<UInt64> = .constant(0),
        activeListeningEventIndex: Int? = nil,
        onSelectListeningEvent: ((Int, MobileMusicRideEventDto) -> Void)? = nil
    ) {
        self.distance = distance
        self.elapsedTime = elapsedTime
        self.elapsedTimeSpokenValue = elapsedTimeSpokenValue
        self.movingTime = movingTime
        self.movingTimeSpokenValue = movingTimeSpokenValue
        self.averageSpeed = averageSpeed
        self.climb = climb
        self.recordedAt = recordedAt
        self.vehicle = vehicle
        self.telemetryState = telemetryState
        self.displayPointCount = displayPointCount
        self.recordedPointCount = recordedPointCount
        self.pointsTruncated = pointsTruncated
        self.segmentCount = segmentCount
        self.segments = segments
        self.segmentsOmittedByBudget = segmentsOmittedByBudget
        self.canonicalBackgroundGapCount = canonicalBackgroundGapCount
        self.musicTimeline = musicTimeline
        self.musicTimelineUnavailable = musicTimelineUnavailable
        self.musicHistoryState = musicHistoryState
        self.musicHistoryError = musicHistoryError
        self.musicHistoryCanForget = musicHistoryCanForget
        self.forgetMusicHistory = forgetMusicHistory
        self.state = state
        self.loadRoutePreview = loadRoutePreview
        self.shareText = shareText
        self.endpointMetadata = endpointMetadata
        self.shareRadiusM = shareRadiusM
        self._mapPosition = mapPosition
        self._isApplyingCamera = isApplyingCamera
        self.detailTimeline = detailTimeline
        self.detailAggregates = detailAggregates
        self.detailMeasurements = detailMeasurements
        self.timelineListeningEvents = timelineListeningEvents
        self.timelineProjectionHandle = timelineProjectionHandle
        self.videoRoutePoints = videoRoutePoints
        self._cursorElapsedMs = cursorElapsedMs
        self.activeListeningEventIndex = activeListeningEventIndex
        self.onSelectListeningEvent = onSelectListeningEvent
    }

    private var showsMusicHistory: Bool {
        if musicTimelineUnavailable || musicHistoryError != nil || musicHistoryCanForget { return true }
        if let musicHistoryState, musicHistoryState != .humanReadable { return false }
        return !musicTimeline.listeningHistoryEvents.isEmpty
    }

    private var routeIsCompleteForSharing: Bool {
        ShareRoutePrivacySettings.coversRide(videoRoutePoints, endpointMetadata: endpointMetadata)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if state == .loading {
                HStack(spacing: 8) {
                    ProgressView()
                        .tint(RideHorizonTheme.peach)
                    Text(localizedAppText("ride_map.history_loading"))
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                }
                .accessibilityIdentifier("ride-map.detail-summary-loading")
            } else {
                if state == .error {
                    Label(
                        localizedAppText("ride_map.detail_error_title"),
                        systemImage: "exclamationmark.triangle"
                    )
                    .font(.caption)
                    .foregroundStyle(RideHorizonTheme.peach)
                    .accessibilityIdentifier("ride-map.detail-error")
                }
                RideMapDetailMetrics(
                    distance: distance, elapsedTime: elapsedTime,
                    elapsedTimeSpokenValue: elapsedTimeSpokenValue,
                    movingTime: movingTime, movingTimeSpokenValue: movingTimeSpokenValue,
                    averageSpeed: averageSpeed,
                    climb: climb
                )
                if let detailTimeline, !detailTimeline.points.isEmpty {
                    RideDetailSyncedTimelineView(
                        timeline: detailTimeline,
                        listeningEvents: timelineListeningEvents,
                        projectionHandle: timelineProjectionHandle,
                        cursorElapsedMs: $cursorElapsedMs
                    )
                    .padding(.top, 4)
                }
                if let detailAggregates {
                    RideDetailPeakTelemetrySection(aggregates: detailAggregates)
                        .padding(.top, 4)
                }
                if detailMeasurements != nil || detailAggregates != nil {
                    RideDetailMeasurementsSection(measurements: detailMeasurements)
                        .padding(.top, 4)
                }
                RideMapRouteTruthView(
                    displayedPointCount: displayPointCount,
                    recordedPointCount: recordedPointCount,
                    rustSegmentCount: segmentCount,
                    showsRecordedBounds: !pointsTruncated,
                    segmentsOmittedByBudget: segmentsOmittedByBudget,
                    segments: segments,
                    canonicalBackgroundGapCount: canonicalBackgroundGapCount,
                    hasRoute: RideMapRouteTruthView.routeExists(
                        recordedPointCount: recordedPointCount,
                        displayedPointCount: displayPointCount
                    ),
                    telemetryState: telemetryState
                )
                if showsMusicHistory {
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(alignment: .firstTextBaseline) {
                            Text(localizedAppText("music.timeline.title"))
                                .font(.headline.weight(.semibold))
                            Spacer()
                            if musicHistoryCanForget {
                                Button(localizedAppText("music.history.forget"), role: .destructive) {
                                    isMusicHistoryForgetConfirmationPresented = true
                                }
                            }
                        }
                        if musicTimelineUnavailable && musicHistoryError == nil {
                            Text(localizedAppText("music.history.unavailable"))
                                .font(.caption)
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                        } else {
                            musicHistoryContent
                        }
                    }
                    .accessibilityIdentifier("ride-map.detail-music-timeline")
                    .confirmationDialog(
                        localizedAppText("music.history.forget.title"),
                        isPresented: $isMusicHistoryForgetConfirmationPresented,
                        titleVisibility: .visible
                    ) {
                        Button(localizedAppText("music.history.forget"), role: .destructive) {
                            Task { @MainActor in
                                if await forgetMusicHistory() == false {
                                    isMusicHistoryForgetErrorPresented = true
                                }
                            }
                        }
                        .accessibilityIdentifier("ride-map.detail-forget-music-history")
                        Button(localizedAppText("common.cancel"), role: .cancel) {}
                    } message: {
                        Text(localizedAppText("music.history.forget.message"))
                    }
                    .alert(
                        localizedAppText("music.history.unavailable"),
                        isPresented: $isMusicHistoryForgetErrorPresented
                    ) {
                        Button(localizedAppText("common.cancel"), role: .cancel) {}
                    } message: {
                        Text(localizedAppText("music.history.unavailable"))
                    }
                }
                HStack(spacing: 10) {
                    if pointsTruncated || state == .error || state == .emptyViewport {
                        Button(
                            state == .error
                                ? localizedAppText("ride_map.history_retry")
                                : localizedAppText("ride_map.show_route_preview"),
                            action: showRoutePreview
                        )
                        .buttonStyle(.bordered)
                        .tint(RideHorizonTheme.ink)
                    }

                    Button {
                        isShareReviewPresented = true
                    } label: {
                        Label(
                            localizedAppText("ride_map.share"), systemImage: "square.and.arrow.up")
                    }
                    .buttonStyle(.bordered)
                    .tint(RideHorizonTheme.ink)
                    .accessibilityIdentifier("ride-map.detail-share")

                    if let timelineProjectionHandle {
                        Button {
                            isVideoExportPresented = true
                        } label: {
                            Label(localizedAppText("ride_video.export"), systemImage: "video.badge.waveform")
                        }
                        .buttonStyle(.bordered)
                        .tint(RideHorizonTheme.ink)
                        .accessibilityIdentifier("ride-map.detail-video-export")
                        .sheet(isPresented: $isVideoExportPresented) {
                            RideVideoExportSheet(
                                handle: timelineProjectionHandle,
                                routePoints: videoRoutePoints,
                                routeIsComplete: routeIsCompleteForSharing,
                                routeIsSimplified: pointsTruncated
                            )
                        }
                    }
                }
            }
        }
        .sheet(isPresented: $isShareReviewPresented) {
            RideMapShareReviewSheet(
                distance: distance,
                elapsedTime: elapsedTime,
                elapsedTimeSpokenValue: elapsedTimeSpokenValue,
                climb: climb,
                hasRoute: RideMapRouteTruthView.routeExists(
                    recordedPointCount: recordedPointCount,
                    displayedPointCount: displayPointCount
                ) && routeIsCompleteForSharing,
                routePoints: routeIsCompleteForSharing ? videoRoutePoints : [],
                pointsTruncated: pointsTruncated,
                shareText: shareText,
                initialRadiusM: shareRadiusM,
                onDismiss: { isShareReviewPresented = false }
            )
        }
        .font(.subheadline)
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RideHorizonTheme.canvas)
    }

    @ViewBuilder
    private var musicHistoryContent: some View {
        switch MusicHistoryPresentation(events: musicTimeline, state: musicHistoryState, error: musicHistoryError) {
        case .unavailable(let error):
            Text(error.musicHistoryAccessibilityText)
                .font(.caption)
                .foregroundStyle(RideHorizonTheme.mutedInk)
        case .status(let state):
            Label(state.detailTitle, systemImage: state.detailSymbol)
                .font(.caption.weight(.semibold))
        case .timeline(let events):
            MusicTimelineRows(
                events: events,
                activeEventIndex: activeListeningEventIndex,
                onSelectEvent: onSelectListeningEvent
            )
        }
    }

    private func showRoutePreview() {
        isApplyingCamera = true
        loadRoutePreview()
        mapPosition = .automatic
    }
}

struct RideMapDetailMetrics: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    let distance: String
    var elapsedTime: String = "--"
    var elapsedTimeSpokenValue: String? = nil
    let movingTime: String
    var movingTimeSpokenValue: String? = nil
    let averageSpeed: String
    var climb: String? = nil

    var body: some View {
        if dynamicTypeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: 12) { metrics }
        } else {
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .top, spacing: 12) { metrics }
                VStack(alignment: .leading, spacing: 12) { metrics }
            }
        }
    }

    @ViewBuilder
    private var metrics: some View {
        RideMapDetailMetric(value: distance, label: localizedAppText("ride_map.metric_distance"))
        RideMapDetailMetric(
            value: elapsedTime, label: localizedAppText("ride_map.metric_elapsed_time"),
            spokenValue: elapsedTimeSpokenValue
        )
        if let climb {
            RideMapDetailMetric(value: climb, label: localizedAppText("ride_map.metric_climb"))
        } else {
            RideMapDetailMetric(value: averageSpeed, label: localizedAppText("ride_map.metric_average_speed"))
        }
    }
}

struct RideMapDetailMetric: View {
    let value: String
    let label: String
    var spokenValue: String? = nil

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(value)
                .font(.title2.weight(.bold).monospacedDigit())
                .lineLimit(3)
                .fixedSize(horizontal: false, vertical: true)
                .foregroundStyle(
                    label == localizedAppText("ride_map.metric_distance")
                        ? RideHorizonTheme.peach : RideHorizonTheme.ink)
            Text(label)
                .font(.caption)
                .foregroundStyle(RideHorizonTheme.mutedInk)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(spokenValue ?? value)
    }
}

private struct RideMapShareReviewSheet: View {
    @Environment(\.rideCockpitPaletteTokens) private var paletteTokens
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let distance: String
    let elapsedTime: String
    let elapsedTimeSpokenValue: String?
    let climb: String?
    let hasRoute: Bool
    let routePoints: [MobileRideMapRouteDisplayPoint]
    let pointsTruncated: Bool
    let shareText: String
    let initialRadiusM: UInt32
    let onDismiss: () -> Void

    @State private var includeRoute = false
    @State private var radiusM = ShareRoutePrivacySettings.defaultRadius

    private var palette: RideCockpitPaletteTokens {
        paletteTokens
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    var body: some View {
        let sharedRoute = ShareRoutePrivacySettings.project(routePoints, radiusM: radiusM)
        let geometry = hasRoute && includeRoute ? sharedRoute.geoJson : nil
        let simplification = geometry != nil && pointsTruncated ? localizedAppText("ride_map.share_simplified") : nil
        let payload = [shareText, simplification, geometry].compactMap { $0 }.joined(separator: "\n")
        let cardShape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        let buttonShape = RoundedRectangle(cornerRadius: 16, style: .continuous)

        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                HStack {
                    Button(action: onDismiss) {
                        Image(systemName: "chevron.left")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(palette.ink)
                            .frame(width: 44, height: 44)
                            .background(palette.card, in: Circle())
                            .overlay {
                                Circle().strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
                            }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(localizedAppText("ride_map.detail_back"))
                    .accessibilityIdentifier("ride-map.share.back")
                    Spacer()
                }

                VStack(alignment: .leading, spacing: 4) {
                    Text(localizedAppText("ride_map.share_title"))
                        .font(.largeTitle.weight(.bold))
                    Text(localizedAppText("ride_map.share_subtitle"))
                        .font(.subheadline)
                        .foregroundStyle(palette.mutedInk)
                }

                Group {
                    if dynamicTypeSize.isAccessibilitySize {
                        VStack(alignment: .leading, spacing: 12) { summaryMetrics }
                    } else {
                        HStack(alignment: .top, spacing: 14) { summaryMetrics }
                    }
                }

                if hasRoute {
                    VStack(alignment: .leading, spacing: 12) {
                        Toggle(localizedAppText("ride_map.share_include_route"), isOn: $includeRoute)
                            .font(.headline)
                            .tint(RideMapHorizonColors.warmApricotFill)
                            .padding(.vertical, 6)
                            .disabled(sharedRoute.geoJson == nil)
                            .accessibilityIdentifier("ride-map.share.include-route")
                        Picker(localizedAppText("ride_map.share_radius"), selection: $radiusM) {
                            ForEach(ShareRoutePrivacySettings.radii, id: \.self) { radius in
                                Text(ShareRoutePrivacySettings.formattedRadius(radius)).tag(radius)
                            }
                        }
                        .accessibilityIdentifier("ride-map.share.radius")
                        if includeRoute, sharedRoute.geoJson != nil {
                            if pointsTruncated {
                                Text(localizedAppText("ride_map.share_simplified"))
                                    .font(.footnote)
                                    .foregroundStyle(palette.mutedInk)
                            }
                            ShareRoutePreview(points: sharedRoute.points)
                                .frame(height: 136)
                                .accessibilityLabel(localizedAppText("ride_map.share_preview"))
                                .accessibilityIdentifier("ride-map.share.route-preview")
                        } else if sharedRoute.geoJson == nil {
                            Text(localizedAppText("ride_map.share_route_unavailable"))
                                .font(.footnote)
                                .foregroundStyle(palette.mutedInk)
                        }
                    }
                }

                Text(localizedAppText("ride_map.share_privacy_notice"))
                    .font(.subheadline)
                    .foregroundStyle(palette.ink)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(14)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(palette.card, in: cardShape)
                    .overlay {
                        cardShape.strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
                    }
                    .accessibilityIdentifier("ride-map.share.privacy-notice")

                VStack(spacing: 12) {
                    ShareLink(item: payload) {
                        Label(localizedAppText("ride_map.share"), systemImage: "square.and.arrow.up")
                            .font(.headline.weight(.bold))
                            .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                            .frame(maxWidth: .infinity, minHeight: RideMapControlsView.minimumActionHeight)
                            .padding(.horizontal, 16)
                            .background(RideMapHorizonColors.warmApricotFill, in: buttonShape)
                            .contentShape(buttonShape)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("ride-map.share.confirm")

                    Button(action: onDismiss) {
                        Text(localizedAppText("ride_map.share_return_to_ride"))
                            .font(.headline.weight(.bold))
                            .foregroundStyle(palette.ink)
                            .frame(maxWidth: .infinity, minHeight: RideMapControlsView.minimumActionHeight)
                            .padding(.horizontal, 16)
                            .background(palette.elevatedCard, in: buttonShape)
                            .overlay {
                                buttonShape.strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
                            }
                            .contentShape(buttonShape)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("ride-map.share.return")
                }

            }
            .padding(24)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(palette.canvas.ignoresSafeArea())
        .foregroundStyle(palette.ink)
        .onAppear { radiusM = initialRadiusM }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-map.share-review")
    }

    @ViewBuilder
    private var summaryMetrics: some View {
        shareMetric(
            label: localizedAppText("ride_map.metric_distance"),
            value: distance,
            color: RideMapHorizonColors.warmApricotFill
        )
        shareMetric(
            label: localizedAppText("ride_map.metric_elapsed_time"),
            value: elapsedTime,
            spokenValue: elapsedTimeSpokenValue,
            color: palette.ink
        )
        if let climb {
            shareMetric(
                label: localizedAppText("ride_map.metric_climb"),
                value: climb,
                color: palette.ink
            )
        }
    }

    private func shareMetric(
        label: String,
        value: String,
        spokenValue: String? = nil,
        color: Color
    ) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label)
                .font(.caption.weight(.medium))
                .foregroundStyle(palette.mutedInk)
            Text(value)
                .font(.title2.weight(.bold).monospacedDigit())
                .foregroundStyle(
                    label == localizedAppText("ride_map.metric_distance")
                        ? RideHorizonTheme.peach : RideHorizonTheme.ink
                )
                .foregroundStyle(color)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(spokenValue ?? value)
    }
}

struct ShareRoutePreview: View {
    let points: [MobileShareRoutePointDto]

    var body: some View {
        Canvas { context, size in
            guard points.count >= 2 else { return }
            let longitudes = points.map(\.longitudeDegrees)
            let latitudes = points.map(\.latitudeDegrees)
            guard let minLongitude = longitudes.min(), let maxLongitude = longitudes.max(),
                let minLatitude = latitudes.min(), let maxLatitude = latitudes.max()
            else { return }
            let longitudeSpan = max(maxLongitude - minLongitude, 0.000_001)
            let latitudeSpan = max(maxLatitude - minLatitude, 0.000_001)
            let scale = min((size.width - 28) / longitudeSpan, (size.height - 28) / latitudeSpan)
            let originX = (size.width - longitudeSpan * scale) / 2
            let originY = (size.height - latitudeSpan * scale) / 2
            var path = Path()
            for (index, point) in points.enumerated() {
                let position = CGPoint(
                    x: originX + (point.longitudeDegrees - minLongitude) * scale,
                    y: size.height - originY - (point.latitudeDegrees - minLatitude) * scale
                )
                if index == 0 || !point.connectedToPrevious {
                    path.move(to: position)
                } else {
                    path.addLine(to: position)
                }
            }
            context.stroke(
                path,
                with: .color(RideMapHorizonColors.warmApricotFill),
                style: StrokeStyle(lineWidth: 3, lineCap: .round, lineJoin: .round)
            )
        }
        .padding(10)
        .background(RideHorizonTheme.elevatedSurface, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    }
}
