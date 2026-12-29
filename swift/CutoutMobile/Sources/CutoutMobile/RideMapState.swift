import CutoutMobileFFI
import Foundation
import OSLog

public enum MobileRideMapAvailability: Equatable, Hashable, Sendable {
    case checking
    case ready
    case permissionRequired
    case denied
    case restricted
    case servicesDisabled
    case locationUnavailable
    case storageUnavailable
}

extension MobileMusicHistoryDto {
    public var historyState: MobileMusicHistoryStateDto? {
        switch status {
        case .missing: .missing
        case .disabled: .disabled
        case .redacted: .redacted
        case .available: .humanReadable
        case .deleted: .deleted
        case .unavailable: nil
        }
    }
}

/// Errors surfaced by the map presentation adapter.
public enum MobileRideMapError: Error, Equatable, Hashable, Sendable {
    case alreadyRecording
    case noActiveRide
    case invalidTransition
    case invalidLocation
    case locationBatchTooLarge
    case invalidVehicleIdentity
    case staleConnection
    case staleCommand
    case admissionPending
    case invalidRouteProjection
    case invalidMusicInput(String)
    case rideNotFound
    case cancelled
    case storageError(String)
}

public enum MobileRideMapAdmissionState {
    case pending
    case completed(MobileRideMapSnapshotDto?)
}

public enum MobileRideMapLifecycleState {
    case pending
    case completed(MobileRideMapSnapshotDto)
}

public enum MobileRideMapMusicState {
    case pending
    case completed(MobileMusicTimelineRecordResultDto)
}

/// Rust-owned ride identity captured when an asynchronous map operation starts.
public struct MobileRideMapErrorContext: Equatable, Hashable, Sendable {
    public let rideID: String?
    public let generation: UInt64?

    public init(recordingToken: MobileRideMapRecordingTokenDto?) {
        rideID = recordingToken?.rideId
        generation = recordingToken?.generation
    }

    public init(snapshot: MobileRideMapSnapshotDto?) {
        rideID = snapshot?.recordingToken?.rideId ?? snapshot?.rideID
        generation = snapshot?.recordingToken?.generation
    }
}

/// An asynchronous map error paired with the Rust identity that produced it.
public struct MobileRideMapErrorEvent: Equatable, Hashable, Sendable {
    public let context: MobileRideMapErrorContext
    public let error: MobileRideMapError

    public init(context: MobileRideMapErrorContext, error: MobileRideMapError) {
        self.context = context
        self.error = error
    }
}

/// Swift-owned handle for cancelling one Rust durable route projection.
public final class MobileRideMapProjectionCancellation: @unchecked Sendable {
    fileprivate let ffi: MobileRouteProjectionCancellation
    private let lock = NSLock()
    private var cancelled = false
    private var historySelection: MobileRideHistorySelection?

    public init() {
        ffi = MobileRouteProjectionCancellation()
    }

    public var isCancelled: Bool {
        lock.lock()
        defer { lock.unlock() }
        return cancelled
    }

    public func cancel() {
        ffi.cancel()
        let selection: MobileRideHistorySelection?
        lock.lock()
        cancelled = true
        selection = historySelection
        lock.unlock()
        if let selection {
            _ = selection.clearSelection()
        }
    }

    fileprivate func attach(_ selection: MobileRideHistorySelection) -> Bool {
        lock.lock()
        if cancelled {
            lock.unlock()
            return false
        }
        historySelection = selection
        lock.unlock()
        return true
    }

    fileprivate func detach(_ selection: MobileRideHistorySelection) {
        lock.lock()
        if historySelection === selection {
            historySelection = nil
        }
        lock.unlock()
    }
}

/// Swift-owned handle for cancelling one live in-memory route projection.
public final class MobileLiveRideMapProjectionCancellation: @unchecked Sendable {
    fileprivate let ffi: MobileLiveRouteProjectionCancellation

    public init() {
        ffi = MobileLiveRouteProjectionCancellation()
    }

    public func cancel() {
        ffi.cancel()
    }
}

public enum MobileRideMapStateDto: Equatable, Hashable, Sendable {
    case draft
    case active
    case paused
    case stopped
    case interrupted
    case discarded
    case saved
    case imported

    /// Whether the ride still accepts live metadata updates.
    public var isOpen: Bool {
        self == .active || self == .paused
    }
}

public enum MobileRideMapTelemetryStateDto: Equatable, Hashable, Sendable {
    case gpsOnly
    case associatedNoTelemetry
    case associatedFresh
    case associatedStale
    case unknown
}

public enum MobileRideMapActionDto: Equatable, Hashable, Sendable {
    case start
    case pause
    case resume
    case stop
    case discard
    case save
}

public enum MobileRideMapTelemetryObservation: Equatable, Hashable, Sendable {
    case observed
    case alreadyObserved
    case notAssociated
    case timestampOutOfOrder
    case rideNotOpen
    case unknown
}

/// Rust's moving-time value and coverage. The native shell only formats these values.
public enum MobileRideMapMovingTimeDto: Equatable, Hashable, Sendable {
    case unavailable
    case complete(movingMilliseconds: UInt64, observedMilliseconds: UInt64)
    case partial(movingMilliseconds: UInt64, observedMilliseconds: UInt64, unknownMilliseconds: UInt64)

    fileprivate init(_ value: MobileRideMovingTimeDto) {
        switch value {
        case .unavailable:
            self = .unavailable
        case .complete(let movingMilliseconds, let observedMilliseconds):
            self = .complete(movingMilliseconds: movingMilliseconds, observedMilliseconds: observedMilliseconds)
        case .partial(let movingMilliseconds, let observedMilliseconds, let unknownMilliseconds):
            self = .partial(
                movingMilliseconds: movingMilliseconds,
                observedMilliseconds: observedMilliseconds,
                unknownMilliseconds: unknownMilliseconds
            )
        }
    }
}

/// Rust's elapsed-time value and coverage, rendered directly by the native shell.
public typealias MobileRideMapElapsedTimeDto = MobileRideElapsedTimeDto

public struct MobileRideMapSummaryDto: Equatable, Hashable, Sendable {
    public let pointCount: UInt64
    public let distanceMeters: Double
    /// Rust recording duration; excludes pauses and interruptions and is not moving or elapsed time.
    public let durationMilliseconds: UInt64
    public let averageSpeedMillimetresPerSecond: UInt64?
    public let movingTime: MobileRideMapMovingTimeDto
    public let elapsedTime: MobileRideMapElapsedTimeDto

    public init(
        pointCount: UInt64,
        distanceMeters: Double,
        durationMilliseconds: UInt64,
        averageSpeedMillimetresPerSecond: UInt64? = nil,
        movingTime: MobileRideMapMovingTimeDto = .unavailable,
        elapsedTime: MobileRideMapElapsedTimeDto = .unavailable
    ) {
        self.pointCount = pointCount
        self.distanceMeters = distanceMeters
        self.durationMilliseconds = durationMilliseconds
        self.averageSpeedMillimetresPerSecond = averageSpeedMillimetresPerSecond
        self.movingTime = movingTime
        self.elapsedTime = elapsedTime
    }
}

public struct MobileRideMapPointDto: Equatable, Hashable, Sendable {
    public let sequence: UInt64
    public let segmentId: UInt64
    public let startReason: MobileRideMapSegmentStartReason
    public let latitudeDegrees: Double
    public let longitudeDegrees: Double
    public let wallClockUnixMs: UInt64
    public let monotonicMs: UInt64
    public let horizontalAccuracyMeters: Double?
    public let telemetryState: MobileRideMapTelemetryStateDto

    public init(
        sequence: UInt64,
        segmentId: UInt64,
        startReason: MobileRideMapSegmentStartReason,
        latitudeDegrees: Double,
        longitudeDegrees: Double,
        wallClockUnixMs: UInt64,
        monotonicMs: UInt64,
        horizontalAccuracyMeters: Double?,
        telemetryState: MobileRideMapTelemetryStateDto
    ) {
        self.sequence = sequence
        self.segmentId = segmentId
        self.startReason = startReason
        self.latitudeDegrees = latitudeDegrees
        self.longitudeDegrees = longitudeDegrees
        self.wallClockUnixMs = wallClockUnixMs
        self.monotonicMs = monotonicMs
        self.horizontalAccuracyMeters = horizontalAccuracyMeters
        self.telemetryState = telemetryState
    }
}

public struct MobileRideMapPointBatchDto: Equatable, Hashable, Sendable {
    public let points: [MobileRideMapPointDto]
    public let nextCursor: UInt64?
    public let hasMore: Bool

    public init(points: [MobileRideMapPointDto], nextCursor: UInt64?, hasMore: Bool) {
        self.points = points
        self.nextCursor = nextCursor
        self.hasMore = hasMore
    }
}

public enum MobileRideMapRoutePrivacyPolicy: Equatable, Hashable, Sendable {
    case precise
    case grid(e7: UInt32)
}

public enum MobileRideMapRoutePrivacyClass: Equatable, Hashable, Sendable {
    case precise
    case gridRedacted
}

/// Rust's reason for starting a route segment.
///
/// Segment identity alone is not enough to decide whether a route should be drawn as a gap:
/// resuming a paused ride and crossing an import boundary are different from a background
/// location gap. The map presentation uses `isBackgroundGap` rather than inferring semantics from
/// adjacent segment IDs.
public enum MobileRideMapSegmentStartReason: Equatable, Hashable, Sendable {
    case initial
    case resume
    case backgroundGap
    case importBoundary
    case stationary
    case unknown

    public var isBackgroundGap: Bool {
        self == .backgroundGap
    }

    public var accessibilityLabel: String {
        switch self {
        case .initial:
            return pevLocalizedText("ride_map.segment.initial")
        case .resume:
            return pevLocalizedText("ride_map.segment.resume")
        case .backgroundGap:
            return pevLocalizedText("ride_map.segment.background_gap")
        case .importBoundary:
            return pevLocalizedText("ride_map.segment.import_boundary")
        case .stationary:
            return pevLocalizedText("ride_map.segment.stationary")
        case .unknown:
            return pevLocalizedText("ride_map.segment.unknown")
        }
    }

    /// Accessibility text for a singleton retained by the bounded display projection.
    ///
    /// The wording intentionally describes the displayed point rather than claiming that the
    /// canonical source segment contains one point or that this point is a route endpoint.
    public var retainedSingletonAccessibilityLabel: String {
        switch self {
        case .initial:
            return pevLocalizedText("ride_map.segment.singleton_initial")
        case .resume:
            return pevLocalizedText("ride_map.segment.singleton_resume")
        case .backgroundGap:
            return pevLocalizedText("ride_map.segment.singleton_background_gap")
        case .importBoundary:
            return pevLocalizedText("ride_map.segment.singleton_import_boundary")
        case .stationary:
            return pevLocalizedText("ride_map.segment.singleton_stationary")
        case .unknown:
            return pevLocalizedText("ride_map.segment.singleton_unknown")
        }
    }
}

public struct MobileRideMapRouteDisplayPoint: Equatable, Hashable, Sendable {
    public let sequence: UInt64
    public let segmentId: UInt64
    public let latitudeDegrees: Double
    public let longitudeDegrees: Double
    public let privacyClass: MobileRideMapRoutePrivacyClass
    public let speedIntensity: MobileRideSpeedIntensityTierDto
    public let connectedToPrevious: Bool

