import CutoutMobile
import MapKit
import SwiftUI

#if os(iOS)
    import UIKit
#endif

struct RideMapLiveContentView: View {
    static let cameraControlSize: CGFloat = 56
    static let drawerCornerRadius: CGFloat = 24

    @Environment(\.musicCompactPlayerFrame) private var musicCompactPlayerFrame
    @Environment(\.rideCockpitPaletteTokens) private var paletteTokens
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    let displayPoints: [MobileRideMapRouteDisplayPoint]
    let routeID: String
    let projectionVersion: UInt64
    let endpointMetadata: MobileRideMapRouteEndpointMetadata
    let cameraRegion: MobileRideMapCameraRegion?
    let segments: [MobileRideMapSegmentDisplayMetadata]
    let snapshot: MobileRideMapSnapshotDto?
    let isInitialSnapshotPending: Bool
    let availability: MobileRideMapAvailability
    let storageError: String?
    let speed: SpeedReadout
    let vehicleName: String?
    let mapError: MobileRideMapError?
    let telemetryState: MobileRideMapTelemetryStateDto?
    let pointsTruncated: Bool
    let segmentsOmittedByBudget: Bool
    let canonicalBackgroundGapCount: UInt64
    let onVisibilityChange: (Bool) -> Void
    @Binding var mapPosition: MapCameraPosition
    @Binding var isApplyingCamera: Bool
    @Binding var followsLatestPoint: Bool
    var cameraSpan: MKCoordinateSpan = RideMapPresentationState.defaultLocalSpan
    var userLocationCenter: CLLocationCoordinate2D? = nil
    var cameraSpanDidChange: (MKCoordinateSpan) -> Void = { _ in }
    let pause: () -> Void
    let resume: () -> Void
    let save: () -> Void
    let stop: () -> Void
    let start: () -> Void
    let discard: () -> Void
    var climbText: String? = nil
    var onOpenHistory: (() -> Void)? = nil
    var saveAction: (() async -> Bool)? = nil
    var stopAction: (() async -> Bool)? = nil
    var discardAction: (() async -> Bool)? = nil

    @State private var isDiscardConfirmationPresented = false
    @State private var isFinishReviewPresented = false
    @State private var finishReviewStep: FinishReviewStep = .review
    @State private var saveAttemptFailed = false
    @State private var isCommandInFlight = false
    @State private var awaitingLegacyStopResult = false
    @State private var awaitingLegacySaveResult = false
    @State private var didPlaceInitialCamera = false
    @State private var drawerContentHeight: CGFloat = 0

    enum FinishReviewStep: Equatable {
        case review
        case confirmDiscard
    }

