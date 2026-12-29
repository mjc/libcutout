import CoreGraphics
import CoreLocation
import CutoutMobile
import CutoutMobileFFI
import Foundation
import ImageIO
import MapKit
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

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
    @State private var shareRadiusM = Int(ShareRoutePrivacySettings.defaultRadius)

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
    var detailMeasurements: MobileRideMeasurementsDto? = nil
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
        return min(availableHeight, min(max(availableHeight * 0.42, 220), 420))
    }

    static func hasConfirmedAbsentRoute(
        routeError: MobileRideMapError?,
        isLoading: Bool,
        recordedPointCount: UInt64?,
        displayedPointCount: Int
    ) -> Bool {
        routeError == nil && !isLoading && recordedPointCount == 0 && displayedPointCount == 0
    }

    static func clampedCursorElapsedMs(
        _ current: UInt64,
        timeline: MobileRideDetailTimelineDto?,
        listeningEvents: [MobileRideDetailListeningEventInputDto]
    ) -> UInt64 {
        mobileRideReplayBounds(
            timeline: timeline,
            listeningEvents: listeningEvents,
            requestedCursorElapsedMs: current
        ).cursorElapsedMs
    }

    static func routeID(for historyID: String?, cameraFitVersion: UInt64 = 0) -> String {
        "\(historyID ?? "history-detail"):fit-\(cameraFitVersion)"
    }

    static func showsRecordedEnd(for state: MobileRideMapStateDto?) -> Bool {
        switch state {
        case .some(.stopped), .some(.saved), .some(.discarded), .some(.imported):
            true
        case .none, .some(.draft), .some(.active), .some(.paused), .some(.interrupted):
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
                                if Self.hasConfirmedAbsentRoute(
                                    routeError: routeError,
                                    isLoading: isLoading,
                                    recordedPointCount: selectedRide?.summary.pointCount,
                                    displayedPointCount: displayPoints.count
                                ) {
                                    HStack(spacing: 10) {
                                        Image(systemName: "location.slash")
                                            .foregroundStyle(RideHorizonTheme.mutedInk)
                                            .accessibilityHidden(true)
                                        Text(localizedAppText("ride_map.no_points"))
                                            .font(.subheadline)
                                            .foregroundStyle(RideHorizonTheme.mutedInk)
                                    }
                                    .padding(.horizontal, 16)
                                    .padding(.vertical, 14)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .background(RideHorizonTheme.infoCardFill)
                                    .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
                                    .accessibilityElement(children: .combine)
                                    .accessibilityIdentifier("ride-map.detail-no-points")
                                } else {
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
                                    .frame(height: Self.mapHeight(for: visibleHeight))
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
                                    shareText: Self.shareText(for: ride, climb: climbText),
                                    endpointMetadata: endpointMetadata,
                                    shareRadiusM: ShareRoutePrivacySettings.validRadius(UInt32(clamping: shareRadiusM)),
                                    mapPosition: $mapPosition,
                                    isApplyingCamera: $isApplyingCamera,
                                    detailTimeline: detailTimeline,
                                    detailAggregates: detailAggregates,
                                    detailMeasurements: detailMeasurements,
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
                                        cursorElapsedMs = Self.clampedCursorElapsedMs(
                                            targetMs,
                                            timeline: detailTimeline,
                                            listeningEvents: timelineListeningEvents
                                        )
                                    }
                                )
                                .id(activeHistoryID)
                                if let activeHistoryID {
                                    RideMapHistoryPhotosSection(rideID: activeHistoryID)
                                        .id(activeHistoryID)
                                }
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
            shareRadiusM = Int(
                (try? await ShareRoutePrivacySettings.loadDurableRadius()) ?? ShareRoutePrivacySettings.defaultRadius)
            startedSelectionTaskID = selectionTaskID
            cursorElapsedMs = detailTimeline?.points.first?.elapsedMs ?? 0
            resetTimelineProjection()
            ensureSelection(initialHistoryID)
        }
        .onChange(of: detailTimeline) { _, updatedTimeline in
            cursorElapsedMs = Self.clampedCursorElapsedMs(
                cursorElapsedMs,
                timeline: updatedTimeline,
                listeningEvents: timelineListeningEvents
            )
            resetTimelineProjection()
        }
        .onChange(of: timelineListeningEvents) { _, events in
            cursorElapsedMs = Self.clampedCursorElapsedMs(
                cursorElapsedMs,
                timeline: detailTimeline,
                listeningEvents: events
            )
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

    static func shareText(for ride: MobileRideMapHistorySummaryDto, climb: String? = nil) -> String {
        let distance = RideMapMetricFormatting.distanceText(for: ride.summary)
        let elapsedTime = RideMapMetricFormatting.elapsedTimeSpokenValue(for: ride.summary)
        let movingTime = RideMapMetricFormatting.movingTimeSpokenValue(for: ride.summary)
        let title = localizedAppText("ride_map.detail_title")
        let summary =
            "\(title)\n\(distance) · \(localizedAppText("ride_map.elapsed_time", elapsedTime)) · "
            + localizedAppText("ride_map.moving_time", movingTime)
        var lines = [summary]
        if let climb {
            lines.append("\(localizedAppText("ride_map.metric_climb")): \(climb)")
        }
        return lines.joined(separator: "\n")
    }
}