    init(
        sequence: UInt64,
        segmentId: UInt64,
        latitudeDegrees: Double,
        longitudeDegrees: Double,
        privacyClass: MobileRideMapRoutePrivacyClass,
        speedIntensity: MobileRideSpeedIntensityTierDto = .unknown,
        connectedToPrevious: Bool = false
    ) {
        self.sequence = sequence
        self.segmentId = segmentId
        self.latitudeDegrees = latitudeDegrees
        self.longitudeDegrees = longitudeDegrees
        self.privacyClass = privacyClass
        self.speedIntensity = speedIntensity
        self.connectedToPrevious = connectedToPrevious
    }
}

/// Bounded metadata for one segment represented by a route projection.
public struct MobileRideMapSegmentDisplayMetadata: Equatable, Hashable, Sendable, Identifiable {
    public let segmentId: UInt64
    public let startReason: MobileRideMapSegmentStartReason
    /// Number of points retained for this segment in the bounded display projection.
    /// This is not the cardinality of the canonical source segment.
    public let visiblePointCount: UInt64
    /// Number of points in the canonical source segment, when the projection has durable data.
    /// Live-tail projections may leave this unknown after older points are evicted.
    public let canonicalPointCount: UInt64?
    public let firstVisibleSequence: UInt64?
    public let lastVisibleSequence: UInt64?

    public var id: UInt64 { segmentId }

    public var isBackgroundGap: Bool {
        startReason.isBackgroundGap
    }

    /// Whether exactly one point from this segment was retained for display.
    ///
    /// A retained singleton does not imply that the canonical source segment contains one point.
    public var isRetainedSingleton: Bool {
        visiblePointCount == 1
    }

    /// Whether the canonical source segment contains exactly one point.
    public var isCanonicalSingleton: Bool {
        canonicalPointCount == 1
    }

    /// Accessibility text that distinguishes a canonical singleton from a display-only LOD
    /// singleton. A missing canonical count is intentionally left as the generic retained-point
    /// wording used by live-tail projections.
    public var singletonAccessibilityLabel: String? {
        guard isRetainedSingleton else { return nil }
        guard let canonicalPointCount else {
            return startReason.retainedSingletonAccessibilityLabel
        }
        if canonicalPointCount == 1 {
            return pevLocalizedText(
                "ride_map.segment.canonical_singleton",
                startReason.accessibilityLabel
            )
        }
        return pevLocalizedText(
            "ride_map.segment.display_singleton",
            startReason.accessibilityLabel,
            canonicalPointCount.formatted()
        )
    }

    /// Counts displayed segments that represent a background location gap.
    ///
    /// This is a visible-segment helper for secondary presentation diagnostics. Canonical route
    /// truth must use `MobileRideMapRouteProjection.backgroundGapCount`, which covers omitted
    /// segments too.
    public static func visibleBackgroundGapCount(
        for segments: [MobileRideMapSegmentDisplayMetadata]
    ) -> UInt64 {
        UInt64(segments.lazy.filter(\.isBackgroundGap).count)
    }

    public init(
        segmentId: UInt64,
        startReason: MobileRideMapSegmentStartReason,
        visiblePointCount: UInt64,
        canonicalPointCount: UInt64? = nil,
        firstVisibleSequence: UInt64?,
        lastVisibleSequence: UInt64?
    ) {
        self.segmentId = segmentId
        self.startReason = startReason
        self.visiblePointCount = visiblePointCount
        self.canonicalPointCount = canonicalPointCount
        self.firstVisibleSequence = firstVisibleSequence
        self.lastVisibleSequence = lastVisibleSequence
    }
}

public struct MobileRideMapCameraRegion: Equatable, Hashable, Sendable {
    public let centerLatitudeDegrees: Double
    public let centerLongitudeDegrees: Double
    public let latitudeSpanDegrees: Double
    public let longitudeSpanDegrees: Double

    public init(
        centerLatitudeDegrees: Double,
        centerLongitudeDegrees: Double,
        latitudeSpanDegrees: Double,
        longitudeSpanDegrees: Double
    ) {
        self.centerLatitudeDegrees = centerLatitudeDegrees
        self.centerLongitudeDegrees = centerLongitudeDegrees
        self.latitudeSpanDegrees = latitudeSpanDegrees
        self.longitudeSpanDegrees = longitudeSpanDegrees
    }
}

public struct MobileRideMapRouteProjection: Equatable, Hashable, Sendable {
    public let points: [MobileRideMapRouteDisplayPoint]
    public let segments: [MobileRideMapSegmentDisplayMetadata]
    public let sourceRevision: UInt64
    public let sourcePointCount: UInt64
    public let sourceSegmentCount: UInt64
    public let candidatePointCount: UInt64
    public let candidateSegmentCount: UInt64
    public let displayedSegmentCount: UInt64
    /// Number of canonical BackgroundGap segments in the complete route.
    public let backgroundGapCount: UInt64
    public let canonicalStartSequence: UInt64?
    public let canonicalEndSequence: UInt64?
    public let canonicalStartVisible: Bool
    public let canonicalEndVisible: Bool
    public let cameraRegion: MobileRideMapCameraRegion?
    public let canonicalCameraRegion: MobileRideMapCameraRegion?
    /// Rust-owned distinction between an empty ride and an empty viewport.
    public let presence: MobileRideMapRoutePresence
    /// Rust-owned gap-preserving speed-colored route segments for map rendering.
    public let speedColoredSegments: [MobileSpeedColoredRouteSegmentDto]

    public init(
        points: [MobileRideMapRouteDisplayPoint],
        segments: [MobileRideMapSegmentDisplayMetadata],
        sourceRevision: UInt64 = 0,
        sourcePointCount: UInt64,
        sourceSegmentCount: UInt64,
        candidatePointCount: UInt64,
        candidateSegmentCount: UInt64,
        displayedSegmentCount: UInt64,
        backgroundGapCount: UInt64,
        canonicalStartSequence: UInt64? = nil,
        canonicalEndSequence: UInt64? = nil,
        canonicalStartVisible: Bool = false,
        canonicalEndVisible: Bool = false,
        cameraRegion: MobileRideMapCameraRegion? = nil,
        canonicalCameraRegion: MobileRideMapCameraRegion? = nil,
        presence: MobileRideMapRoutePresence,
        speedColoredSegments: [MobileSpeedColoredRouteSegmentDto] = []
    ) {
        self.points = points
        self.segments = segments
        self.sourceRevision = sourceRevision
        self.sourcePointCount = sourcePointCount
        self.sourceSegmentCount = sourceSegmentCount
        self.candidatePointCount = candidatePointCount
        self.candidateSegmentCount = candidateSegmentCount
        self.displayedSegmentCount = displayedSegmentCount
        self.backgroundGapCount = backgroundGapCount
        self.canonicalStartSequence = canonicalStartSequence
        self.canonicalEndSequence = canonicalEndSequence
        self.canonicalStartVisible = canonicalStartVisible
        self.canonicalEndVisible = canonicalEndVisible
        self.cameraRegion = cameraRegion
        self.canonicalCameraRegion = canonicalCameraRegion
        self.presence = presence
        self.speedColoredSegments = speedColoredSegments
    }

    public var endpointMetadata: MobileRideMapRouteEndpointMetadata {
        MobileRideMapRouteEndpointMetadata(
            canonicalStartSequence: canonicalStartSequence,
            canonicalEndSequence: canonicalEndSequence,
            canonicalStartVisible: canonicalStartVisible,
            canonicalEndVisible: canonicalEndVisible,
            sourcePointCount: sourcePointCount,
            candidatePointCount: candidatePointCount
        )
    }

    /// Whether display LOD omitted candidate points after viewport filtering.
    public var pointsOmittedByBudget: Bool {
        UInt64(points.count) < candidatePointCount
    }

    /// Whether route segments were omitted by the bounded display projection.
    public var segmentsOmittedByBudget: Bool {
        displayedSegmentCount < candidateSegmentCount
    }

}

public enum MobileRideMapRoutePresence: Equatable, Hashable, Sendable {
    case emptyRide
    case emptyViewport
    case visible
}

/// Canonical endpoint identity and viewport visibility for a bounded route projection.
///
/// The Rust projection owns which points are the route endpoints. Swift only decides whether
/// to annotate a displayed point when its canonical sequence matches this metadata.
public struct MobileRideMapRouteEndpointMetadata: Equatable, Hashable, Sendable {
    public let sourcePointCount: UInt64
    public let candidatePointCount: UInt64
    public let canonicalStartSequence: UInt64?
    public let canonicalEndSequence: UInt64?
    public let canonicalStartVisible: Bool
    public let canonicalEndVisible: Bool

    public init(
        canonicalStartSequence: UInt64? = nil,
        canonicalEndSequence: UInt64? = nil,
        canonicalStartVisible: Bool = false,
        canonicalEndVisible: Bool = false,
        sourcePointCount: UInt64 = 0,
        candidatePointCount: UInt64 = 0
    ) {
        self.sourcePointCount = sourcePointCount
        self.candidatePointCount = candidatePointCount
        self.canonicalStartSequence = canonicalStartSequence
        self.canonicalEndSequence = canonicalEndSequence
        self.canonicalStartVisible = canonicalStartVisible && canonicalStartSequence != nil
        self.canonicalEndVisible = canonicalEndVisible && canonicalEndSequence != nil
    }

    public static let empty = Self()
}

public struct MobileRideMapSnapshotDto: Equatable, Hashable, Sendable {
    public let rideID: String
    public let revision: UInt64
    /// Token captured with an active recording for asynchronous location callbacks.
    public let recordingToken: MobileRideMapRecordingTokenDto?
    /// Rust-owned lifecycle identity used to target commands at this displayed ride.
    public let commandToken: MobileRideMapCommandTokenDto?
    /// Rust-selected native location effects and availability for this ride snapshot.
    public let locationAcquisition: MobileRideMapLocationAcquisitionDto?
    public let state: MobileRideMapStateDto
    public let allowedActions: [MobileRideMapActionDto]
    public let telemetryState: MobileRideMapTelemetryStateDto
    public let summary: MobileRideMapSummaryDto
    public let liveActivityStatistics: MobileRideMapLiveActivityStatisticsDto?
    public let liveSpeed: MobileRideMapSpeedDto?
    public let segmentCount: UInt64
    public let associatedVehicle: String?
    public let recordedBoundsAvailable: Bool

    public init(
        rideID: String,
        revision: UInt64 = 0,
        recordingToken: MobileRideMapRecordingTokenDto? = nil,
        commandToken: MobileRideMapCommandTokenDto? = nil,
        locationAcquisition: MobileRideMapLocationAcquisitionDto? = nil,
        state: MobileRideMapStateDto,
        allowedActions: [MobileRideMapActionDto] = [],
        telemetryState: MobileRideMapTelemetryStateDto = .unknown,
        summary: MobileRideMapSummaryDto,
        liveActivityStatistics: MobileRideMapLiveActivityStatisticsDto? = nil,
        liveSpeed: MobileRideMapSpeedDto? = nil,
        segmentCount: UInt64,
        associatedVehicle: String?,
        recordedBoundsAvailable: Bool = false
    ) {
        self.rideID = rideID
        self.revision = revision
        self.recordingToken = recordingToken
        self.commandToken = commandToken
        self.locationAcquisition = locationAcquisition
        self.state = state
        self.allowedActions = allowedActions
        self.telemetryState = telemetryState
        self.summary = summary
        self.liveActivityStatistics = liveActivityStatistics
        self.liveSpeed = liveSpeed
        self.segmentCount = segmentCount
        self.associatedVehicle = associatedVehicle
        self.recordedBoundsAvailable = recordedBoundsAvailable
    }
}