    private var palette: RideCockpitPaletteTokens {
        paletteTokens
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    var body: some View {
        GeometryReader { viewport in
            let visibleHeight = RideViewportLayout.visibleHeight(
                in: viewport, musicPlayerFrame: musicCompactPlayerFrame)
            let maxDrawerHeight = min(visibleHeight, max(180, visibleHeight * 0.58))
            let resolvedDrawerHeight: CGFloat? =
                drawerContentHeight > 0 ? min(drawerContentHeight, maxDrawerHeight) : nil
            let drawerShape = UnevenRoundedRectangle(
                topLeadingRadius: Self.drawerCornerRadius,
                bottomLeadingRadius: 0,
                bottomTrailingRadius: 0,
                topTrailingRadius: Self.drawerCornerRadius,
                style: .continuous
            )
            let topBorderWidth = max(1.5, palette.borderWidth)

            ZStack(alignment: .bottom) {
                RideMapCanvasView(
                    points: displayPoints,
                    routeID: routeID,
                    projectionVersion: projectionVersion,
                    showsStartMarker: showsRecordedBounds,
                    showsEndMarker: showsRecordedBounds,
                    showsCurrentMarker: true,
                    endpointMetadata: endpointMetadata,
                    cameraRegion: cameraRegion,
                    segments: segments,
                    contextRoutes: [],
                    fitsRouteOnChange: isTerminalRide,
                    cameraFitID: cameraFitID,
                    mapPosition: $mapPosition,
                    isApplyingCamera: $isApplyingCamera,
                    cameraDidChange: { _ in
                        followsLatestPoint = false
                    },
                    cameraSpanDidChange: cameraSpanDidChange,
                    defaultCameraSpan: isTerminalRide ? nil : cameraSpan,
                    defaultCameraCenter: isTerminalRide
                        ? nil : RideMapCanvasView.validatedCoordinate(userLocationCenter),
                    currentLocation: Self.phoneLocationAnnotationCoordinate(
                        routePoints: displayPoints,
                        location: userLocationCenter
                    )
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)

                VStack(spacing: 0) {
                    HStack {
                        Spacer(minLength: 0)
                        RideMapCameraControlsView(
                            mode: cameraActionMode,
                            palette: palette,
                            action: performCameraAction
                        )
                    }
                    .padding(.horizontal, 16)
                    .padding(.bottom, 12)

                    ScrollView(.vertical, showsIndicators: false) {
                        VStack(alignment: .leading, spacing: 14) {
                            RideMapLiveStatusView(
                                displayPointCount: displayPoints.count,
                                snapshot: snapshot,
                                isInitialSnapshotPending: isInitialSnapshotPending,
                                availability: availability,
                                storageError: storageError,
                                vehicleName: vehicleName,
                                mapError: mapError,
                                telemetryState: telemetryState,
                                pointsTruncated: pointsTruncated,
                                segmentsOmittedByBudget: segmentsOmittedByBudget,
                                segments: segments,
                                canonicalBackgroundGapCount: canonicalBackgroundGapCount,
                                saveFailed: saveAttemptFailed,
                                isSaving: isCommandInFlight,
                                palette: palette,
                                onRetrySave: triggerSave,
                                onKeepRideOpen: { saveAttemptFailed = false },
                                onOpenHistory: onOpenHistory
                            )
                            RideMapSummaryView(snapshot: snapshot, speed: speed, vehicleName: vehicleName)
                            RideMapControlsView(
                                state: snapshot?.state,
                                allowedActions: Self.allowedControlActions(
                                    isInitialSnapshotPending: isInitialSnapshotPending,
                                    availability: availability,
                                    storageError: storageError,
                                    mapError: mapError,
                                    snapshotAllowedActions: snapshot?.allowedActions
                                ),
                                isDiscardConfirmationPresented: $isDiscardConfirmationPresented,
                                pause: pause,
                                resume: resume,
                                save: triggerSave,
                                stop: triggerStop,
                                start: start
                            )
                        }
                        .padding(.horizontal, 16)
                        .padding(.top, 16)
                        .padding(.bottom, 16)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .onGeometryChange(for: CGFloat.self) { proxy in
                            proxy.size.height
                        } action: { height in
                            if abs(drawerContentHeight - height) > 0.5 {
                                drawerContentHeight = height
                            }
                        }
                    }
                    .scrollBounceBehavior(.basedOnSize)
                    .frame(height: resolvedDrawerHeight)
                    .frame(maxWidth: .infinity, maxHeight: maxDrawerHeight)
                    .background(palette.canvas, in: drawerShape)
                    .overlay(alignment: .top) {
                        drawerShape
                            .strokeBorder(palette.border, lineWidth: topBorderWidth)
                            .mask(alignment: .top) {
                                VStack(spacing: 0) {
                                    Rectangle().frame(height: Self.drawerCornerRadius + 2)
                                    Spacer(minLength: 0)
                                }
                            }
                            .allowsHitTesting(false)
                    }
                    .clipShape(drawerShape)
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("ride-map.live-viewport")
                }
            }
            .frame(height: visibleHeight, alignment: .top)
            // Native scroll views extend into TabView's safe area; bound drawing
            // and hit testing to the measured viewport above its music accessory.
            .clipped()
            .contentShape(Rectangle())
        }
        .onChange(of: routeID) { _, _ in
            followsLatestPoint = true
            didPlaceInitialCamera = false
            saveAttemptFailed = false
            isFinishReviewPresented = false
            finishReviewStep = .review
        }
        .onChange(of: snapshot?.state) { previousState, newState in
            if newState == .saved || newState == .discarded {
                awaitingLegacySaveResult = false
                awaitingLegacyStopResult = false
                saveAttemptFailed = false
                isFinishReviewPresented = false
                isDiscardConfirmationPresented = false
                finishReviewStep = .review
            } else if awaitingLegacyStopResult, newState == .stopped, previousState != .stopped {
                awaitingLegacyStopResult = false
                finishReviewStep = .review
                saveAttemptFailed = false
                isFinishReviewPresented = true
            }
        }
        .onChange(of: mapError) { _, newError in
            if awaitingLegacySaveResult, newError != nil, snapshot?.state != .saved {
                awaitingLegacySaveResult = false
                saveAttemptFailed = true
            }
        }
        .onChange(of: storageError) { _, newError in
            if awaitingLegacySaveResult, newError != nil, snapshot?.state != .saved {
                awaitingLegacySaveResult = false
                saveAttemptFailed = true
            }
        }
        .onChange(of: projectionVersion, initial: true) { _, _ in
            guard followsLatestPoint else { return }
            recenterForLiveData(centerOnUserLocation: !didPlaceInitialCamera)
            didPlaceInitialCamera = RideMapCanvasView.validatedCoordinate(userLocationCenter) != nil
        }
        .onChange(of: userLocationCenter?.latitude) { _, _ in
            guard followsLatestPoint, !didPlaceInitialCamera else { return }
            recenterForLiveData(centerOnUserLocation: true)
            didPlaceInitialCamera = RideMapCanvasView.validatedCoordinate(userLocationCenter) != nil
        }
        .onChange(of: userLocationCenter?.longitude) { _, _ in
            guard followsLatestPoint, !didPlaceInitialCamera else { return }
            recenterForLiveData(centerOnUserLocation: true)
            didPlaceInitialCamera = RideMapCanvasView.validatedCoordinate(userLocationCenter) != nil
        }
        .sheet(isPresented: $isFinishReviewPresented) {
            if let snapshot {
                RideMapFinishReviewSheet(
                    snapshot: snapshot,
                    vehicleLabel: resolvedVehicleTitle,
                    climbText: climbText,
                    step: $finishReviewStep,
                    saveFailed: saveAttemptFailed,
                    saveErrorDescription: Self.descriptiveErrorText(
                        mapError: mapError,
                        storageError: storageError,
                        forSaveFailure: true
                    ),
                    isSaving: isCommandInFlight,
                    palette: palette,
                    onSave: triggerSave,
                    onBackToMap: {
                        isFinishReviewPresented = false
                        finishReviewStep = .review
                    },
                    onKeepRideOpen: {
                        isFinishReviewPresented = false
                        finishReviewStep = .review
                    },
                    onConfirmDiscard: triggerDiscard
                )
            }
        }
        .sheet(isPresented: $isDiscardConfirmationPresented) {
            if let snapshot {
                RideMapDiscardConfirmationSheet(
                    snapshot: snapshot,
                    vehicleLabel: resolvedVehicleTitle,
                    climbText: climbText,
                    palette: palette,
                    onKeepRide: {
                        isDiscardConfirmationPresented = false
                    },
                    onConfirmDiscard: triggerDiscard
                )
            }
        }
        .onAppear { onVisibilityChange(true) }
        .onDisappear { onVisibilityChange(false) }
    }

    private var resolvedVehicleTitle: String {
        vehicleName
            ?? RideMapSummaryView.vehicleLabel(for: snapshot?.associatedVehicle)
    }

    private func triggerStop() {
        guard !isCommandInFlight else { return }
        if let stopAction {
            isCommandInFlight = true
            Task { @MainActor in
                let stopped = await stopAction()
                isCommandInFlight = false
                if stopped {
                    saveAttemptFailed = false
                    finishReviewStep = .review
                    isFinishReviewPresented = true
                }
            }
        } else {
            awaitingLegacyStopResult = true
            stop()
        }
    }

    private func triggerSave() {
        guard !isCommandInFlight else { return }
        if let saveAction {
            isCommandInFlight = true
            Task { @MainActor in
                let saved = await saveAction()
                isCommandInFlight = false
                if saved {
                    saveAttemptFailed = false
                    isFinishReviewPresented = false
                    finishReviewStep = .review
                } else {
                    saveAttemptFailed = true
                }
            }
        } else {
            awaitingLegacySaveResult = true
            save()
        }
    }

    private func triggerDiscard() {
        guard !isCommandInFlight else { return }
        if let discardAction {
            isCommandInFlight = true
            Task { @MainActor in
                let discarded = await discardAction()
                isCommandInFlight = false
                if discarded {
                    saveAttemptFailed = false
                    isFinishReviewPresented = false
                    isDiscardConfirmationPresented = false
                    finishReviewStep = .review
                }
            }
        } else {
            isFinishReviewPresented = false
            isDiscardConfirmationPresented = false
            finishReviewStep = .review
            discard()
        }
    }

    static func descriptiveErrorText(
        mapError: MobileRideMapError?,
        storageError: String?,
        forSaveFailure: Bool = false
    ) -> String {
        if let storageError, !storageError.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return forSaveFailure
                ? localizedAppText("ride_map.save_failed_storage")
                : localizedAppText("ride_map.persistence_unavailable")
        }
        guard let mapError else {
            return localizedAppText(
                forSaveFailure ? "ride_map.save_failed_generic" : "ride_map.persistence_unavailable"
            )
        }
        switch mapError {
        case .alreadyRecording:
            return localizedAppText("ride_map.error.already_recording")
        case .noActiveRide:
            return localizedAppText("ride_map.error.no_active_ride")
        case .invalidTransition:
            return localizedAppText("ride_map.error.invalid_transition")
        case .invalidLocation:
            return localizedAppText("ride_map.error.invalid_location")
        case .locationBatchTooLarge:
            return localizedAppText("ride_map.error.location_batch_too_large")
        case .invalidVehicleIdentity:
            return localizedAppText("ride_map.error.invalid_vehicle_identity")
        case .staleConnection:
            return localizedAppText("ride_map.error.stale_connection")
        case .staleCommand:
            return localizedAppText("ride_map.error.stale_command")
        case .admissionPending:
            return localizedAppText("ride_map.error.admission_pending")
        case .invalidRouteProjection:
            return localizedAppText("ride_map.error.invalid_route_projection")
        case .invalidMusicInput:
            return localizedAppText("ride_map.error.invalid_music_input")
        case .rideNotFound:
            return localizedAppText("ride_map.error.ride_not_found")
        case .cancelled:
            return localizedAppText("ride_map.error.cancelled")
        case .storageError:
            return localizedAppText(
                forSaveFailure ? "ride_map.save_failed_storage" : "ride_map.persistence_unavailable"
            )
        }
    }