@MainActor
struct RideMapHistoryPhotosSection: View {
    let rideID: String

    @State private var photos: [RideMapHistoryPhoto] = []
    @State private var selection: [PhotosPickerItem] = []
    @State private var selectedPhoto: RideMapHistoryPhoto?
    @State private var photoToRemove: String?
    @State private var alertMessage: String?
    @State private var isLoading = true
    @State private var isSaving = false
    private let limitCount = Int(mobileRidePhotoLimits().count)
    private let maximumBytes = Int(mobileRidePhotoLimits().bytesPerPhoto)

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(localizedAppText("ride_photo.title"))
                    .font(.headline)
                Spacer()
                Text("\(photos.count)/\(limitCount)")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            }
            if isLoading {
                ProgressView()
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else if photos.isEmpty {
                Text(localizedAppText("ride_photo.empty"))
                    .font(.caption)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 12) {
                        ForEach(photos, id: \.id) { photo in
                            VStack(spacing: 6) {
                                Button {
                                    selectedPhoto = photo
                                } label: {
                                    photoImage(photo.jpeg)
                                        .resizable()
                                        .scaledToFill()
                                        .frame(width: 112, height: 112)
                                        .clipShape(RoundedRectangle(cornerRadius: 12))
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel(localizedAppText("ride_photo.open"))
                                Button(role: .destructive) {
                                    photoToRemove = photo.id
                                } label: {
                                    Label(localizedAppText("ride_photo.remove"), systemImage: "trash")
                                        .labelStyle(.iconOnly)
                                }
                                .disabled(isSaving)
                                .accessibilityLabel(localizedAppText("ride_photo.remove"))
                            }
                        }
                    }
                    .padding(.vertical, 2)
                }
            }
            let pickerLabel = isSaving ? localizedAppText("ride_photo.saving") : localizedAppText("ride_photo.add")
            PhotosPicker(
                selection: $selection,
                maxSelectionCount: max(1, limitCount - photos.count),
                matching: .images,
                photoLibrary: .shared()
            ) {
                Label(pickerLabel, systemImage: "plus")
            }
            .buttonStyle(.bordered)
            .disabled(isLoading || isSaving || photos.count >= limitCount)
            .accessibilityIdentifier("ride-map.detail-photos-add")
            Text(localizedAppText("ride_photo.privacy"))
                .font(.caption2)
                .foregroundStyle(RideHorizonTheme.mutedInk)
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RideHorizonTheme.canvas, in: RoundedRectangle(cornerRadius: 16))
        .task(id: rideID) { await reload(for: rideID) }
        .onChange(of: selection) { _, items in
            guard !items.isEmpty else { return }
            Task { await add(items, to: rideID) }
        }
        .confirmationDialog(
            localizedAppText("ride_photo.remove_title"),
            isPresented: Binding(
                get: { photoToRemove != nil },
                set: { if !$0 { photoToRemove = nil } }
            ),
            titleVisibility: .visible
        ) {
            Button(localizedAppText("ride_photo.remove"), role: .destructive) {
                guard let photoToRemove else { return }
                Task { await remove(photoToRemove, from: rideID) }
            }
            Button(localizedAppText("common.cancel"), role: .cancel) { photoToRemove = nil }
        } message: {
            Text(localizedAppText("ride_photo.remove_message"))
        }
        .sheet(item: $selectedPhoto) { photo in
            NavigationStack {
                photoImage(photo.jpeg)
                    .resizable()
                    .scaledToFit()
                    .padding()
                    .navigationTitle(localizedAppText("ride_photo.title"))
                    #if os(iOS)
                        .navigationBarTitleDisplayMode(.inline)
                    #endif
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button(localizedAppText("ride_photo.done")) { selectedPhoto = nil }
                        }
                    }
            }
        }
        .alert(
            localizedAppText("ride_photo.error_title"),
            isPresented: Binding(
                get: { alertMessage != nil }, set: { if !$0 { alertMessage = nil } }
            )
        ) {
            Button(localizedAppText("ride_photo.done"), role: .cancel) { alertMessage = nil }
        } message: {
            Text(alertMessage ?? localizedAppText("ride_photo.failed"))
        }
    }

    private func photoImage(_ data: Data) -> Image {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
            let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else { return Image(systemName: "photo") }
        return Image(decorative: image, scale: 1)
    }

    private func reload(for requestedRideID: String) async {
        isLoading = true
        do {
            let ride = try Self.ffiRideID(requestedRideID)
            let database = try await RustPersistenceStore.open()
            let result = try await Task.detached(priority: .utility) {
                try database.ridePhotos(rideId: ride)
            }.value
            guard requestedRideID == rideID else { return }
            photos = result.map { RideMapHistoryPhoto(id: $0.id, jpeg: $0.jpeg) }
            isLoading = false
        } catch {
            guard requestedRideID == rideID else { return }
            isLoading = false
            alertMessage = localizedAppText("ride_photo.failed")
        }
    }

    private func add(_ items: [PhotosPickerItem], to requestedRideID: String) async {
        selection = []
        isSaving = true
        defer { isSaving = false }
        do {
            let ride = try Self.ffiRideID(requestedRideID)
            let database = try await RustPersistenceStore.open()
            for item in items.prefix(max(0, limitCount - photos.count)) {
                guard requestedRideID == rideID else { return }
                guard let source = try await item.loadTransferable(type: Data.self) else { continue }
                let byteLimit = maximumBytes
                let jpeg = try await Task.detached(priority: .utility) {
                    try RideMapHistoryPhotoNormalizer.reencode(source, maximumBytes: byteLimit)
                }.value
                guard requestedRideID == rideID else { return }
                _ = try await Task.detached(priority: .utility) {
                    try database.addRidePhoto(rideId: ride, jpeg: jpeg)
                }.value
            }
            guard requestedRideID == rideID else { return }
            await reload(for: requestedRideID)
        } catch {
            guard requestedRideID == rideID else { return }
            alertMessage = localizedAppText("ride_photo.failed")
            await reload(for: requestedRideID)
        }
    }

    private func remove(_ photoID: String, from requestedRideID: String) async {
        photoToRemove = nil
        do {
            let ride = try Self.ffiRideID(requestedRideID)
            let database = try await RustPersistenceStore.open()
            let removed = try await Task.detached(priority: .utility) {
                try database.removeRidePhoto(rideId: ride, photoId: photoID)
            }.value
            guard requestedRideID == rideID else { return }
            if removed { await reload(for: requestedRideID) }
        } catch {
            guard requestedRideID == rideID else { return }
            alertMessage = localizedAppText("ride_photo.failed")
        }
    }

    private static func ffiRideID(_ rideID: String) throws -> MobileRideIdDto {
        guard let uuid = UUID(uuidString: rideID) else { throw MobileRideMapError.rideNotFound }
        return MobileRideIdDto(bytes: withUnsafeBytes(of: uuid) { Data($0) })
    }
}