public struct MobileRideMapHistorySummaryDto: Equatable, Hashable, Sendable {
    public let rideID: String
    public let state: MobileRideMapStateDto
    public let summary: MobileRideMapSummaryDto
    public let segmentCount: UInt64
    public let createdAtMilliseconds: UInt64
    public let candidateVehicle: String?
    public let associatedVehicle: String?
    public let candidateVehicleName: String?
    public let associatedVehicleName: String?
    /// Rust-derived telemetry provenance for the latest durable route evidence.
    public let telemetryState: MobileRideMapTelemetryStateDto

    public init(
        rideID: String,
        state: MobileRideMapStateDto,
        summary: MobileRideMapSummaryDto,
        segmentCount: UInt64,
        createdAtMilliseconds: UInt64,
        candidateVehicle: String?,
        associatedVehicle: String?,
        candidateVehicleName: String? = nil,
        associatedVehicleName: String? = nil,
        telemetryState: MobileRideMapTelemetryStateDto
    ) {
        self.rideID = rideID
        self.state = state
        self.summary = summary
        self.segmentCount = segmentCount
        self.createdAtMilliseconds = createdAtMilliseconds
        self.candidateVehicle = candidateVehicle
        self.associatedVehicle = associatedVehicle
        self.candidateVehicleName = candidateVehicleName
        self.associatedVehicleName = associatedVehicleName
        self.telemetryState = telemetryState
    }

    /// Returns the persisted display name for the confirmed vehicle, falling back to the ride's
    /// candidate vehicle name when association was not completed.
    public var vehicleDisplayName: String? {
        if associatedVehicle != nil {
            return associatedVehicleName
        }
        return candidateVehicleName
    }

}

public struct MobileRideMapHistoryVehicleOptionDto: Equatable, Hashable, Sendable, Identifiable {
    public var platformIdentifier: String
    public var displayName: String?

    public init(platformIdentifier: String, displayName: String?) {
        self.platformIdentifier = platformIdentifier
        self.displayName = displayName
    }

    public var id: String { platformIdentifier }
}

public struct MobileRideMapHistoryPageDto: Equatable, Hashable, Sendable {
    public let summaries: [MobileRideMapHistorySummaryDto]
    public let nextCursor: MobileRideCursorDto?

    public init(summaries: [MobileRideMapHistorySummaryDto], nextCursor: MobileRideCursorDto?) {
        self.summaries = summaries
        self.nextCursor = nextCursor
    }
}

public struct RideHistoryRefreshSnapshot: Sendable {
    public let page: MobileRideMapHistoryPageDto
    public let vehicles: [MobileRideMapHistoryVehicleOptionDto]
    public let rollups: [MobileRideHistoryPeriodDto: MobileRideHistoryRollupDto]
    public let analytics: MobileRideHistoryAnalyticsDto

    public init(
        page: MobileRideMapHistoryPageDto,
        vehicles: [MobileRideMapHistoryVehicleOptionDto],
        rollups: [MobileRideHistoryPeriodDto: MobileRideHistoryRollupDto],
        analytics: MobileRideHistoryAnalyticsDto
    ) {
        self.page = page
        self.vehicles = vehicles
        self.rollups = rollups
        self.analytics = analytics
    }
}

/// Complete Rust-assembled ride detail bundle mapped for presentation.
public struct MobileRideMapSelectedDetailBundle: Equatable, Sendable {
    public let ride: MobileRideMapHistorySummaryDto?
    public let route: MobileRideMapRouteProjection
    public let projectedTimeline: MobileProjectedRideDetailTimelineDto
    public let measurements: MobileRideMeasurementsDto?
    public let musicEvents: [MobileMusicRideEventDto]
    public let musicState: MobileMusicHistoryStateDto?
    public let musicError: MobileRideMapError?

    public init(
        ride: MobileRideMapHistorySummaryDto? = nil,
        route: MobileRideMapRouteProjection,
        projectedTimeline: MobileProjectedRideDetailTimelineDto,
        measurements: MobileRideMeasurementsDto?,
        musicEvents: [MobileMusicRideEventDto],
        musicState: MobileMusicHistoryStateDto?,
        musicError: MobileRideMapError?
    ) {
        self.ride = ride
        self.route = route
        self.projectedTimeline = projectedTimeline
        self.measurements = measurements
        self.musicEvents = musicEvents
        self.musicState = musicState
        self.musicError = musicError
    }
}

/// Rust-enforced bounds for the history overview's contextual route projection.
///
/// The application passes this value across the FFI boundary; it never pages raw route points
/// into Swift. Keeping the limits in one value makes the memory contract visible at the call site
/// and prevents a new history surface from accidentally requesting an unbounded projection.
public struct MobileRideMapHistoryContextBudget: Equatable, Hashable, Sendable {
    public let historyPageLimit: UInt32
    public let maxRoutes: UInt32
    public let perRouteBudget: UInt32
    public let totalPointBudget: UInt32

    public init(
        historyPageLimit: UInt32,
        maxRoutes: UInt32,
        perRouteBudget: UInt32,
        totalPointBudget: UInt32
    ) {
        self.historyPageLimit = historyPageLimit
        self.maxRoutes = maxRoutes
        self.perRouteBudget = perRouteBudget
        self.totalPointBudget = totalPointBudget
    }

    /// The bounded overview contract returned by Rust.
    public static var overview: Self {
        let limits = MobileRideMapLimits.rustOwned
        return Self(
            historyPageLimit: limits.historyPageLimit,
            maxRoutes: limits.historyContextMaxRoutes,
            perRouteBudget: limits.historyContextPerRouteBudget,
            totalPointBudget: limits.historyContextTotalPointBudget
        )
    }
}

/// Rust-owned bounds shared by every mobile map presentation.
public struct MobileRideMapLimits: Equatable, Hashable, Sendable {
    public let liveTailPointLimit: UInt32
    public let historyPreviewPointLimit: UInt32
    public let historyPageLimit: UInt32
    public let historyContextMaxRoutes: UInt32
    public let historyContextPerRouteBudget: UInt32
    public let historyContextTotalPointBudget: UInt32
    public let historyRecentWindowMilliseconds: UInt64

    fileprivate init(_ dto: MobileRideMapLimitsDto) {
        liveTailPointLimit = dto.liveTailPointLimit
        historyPreviewPointLimit = dto.historyPreviewPointLimit
        historyPageLimit = dto.historyPageLimit
        historyContextMaxRoutes = dto.historyContextMaxRoutes
        historyContextPerRouteBudget = dto.historyContextPerRouteBudget
        historyContextTotalPointBudget = dto.historyContextTotalPointBudget
        historyRecentWindowMilliseconds = dto.historyRecentWindowMilliseconds
    }

    public static var rustOwned: Self {
        Self(mobileRideMapLimits())
    }
}

/// One bounded contextual route returned by Rust for a history overview.
public struct MobileRideMapHistoryContextRoute: Equatable, Hashable, Sendable, Identifiable {
    public let rideID: String
    public let projection: MobileRideMapRouteProjection

    public init(rideID: String, projection: MobileRideMapRouteProjection) {
        self.rideID = rideID
        self.projection = projection
    }

    public var id: String { rideID }
}

/// Bounded surrounding-route context for a selected history route.
public struct MobileRideMapHistoryContextProjection: Equatable, Hashable, Sendable {
    public let routes: [MobileRideMapHistoryContextRoute]
    public let sourceHistoryRouteCount: UInt64
    public let contextRouteCount: UInt64
    public let totalDisplayPointCount: UInt64
    public let routesOmittedByBudget: Bool
    public let historyPageHasMore: Bool

    public init(
        routes: [MobileRideMapHistoryContextRoute],
        sourceHistoryRouteCount: UInt64,
        contextRouteCount: UInt64,
        totalDisplayPointCount: UInt64,
        routesOmittedByBudget: Bool,
        historyPageHasMore: Bool
    ) {
        self.routes = routes
        self.sourceHistoryRouteCount = sourceHistoryRouteCount
        self.contextRouteCount = contextRouteCount
        self.totalDisplayPointCount = totalDisplayPointCount
        self.routesOmittedByBudget = routesOmittedByBudget
        self.historyPageHasMore = historyPageHasMore
    }
}

public enum MobileRideMapAssociationDto: Equatable, Hashable, Sendable {
    case associated
    case alreadyAssociated
    case candidateMissing
    case identityMismatch
    case timestampOutOfOrder
    case rideNotOpen
    case unknown
}

public enum MobileRideMapDecisionReason: Equatable, Hashable, Sendable {
    case rideNotRecording
    case duplicateLocation
    case parked
    case motionHistoryRetired
    case timestampOutOfOrder
    case accuracyTooLow
    case unrealisticJump
}

public enum MobileRideMapDecisionDto: Equatable, Hashable, Sendable {
    /// The point passed admission but is still awaiting durable SQLite confirmation.
    case pending(point: MobileRideMapPointDto)
    case accepted(point: MobileRideMapPointDto)
    case rejected(reason: MobileRideMapDecisionReason)
    case ignored(reason: MobileRideMapDecisionReason)
    /// Durable persistence could not confirm this point. The point is not part of the durable ride.
    case storageError(message: String)
}

/// A Rust decision paired with the exact ride projection produced under the same lock.
public struct MobileRideMapOutcomeDto: Equatable, Hashable, Sendable {
    public let requestID: UInt64?
    public let rideID: String
    public let decision: MobileRideMapDecisionDto
    public let snapshot: MobileRideMapSnapshotDto

    public init(
        requestID: UInt64?,
        rideID: String,
        decision: MobileRideMapDecisionDto,
        snapshot: MobileRideMapSnapshotDto
    ) {
        self.requestID = requestID
        self.rideID = rideID
        self.decision = decision
        self.snapshot = snapshot
    }
}

/// Swift keeps only presentation DTOs and the canonical history handle. Rust owns all active
/// lifecycle, association, admission, locking, and live-route projection state. The FFI core
/// serializes every mutation, so this adapter is safe to call from the BLE and location queues.
public final class MobileRideMapState: @unchecked Sendable {
    private static let logger = Logger(subsystem: "io.cutout.mobile", category: "ride-map")

    private let core: MobileRideMapCore?
    private let database: RideDatabaseHandle?
    private let activeCommandTaskLock = NSLock()
    private var activeCommandTaskCancellations = [UUID: @Sendable () -> Void]()

    /// Evaluates charging-stop suggestions against this canonical recording and device owner.
    public func chargingStopPrompt(
        policy: MobileChargingStopPrompts,
        session: CutoutSessionStateHandle,
        context: MobileChargingStopContextDto
    ) async -> MobileChargingStopDecisionDto {
        guard let core else { return .noAssociatedRide }
        return await policy.observe(ride: core, session: session, context: context)
    }
    public var initializationError: MobileRideMapError? {
        if let storageUnavailableError { return storageUnavailableError }
        return core?.initializationError().map(Self.mapCoreError)
    }
    private let storageUnavailableError: MobileRideMapError?

    #if DEBUG
        /// Creates the existing typed unavailable-storage state for deterministic app UI tests.
        public static func uiTestStorageUnavailable(message: String) -> MobileRideMapState {
            MobileRideMapState(storageUnavailable: message)
        }
    #endif