    enum CameraActionMode: Equatable {
        case following
        case notFollowing
        case showFullRide
        case unavailable
    }

    private var cameraActionMode: CameraActionMode {
        Self.cameraActionMode(
            state: snapshot?.state,
            hasPoints: displayPoints.isEmpty == false,
            hasCameraRegion: cameraRegion != nil,
            followsLatestPoint: followsLatestPoint,
            hasUserLocation: RideMapCanvasView.validatedCoordinate(userLocationCenter) != nil
        )
    }

    static func cameraActionMode(
        state: MobileRideMapStateDto?,
        hasPoints: Bool,
        hasCameraRegion: Bool,
        followsLatestPoint: Bool,
        hasUserLocation: Bool = false
    ) -> CameraActionMode {
        switch state {
        case .active, .paused:
            guard (hasPoints && hasCameraRegion) || hasUserLocation else { return .unavailable }
            return followsLatestPoint ? .following : .notFollowing
        case .stopped, .interrupted, .discarded, .saved, .imported:
            guard hasPoints, hasCameraRegion else { return .unavailable }
            return .showFullRide
        case .draft, nil:
            return .unavailable
        }
    }

    static func allowedControlActions(
        isInitialSnapshotPending: Bool,
        availability: MobileRideMapAvailability,
        storageError: String?,
        mapError: MobileRideMapError? = nil,
        snapshotAllowedActions: [MobileRideMapActionDto]?
    ) -> [MobileRideMapActionDto] {
        if let snapshotAllowedActions { return snapshotAllowedActions }
        guard !isInitialSnapshotPending,
            !hasStorageFailure(availability: availability, storageError: storageError, mapError: mapError)
        else { return [] }
        return [.start]
    }

