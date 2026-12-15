import CoreLocation
import CutoutMobile
import CutoutMobileFFI
import MapKit
import SwiftUI

struct RideMapCanvasView: View {
    private struct SegmentPath: Identifiable {
        let id: UInt64
        let segmentId: UInt64
        let startReason: MobileRideMapSegmentStartReason
        let singletonAccessibilityLabel: String?
        var coordinates: [CLLocationCoordinate2D]

        var isGap: Bool {
            startReason.isBackgroundGap
        }
    }

    private struct ContextSegmentPath: Identifiable {
        let id: String
        let startReason: MobileRideMapSegmentStartReason
        var coordinates: [CLLocationCoordinate2D]

        var isGap: Bool {
            startReason.isBackgroundGap
        }
    }

    struct PathKey: Equatable {
        struct SegmentMetadata: Equatable {
            let id: UInt64
            let startReason: MobileRideMapSegmentStartReason
            let visiblePointCount: UInt64
            let canonicalPointCount: UInt64?
        }

        struct ContextRouteMetadata: Equatable {
            let routeID: String
            let pointCount: Int
            let firstSequence: UInt64?
            let lastSequence: UInt64?
        }

        let routeID: String
        let projectionVersion: UInt64
        let firstSequence: UInt64?
        let lastSequence: UInt64?
        let pointCount: Int
        let segmentMetadata: [SegmentMetadata]
        let contextRouteMetadata: [ContextRouteMetadata]
        let cameraFitID: String?
    }

    let points: [MobileRideMapRouteDisplayPoint]
    let routeID: String
    let projectionVersion: UInt64
    let showsStartMarker: Bool
    let showsEndMarker: Bool
    let showsCurrentMarker: Bool
    let endpointMetadata: MobileRideMapRouteEndpointMetadata
    let cameraRegion: MobileRideMapCameraRegion?
    let segments: [MobileRideMapSegmentDisplayMetadata]
    /// Rust-bounded surrounding routes. These are rendered as subdued context and never fit the
    /// camera or participate in the selected route's endpoint annotations.
    let contextRoutes: [MobileRideMapHistoryContextRoute]
    let fitsRouteOnChange: Bool
    var cameraFitID: String? = nil
    /// History omits pan so one-finger drags scroll its parent; pinch zoom remains enabled.
    var interactionModes: MapInteractionModes = [.pan, .zoom]
    @Binding var mapPosition: MapCameraPosition
    @Binding var isApplyingCamera: Bool
    let cameraDidChange: (MKCoordinateRegion) -> Void
    var cameraDistanceDidChange: (CLLocationDistance) -> Void = { _ in }
    var cameraDistance: CLLocationDistance? = nil
    var cameraSpanDidChange: (MKCoordinateSpan) -> Void = { _ in }
    var defaultCameraSpan: MKCoordinateSpan? = nil
    var defaultCameraCenter: CLLocationCoordinate2D? = nil
    var currentLocation: CLLocationCoordinate2D? = nil
    var scrubCursorCoordinate: CLLocationCoordinate2D? = nil
    var scrubCursorInGap: Bool = false
    var coloredRouteSegments: [RideDetailColoredSegment] = []
    var mapLayerStyle: RideMapLayerStyle = .standard
    var previouslyFittedCameraID: String? = nil
    var cameraFitDidApply: (String) -> Void = { _ in }
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @State private var segmentPaths = [SegmentPath]()
    @State private var contextSegmentPaths = [ContextSegmentPath]()
    @State private var renderedKey: PathKey?
    @State private var fittedRouteID: String?