    #if DEBUG
        static let debugDatabasePath = FileManager.default.temporaryDirectory
            .appendingPathComponent("cutout-map-test-\(UUID().uuidString).sqlite")
            .path
        private static let debugDatabaseOpenResult: Result<RideDatabaseHandle, Error> = Result {
            try openRideDatabase(path: debugDatabasePath)
        }

        static var debugDatabase: RideDatabaseHandle? { try? debugDatabaseOpenResult.get() }

        /// Creates a fresh durable map state for deterministic tests only.
        public convenience init() {
            let database: RideDatabaseHandle
            do {
                database = try Self.debugDatabaseOpenResult.get()
            } catch {
                self.init(storageUnavailable: "Rust ride test database could not open: \(error)")
                return
            }
            self.init(database: database)
            do {
                _ = try restore(atMs: Self.monotonicMillisecondsNow())
            } catch {
                Self.logger.error("Debug ride map restore failed: \(error.localizedDescription, privacy: .public)")
            }
            if let core, core.currentSnapshot(atMs: Self.monotonicMillisecondsNow()) != nil {
                // Discard is only valid for a stopped ride. Finish any leftover debug
                // ride before clearing it so each convenience instance starts empty.
                do {
                    _ = try core.stop(atMs: Self.monotonicMillisecondsNow())
                } catch {
                    Self.logger.error("Debug ride map stop failed: \(error.localizedDescription, privacy: .public)")
                }
                do {
                    _ = try core.discard()
                } catch {
                    Self.logger.error("Debug ride map discard failed: \(error.localizedDescription, privacy: .public)")
                }
            }
        }
    #endif

    public init(database: RideDatabaseHandle) {
        let core = MobileRideMapCore.withDatabase(database: database)
        self.core = core
        self.database = database
        storageUnavailableError = nil
    }

    init(storageUnavailable message: String) {
        core = nil
        database = nil
        let error = MobileRideMapError.storageError(message)
        storageUnavailableError = error
    }

    deinit {
        let cancellations = activeCommandTaskLock.withLock {
            let values = Array(activeCommandTaskCancellations.values)
            activeCommandTaskCancellations.removeAll()
            return values
        }
        for cancel in cancellations {
            cancel()
        }
    }

    private func requireCore() throws -> MobileRideMapCore {
        guard let core else {
            throw storageUnavailableError ?? .storageError("Rust ride database is unavailable")
        }
        return core
    }

    private func withCore<T>(_ operation: (MobileRideMapCore) throws -> T) throws -> T {
        do {
            return try operation(requireCore())
        } catch {
            throw map(error)
        }
    }

    private func withDatabase<T>(_ operation: (RideDatabaseHandle) throws -> T) throws -> T {
        guard let database else {
            throw storageUnavailableError ?? .storageError("Rust ride database is unavailable")
        }
        do {
            return try operation(database)
        } catch {
            throw map(error)
        }
    }

    private func ffiRideID(_ rideID: String) throws -> MobileRideIdDto {
        guard let uuid = UUID(uuidString: rideID) else {
            throw MobileRideMapError.rideNotFound
        }
        return MobileRideIdDto(bytes: withUnsafeBytes(of: uuid) { Data($0) })
    }

    private func rideIDString(_ rideID: MobileRideIdDto) -> String {
        guard rideID.bytes.count == 16 else { return "" }
        return UUID(
            uuid: (
                rideID.bytes[0], rideID.bytes[1], rideID.bytes[2], rideID.bytes[3],
                rideID.bytes[4], rideID.bytes[5], rideID.bytes[6], rideID.bytes[7],
                rideID.bytes[8], rideID.bytes[9], rideID.bytes[10], rideID.bytes[11],
                rideID.bytes[12], rideID.bytes[13], rideID.bytes[14], rideID.bytes[15]
            )
        ).uuidString.lowercased()
    }

    public func currentSnapshot() -> MobileRideMapSnapshotDto? {
        core?.currentSnapshot(atMs: Self.monotonicMillisecondsNow()).map(mapSnapshot)
    }

    /// Query Rust's authoritative identity off the caller's actor. GPS durability may
    /// hold the shared Rust mutex; presentation never waits for that lock on Main.
    public func currentSnapshotAsync(atMs: UInt64? = nil) async -> MobileRideMapSnapshotDto? {
        await Task.detached(priority: .utility) { [self] in
            if let atMs { return currentSnapshot(atMs: atMs) }
            return currentSnapshot()
        }.value
    }

    public func currentSnapshot(atMs: UInt64) -> MobileRideMapSnapshotDto? {
        core?.currentSnapshot(atMs: atMs).map(mapSnapshot)
    }

    public var isReady: Bool {
        core?.isReady() ?? false
    }

    /// Completes Rust-owned recovery without projecting the route. The caller owns the queue
    /// used to invoke this method; subsequent route display uses the cancellable projection API.
    @discardableResult
    public func restore(atMs: UInt64) throws -> MobileRideMapSnapshotDto? {
        try withCore {
            try $0.restore(atMs: atMs).map(mapSnapshot)
        }
    }

    public func beginRestoreCommand(atMs: UInt64) throws -> MobileRideMapRestoreCommand {
        try withCore { try $0.beginRestoreCommand(atMs: atMs) }
    }

    public func restoreCommand(atMs: UInt64) async throws -> MobileRideMapSnapshotDto? {
        try await completeRestoreCommand(beginRestoreCommand(atMs: atMs))
    }

    public func startGpsOnly(atMs: UInt64) throws -> MobileRideMapSnapshotDto {
        try withCore {
            mapSnapshot(try $0.startGpsOnly(atMs: atMs))
        }
    }

    public func beginStartGpsOnlyCommand(
        atMs: UInt64,
        musicHistoryPolicy: MobileMusicHistoryPolicyDto
    ) throws -> MobileRideMapLifecycleCommand {
        try withCore { try $0.beginStartGpsOnlyCommand(atMs: atMs, musicHistoryPolicy: musicHistoryPolicy) }
    }

    public func startGpsOnlyCommand(
        atMs: UInt64,
        musicHistoryPolicy: MobileMusicHistoryPolicyDto
    ) async throws -> MobileRideMapSnapshotDto {
        try await completeLifecycleCommand(
            beginStartGpsOnlyCommand(atMs: atMs, musicHistoryPolicy: musicHistoryPolicy))
    }

    public func beginVerifiedConnectionAdmission(
        connectionState: CutoutSessionStateHandle,
        token: ConnectionAttemptToken,
        atMs: UInt64,
        musicHistoryPolicy: MobileMusicHistoryPolicyDto = .disabled
    ) throws -> MobileRideMapConnectionAdmission {
        try withCore {
            try connectionState.beginRideRecordingForVerifiedConnection(
                rideMap: $0,
                token: token,
                atMs: atMs,
                musicHistoryPolicy: musicHistoryPolicy
            )
        }
    }

    public func pollVerifiedConnectionAdmission(
        _ admission: MobileRideMapConnectionAdmission
    ) throws -> MobileRideMapAdmissionState {
        switch try admission.poll() {
        case .pending:
            .pending
        case .completed(let snapshot):
            .completed(snapshot.map(mapSnapshot))
        }
    }

    /// Waits only on the background recording executor for the Rust admission receipt.
    func waitVerifiedConnectionAdmission(
        _ admission: MobileRideMapConnectionAdmission
    ) throws -> MobileRideMapSnapshotDto? {
        try withCore { _ in try admission.wait().map(mapSnapshot) }
    }

    public func beginLifecycleCommand(
        event: MobileRideEventDto,
        expected: MobileRideMapCommandTokenDto,
        atMs: UInt64
    ) throws -> MobileRideMapLifecycleCommand {
        try withCore { try $0.beginLifecycleCommand(event: event, expected: expected, atMs: atMs) }
    }

    public func observeLocationEnvironment(
        _ environment: MobileRideMapLocationEnvironmentDto
    ) throws -> MobileRideMapLocationAcquisitionDto {
        try withCore { $0.observeLocationEnvironment(environment: environment) }
    }

    func observeLocationEnvironmentAsync(
        _ environment: MobileRideMapLocationEnvironmentDto
    ) async -> MobileRideMapLocationAcquisitionDto? {
        await Task.detached(priority: .utility) { [self] in
            do {
                return try observeLocationEnvironment(environment)
            } catch {
                Self.logger.error(
                    "Failed to observe location environment: \(String(describing: error), privacy: .public)"
                )
                return nil
            }
        }.value
    }

    public func observeDiagnosticCaptureLocation(
        generation: MobileCaptureGenerationDto,
        active: Bool
    ) throws -> MobileRideMapLocationAcquisitionDto {
        try withCore {
            $0.observeDiagnosticCaptureLocation(generation: generation, active: active)
        }
    }

    public func pollLifecycleCommand(
        _ command: MobileRideMapLifecycleCommand
    ) throws -> MobileRideMapLifecycleState {
        do {
            return switch try command.poll() {
            case .pending:
                .pending
            case .completed(let snapshot):
                .completed(mapSnapshot(snapshot))
            }
        } catch {
            throw map(error)
        }
    }

    public func performLifecycleCommand(
        event: MobileRideEventDto,
        expected: MobileRideMapCommandTokenDto,
        atMs: UInt64
    ) async throws -> MobileRideMapSnapshotDto {
        try await completeLifecycleCommand(beginLifecycleCommand(event: event, expected: expected, atMs: atMs))
    }

    private func runTrackedCommandTask<Success: Sendable>(
        _ operation: @escaping @Sendable () async throws -> Success
    ) async throws -> Success {
        let id = UUID()
        let completion = Task {
            try await operation()
        }
        activeCommandTaskLock.withLock {
            activeCommandTaskCancellations[id] = { completion.cancel() }
        }
        defer {
            _ = activeCommandTaskLock.withLock {
                activeCommandTaskCancellations.removeValue(forKey: id)
            }
        }
        return try await completion.value
    }

    private func completeLifecycleCommand(
        _ command: MobileRideMapLifecycleCommand
    ) async throws -> MobileRideMapSnapshotDto {
        // Rust settles the accepted command independently and caches its terminal receipt.
        // Keep receipt delivery independent of caller cancellation.
        try await runTrackedCommandTask { [weak self] in
            while !Task.isCancelled {
                guard let self else { throw MobileRideMapError.cancelled }
                switch try self.pollLifecycleCommand(command) {
                case .pending:
                    try await Task.sleep(nanoseconds: 10_000_000)
                case .completed(let snapshot):
                    return snapshot
                }
            }
            throw MobileRideMapError.cancelled
        }
    }

    private func completeRestoreCommand(
        _ command: MobileRideMapRestoreCommand
    ) async throws -> MobileRideMapSnapshotDto? {
        try await runTrackedCommandTask { [weak self] in
            while !Task.isCancelled {
                guard let self else { throw MobileRideMapError.cancelled }
                switch try command.poll() {
                case .pending:
                    try await Task.sleep(nanoseconds: 10_000_000)
                case .completed(let snapshot):
                    return snapshot.map(self.mapSnapshot)
                }
            }
            throw MobileRideMapError.cancelled
        }
    }

    public func pause(atMs: UInt64) throws -> MobileRideMapSnapshotDto {
        try transition { try $0.pauseAt(atMs: atMs) }
    }