    static func emptySnapshotStatusKey(
        isInitialSnapshotPending: Bool,
        availability: MobileRideMapAvailability,
        storageError: String?,
        mapError: MobileRideMapError? = nil
    ) -> String {
        if hasStorageFailure(availability: availability, storageError: storageError, mapError: mapError) {
            return "ride_map.persistence_unavailable"
        }
        return isInitialSnapshotPending ? "ride_map.initial_snapshot_loading" : "ride_map.no_active"
    }

    private static func hasStorageFailure(
        availability: MobileRideMapAvailability,
        storageError: String?,
        mapError: MobileRideMapError?
    ) -> Bool {
        if availability == .storageUnavailable || storageError != nil { return true }
        if case .storageError? = mapError { return true }
        return false
    }

    static func supportsLatestPointFollow(state: MobileRideMapStateDto?) -> Bool {
        switch state {
        case .active, .paused:
            return true
        case .draft, .stopped, .interrupted, .discarded, .saved, .imported, nil:
            return false
        }
    }

    static func phoneLocationAnnotationCoordinate(
        routePoints: [MobileRideMapRouteDisplayPoint],
        location: CLLocationCoordinate2D?
    ) -> CLLocationCoordinate2D? {
        guard routePoints.isEmpty else { return nil }
        return RideMapCanvasView.validatedCoordinate(location)
    }

    static func emptyRouteCameraRegion(
        location: CLLocationCoordinate2D?,
        span: MKCoordinateSpan
    ) -> MKCoordinateRegion? {
        RideMapCanvasView.emptyRouteDefaultRegion(center: location, span: span)
    }

    private func showFullRide() {
        guard cameraActionMode == .showFullRide,
            let cameraRegion,
            let region = RideMapCanvasView.mapRegion(for: cameraRegion)
        else { return }
        followsLatestPoint = false
        isApplyingCamera = true
        mapPosition = .region(region)
    }

    private var showsRecordedBounds: Bool {
        snapshot?.recordedBoundsAvailable == true
    }

    private var isTerminalRide: Bool {
        guard let state = snapshot?.state else { return false }
        switch state {
        case .active, .paused:
            return false
        case .draft, .stopped, .interrupted, .discarded, .saved, .imported:
            return true
        }
    }

    private var cameraFitID: String {
        isTerminalRide ? "\(routeID):terminal" : routeID
    }

    private func performCameraAction() {
        switch cameraActionMode {
        case .following, .notFollowing:
            recenterForLiveData(centerOnUserLocation: true)
        case .showFullRide:
            showFullRide()
        case .unavailable:
            return
        }
    }

    private func recenterOnLatestPoint(centerOnUserLocation: Bool = false) {
        guard Self.supportsLatestPointFollow(state: snapshot?.state),
            let point = displayPoints.last,
            cameraRegion != nil
        else {
            return
        }
        followsLatestPoint = true
        isApplyingCamera = true
        let center =
            centerOnUserLocation
            ? (RideMapCanvasView.validatedCoordinate(userLocationCenter) ?? coordinate(for: point))
            : coordinate(for: point)
        guard let region = RideMapCanvasView.localRegion(center: center, span: cameraSpan) else {
            return
        }
        mapPosition = .region(region)
    }

    private func recenterForLiveData(centerOnUserLocation: Bool) {
        guard Self.supportsLatestPointFollow(state: snapshot?.state) else { return }
        if !displayPoints.isEmpty, cameraRegion != nil {
            recenterOnLatestPoint(centerOnUserLocation: centerOnUserLocation)
            return
        }
        guard displayPoints.isEmpty,
            let region = Self.emptyRouteCameraRegion(location: userLocationCenter, span: cameraSpan)
        else { return }
        followsLatestPoint = true
        isApplyingCamera = true
        mapPosition = .region(region)
    }

    private func coordinate(for point: MobileRideMapRouteDisplayPoint) -> CLLocationCoordinate2D {
        CLLocationCoordinate2D(latitude: point.latitudeDegrees, longitude: point.longitudeDegrees)
    }

    static func followRegion(
        centeredOn point: MobileRideMapRouteDisplayPoint,
        span: MKCoordinateSpan
    ) -> MKCoordinateRegion? {
        let center = CLLocationCoordinate2D(
            latitude: point.latitudeDegrees,
            longitude: point.longitudeDegrees
        )
        guard CLLocationCoordinate2DIsValid(center),
            span.latitudeDelta.isFinite,
            span.longitudeDelta.isFinite,
            span.latitudeDelta > 0,
            span.longitudeDelta > 0
        else { return nil }
        return MKCoordinateRegion(center: center, span: span)
    }
}

private struct RideMapCameraControlsView: View {
    let mode: RideMapLiveContentView.CameraActionMode
    let palette: RideCockpitPaletteTokens
    let action: () -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        let borderWidth = max(1.5, palette.borderWidth)
        let fill = mode == .unavailable ? palette.elevatedCard : palette.card
        let foreground: Color =
            switch mode {
            case .following: palette.accent
            case .notFollowing, .showFullRide: palette.ink
            case .unavailable: palette.mutedInk.opacity(0.55)
            }
        let border: Color =
            switch mode {
            case .following: palette.accent
            case .notFollowing, .showFullRide: palette.ink.opacity(0.45)
            case .unavailable: palette.border
            }