private struct RideMapHistoryPhoto: Identifiable {
    let id: String
    let jpeg: Data
}

enum RideMapHistoryPhotoNormalizer {
    enum NormalizationError: Error { case invalidImage, tooLarge }

    static func reencode(_ sourceData: Data, maximumBytes: Int) throws -> Data {
        guard let source = CGImageSourceCreateWithData(sourceData as CFData, nil) else {
            throw NormalizationError.invalidImage
        }
        var maximumDimension = 1600
        while maximumDimension >= 200 {
            let options =
                [
                    kCGImageSourceCreateThumbnailFromImageAlways: true,
                    kCGImageSourceCreateThumbnailWithTransform: true,
                    kCGImageSourceThumbnailMaxPixelSize: maximumDimension,
                    kCGImageSourceShouldCacheImmediately: true,
                ] as CFDictionary
            guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options) else {
                throw NormalizationError.invalidImage
            }
            let output = NSMutableData()
            guard
                let destination = CGImageDestinationCreateWithData(
                    output, UTType.jpeg.identifier as CFString, 1, nil
                )
            else { throw NormalizationError.invalidImage }
            CGImageDestinationAddImage(
                destination, image, [kCGImageDestinationLossyCompressionQuality: 0.82] as CFDictionary)
            guard CGImageDestinationFinalize(destination) else { throw NormalizationError.invalidImage }
            if output.length <= maximumBytes { return output as Data }
            maximumDimension = maximumDimension * 3 / 4
        }
        throw NormalizationError.tooLarge
    }
}