    /// Settles pending writes before transport disconnect, keeping the GPS ride active.
    public func prepareDisconnect(
        expected: MobileRideMapRecordingTokenDto?,
        atMs: UInt64
    ) throws -> MobileRideMapSnapshotDto? {
        try withCore { try $0.prepareDisconnect(expected: expected, atMs: atMs).map(mapSnapshot) }
    }

    public func resume(atMs: UInt64) throws -> MobileRideMapSnapshotDto {
        try transition { try $0.resumeAt(atMs: atMs) }
    }

    public func stop(atMs: UInt64) throws -> MobileRideMapSnapshotDto {
        try transition { try $0.stopAt(atMs: atMs) }
    }

    public func save() throws -> MobileRideMapSnapshotDto {
        try transition { try $0.save() }
    }

    public func discard() throws -> MobileRideMapSnapshotDto {
        try transition { try $0.discard() }
    }

    public func observeTelemetry(atMs: UInt64) throws -> MobileRideMapTelemetryObservation {
        try withCore { map(try $0.observeTelemetry(atMs: atMs)) }
    }

    public func observeTelemetryForVerifiedConnection(
        connectionState: CutoutSessionStateHandle,
        token: ConnectionAttemptToken,
        atMs: UInt64,
        speedObservation: MobileRideMapSpeedObservationDto?
    ) throws -> MobileRideMapTelemetryObservation {
        try withCore {
            map(
                try connectionState.observeRideTelemetryForVerifiedConnection(
                    rideMap: $0,
                    token: token,
                    atMs: atMs,
                    speedObservation: speedObservation
                ))
        }
    }

    func queueBmsVoltageSamples(
        deviceIdentity: String,
        samples: [MobileStoredBmsVoltageSampleDto]
    ) throws {
        guard !samples.isEmpty else { return }
        try withDatabase {
            _ = try $0.queueBmsVoltageSamples(deviceIdentity: deviceIdentity, samples: samples)
        }
    }

    /// Reads the Rust-owned preference for future automatic ride starts.
    public func rideAutostartEnabled() throws -> Bool {
        try withCore { try $0.rideAutostartEnabled() }
    }

    /// Saves the preference without changing the current ride.
    public func setRideAutostartEnabled(_ enabled: Bool) throws {
        try withCore { try $0.setRideAutostartEnabled(enabled: enabled) }
    }

    func finishBmsVoltageWrites() -> [MobileBmsVoltageWriteOutcomeDto] {
        database?.finishBmsVoltageWrites() ?? []
    }

    func pollBmsVoltageWrites() -> [MobileBmsVoltageWriteOutcomeDto] {
        database?.pollBmsVoltageWrites() ?? []
    }
    /// Sets the active ride's bounded music-history retention policy.
    public func setMusicHistoryPolicy(_ policy: MobileMusicHistoryPolicyDto) throws {
        try withCore { try $0.setMusicHistoryPolicy(policy: policy) }
    }

    /// Returns the Rust-owned music-history policy restored for the active ride.
    public func currentMusicHistoryPolicy() -> MobileMusicHistoryPolicyDto {
        core?.currentMusicHistoryPolicy() ?? .disabled
    }

    public func currentMusicHistoryPolicyAsync() async -> MobileMusicHistoryPolicyDto {
        await Task.detached(priority: .utility) { [self] in currentMusicHistoryPolicy() }.value
    }

    /// Records one low-rate provider transition for the active ride.
    public func recordMusicEvent(
        snapshot: MobileMusicSnapshotDto,
        kind: MobileMusicRideEventKindDto,
        monotonicAtMs: UInt64,
        wallClockAtMs: UInt64,
        clockUncertaintyMs: UInt64
    ) throws -> MobileMusicTimelineOutcomeDto {
        try withCore {
            try $0.recordMusicEvent(
                snapshot: snapshot,
                kind: kind,
                monotonicAtMs: monotonicAtMs,
                wallClockAtMs: wallClockAtMs,
                clockUncertaintyMs: clockUncertaintyMs
            )
        }
    }

    /// Records a transition and returns the Rust-assigned ride-local sequence.
    public func recordMusicEventWithSequence(
        snapshot: MobileMusicSnapshotDto,
        kind: MobileMusicRideEventKindDto,
        monotonicAtMs: UInt64,
        wallClockAtMs: UInt64,
        clockUncertaintyMs: UInt64
    ) throws -> MobileMusicTimelineRecordResultDto {
        try withCore {
            try $0.recordMusicEventWithSequence(
                snapshot: snapshot,
                kind: kind,
                monotonicAtMs: monotonicAtMs,
                wallClockAtMs: wallClockAtMs,
                clockUncertaintyMs: clockUncertaintyMs
            )
        }
    }

    public func beginRecordMusicEvent(
        snapshot: MobileMusicSnapshotDto,
        kind: MobileMusicRideEventKindDto,
        monotonicAtMs: UInt64,
        wallClockAtMs: UInt64,
        clockUncertaintyMs: UInt64
    ) throws -> MobileRideMapMusicCommand {
        try withCore {
            try $0.beginRecordMusicEvent(
                snapshot: snapshot,
                kind: kind,
                monotonicAtMs: monotonicAtMs,
                wallClockAtMs: wallClockAtMs,
                clockUncertaintyMs: clockUncertaintyMs
            )
        }
    }

    public func pollMusicCommand(
        _ command: MobileRideMapMusicCommand
    ) throws -> MobileRideMapMusicState {
        switch try command.poll() {
        case .pending:
            .pending
        case .completed(let result):
            .completed(result)
        }
    }

    public func setMusicHistoryPolicyAsync(_ policy: MobileMusicHistoryPolicyDto) async throws {
        let command = try withCore { try $0.beginSetMusicHistoryPolicy(policy: policy) }
        try await completeMusicHistoryWrite(command)
    }

    public func deleteMusicHistoryAsync(rideID: String) async throws {
        let command = try withCore {
            try $0.beginDeleteStoredMusicHistory(rideId: ffiRideID(rideID))
        }
        try await completeMusicHistoryWrite(command)
    }

    public func deleteCurrentMusicHistoryAsync() async throws {
        let command = try withCore { try $0.beginDeleteCurrentMusicHistory() }
        try await completeMusicHistoryWrite(command)
    }

    /// Provider withdrawal runs on the existing Rust database worker, away from the UI thread.
    public func deleteSpotifyMusicHistoryAsync() async throws {
        let core = try withCore { $0 }
        do {
            try await Task.detached { try core.deleteSpotifyMusicHistory() }.value
        } catch {
            throw map(error)
        }
    }

    private func completeMusicHistoryWrite(_ command: MobileRideMapMusicWriteCommand) async throws {
        // Once accepted, let the durable write settle independently of caller cancellation.
        do {
            try await runTrackedCommandTask {
                while !Task.isCancelled {
                    switch try command.poll() {
                    case .pending:
                        try await Task.sleep(nanoseconds: 10_000_000)
                    case .completed:
                        return
                    }
                }
                throw MobileRideMapError.cancelled
            }
        } catch is CancellationError {
            throw MobileRideMapError.cancelled
        } catch {
            throw map(error)
        }
    }

    public func retireClosedMusicHistoryAsync(
        lifecycle: MobileMusicProviderLifecycle,
        lease: MobileMusicObservationLease
    ) async throws -> MobileMusicHistoryTerminalFailure? {
        try withCore { try $0.retireClosedMusicHistory(lifecycle: lifecycle, lease: lease) }
    }

    public func bindMusicObservationLifecycle(lifecycle: MobileMusicProviderLifecycle) throws {
        try withCore { try $0.bindMusicObservationLifecycle(lifecycle: lifecycle) }
    }

    public func musicObservationContextAsync(
        expectedRideID: String, observedAtMs: UInt64, lease: MobileMusicObservationLease? = nil
    )
        async throws -> MobileMusicObservationContext
    {
        try withCore {
            if let lease {
                return try $0.musicObservationContextForObservation(
                    lease: lease, expectedRideId: expectedRideID, observedAtMs: observedAtMs)
            }
            return try $0.musicObservationContext(expectedRideId: expectedRideID, observedAtMs: observedAtMs)
        }
    }

    public func recordMusicObservationAsync(lease: MobileMusicObservationLease)
        async throws -> MobileMusicTimelineRecordResultDto
    {
        let command = try withCore { try $0.beginRecordMusicObservation(lease: lease) }
        while true {
            switch try pollMusicCommand(command) {
            case .pending: try await Task.sleep(nanoseconds: 10_000_000)
            case .completed(let result): return result
            }
        }
    }

    public func recordMusicEventWithSequenceAsync(
        snapshot: MobileMusicSnapshotDto,
        kind: MobileMusicRideEventKindDto,
        monotonicAtMs: UInt64,
        wallClockAtMs: UInt64,
        clockUncertaintyMs: UInt64
    ) async throws -> MobileMusicTimelineRecordResultDto {
        let command = try beginRecordMusicEvent(
            snapshot: snapshot,
            kind: kind,
            monotonicAtMs: monotonicAtMs,
            wallClockAtMs: wallClockAtMs,
            clockUncertaintyMs: clockUncertaintyMs
        )
        let completion = Task {
            while true {
                switch try pollMusicCommand(command) {
                case .pending:
                    try await Task.sleep(nanoseconds: 10_000_000)
                case .completed(let result):
                    return result
                }
            }
        }
        return try await completion.value
    }

    public func currentMusicHistoryAsync() async throws -> MobileMusicHistoryDto? {
        let command = try withCore { try $0.beginCurrentMusicHistory() }
        while true {
            switch try command.poll() {
            case .pending:
                try await Task.sleep(nanoseconds: 10_000_000)
            case .completed(let history):
                return history
            }
        }
    }

    /// Returns nil when a healthy core has no active ride. A storage initialization failure
    /// returns an unavailable projection because active-ride state cannot be determined.
    public func currentMusicHistory() -> MobileMusicHistoryDto? {
        if let core { return core.currentMusicHistory() }
        guard storageUnavailableError != nil else { return nil }
        return MobileMusicHistoryDto(status: .unavailable, events: [])
    }

    /// Returns the active ride's authoritative bounded music timeline, or an empty array when
    /// there is no active ride or music storage is unavailable. Use `currentMusicHistory()` when
    /// callers need to distinguish those states from an empty timeline.
    public func currentMusicEvents() -> [MobileMusicRideEventDto] {
        core?.currentMusicEvents() ?? []
    }

    /// Returns a bounded stored music timeline for one ride.
    public func storedMusicEvents(rideID: String) throws -> [MobileMusicRideEventDto] {
        try withCore {
            try $0.storedMusicEvents(rideId: ffiRideID(rideID))
        }
    }

    /// Returns the durable state of one ride's music-history record.
    public func storedMusicHistoryState(rideID: String) throws -> MobileMusicHistoryStateDto {
        try withDatabase {
            try $0.musicHistoryState(rideId: ffiRideID(rideID))
        }
    }

    /// Returns the durable history state and events from one Rust worker query.
    public func storedMusicHistory(rideID: String) throws -> MobileMusicHistoryDto {
        try withDatabase {
            try $0.musicHistory(rideId: ffiRideID(rideID))
        }
    }

    public func storedMusicHistoryAsync(rideID: String) async throws -> MobileMusicHistoryDto {
        try Task.checkCancellation()
        let command = try withCore {
            try $0.beginStoredMusicHistory(rideId: ffiRideID(rideID))
        }
        while true {
            try Task.checkCancellation()
            switch try command.poll() {
            case .pending:
                try await Task.sleep(nanoseconds: 10_000_000)
            case .completed(let history):
                guard let history else { throw MobileRideMapError.rideNotFound }
                return history
            }
        }
    }