        let button = Button(action: action) {
            Image(systemName: symbolName)
                .font(.system(size: 22, weight: .bold))
                .frame(
                    width: RideMapLiveContentView.cameraControlSize,
                    height: RideMapLiveContentView.cameraControlSize
                )
                .contentShape(shape)
                .accessibilityHidden(true)
        }
        .buttonStyle(.plain)
        .foregroundStyle(foreground)
        .background(fill, in: shape)
        .overlay {
            shape.strokeBorder(border, lineWidth: borderWidth)
        }
        .shadow(color: .black.opacity(0.28), radius: 6, y: 2)
        .disabled(mode == .unavailable)
        .accessibilityLabel(localizedAppText(mode == .showFullRide ? "ride_map.show_full_ride" : "ride_map.recenter"))
        .accessibilityIdentifier("ride-map.recenter")

        switch mode {
        case .following:
            button.accessibilityValue(localizedAppText("ride_map.following"))
        case .notFollowing:
            button.accessibilityValue(localizedAppText("ride_map.not_following"))
        case .showFullRide, .unavailable:
            button
        }
    }

    private var symbolName: String {
        switch mode {
        case .following:
            "location.fill"
        case .notFollowing, .unavailable:
            "location"
        case .showFullRide:
            "viewfinder"
        }
    }
}

private struct RideMapLiveStatusView: View {
    @Environment(\.openURL) private var openURL

    let displayPointCount: Int
    let snapshot: MobileRideMapSnapshotDto?
    let isInitialSnapshotPending: Bool
    let availability: MobileRideMapAvailability
    let storageError: String?
    let vehicleName: String?
    let mapError: MobileRideMapError?
    let telemetryState: MobileRideMapTelemetryStateDto?
    let pointsTruncated: Bool
    let segmentsOmittedByBudget: Bool
    let segments: [MobileRideMapSegmentDisplayMetadata]
    let canonicalBackgroundGapCount: UInt64
    let saveFailed: Bool
    let isSaving: Bool
    let palette: RideCockpitPaletteTokens
    let onRetrySave: () -> Void
    let onKeepRideOpen: () -> Void
    let onOpenHistory: (() -> Void)?

    private var showsSaveRecoveryBanner: Bool {
        saveFailed && snapshot != nil && snapshot?.state != .saved && snapshot?.state != .discarded
    }

    private var needsLocationRecoveryActions: Bool {
        snapshot?.locationAcquisition?.recoveryAction == .openSettings
            || availability == .denied
            || availability == .restricted
            || availability == .permissionRequired
            || availability == .servicesDisabled
    }