    private var palette: RideCockpitPaletteTokens {
        environmentPalette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    static func markerOffsets(
        for coordinates: [CLLocationCoordinate2D],
        dynamicTypeSize: DynamicTypeSize = .large
    ) -> (start: CGSize, end: CGSize) {
        markerOffsets(
            first: coordinates.first,
            last: coordinates.last,
            coordinateCount: coordinates.count,
            dynamicTypeSize: dynamicTypeSize
        )
    }

    private static func markerOffsets(
        first: CLLocationCoordinate2D?,
        last: CLLocationCoordinate2D?,
        coordinateCount: Int,
        dynamicTypeSize: DynamicTypeSize
    ) -> (start: CGSize, end: CGSize) {
        let scale: CGFloat = dynamicTypeSize.isAccessibilitySize ? 1.5 : 1
        guard coordinateCount > 1, let first, let last else { return (.zero, .zero) }
        let distance = CLLocation(latitude: first.latitude, longitude: first.longitude)
            .distance(from: CLLocation(latitude: last.latitude, longitude: last.longitude))
        guard distance < 80 else { return (.zero, .zero) }
        return (
            CGSize(width: -56 * scale, height: -24 * scale),
            CGSize(width: 56 * scale, height: 0)
        )
    }

    static func canonicalEndpointPoint(
        in points: [MobileRideMapRouteDisplayPoint],
        sequence: UInt64?,
        isVisible: Bool
    ) -> MobileRideMapRouteDisplayPoint? {
        guard isVisible, let sequence else { return nil }
        return points.first { $0.sequence == sequence }
    }

    static func retainedSingletonSegmentIDs(
        in points: [MobileRideMapRouteDisplayPoint],
        segments: [MobileRideMapSegmentDisplayMetadata]
    ) -> Set<UInt64> {
        let displayedSegmentIDs = Set(points.map(\.segmentId))
        return Set(
            segments.lazy
                .filter { $0.isRetainedSingleton && displayedSegmentIDs.contains($0.segmentId) }
                .map(\.segmentId)
        )
    }

    static func pathKey(
        routeID: String,
        projectionVersion: UInt64,
        points: [MobileRideMapRouteDisplayPoint],
        segments: [MobileRideMapSegmentDisplayMetadata] = [],
        contextRoutes: [MobileRideMapHistoryContextRoute] = [],
        cameraFitID: String? = nil
    ) -> PathKey {
        return PathKey(
            routeID: routeID,
            projectionVersion: projectionVersion,
            firstSequence: points.first?.sequence,
            lastSequence: points.last?.sequence,
            pointCount: points.count,
            segmentMetadata: segments.map {
                PathKey.SegmentMetadata(
                    id: $0.segmentId,
                    startReason: $0.startReason,
                    visiblePointCount: $0.visiblePointCount,
                    canonicalPointCount: $0.canonicalPointCount
                )
            },
            contextRouteMetadata: contextRoutes.map {
                PathKey.ContextRouteMetadata(
                    routeID: $0.rideID,
                    pointCount: $0.projection.points.count,
                    firstSequence: $0.projection.points.first?.sequence,
                    lastSequence: $0.projection.points.last?.sequence
                )
            },
            cameraFitID: cameraFitID
        )
    }

    static func cameraFitID(routeID: String, fitVersion: UInt64) -> String {
        "\(routeID):fit-\(fitVersion)"
    }

    static func cameraFitID(routeID: String) -> String { routeID }

    static func mapRegion(
        for cameraRegion: MobileRideMapCameraRegion,
        centeredOn latest: MobileRideMapRouteDisplayPoint? = nil
    ) -> MKCoordinateRegion? {
        let center =
            latest.map {
                CLLocationCoordinate2D(latitude: $0.latitudeDegrees, longitude: $0.longitudeDegrees)
            }
            ?? CLLocationCoordinate2D(
                latitude: cameraRegion.centerLatitudeDegrees,
                longitude: cameraRegion.centerLongitudeDegrees
            )
        guard CLLocationCoordinate2DIsValid(center),
            cameraRegion.latitudeSpanDegrees.isFinite,
            cameraRegion.longitudeSpanDegrees.isFinite,
            cameraRegion.latitudeSpanDegrees > 0,
            cameraRegion.longitudeSpanDegrees > 0
        else {
            return nil
        }
        return MKCoordinateRegion(
            center: center,
            span: MKCoordinateSpan(
                latitudeDelta: min(cameraRegion.latitudeSpanDegrees, 180),
                longitudeDelta: min(cameraRegion.longitudeSpanDegrees, 360)
            )
        )
    }

    static func cameraPosition(
        for cameraRegion: MobileRideMapCameraRegion?,
        distance: CLLocationDistance?
    ) -> MapCameraPosition? {
        guard let cameraRegion, let region = mapRegion(for: cameraRegion) else { return nil }
        guard let distance, distance.isFinite, distance > 0 else { return .region(region) }
        return .camera(
            MapCamera(centerCoordinate: region.center, distance: distance, heading: 0, pitch: 0)
        )
    }

    /// Converts MapKit's camera region into the validated Rust viewport contract.
    /// Longitude bounds retain antimeridian crossings (minimum greater than maximum).
    static func geoBounds(for region: MKCoordinateRegion) -> MobileGeoBoundsDto? {
        let center = region.center
        let span = region.span
        guard center.latitude.isFinite, center.longitude.isFinite,
            span.latitudeDelta.isFinite, span.longitudeDelta.isFinite,
            span.latitudeDelta > 0, span.longitudeDelta > 0
        else {
            return nil
        }

        let halfLatitude = span.latitudeDelta / 2
        let halfLongitude = span.longitudeDelta / 2
        guard halfLatitude.isFinite, halfLongitude.isFinite else { return nil }

        let minimumLatitude = max(-90, center.latitude - halfLatitude)
        let maximumLatitude = min(90, center.latitude + halfLatitude)
        guard minimumLatitude <= maximumLatitude else { return nil }

        if span.longitudeDelta >= 360 {
            return MobileGeoBoundsDto(
                minimumLatitudeDegrees: minimumLatitude,
                maximumLatitudeDegrees: maximumLatitude,
                minimumLongitudeDegrees: -180,
                maximumLongitudeDegrees: 180
            )
        }

        return MobileGeoBoundsDto(
            minimumLatitudeDegrees: minimumLatitude,
            maximumLatitudeDegrees: maximumLatitude,
            minimumLongitudeDegrees: normalizedLongitude(center.longitude - halfLongitude),
            maximumLongitudeDegrees: normalizedLongitude(center.longitude + halfLongitude)
        )
    }

    private static func normalizedLongitude(_ longitude: CLLocationDegrees) -> CLLocationDegrees {
        let wrapped = longitude.truncatingRemainder(dividingBy: 360)
        if wrapped > 180 { return wrapped - 360 }
        if wrapped < -180 { return wrapped + 360 }
        return wrapped
    }

    private var fallbackGapPaths: [SegmentPath] {
        coloredRouteSegments.contains(where: \.isBackgroundGap) ? [] : segmentPaths.filter(\.isGap)
    }

    var body: some View {
        let startPoint = Self.canonicalEndpointPoint(
            in: points,
            sequence: endpointMetadata.canonicalStartSequence,
            isVisible: endpointMetadata.canonicalStartVisible
        )
        let endPoint = Self.canonicalEndpointPoint(
            in: points,
            sequence: endpointMetadata.canonicalEndSequence,
            isVisible: endpointMetadata.canonicalEndVisible
        )
        let visibleMarkerCoordinates = [
            (showsStartMarker ? startPoint : nil),
            ((showsEndMarker || showsCurrentMarker) ? endPoint : nil),
        ]
        .compactMap { $0 }
        .map(coordinate(for:))
        let endpointOffsets = Self.markerOffsets(
            for: visibleMarkerCoordinates,
            dynamicTypeSize: dynamicTypeSize
        )
        let retainedSingletonSegmentIDs = Self.retainedSingletonSegmentIDs(in: points, segments: segments)
        let retainedSingletonPaths = segmentPaths.filter {
            retainedSingletonSegmentIDs.contains($0.segmentId) && $0.coordinates.count == 1
        }

        GeometryReader { mapGeometry in
            let markerCaptionWidth = min(300, mapGeometry.size.width * 0.75)

            Map(position: $mapPosition, interactionModes: interactionModes) {
                if let currentLocation = validatedCurrentLocation {
                    Annotation("", coordinate: currentLocation) {
                        RideMapRouteMarker(
                            title: localizedAppText("ride_map.current_marker"),
                            color: RideHorizonTheme.mint,
                            captionOffset: .zero,
                            captionWidth: markerCaptionWidth
                        )
                        .accessibilityIdentifier("ride-map.phone-location-marker")
                    }
                }
                ForEach(contextSegmentPaths) { segment in
                    MapPolyline(coordinates: segment.coordinates)
                        .stroke(
                            RideHorizonTheme.mutedInk.opacity(0.72),
                            style: StrokeStyle(
                                lineWidth: 3,
                                lineCap: .round,
                                dash: segment.isGap ? [7, 6] : []
                            )
                        )
                }
                if coloredRouteSegments.isEmpty {
                    ForEach(segmentPaths) { segment in
                        MapPolyline(coordinates: segment.coordinates)
                            .stroke(
                                RideHorizonTheme.amber,
                                style: StrokeStyle(
                                    lineWidth: 4,
                                    lineCap: .round,
                                    dash: segment.isGap ? [8, 6] : []
                                )
                            )
                    }
                } else {
                    ForEach(fallbackGapPaths) { segment in
                        MapPolyline(coordinates: segment.coordinates)
                            .stroke(
                                palette.mutedInk.opacity(0.6),
                                style: StrokeStyle(
                                    lineWidth: 3,
                                    lineCap: .round,
                                    dash: [8, 6]
                                )
                            )
                    }
                    ForEach(coloredRouteSegments) { segment in
                        MapPolyline(coordinates: segment.coordinates)
                            .stroke(
                                segment.isBackgroundGap
                                    ? palette.mutedInk.opacity(0.6)
                                    : RideSpeedIntensityStyle.color(for: segment.tier, palette: palette),
                                style: StrokeStyle(
                                    lineWidth: segment.isBackgroundGap ? 3 : 4.5,
                                    lineCap: .round,
                                    lineJoin: .round,
                                    dash: segment.isBackgroundGap ? [8, 6] : []
                                )
                            )
                    }
                }
                ForEach(retainedSingletonPaths) { segment in
                    Annotation(
                        segment.singletonAccessibilityLabel
                            ?? segment.startReason.retainedSingletonAccessibilityLabel,
                        coordinate: segment.coordinates[0]
                    ) {
                        RideMapRetainedSingletonSegmentMarker(
                            startReason: segment.startReason,
                            accessibilityLabel: segment.singletonAccessibilityLabel
                                ?? segment.startReason.retainedSingletonAccessibilityLabel
                        )
                    }
                }
                if showsStartMarker, let startPoint {
                    Annotation(
                        "",
                        coordinate: coordinate(for: startPoint)
                    ) {
                        RideMapRouteMarker(
                            title: localizedAppText("ride_map.start_marker"),
                            color: RideHorizonTheme.amber,
                            captionOffset: endpointOffsets.start,
                            captionWidth: markerCaptionWidth
                        )
                    }
                }
                if showsEndMarker, let endPoint {
                    Annotation(
                        "",
                        coordinate: coordinate(for: endPoint)
                    ) {
                        RideMapRouteMarker(
                            title: localizedAppText("ride_map.end_marker"),
                            color: RideHorizonTheme.coral,
                            captionOffset: endpointOffsets.end,
                            captionWidth: markerCaptionWidth
                        )
                    }
                }
                if showsCurrentMarker, !showsEndMarker, let endPoint {
                    Annotation(
                        "",
                        coordinate: coordinate(for: endPoint)
                    ) {
                        RideMapRouteMarker(
                            title: localizedAppText("ride_map.current_marker"),
                            color: RideHorizonTheme.mint,
                            captionOffset: endpointOffsets.end,
                            captionWidth: markerCaptionWidth
                        )
                        .accessibilityIdentifier("ride-map.latest-point-marker")
                    }
                }
                if let scrubCoordinate = Self.validatedCoordinate(scrubCursorCoordinate) {
                    Annotation("", coordinate: scrubCoordinate) {
                        RideMapScrubCursorPin(inGap: scrubCursorInGap)
                            .accessibilityIdentifier("ride-map.scrub-cursor-marker")
                    }
                }
            }
            .mapStyle(mapLayerStyle.mapStyle)
            .onMapCameraChange(frequency: .onEnd) { context in
                if isApplyingCamera {
                    // Consume the callback generated by our own region update. Waiting for
                    // MapKit's callback, instead of dispatching a delayed reset, keeps a
                    // programmatic recenter from being mistaken for a user pan.
                    isApplyingCamera = false
                } else if mapPosition.positionedByUser {
                    cameraDidChange(context.region)
                    cameraDistanceDidChange(context.camera.distance)
                    cameraSpanDidChange(context.region.span)
                }
            }
            .task(id: pathKey) {
                let key = pathKey
                let priorRouteID = renderedKey?.routeID
                updatePaths(for: key)
                rebuildContextPaths()
                if priorRouteID != key.routeID, points.isEmpty {
                    // Do not leave an unrelated route's camera behind while an empty route is
                    // selected. Live mode may have a canonical phone location before its first
                    // recorded route point, so retain that valid local camera when available.
                    if let region = Self.emptyRouteDefaultRegion(
                        center: defaultCameraCenter,
                        span: defaultCameraSpan
                    ) {
                        mapPosition = .region(region)
                    } else {
                        mapPosition = .automatic
                    }
                    isApplyingCamera = true
                }
                let cameraFitID = key.cameraFitID ?? key.routeID
                if fitsRouteOnChange, fittedRouteID != cameraFitID,
                    previouslyFittedCameraID != cameraFitID, points.isEmpty == false,
                    fitMap(to: cameraRegion)
                {
                    fittedRouteID = cameraFitID
                    cameraFitDidApply(cameraFitID)
                }
            }
            .accessibilityLabel(localizedAppText("ride_map.map_alternative"))
            .accessibilityIdentifier("ride-map.map")
        }
    }

    private var pathKey: PathKey {
        Self.pathKey(
            routeID: routeID,
            projectionVersion: projectionVersion,
            points: points,
            segments: segments,
            contextRoutes: contextRoutes,
            cameraFitID: cameraFitID
        )
    }

    private var validatedCurrentLocation: CLLocationCoordinate2D? {
        Self.validatedCoordinate(currentLocation)
    }

    static func validatedCoordinate(_ coordinate: CLLocationCoordinate2D?) -> CLLocationCoordinate2D? {
        guard let coordinate, CLLocationCoordinate2DIsValid(coordinate),
            coordinate.latitude.isFinite, coordinate.longitude.isFinite
        else { return nil }
        return coordinate
    }

    private var startReasonsBySegmentID: [UInt64: MobileRideMapSegmentStartReason] {
        Dictionary(segments.map { ($0.segmentId, $0.startReason) }, uniquingKeysWith: { first, _ in first })
    }

    private var segmentMetadataByID: [UInt64: MobileRideMapSegmentDisplayMetadata] {
        Dictionary(segments.map { ($0.segmentId, $0) }, uniquingKeysWith: { first, _ in first })
    }

    private func updatePaths(for key: PathKey) {
        guard let currentKey = renderedKey,
            currentKey.routeID == key.routeID,
            currentKey.projectionVersion == key.projectionVersion
        else {
            rebuildPaths(for: key)
            return
        }

        guard currentKey.segmentMetadata == key.segmentMetadata else {
            rebuildPaths(for: key)
            return
        }

        guard let firstSequence = key.firstSequence,
            let lastSequence = key.lastSequence,
            let renderedFirst = currentKey.firstSequence,
            let renderedLast = currentKey.lastSequence
        else {
            rebuildPaths(for: key)
            return
        }

        if key.pointCount == currentKey.pointCount + 1,
            firstSequence == renderedFirst,
            lastSequence == renderedLast + 1,
            let point = points.last
        {
            append(point)
            renderedKey = key
            return
        }

        if key.pointCount == currentKey.pointCount,
            firstSequence == renderedFirst + 1,
            lastSequence == renderedLast + 1,
            let point = points.last
        {
            dropFirstPoint()
            append(point)
            renderedKey = key
            return
        }

        rebuildPaths(for: key)
    }

    private func rebuildPaths(for key: PathKey) {
        var rebuilt = [SegmentPath]()
        for point in points {
            let coordinate = coordinate(for: point)
            if point.connectedToPrevious, rebuilt.last?.segmentId == point.segmentId {
                rebuilt[rebuilt.index(before: rebuilt.endIndex)].coordinates.append(coordinate)
            } else {
                rebuilt.append(
                    SegmentPath(
                        id: point.sequence, segmentId: point.segmentId,
                        startReason: startReasonsBySegmentID[point.segmentId] ?? .unknown,
                        singletonAccessibilityLabel: segmentMetadataByID[point.segmentId]?
                            .singletonAccessibilityLabel,
                        coordinates: [coordinate]
                    )
                )
            }
        }
        segmentPaths = rebuilt
        renderedKey = key
    }

    private func rebuildContextPaths() {
        if contextRoutes.isEmpty {
            if contextSegmentPaths.isEmpty {
                return
            }
            contextSegmentPaths = []
            return
        }

        var rebuilt = [ContextSegmentPath]()
        for route in contextRoutes {
            let reasonsBySegmentID = Dictionary(
                route.projection.segments.map { ($0.segmentId, $0.startReason) },
                uniquingKeysWith: { first, _ in first }
            )
            var previousSegment: UInt64?
            for point in route.projection.points {
                defer { previousSegment = point.segmentId }
                if point.connectedToPrevious, previousSegment == point.segmentId {
                    rebuilt[rebuilt.index(before: rebuilt.endIndex)].coordinates.append(coordinate(for: point))
                } else {
                    rebuilt.append(
                        ContextSegmentPath(
                            id: "\(route.rideID):\(point.sequence)",
                            startReason: reasonsBySegmentID[point.segmentId] ?? .unknown,
                            coordinates: [coordinate(for: point)]
                        )
                    )
                }
            }
        }
        contextSegmentPaths = rebuilt
    }

    private func append(_ point: MobileRideMapRouteDisplayPoint) {
        let coordinate = coordinate(for: point)
        if point.connectedToPrevious, segmentPaths.last?.segmentId == point.segmentId {
            segmentPaths[segmentPaths.index(before: segmentPaths.endIndex)].coordinates.append(coordinate)
        } else {
            segmentPaths.append(
                SegmentPath(
                    id: point.sequence, segmentId: point.segmentId,
                    startReason: startReasonsBySegmentID[point.segmentId] ?? .unknown,
                    singletonAccessibilityLabel: segmentMetadataByID[point.segmentId]?
                        .singletonAccessibilityLabel,
                    coordinates: [coordinate]
                )
            )
        }
    }

    private func dropFirstPoint() {
        guard let firstPath = segmentPaths.first else { return }
        if firstPath.coordinates.count == 1 {
            segmentPaths.removeFirst()
        } else {
            segmentPaths[segmentPaths.startIndex].coordinates.removeFirst()
        }
    }

    private func coordinate(for point: MobileRideMapRouteDisplayPoint) -> CLLocationCoordinate2D {
        CLLocationCoordinate2D(latitude: point.latitudeDegrees, longitude: point.longitudeDegrees)
    }

    @discardableResult
    private func fitMap(to cameraRegion: MobileRideMapCameraRegion?) -> Bool {
        guard let cameraRegion else { return false }
        let position: MapCameraPosition
        if let defaultCameraSpan,
            let routeRegion = Self.mapRegion(for: cameraRegion)
        {
            guard
                let region = RideMapPresentationState.localRegion(
                    center: defaultCameraCenter ?? routeRegion.center,
                    longitudeDelta: defaultCameraSpan.longitudeDelta
                )
            else { return false }
            position = .region(region)
        } else {
            guard let fitted = Self.cameraPosition(for: cameraRegion, distance: cameraDistance) else {
                return false
            }
            position = fitted
        }
        isApplyingCamera = true
        mapPosition = position
        return true
    }

    static func localRegion(
        center: CLLocationCoordinate2D,
        span: MKCoordinateSpan
    ) -> MKCoordinateRegion? {
        RideMapPresentationState.localRegion(center: center, longitudeDelta: span.longitudeDelta)
    }

    static func emptyRouteDefaultRegion(
        center: CLLocationCoordinate2D?,
        span: MKCoordinateSpan?
    ) -> MKCoordinateRegion? {
        guard let center = validatedCoordinate(center), let span else { return nil }
        return localRegion(center: center, span: span)
    }
}

private struct RideMapRetainedSingletonSegmentMarker: View {
    let startReason: MobileRideMapSegmentStartReason
    let accessibilityLabel: String