    /// Permanently deletes stored music metadata for one ride.
    public func deleteStoredMusicHistory(rideID: String) throws {
        try withCore {
            try $0.deleteStoredMusicHistory(rideId: ffiRideID(rideID))
        }
    }

    /// Redacts stored music metadata for one ride.
    public func redactStoredMusicHistory(rideID: String) throws {
        try withCore {
            try $0.redactStoredMusicHistory(rideId: ffiRideID(rideID))
        }
    }

    /// Deletes a ride's music metadata while preserving the ride and its route.
    public func deleteMusicHistory(rideID: String) throws {
        try deleteStoredMusicHistory(rideID: rideID)
    }

    /// Deletes the current ride's music history and updates the Rust-owned live projection.
    public func deleteCurrentMusicHistory() throws {
        try withCore { try $0.deleteCurrentMusicHistory() }
    }

    public func ingestLocation(
        monotonicMs: UInt64,
        wallClockUnixMs: UInt64,
        latitudeDegrees: Double,
        longitudeDegrees: Double,
        horizontalAccuracyMeters: Double
    ) throws -> MobileRideMapDecisionDto {
        return try withCore {
            map(
                try $0.ingestLocation(
                    monotonicMs: monotonicMs,
                    wallClockUnixMs: wallClockUnixMs,
                    latitudeDegrees: latitudeDegrees,
                    longitudeDegrees: longitudeDegrees,
                    horizontalAccuracyMeters: horizontalAccuracyMeters
                ))
        }
    }

    /// Ingests the canonical phone sample into Rust's recorder.
    public func ingestLocation(
        monotonicMs: UInt64,
        sample: MobilePhoneLocationSampleDto
    ) throws -> MobileRideMapDecisionDto {
        guard let horizontalAccuracyMeters = sample.horizontalAccuracyMeters else {
            throw MobileRideMapError.invalidLocation
        }
        return try withCore {
            map(
                try $0.ingestLocation(
                    monotonicMs: monotonicMs,
                    wallClockUnixMs: sample.wallClockUnixMs,
                    latitudeDegrees: sample.latitudeDegrees,
                    longitudeDegrees: sample.longitudeDegrees,
                    horizontalAccuracyMeters: horizontalAccuracyMeters
                ))
        }
    }

    /// Forwards one complete Core Location callback to Rust; Rust owns source-time admission.
    public func ingestLocationBatch(
        recordingToken: MobileRideMapRecordingTokenDto?,
        receiptMonotonicMs: UInt64,
        receiptWallClockUnixMs: UInt64,
        samples: [MobilePhoneLocationSampleDto]
    ) throws -> [MobileRideMapDecisionDto] {
        try withCore {
            try $0.ingestLocationBatch(
                recording: recordingToken,
                receiptMonotonicMs: receiptMonotonicMs,
                receiptWallClockUnixMs: receiptWallClockUnixMs,
                samples: samples
            ).map(map)
        }
    }

    public func ingestLocationBatchOutcomes(
        recordingToken: MobileRideMapRecordingTokenDto?,
        receiptMonotonicMs: UInt64,
        receiptWallClockUnixMs: UInt64,
        samples: [MobilePhoneLocationSampleDto]
    ) throws -> [MobileRideMapOutcomeDto] {
        try withCore {
            try $0.ingestLocationBatchWithOutcomes(
                recording: recordingToken,
                receiptMonotonicMs: receiptMonotonicMs,
                receiptWallClockUnixMs: receiptWallClockUnixMs,
                samples: samples
            ).map(mapOutcome)
        }
    }

    func takeLocationAcquisitionChange() -> Bool {
        core?.takeLocationAcquisitionChange() ?? false
    }

    func reserveRecordingWork(observationCount: UInt64) throws -> MobileRideMapRecordingWorkPermit {
        try withCore { try $0.reserveRecordingWork(observationCount: observationCount) }
    }

    /// Transfers native callback ownership to Rust before dispatch; capacity waits are lossless.
    func admitLocationCallback(
        receiptMonotonicMs: UInt64,
        receiptWallClockUnixMs: UInt64,
        samples: [MobilePhoneLocationSampleDto]
    ) throws -> MobileRideMapLocationCallback {
        try withCore {
            try $0.admitLocationCallback(
                receiptMonotonicMs: receiptMonotonicMs,
                receiptWallClockUnixMs: receiptWallClockUnixMs,
                samples: samples
            )
        }
    }

    func finishLocationCallback(_ callback: MobileRideMapLocationCallback) throws -> [MobileRideMapOutcomeDto] {
        try withCore { _ in try callback.finish().map(mapOutcome) }
    }

    /// Records a complete native callback from the serial background recording executor.
    /// Rust settles bounded groups before admitting more, preserving every source timestamp.
    public func ingestLocationCallbackOutcomes(
        recordingToken: MobileRideMapRecordingTokenDto?,
        receiptMonotonicMs: UInt64,
        receiptWallClockUnixMs: UInt64,
        samples: [MobilePhoneLocationSampleDto]
    ) throws -> [MobileRideMapOutcomeDto] {
        try withCore {
            try $0.ingestLocationCallbackWithOutcomes(
                recording: recordingToken,
                receiptMonotonicMs: receiptMonotonicMs,
                receiptWallClockUnixMs: receiptWallClockUnixMs,
                samples: samples
            ).map(mapOutcome)
        }
    }

    /// Drains durable outcomes without waiting for the SQLite worker.
    ///
    /// A pending location is not part of the durable route until this method returns its accepted
    /// outcome. Callers should poll from a bounded scheduler and publish each terminal result.
    public func pollLocationWrites() -> [MobileRideMapDecisionDto] {
        guard let core else {
            guard case .storageError(let message)? = storageUnavailableError else { return [] }
            return [.storageError(message: message)]
        }
        return core.pollLocationWrites().map(map)
    }

    public func pollLocationWriteOutcomes(atMs: UInt64) -> [MobileRideMapOutcomeDto] {
        guard let core else { return [] }
        return core.pollLocationWriteOutcomes(atMilliseconds: atMs).map(mapOutcome)
    }

    /// Waits for Rust's queued-write barrier off the caller's executor and returns every outcome
    /// settled by that barrier.
    public func checkpoint() async throws -> [MobileRideMapOutcomeDto] {
        guard let core else { return [] }
        let outcomes = try await Task.detached(priority: .utility) {
            try core.checkpoint()
        }.value
        return outcomes.map(mapOutcome)
    }

    public var hasPendingLocationWrites: Bool {
        core?.hasPendingLocationWrites() ?? false
    }

    public func pointsAfter(afterCursor: UInt64?, limit: UInt32) throws -> MobileRideMapPointBatchDto {
        try withCore { map(try $0.pointsAfter(afterCursor: afterCursor, limit: limit)) }
    }

    /// Projects the Rust-owned recorder tail for a bounded map display.
    ///
    /// This is a presentation projection over the active recorder tail. Durable history uses
    /// `projectStoredPoints`, so the application layer never performs route decimation itself.
    public func projectPoints(
        budget: UInt32,
        viewport: MobileGeoBoundsDto? = nil,
        privacy: MobileRideMapRoutePrivacyPolicy = .precise,
        cancellation: MobileLiveRideMapProjectionCancellation? = nil
    ) throws -> MobileRideMapRouteProjection {
        try withCore {
            let options = MobileRideMapRouteProjectionOptionsDto(
                viewport: viewport,
                budget: budget,
                privacy: Self.ffiPrivacyPolicy(privacy)
            )
            if let cancellation {
                return map(
                    try $0.projectPointsCancellable(
                        options: options,
                        cancellation: cancellation.ffi
                    ))
            }
            return map(try $0.projectPoints(options: options))
        }
    }

    /// Projects a durable route through Rust-owned viewport, LOD, and privacy policy.
    ///
    /// The raw route remains a persistence concern; only bounded display points cross into the
    /// application layer.
    public func projectStoredPoints(
        rideID: String,
        budget: UInt32,
        viewport: MobileGeoBoundsDto? = nil,
        privacy: MobileRideMapRoutePrivacyPolicy = .precise,
        cancellation: MobileRideMapProjectionCancellation? = nil
    ) throws -> MobileRideMapRouteProjection {
        try withDatabase { database in
            let options = MobileRideMapRouteProjectionOptionsDto(
                viewport: viewport,
                budget: budget,
                privacy: Self.ffiPrivacyPolicy(privacy)
            )
            let projectionCancellation = cancellation ?? MobileRideMapProjectionCancellation()
            let projection = try database.projectRoutePointsCancellable(
                rideId: try ffiRideID(rideID),
                options: options,
                cancellation: projectionCancellation.ffi
            )
            return map(projection)
        }
    }

    /// Projects the current ride through its durable route when storage is available.
    ///
    /// The live recorder is intentionally bounded, so using it after recovery would replace a
    /// complete durable route with only its continuation tail. In-memory map tests still use the
    /// recorder projection because they have no durable route to query.
    public func projectCurrentRoutePoints(
        budget: UInt32,
        rideID: String? = nil,
        viewport: MobileGeoBoundsDto? = nil,
        privacy: MobileRideMapRoutePrivacyPolicy = .precise,
        durableCancellation: MobileRideMapProjectionCancellation? = nil,
        liveCancellation: MobileLiveRideMapProjectionCancellation? = nil
    ) throws -> MobileRideMapRouteProjection {
        if database != nil,
            let rideID = rideID ?? core?.currentSnapshot(atMs: Self.monotonicMillisecondsNow())?.rideId
        {
            return try projectStoredPoints(
                rideID: rideID,
                budget: budget,
                viewport: viewport,
                privacy: privacy,
                cancellation: durableCancellation
            )
        }
        return try projectPoints(
            budget: budget,
            viewport: viewport,
            privacy: privacy,
            cancellation: liveCancellation
        )
    }

    public func storedSummaries(limit: UInt32) throws -> [MobileRideMapHistorySummaryDto] {
        try storedHistoryPage(cursor: nil, limit: limit).summaries
    }

    private func mapHistoryVehicle(_ option: MobileRideHistoryVehicleOptionDto) -> MobileRideMapHistoryVehicleOptionDto
    {
        MobileRideMapHistoryVehicleOptionDto(
            platformIdentifier: option.platformIdentifier, displayName: option.displayName)
    }

    public func storedHistoryVehicleOptions() throws -> [MobileRideMapHistoryVehicleOptionDto] {
        try withDatabase { database in
            try database.listRideHistoryVehicleOptions().map(mapHistoryVehicle)
        }
    }

    public func storedHistoryRide(rideID: String) throws -> MobileRideMapHistorySummaryDto? {
        try withDatabase { database in
            let ride = try database.findRide(rideId: try ffiRideID(rideID))
            return ride.map(mapHistorySummary)
        }
    }

    public func storedHistoryRide(
        rideID: String,
        filter: MobileRideHistoryFilterDto
    ) throws -> MobileRideMapHistorySummaryDto? {
        try withDatabase { database in
            let ride = try database.findRideFiltered(
                rideId: try ffiRideID(rideID),
                filter: filter
            )
            return ride.map(mapHistorySummary)
        }
    }