    var body: some View {
        if showsSaveRecoveryBanner {
            saveRecoveryBanner
        } else if snapshot != nil && hasStorageFailure {
            Label(
                localizedAppText("ride_map.persistence_unavailable"),
                systemImage: "exclamationmark.triangle.fill"
            )
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(palette.warningInk)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(palette.warningFill, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(palette.warningBorder, lineWidth: max(1.5, palette.borderWidth))
            }
            .accessibilityIdentifier("ride-map.persistence-warning")
        } else if availability != .ready && availability != .storageUnavailable {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "location.slash")
                    .font(.system(size: 20, weight: .semibold))
                    .accessibilityHidden(true)
                Text(availabilityVisibleText)
                    .font(.subheadline.weight(.medium))
                    .fixedSize(horizontal: false, vertical: true)
            }
            .foregroundStyle(palette.caution)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(availabilityText)
            .accessibilityIdentifier("ride-map.location-availability")
        }

        if needsLocationRecoveryActions {
            locationRecoveryActions
        }

        if !showsSaveRecoveryBanner, mapError != nil && !isStorageError(mapError) {
            Label(
                RideMapLiveContentView.descriptiveErrorText(
                    mapError: mapError,
                    storageError: storageError,
                    forSaveFailure: false
                ),
                systemImage: "exclamationmark.circle.fill"
            )
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(palette.warningInk)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(palette.warningFill, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(palette.warningBorder, lineWidth: max(1.5, palette.borderWidth))
            }
            .accessibilityIdentifier("ride-map.command-error")
        }

        HStack(spacing: 8) {
            if snapshot?.state == .active || snapshot?.state == .paused {
                Image(systemName: snapshot?.state == .paused ? "pause.circle.fill" : "record.circle.fill")
                    .font(.system(size: 16, weight: .bold))
                    .foregroundStyle(snapshot?.state == .paused ? palette.caution : palette.safe)
                    .accessibilityHidden(true)
            }
            Text(statusTitle)
                .font(.headline.weight(.bold))
                .foregroundStyle(palette.ink)
                .accessibilityAddTraits(.isHeader)
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("ride-map.recording-pill")
        RideMapRouteTruthView(
            displayedPointCount: displayPointCount,
            recordedPointCount: snapshot?.summary.pointCount,
            rustSegmentCount: snapshot?.segmentCount ?? 0,
            showsRecordedBounds: snapshot?.recordedBoundsAvailable == true,
            pointsOmittedByBudget: pointsTruncated,
            segmentsOmittedByBudget: segmentsOmittedByBudget,
            segments: segments,
            canonicalBackgroundGapCount: canonicalBackgroundGapCount,
            telemetryState: telemetryState
        )
    }

    private var statusTitle: String {
        switch snapshot?.state {
        case .active:
            localizedAppText("ride_map.status.recording")
        case .paused:
            localizedAppText("ride_map.status.paused")
        case .stopped:
            localizedAppText("ride_map.status.stopped")
        case .saved:
            localizedAppText("ride_map.status.saved")
        case .discarded:
            localizedAppText("ride_map.status.discarded")
        case .draft:
            localizedAppText("ride_map.status.draft")
        case .interrupted:
            localizedAppText("ride_map.status.interrupted")
        case .imported:
            localizedAppText("ride_map.status.imported")
        case nil:
            localizedAppText(
                RideMapLiveContentView.emptySnapshotStatusKey(
                    isInitialSnapshotPending: isInitialSnapshotPending,
                    availability: availability,
                    storageError: storageError,
                    mapError: mapError
                )
            )
        }
    }

    private var hasStorageFailure: Bool {
        availability == .storageUnavailable || storageError != nil || isStorageError(mapError)
    }

    private func isStorageError(_ error: MobileRideMapError?) -> Bool {
        if case .storageError? = error { return true }
        return false
    }

    #if os(iOS)
        private func openLocationSettings() {
            guard let settingsURL = URL(string: UIApplication.openSettingsURLString) else { return }
            openURL(settingsURL)
        }
    #endif

    private var availabilityText: String {
        switch availability {
        case .checking:
            localizedAppText("ride_map.location_checking")
        case .ready:
            ""
        case .permissionRequired:
            localizedAppText("ride_map.location_permission_required")
        case .denied:
            localizedAppText("ride_map.location_denied")
        case .restricted:
            localizedAppText("ride_map.location_restricted")
        case .servicesDisabled:
            localizedAppText("ride_map.location_services_disabled")
        case .locationUnavailable:
            localizedAppText("ride_map.location_unavailable")
        case .storageUnavailable:
            localizedAppText("ride_map.persistence_unavailable")
        }
    }

    private var availabilityVisibleText: String {
        switch availability {
        case .checking:
            localizedAppText("ride_map.location_checking")
        case .ready, .storageUnavailable:
            ""
        case .permissionRequired:
            localizedAppText("ride_map.location_permission_required_short")
        case .denied:
            localizedAppText("ride_map.location_denied_short")
        case .restricted:
            localizedAppText("ride_map.location_restricted_short")
        case .servicesDisabled:
            localizedAppText("ride_map.location_services_disabled_short")
        case .locationUnavailable:
            localizedAppText("ride_map.location_unavailable_short")
        }
    }

    private var saveRecoveryBanner: some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        return VStack(alignment: .leading, spacing: 10) {
            Label(
                localizedAppText("ride_map.save_failed_title"),
                systemImage: "exclamationmark.triangle.fill"
            )
            .font(.subheadline.weight(.bold))
            .foregroundStyle(palette.warningInk)

            Text(
                RideMapLiveContentView.descriptiveErrorText(
                    mapError: mapError,
                    storageError: storageError,
                    forSaveFailure: true
                )
            )
            .font(.footnote)
            .foregroundStyle(palette.ink)
            .fixedSize(horizontal: false, vertical: true)

            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    saveRecoveryRetryButton
                    saveRecoveryKeepOpenButton
                }
                VStack(alignment: .leading, spacing: 8) {
                    saveRecoveryRetryButton
                    saveRecoveryKeepOpenButton
                }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(palette.warningFill, in: shape)
        .overlay {
            shape.strokeBorder(palette.warningBorder, lineWidth: max(1.5, palette.borderWidth))
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-map.save-failed-recovery")
    }

    private var saveRecoveryRetryButton: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        return Button(action: onRetrySave) {
            Text(localizedAppText("ride_map.retry_save"))
                .font(.subheadline.weight(.bold))
                .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                .padding(.horizontal, 14)
                .frame(maxWidth: .infinity, minHeight: 44)
                .background(RideMapHorizonColors.warmApricotFill, in: shape)
                .contentShape(shape)
        }
        .buttonStyle(.plain)
        .disabled(isSaving)
        .accessibilityIdentifier("ride-map.retry-save")
    }

    private var saveRecoveryKeepOpenButton: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        return Button(action: onKeepRideOpen) {
            Text(localizedAppText("ride_map.keep_ride_open"))
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(palette.ink)
                .padding(.horizontal, 14)
                .frame(maxWidth: .infinity, minHeight: 44)
                .background(palette.card, in: shape)
                .overlay {
                    shape.strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
                }
                .contentShape(shape)
        }
        .buttonStyle(.plain)
        .disabled(isSaving)
        .accessibilityIdentifier("ride-map.keep-ride-open")
    }

    @ViewBuilder
    private var locationRecoveryActions: some View {
        let buttonShape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 10) {
                reviewPermissionsButton(shape: buttonShape)
                rideHistoryShortcutButton(shape: buttonShape)
            }
            VStack(alignment: .leading, spacing: 8) {
                reviewPermissionsButton(shape: buttonShape)
                rideHistoryShortcutButton(shape: buttonShape)
            }
        }
    }

    @ViewBuilder
    private func reviewPermissionsButton(shape: RoundedRectangle) -> some View {
        #if os(iOS)
            if snapshot?.locationAcquisition?.recoveryAction == .openSettings
                || availability == .denied
                || availability == .restricted
                || availability == .permissionRequired
                || availability == .servicesDisabled
            {
                Button {
                    openLocationSettings()
                } label: {
                    Label(localizedAppText("ride_map.review_permissions"), systemImage: "gear")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                        .padding(.horizontal, 14)
                        .frame(minHeight: 44)
                        .background(RideMapHorizonColors.warmApricotFill, in: shape)
                        .contentShape(shape)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("ride-map.location-settings")
            }
        #endif
    }

    @ViewBuilder
    private func rideHistoryShortcutButton(shape: RoundedRectangle) -> some View {
        if let onOpenHistory {
            Button(action: onOpenHistory) {
                Label(localizedAppText("ride_map.open_history"), systemImage: "clock.arrow.circlepath")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(palette.ink)
                    .padding(.horizontal, 14)
                    .frame(minHeight: 44)
                    .background(palette.card, in: shape)
                    .overlay {
                        shape.strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
                    }
                    .contentShape(shape)
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("ride-map.location-history")
        }
    }

}

private struct RideMapFinishReviewSheet: View {
    let snapshot: MobileRideMapSnapshotDto
    let vehicleLabel: String
    let climbText: String?
    @Binding var step: RideMapLiveContentView.FinishReviewStep
    let saveFailed: Bool
    let saveErrorDescription: String
    let isSaving: Bool
    let palette: RideCockpitPaletteTokens
    let onSave: () -> Void
    let onBackToMap: () -> Void
    let onKeepRideOpen: () -> Void
    let onConfirmDiscard: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            HStack {
                Button {
                    if step == .confirmDiscard {
                        step = .review
                    } else if saveFailed {
                        onKeepRideOpen()
                    } else {
                        onBackToMap()
                    }
                } label: {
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
                .accessibilityIdentifier("ride-map.finish.dismiss")
                Spacer()
            }

            if step == .confirmDiscard {
                RideMapDiscardConfirmationContent(
                    snapshot: snapshot,
                    vehicleLabel: vehicleLabel,
                    climbText: climbText,
                    palette: palette,
                    onKeepRide: { step = .review },
                    onConfirmDiscard: onConfirmDiscard
                )
            } else if saveFailed {
                saveFailedContent
            } else {
                finishReviewContent
            }

            Spacer(minLength: 0)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(palette.canvas.ignoresSafeArea())
        .foregroundStyle(palette.ink)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-map.finish-review")
    }

    private var finishReviewContent: some View {
        VStack(alignment: .leading, spacing: 20) {
            VStack(alignment: .leading, spacing: 4) {
                Text(localizedAppText("ride_map.finish_title"))
                    .font(.largeTitle.weight(.bold))
                Text(vehicleLabel)
                    .font(.subheadline)
                    .foregroundStyle(palette.mutedInk)
            }

            RideMapReviewMetricsRow(
                snapshot: snapshot,
                climbText: climbText,
                palette: palette
            )

            VStack(spacing: 12) {
                primaryButton(
                    title: localizedAppText("ride_map.save_ride"),
                    identifier: "ride-map.finish.save",
                    action: onSave
                )
                .disabled(isSaving)

                secondaryButton(
                    title: localizedAppText("ride_map.back_to_map"),
                    identifier: "ride-map.finish.back",
                    action: onBackToMap
                )
                .disabled(isSaving)
            }

            Divider()
                .background(palette.border)

            Button(role: .destructive) {
                step = .confirmDiscard
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: "xmark")
                        .font(.subheadline.weight(.bold))
                        .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                    Text(localizedAppText("ride_map.discard_ride"))
                        .font(.body.weight(.semibold))
                        .foregroundStyle(palette.ink)
                    Spacer(minLength: 8)
                    Image(systemName: "chevron.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(palette.mutedInk)
                }
                .frame(maxWidth: .infinity, minHeight: 52, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(isSaving)
            .accessibilityIdentifier("ride-map.finish.discard")
        }
    }

    private var saveFailedContent: some View {
        let cardShape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        return VStack(alignment: .leading, spacing: 20) {
            VStack(alignment: .leading, spacing: 4) {
                Text(localizedAppText("ride_map.save_failed_title"))
                    .font(.largeTitle.weight(.bold))
                Text(vehicleLabel)
                    .font(.subheadline)
                    .foregroundStyle(palette.mutedInk)
            }

            RideMapReviewMetricsRow(
                snapshot: snapshot,
                climbText: climbText,
                palette: palette
            )

            Text(saveErrorDescription)
                .font(.subheadline)
                .foregroundStyle(palette.ink)
                .padding(14)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(palette.card, in: cardShape)
                .overlay {
                    cardShape.strokeBorder(palette.warningBorder, lineWidth: max(1.5, palette.borderWidth))
                }
                .accessibilityIdentifier("ride-map.save-failed-detail")

            VStack(spacing: 12) {
                primaryButton(
                    title: localizedAppText("ride_map.retry_save"),
                    identifier: "ride-map.retry-save",
                    action: onSave
                )
                .disabled(isSaving)

                secondaryButton(
                    title: localizedAppText("ride_map.keep_ride_open"),
                    identifier: "ride-map.keep-ride-open",
                    action: onKeepRideOpen
                )
                .disabled(isSaving)
            }
        }
    }

    private func primaryButton(title: String, identifier: String, action: @escaping () -> Void) -> some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        return Button(action: action) {
            Text(title)
                .font(.headline.weight(.bold))
                .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                .frame(maxWidth: .infinity, minHeight: RideMapControlsView.minimumActionHeight)
                .padding(.horizontal, 16)
                .background(RideMapHorizonColors.warmApricotFill, in: shape)
                .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(identifier)
    }

    private func secondaryButton(title: String, identifier: String, action: @escaping () -> Void) -> some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        return Button(action: action) {
            Text(title)
                .font(.headline.weight(.bold))
                .foregroundStyle(palette.ink)
                .frame(maxWidth: .infinity, minHeight: RideMapControlsView.minimumActionHeight)
                .padding(.horizontal, 16)
                .background(palette.elevatedCard, in: shape)
                .overlay {
                    shape.strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
                }
                .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(identifier)
    }
}

private struct RideMapDiscardConfirmationSheet: View {
    let snapshot: MobileRideMapSnapshotDto
    let vehicleLabel: String
    let climbText: String?
    let palette: RideCockpitPaletteTokens
    let onKeepRide: () -> Void
    let onConfirmDiscard: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            HStack {
                Button(action: onKeepRide) {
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
                .accessibilityLabel(localizedAppText("ride_map.keep_ride"))
                Spacer()
            }

            RideMapDiscardConfirmationContent(
                snapshot: snapshot,
                vehicleLabel: vehicleLabel,
                climbText: climbText,
                palette: palette,
                onKeepRide: onKeepRide,
                onConfirmDiscard: onConfirmDiscard
            )

            Spacer(minLength: 0)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(palette.canvas.ignoresSafeArea())
        .foregroundStyle(palette.ink)
    }
}

private struct RideMapDiscardConfirmationContent: View {
    let snapshot: MobileRideMapSnapshotDto
    let vehicleLabel: String
    let climbText: String?
    let palette: RideCockpitPaletteTokens
    let onKeepRide: () -> Void
    let onConfirmDiscard: () -> Void

    var body: some View {
        let cardShape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        let buttonShape = RoundedRectangle(cornerRadius: 16, style: .continuous)

        VStack(alignment: .leading, spacing: 20) {
            VStack(alignment: .leading, spacing: 4) {
                Text(localizedAppText("ride_map.discard_confirm_title"))
                    .font(.largeTitle.weight(.bold))
                Text(vehicleLabel)
                    .font(.subheadline)
                    .foregroundStyle(palette.mutedInk)
            }

            RideMapReviewMetricsRow(
                snapshot: snapshot,
                climbText: climbText,
                palette: palette
            )

            Text(localizedAppText("ride_map.discard_confirm_message"))
                .font(.subheadline)
                .foregroundStyle(palette.ink)
                .padding(14)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(palette.card, in: cardShape)
                .overlay {
                    cardShape.strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
                }

            VStack(spacing: 12) {
                Button(action: onKeepRide) {
                    Text(localizedAppText("ride_map.keep_ride"))
                        .font(.headline.weight(.bold))
                        .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                        .frame(maxWidth: .infinity, minHeight: RideMapControlsView.minimumActionHeight)
                        .padding(.horizontal, 16)
                        .background(RideMapHorizonColors.warmApricotFill, in: buttonShape)
                        .contentShape(buttonShape)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("ride-map.discard.keep")

                Button(role: .destructive, action: onConfirmDiscard) {
                    Text(localizedAppText("ride_map.discard_confirm_action"))
                        .font(.headline.weight(.bold))
                        .foregroundStyle(palette.alert)
                        .frame(maxWidth: .infinity, minHeight: RideMapControlsView.minimumActionHeight)
                        .padding(.horizontal, 16)
                        .background(palette.elevatedCard, in: buttonShape)
                        .overlay {
                            buttonShape.strokeBorder(palette.warningBorder, lineWidth: max(1.5, palette.borderWidth))
                        }
                        .contentShape(buttonShape)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("ride-map.discard.confirm")
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ride-map.discard-confirmation")
    }
}

private struct RideMapReviewMetricsRow: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let snapshot: MobileRideMapSnapshotDto
    let climbText: String?
    let palette: RideCockpitPaletteTokens

    var body: some View {
        Group {
            if dynamicTypeSize.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 12) {
                    metrics
                }
            } else {
                HStack(alignment: .top, spacing: 14) {
                    metrics
                }
            }
        }
        .accessibilityIdentifier("ride-map.review-metrics")
    }

    @ViewBuilder
    private var metrics: some View {
        metric(
            label: localizedAppText("ride_map.metric_distance"),
            value: RideMapMetricFormatting.distanceText(for: snapshot.summary),
            valueColor: RideMapHorizonColors.warmApricotFill
        )
        metric(
            label: localizedAppText("ride_map.metric_elapsed_time"),
            value: RideMapMetricFormatting.elapsedTimeText(for: snapshot.summary),
            spokenValue: RideMapMetricFormatting.elapsedTimeSpokenValue(for: snapshot.summary),
            valueColor: palette.ink
        )
        if let climbText {
            metric(
                label: localizedAppText("ride_map.metric_climb"),
                value: climbText,
                valueColor: palette.ink
            )
        }
    }

    private func metric(
        label: String,
        value: String,
        spokenValue: String? = nil,
        valueColor: Color
    ) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label)
                .font(.caption.weight(.medium))
                .foregroundStyle(palette.mutedInk)
            Text(value)
                .font(.title2.weight(.bold).monospacedDigit())
                .foregroundStyle(valueColor)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(spokenValue ?? value)
    }
}