    var body: some View {
        Circle()
            .fill(startReason.isBackgroundGap ? RideHorizonTheme.amber : RideHorizonTheme.peach)
            .frame(width: 14, height: 14)
            .overlay {
                Circle()
                    .stroke(.black, lineWidth: 2)
            }
            .accessibilityElement()
            .accessibilityLabel(accessibilityLabel)
    }
}

struct RideMapRouteMarker: View {
    let title: String
    let color: Color
    var captionOffset: CGSize = .zero
    var captionWidth: CGFloat = 300

    var body: some View {
        ZStack {
            Circle()
                .fill(.black.opacity(0.85))
                .frame(width: 26, height: 26)
            Circle()
                .stroke(color, lineWidth: 3)
                .frame(width: 20, height: 20)
            Circle()
                .fill(color)
                .frame(width: 8, height: 8)
        }
        .frame(width: 26, height: 26)
        .overlay(alignment: .bottom) {
            if title.isEmpty == false {
                Text(title)
                    .font(.caption)
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.primary)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(RideHorizonTheme.infoCardFill, in: .rect(cornerRadius: 5))
                    .frame(width: captionWidth)
                    .fixedSize(horizontal: false, vertical: true)
                    // The caption sits 3 points above the fixed 26-point dot.
                    .offset(
                        x: captionOffset.width,
                        y: captionOffset.height - CGFloat(26 + 3)
                    )
                    .accessibilityHidden(true)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title.isEmpty ? localizedAppText("ride_map.current_marker") : title)
    }
}

private struct RideMapScrubCursorPin: View {
    let inGap: Bool

    var body: some View {
        ZStack {
            Circle()
                .fill(.black.opacity(0.9))
                .frame(width: 24, height: 24)
            Circle()
                .stroke(
                    inGap ? RideHorizonTheme.amber : RideHorizonTheme.peach,
                    style: StrokeStyle(lineWidth: 3, dash: inGap ? [4, 3] : [])
                )
                .frame(width: 20, height: 20)
            Circle()
                .fill(inGap ? RideHorizonTheme.amber : .white)
                .frame(width: 9, height: 9)
        }
        .shadow(color: .black.opacity(0.45), radius: 3, y: 1)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(localizedAppText("ride_analytics.timeline.scrubber"))
    }
}