    public func storedHistoryPage(
        cursor: MobileRideCursorDto?,
        limit: UInt32,
        filter: MobileRideHistoryFilterDto? = nil
    ) throws -> MobileRideMapHistoryPageDto {
        try withDatabase { database in
            let filter =
                filter
                ?? MobileRideHistoryFilterDto(
                    createdAfterMilliseconds: nil,
                    vehicleIdentity: nil,
                    searchText: nil,
                    includeShortRides: true
                )
            let page = try database.listRidesFiltered(cursor: cursor, filter: filter, limit: limit)
            return mapHistoryPage(page)
        }
    }

    private func mapHistoryPage(_ page: MobileRidePageDto) -> MobileRideMapHistoryPageDto {
        MobileRideMapHistoryPageDto(summaries: page.rides.map(mapHistorySummary), nextCursor: page.nextCursor)
    }

    /// Projects bounded surrounding history routes through Rust-owned filtering, LOD, and
    /// privacy policy. No raw historical points are accumulated by Swift.
    public func projectStoredHistoryContext(
        filter: MobileRideHistoryFilterDto,
        selectedRideID: String?,
        budget: MobileRideMapHistoryContextBudget = .overview,
        viewport: MobileGeoBoundsDto? = nil,
        privacy: MobileRideMapRoutePrivacyPolicy = .precise
    ) throws -> MobileRideMapHistoryContextProjection {
        try withDatabase { database in
            let ffiBudget = MobileRideHistoryContextBudgetDto(
                historyPageLimit: budget.historyPageLimit,
                maxRoutes: budget.maxRoutes,
                perRouteBudget: budget.perRouteBudget,
                totalPointBudget: budget.totalPointBudget
            )
            let options = MobileRideHistoryContextOptionsDto(
                filter: filter,
                selectedRideId: try selectedRideID.map(ffiRideID),
                budget: ffiBudget,
                viewport: viewport,
                privacy: Self.ffiPrivacyPolicy(privacy)
            )
            return map(try database.projectHistoryContext(options: options))
        }
    }

    private static func monotonicMillisecondsNow() -> UInt64 {
        DispatchTime.now().uptimeNanoseconds / 1_000_000
    }

    private func mapHistoryTelemetryState(_ ride: MobileRideRecordDto) -> MobileRideMapTelemetryStateDto {
        guard ride.associatedVehicle != nil else { return .gpsOnly }
        return ride.lastTelemetryAtMilliseconds == nil ? .associatedNoTelemetry : .associatedStale
    }

    private func mapHistorySummary(_ ride: MobileRideRecordDto) -> MobileRideMapHistorySummaryDto {
        MobileRideMapHistorySummaryDto(
            rideID: rideIDString(ride.id),
            state: mapState(ride.state),
            summary: MobileRideMapSummaryDto(
                pointCount: ride.summary.pointCount,
                distanceMeters: Double(ride.summary.distanceMillimetres) / 1_000,
                durationMilliseconds: ride.durationMilliseconds,
                averageSpeedMillimetresPerSecond: ride.summary.averageSpeedMillimetresPerSecond,
                movingTime: MobileRideMapMovingTimeDto(ride.summary.movingTime),
                elapsedTime: ride.summary.elapsedTime
            ),
            segmentCount: ride.segmentCount,
            createdAtMilliseconds: ride.createdAtMilliseconds,
            candidateVehicle: ride.candidateVehicle,
            associatedVehicle: ride.associatedVehicle,
            candidateVehicleName: ride.candidateVehicleName,
            associatedVehicleName: ride.associatedVehicleName,
            telemetryState: mapHistoryTelemetryState(ride)
        )
    }

    public func storedPointsAfter(rideId: String, afterCursor: UInt64?, limit: UInt32) throws
        -> MobileRideMapPointBatchDto
    {
        try withDatabase { database in
            let page = try database.routePoints(
                rideId: try ffiRideID(rideId),
                cursor: afterCursor.map(MobileRoutePointCursorDto.init(sequence:)),
                limit: limit
            )
            return MobileRideMapPointBatchDto(
                points: page.points.map(mapStoredPoint),
                nextCursor: page.nextCursor?.sequence,
                hasMore: page.nextCursor != nil
            )
        }
    }

    public func projectRideDetailTimeline(
        rideID: String,
        maxPoints: UInt32 = 600
    ) throws -> MobileProjectedRideDetailTimelineDto {
        try withDatabase { database in
            try database.projectRideDetailTimeline(
                rideId: try ffiRideID(rideID),
                maxPoints: maxPoints
            )
        }
    }

    public func projectRideMeasurements(
        rideID: String
    ) throws -> MobileRideMeasurementsDto {
        try withDatabase { database in
            try database.projectRideMeasurements(
                rideId: try ffiRideID(rideID)
            )
        }
    }

    /// Atomically loads the ride record, full-resolution speed-colored route, detail timeline,
    /// measurements, and music history through Rust's selection coordinator.
    public func loadSelectedRideDetailBundle(
        rideID: String,
        routeBudget: UInt32,
        timelineMaxPoints: UInt32 = 600,
        cancellation: MobileRideMapProjectionCancellation? = nil
    ) throws -> MobileRideMapSelectedDetailBundle {
        try withDatabase { database in
            if Task.isCancelled || cancellation?.isCancelled == true {
                throw MobileRideMapError.cancelled
            }
            let selection = database.createHistorySelection()
            if let cancellation, !cancellation.attach(selection) {
                throw MobileRideMapError.cancelled
            }
            defer {
                _ = selection.clearSelection()
                cancellation?.detach(selection)
            }
            let token = try selection.beginSelectionByIdString(rideId: rideID)
            if Task.isCancelled || cancellation?.isCancelled == true {
                throw MobileRideMapError.cancelled
            }
            guard
                let bundle = try selection.loadSelectedDetail(
                    token: token,
                    routeBudget: routeBudget,
                    timelineMaxPoints: timelineMaxPoints
                )
            else {
                if Task.isCancelled || cancellation?.isCancelled == true {
                    throw MobileRideMapError.cancelled
                }
                throw MobileRideMapError.rideNotFound
            }
            if Task.isCancelled || cancellation?.isCancelled == true {
                throw MobileRideMapError.cancelled
            }
            return map(bundle)
        }
    }

    private func map(_ bundle: MobileRideDetailBundleDto) -> MobileRideMapSelectedDetailBundle {
        MobileRideMapSelectedDetailBundle(
            ride: mapHistorySummary(bundle.ride),
            route: map(bundle.route),
            projectedTimeline: bundle.projectedTimeline,
            measurements: bundle.measurements,
            musicEvents: bundle.musicHistory?.events ?? [],
            musicState: bundle.musicHistoryState ?? bundle.musicHistory?.historyState,
            musicError: bundle.musicError.map { .storageError($0) }
        )
    }

    public func rideHistoryRollup(
        period: MobileRideHistoryPeriodDto,
        nowWallClockMs: UInt64,
        filter: MobileRideHistoryFilterDto
    ) throws -> MobileRideHistoryRollupDto {
        try withDatabase { database in
            try database.rideHistoryRollup(
                period: period,
                nowWallClockMs: nowWallClockMs,
                filter: filter
            )
        }
    }

    public func rideHistoryAnalytics(
        nowWallClockMs: UInt64,
        filter: MobileRideHistoryFilterDto
    ) throws -> MobileRideHistoryAnalyticsDto {
        try withDatabase { database in
            try database.rideHistoryAnalytics(
                nowWallClockMs: nowWallClockMs,
                filter: filter
            )
        }
    }

    /// Loads a first history page and its overview analytics through one Rust database boundary.
    public func storedHistorySnapshot(
        cursor: MobileRideCursorDto?,
        limit: UInt32,
        nowWallClockMs: UInt64,
        filter: MobileRideHistoryFilterDto
    ) throws -> RideHistoryRefreshSnapshot {
        try withDatabase { database in
            let snapshot = try database.rideHistorySnapshot(
                cursor: cursor,
                limit: limit,
                nowWallClockMs: nowWallClockMs,
                filter: filter
            )
            return RideHistoryRefreshSnapshot(
                page: mapHistoryPage(snapshot.page),
                vehicles: snapshot.vehicles.map(mapHistoryVehicle),
                rollups: [
                    .last7Days: snapshot.last7Days, .last30Days: snapshot.last30Days, .allTime: snapshot.allTime,
                ],
                analytics: snapshot.analytics
            )
        }
    }

    public func projectRouteThumbnails(
        rideIDs: [String],
        maxPointsPerRide: UInt32 = 32
    ) throws -> [String: [MobileRouteThumbnailPointDto]] {
        try withDatabase { database in
            let ffiIDs = try rideIDs.map(ffiRideID)
            let projected = try database.projectRouteThumbnails(
                rideIds: ffiIDs,
                maxPointsPerRide: maxPointsPerRide
            )
            var result = [String: [MobileRouteThumbnailPointDto]]()
            result.reserveCapacity(projected.count)
            for item in projected where !item.points.isEmpty {
                result[rideIDString(item.rideId)] = item.points
            }
            return result
        }
    }

    private func transition(_ operation: (MobileRideMapCore) throws -> MobileRideMapCoreSnapshotDto) throws
        -> MobileRideMapSnapshotDto
    {
        try withCore { mapSnapshot(try operation($0)) }
    }

    private func mapSnapshot(_ snapshot: MobileRideMapCoreSnapshotDto) -> MobileRideMapSnapshotDto {
        MobileRideMapSnapshotDto(
            rideID: snapshot.rideId,
            revision: snapshot.revision,
            recordingToken: snapshot.recordingToken,
            commandToken: snapshot.commandToken,
            locationAcquisition: MobileRideMapLocationAcquisitionDto(
                revision: snapshot.revision,
                availability: snapshot.locationAcquisition.availability,
                demand: snapshot.locationAcquisition.demand,
                recoveryAction: snapshot.locationAcquisition.recoveryAction
            ),
            state: mapState(snapshot.state),
            allowedActions: snapshot.allowedActions.compactMap(mapAction),
            telemetryState: map(snapshot.telemetryState),
            summary: MobileRideMapSummaryDto(
                pointCount: snapshot.summary.pointCount,
                distanceMeters: snapshot.summary.distanceMeters,
                durationMilliseconds: snapshot.summary.durationMilliseconds,
                movingTime: MobileRideMapMovingTimeDto(snapshot.summary.movingTime),
                elapsedTime: snapshot.summary.elapsedTime
            ),
            liveActivityStatistics: snapshot.liveActivityStatistics,
            liveSpeed: snapshot.liveSpeed.source == .unavailable ? nil : snapshot.liveSpeed,
            segmentCount: snapshot.segmentCount,
            associatedVehicle: snapshot.associatedVehicle,
            recordedBoundsAvailable: snapshot.recordedBoundsAvailable
        )
    }

    private func mapOutcome(_ outcome: MobileRideMapCoreOutcomeDto) -> MobileRideMapOutcomeDto {
        MobileRideMapOutcomeDto(
            requestID: outcome.requestId,
            rideID: outcome.rideId,
            decision: map(outcome.decision),
            snapshot: mapSnapshot(outcome.snapshot)
        )
    }

    private func map(_ batch: MobileRideMapCorePointBatchDto) -> MobileRideMapPointBatchDto {
        MobileRideMapPointBatchDto(
            points: batch.points.map(mapPoint),
            nextCursor: batch.nextCursor,
            hasMore: batch.hasMore
        )
    }

    private func map(_ projection: MobileRideMapRouteProjectionDto) -> MobileRideMapRouteProjection {
        MobileRideMapRouteProjection(
            points: projection.points.map { point in
                MobileRideMapRouteDisplayPoint(
                    sequence: point.sequence,
                    segmentId: point.segmentId,
                    latitudeDegrees: point.latitudeDegrees,
                    longitudeDegrees: point.longitudeDegrees,
                    privacyClass: map(point.privacyClass),
                    speedIntensity: point.speedIntensity,
                    connectedToPrevious: point.connectedToPrevious
                )
            },
            segments: projection.segments.map { segment in
                MobileRideMapSegmentDisplayMetadata(
                    segmentId: segment.segmentId,
                    startReason: map(segment.startReason),
                    visiblePointCount: segment.visiblePointCount,
                    canonicalPointCount: segment.canonicalPointCount,
                    firstVisibleSequence: segment.firstVisibleSequence,
                    lastVisibleSequence: segment.lastVisibleSequence
                )
            },
            sourceRevision: projection.sourceRevision,
            sourcePointCount: projection.sourcePointCount,
            sourceSegmentCount: projection.sourceSegmentCount,
            candidatePointCount: projection.candidatePointCount,
            candidateSegmentCount: projection.candidateSegmentCount,
            displayedSegmentCount: projection.displayedSegmentCount,
            backgroundGapCount: projection.backgroundGapCount,
            canonicalStartSequence: projection.canonicalStartSequence,
            canonicalEndSequence: projection.canonicalEndSequence,
            canonicalStartVisible: projection.canonicalStartVisible,
            canonicalEndVisible: projection.canonicalEndVisible,
            cameraRegion: projection.cameraRegion.map {
                MobileRideMapCameraRegion(
                    centerLatitudeDegrees: $0.centerLatitudeDegrees,
                    centerLongitudeDegrees: $0.centerLongitudeDegrees,
                    latitudeSpanDegrees: $0.latitudeSpanDegrees,
                    longitudeSpanDegrees: $0.longitudeSpanDegrees
                )
            },
            canonicalCameraRegion: projection.canonicalCameraRegion.map {
                MobileRideMapCameraRegion(
                    centerLatitudeDegrees: $0.centerLatitudeDegrees,
                    centerLongitudeDegrees: $0.centerLongitudeDegrees,
                    latitudeSpanDegrees: $0.latitudeSpanDegrees,
                    longitudeSpanDegrees: $0.longitudeSpanDegrees
                )
            },
            presence: map(projection.routePresence),
            speedColoredSegments: projection.speedColoredSegments
        )
    }

    private func map(
        _ presence: MobileRideMapRoutePresenceDto
    ) -> MobileRideMapRoutePresence {
        switch presence {
        case .emptyRide: return .emptyRide
        case .emptyViewport: return .emptyViewport
        case .visible: return .visible
        }
    }

    private static func ffiPrivacyPolicy(
        _ privacy: MobileRideMapRoutePrivacyPolicy
    ) -> MobileRideMapRoutePrivacyPolicyDto {
        switch privacy {
        case .precise:
            return .precise
        case .grid(let e7):
            return .grid(gridE7: e7)
        }
    }

    private func map(
        _ projection: MobileRideHistoryContextProjectionDto
    ) -> MobileRideMapHistoryContextProjection {
        MobileRideMapHistoryContextProjection(
            routes: projection.routes.map {
                MobileRideMapHistoryContextRoute(
                    rideID: rideIDString($0.rideId),
                    projection: map($0.projection)
                )
            },
            sourceHistoryRouteCount: projection.sourceHistoryRouteCount,
            contextRouteCount: projection.contextRouteCount,
            totalDisplayPointCount: projection.totalDisplayPointCount,
            routesOmittedByBudget: projection.routesOmittedByBudget,
            historyPageHasMore: projection.historyPageHasMore
        )
    }

    private func map(_ privacyClass: MobileRideMapRoutePrivacyClassDto) -> MobileRideMapRoutePrivacyClass {
        switch privacyClass {
        case .precise: return .precise
        case .gridRedacted: return .gridRedacted
        }
    }

    private func map(
        _ reason: MobileRideSegmentStartReasonDto
    ) -> MobileRideMapSegmentStartReason {
        switch reason {
        case .initial: return .initial
        case .resume: return .resume
        case .backgroundGap: return .backgroundGap
        case .importBoundary: return .importBoundary
        case .stationary: return .stationary
        }
    }

    private func map(_ decision: MobileRideMapCoreDecisionDto) -> MobileRideMapDecisionDto {
        switch decision {
        case .pending(let point):
            return .pending(point: mapPoint(point))
        case .accepted(let point):
            return .accepted(point: mapPoint(point))
        case .rejected(let reason):
            return .rejected(reason: map(reason))
        case .ignored(let reason):
            return .ignored(reason: map(reason))
        case .storageError(let message):
            return .storageError(message: message)
        }
    }

    private func map(_ reason: CutoutMobileFFI.MobileRideMapDecisionReasonDto) -> MobileRideMapDecisionReason {
        switch reason {
        case .rideNotRecording: return .rideNotRecording
        case .duplicateLocation: return .duplicateLocation
        case .parked: return .parked
        case .motionHistoryRetired: return .motionHistoryRetired
        case .timestampOutOfOrder: return .timestampOutOfOrder
        case .accuracyTooLow: return .accuracyTooLow
        case .unrealisticJump: return .unrealisticJump
        }
    }

    private func map(_ association: MobileRideMapCoreAssociationDto) -> MobileRideMapAssociationDto {
        switch association {
        case .associated: return .associated
        case .alreadyAssociated: return .alreadyAssociated
        case .candidateMissing: return .candidateMissing
        case .identityMismatch: return .identityMismatch
        case .timestampOutOfOrder: return .timestampOutOfOrder
        case .rideNotOpen: return .rideNotOpen
        case .unknown: return .unknown
        }
    }

    private func map(_ observation: CutoutMobileFFI.MobileRideMapTelemetryObservationDto)
        -> MobileRideMapTelemetryObservation
    {
        switch observation {
        case .observed: return .observed
        case .alreadyObserved: return .alreadyObserved
        case .notAssociated: return .notAssociated
        case .timestampOutOfOrder: return .timestampOutOfOrder
        case .rideNotOpen: return .rideNotOpen
        case .unknown: return .unknown
        }
    }

    private func mapPoint(_ point: MobileRideMapCorePointDto) -> MobileRideMapPointDto {
        MobileRideMapPointDto(
            sequence: point.sequence,
            segmentId: point.segmentId,
            startReason: map(point.startReason),
            latitudeDegrees: point.latitudeDegrees,
            longitudeDegrees: point.longitudeDegrees,
            wallClockUnixMs: point.wallClockUnixMs,
            monotonicMs: point.monotonicMs,
            horizontalAccuracyMeters: point.horizontalAccuracyMeters,
            telemetryState: map(point.telemetryState)
        )
    }

    private func mapStoredPoint(_ point: MobileRoutePointDto) -> MobileRideMapPointDto {
        MobileRideMapPointDto(
            sequence: point.sequence,
            segmentId: point.segmentId,
            startReason: map(point.startReason),
            latitudeDegrees: point.location.latitudeDegrees,
            longitudeDegrees: point.location.longitudeDegrees,
            wallClockUnixMs: point.location.wallClockUnixMilliseconds,
            monotonicMs: point.location.monotonicMilliseconds,
            horizontalAccuracyMeters: point.location.horizontalAccuracyMillimetres.map {
                Double($0) / 1_000
            },
            telemetryState: map(point.telemetryState)
        )
    }

    private func map(_ telemetry: MobileRideMapCoreTelemetryStateDto) -> MobileRideMapTelemetryStateDto {
        switch telemetry {
        case .gpsOnly: return .gpsOnly
        case .associatedNoTelemetry: return .associatedNoTelemetry
        case .associatedFresh: return .associatedFresh
        case .associatedStale: return .associatedStale
        case .unknown: return .unknown
        }
    }

    private func mapAction(_ action: MobileRideEventDto) -> MobileRideMapActionDto? {
        switch action {
        case .start: return .start
        case .pause: return .pause
        case .resume: return .resume
        case .stop: return .stop
        case .discard: return .discard
        case .save: return .save
        case .interrupt, .import: return nil
        }
    }

    private func mapState(_ state: MobileRideLifecycleStateDto) -> MobileRideMapStateDto {
        switch state {
        case .draft: return .draft
        case .active: return .active
        case .paused: return .paused
        case .stopped: return .stopped
        case .interrupted: return .interrupted
        case .discarded: return .discarded
        case .saved: return .saved
        case .imported: return .imported
        }
    }

    private func map(_ error: Error) -> MobileRideMapError {
        if let error = error as? MobileRideMapError {
            return error
        }
        if let error = error as? MobileRideMapCoreErrorDto {
            return Self.mapCoreError(error)
        }
        if let error = error as? MobileRideDatabaseError {
            switch error {
            case .NotFound:
                return .rideNotFound
            case .InvalidTransition, .InvalidRideState:
                return .invalidTransition
            case .InvalidRouteProjection:
                return .invalidRouteProjection
            case .Cancelled:
                return .cancelled
            case .InvalidMusicInput(let message):
                return .invalidMusicInput(message)
            case .CaptureNotFinished,
                .CaptureIdentityConflict,
                .InvalidPath,
                .AlreadyOpenForDifferentPath,
                .InvalidIdentifier,
                .UnsupportedSchemaVersion,
                .InvalidDatabaseIdentity,
                .IntegrityCheckFailed,
                .InvalidQueryLimit,
                .InvalidPevcapCaptureCursor,
                .PevcapCaptureNotFound,
                .CapturePayloadUnavailable,
                .PevcapCaptureIntegrity,
                .InvalidPevcapCaptureDigest,
                .InvalidGeographicBounds,
                .InvalidHistoryContextBudget,
                .PevcapLimitExceeded,
                .PevcapPreviewChanged,
                .PevcapImportInProgress,
                .InvalidCoordinate,
                .QueueFull,
                .InvalidConnectionAdmissionPlan,
                .BmsBatchTooLarge,
                .WorkerStopped,
                .MusicTimelineFull,
                .MusicSequenceConflict,
                .MusicEventOutOfOrder,
                .MusicSequenceGap,
                .MusicPolicyConflict,
                .StorageFailure:
                return .storageError(String(describing: error))
            }
        }
        return .storageError(String(describing: error))
    }

    private static func mapCoreError(_ error: MobileRideMapCoreErrorDto) -> MobileRideMapError {
        switch error {
        case .AlreadyRecording: return .alreadyRecording
        case .NoActiveRide: return .noActiveRide
        case .InvalidTransition: return .invalidTransition
        case .InvalidLocation: return .invalidLocation
        case .LocationBatchTooLarge: return .locationBatchTooLarge
        case .InvalidVehicleIdentity: return .invalidVehicleIdentity
        case .StaleConnection: return .staleConnection
        case .StaleRideCommand: return .staleCommand
        case .AdmissionPending: return .admissionPending
        case .InvalidRouteProjection: return .invalidRouteProjection
        case .Cancelled: return .cancelled
        case .PendingMusicHistory: return .storageError("previous ride music history is pending")
        case .MusicHistoryFull: return .storageError("pending ride music history is full")
        case .MusicObservationIncomplete: return .storageError("ride music observation is incomplete")
        case .InvalidMusicInput(let message): return .invalidMusicInput(message)
        case .Storage(let message): return .storageError(message)
        }
    }
}
