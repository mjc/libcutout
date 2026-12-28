import CoreBluetooth
import CoreLocation
import CutoutMobileFFI
import Foundation
import OSLog
import Synchronization

func protocolIdentityFallbackDisplayName(
    protocolFamily: DeviceDetectionProtocolFamily?,
    catalogProtocolID: String? = nil
) -> String {
    switch protocolFamily {
    case .veteranLeaperkimNosfet:
        return pevLocalizedText("protocol_identity.fallback.veteran_nosfet")
    case .begodeGotway:
        return pevLocalizedText("protocol_identity.fallback.begode")
    case .vesc:
        return pevLocalizedText("protocol_identity.fallback.vesc")
    case .backfire:
        return pevLocalizedText("protocol_identity.fallback.backfire")
    case .catalog:
        if let catalogProtocolID,
            let displayName = mobileCatalogProtocolDisplayName(catalogProtocolId: catalogProtocolID)
        {
            return displayName
        }
        return pevLocalizedText("protocol_identity.fallback.unknown")
    case nil:
        return pevLocalizedText("protocol_identity.fallback.unknown")
    }
}

enum ProtocolDetectionFinishDecision: Equatable {
    case awaitPassiveEvidence
    case evaluateResolvedEvidence

    init(resolution: DeviceDetectionResolution) {
        self = resolution.awaitsPassiveEvidence ? .awaitPassiveEvidence : .evaluateResolvedEvidence
    }
}

private struct AcceptedLiveNotificationIngress {
    let channel: BluetoothUuid
    let service: Data
    let bytes: Data
    let receivedAt: MonotonicMilliseconds
}

enum CoreBluetoothCallbackDisposition {
    case ignored
    case failed(Error)
    case accepted
}

func coreBluetoothCallbackDisposition<Callback: AnyObject>(
    subscribed: Callback?,
    callback: Callback,
    error: Error?
) -> CoreBluetoothCallbackDisposition {
    guard subscribed === callback else {
        return .ignored
    }
    if let error {
        return .failed(error)
    }
    return .accepted
}

public enum CaptureWriterHealth: Equatable, Sendable {
    case healthy
    case failed

    public func metricValue(display: String) -> PevDashboardMetricValue {
        .status(display: display, accessibility: display)
    }
}

public struct CaptureProgress: Equatable, Sendable {
    public let elapsedMilliseconds: UInt64
    public let notificationCount: UInt64
    public let fileSizeBytes: UInt64
    public let queuedMessageCount: UInt64
    public let writerError: String?
    public let writerFailed: Bool
    public let droppedMessageCount: UInt64

    public init(
        elapsedMilliseconds: UInt64,
        notificationCount: UInt64,
        fileSizeBytes: UInt64,
        queuedMessageCount: UInt64,
        writerError: String?,
        writerFailed: Bool = false,
        droppedMessageCount: UInt64 = 0
    ) {
        self.elapsedMilliseconds = elapsedMilliseconds
        self.notificationCount = notificationCount
        self.fileSizeBytes = fileSizeBytes
        self.queuedMessageCount = queuedMessageCount
        self.writerError = writerError
        self.writerFailed = writerFailed
        self.droppedMessageCount = droppedMessageCount
    }

    public var writerHealth: CaptureWriterHealth {
        writerFailed ? .failed : .healthy
    }

    public var elapsedMetricValue: PevDashboardMetricValue {
        let value = Duration.seconds(Double(elapsedMilliseconds) / 1_000)
            .formatted(.units(allowed: [.hours, .minutes, .seconds], width: .abbreviated))
        return .available(display: value, accessibility: value)
    }

    public var notificationCountMetricValue: PevDashboardMetricValue {
        let value = notificationCount.formatted()
        return .available(display: value, accessibility: value)
    }

    public var fileSizeMetricValue: PevDashboardMetricValue {
        let value = ByteCountFormatter.string(
            fromByteCount: Int64(clamping: fileSizeBytes),
            countStyle: .file
        )
        return .available(display: value, accessibility: value)
    }

    public var queuedMessageCountMetricValue: PevDashboardMetricValue {
        let value = queuedMessageCount.formatted()
        return .available(display: value, accessibility: value)
    }
}

public struct CaptureGeneration: Comparable, Hashable, Sendable {
    public let rawValue: UInt64

    public init(rawValue: UInt64) {
        self.rawValue = rawValue
    }

    public static let legacy = Self(rawValue: 0)

    public var dto: MobileCaptureGenerationDto { .init(value: rawValue) }

    public static func < (lhs: Self, rhs: Self) -> Bool {
        lhs.rawValue < rhs.rawValue
    }
}

public enum CaptureEvent: Equatable, Sendable {
    /// Immutable lifecycle publication from the shared Rust session owner.
    case lifecycle(MobileCaptureLifecycleSnapshotDto)
    case started(generation: CaptureGeneration, fileURL: URL)
    case notificationRecorded(generation: CaptureGeneration)
    case progress(generation: CaptureGeneration, CaptureProgress)
    case finished(generation: CaptureGeneration, fileURL: URL, artifactId: String? = nil)
    case databaseFinished(generation: CaptureGeneration, outcome: MobileCaptureFinishOutcomeDto)
    case failed(generation: CaptureGeneration)

    // Keep hand-authored fixtures source-compatible while production events carry identity.
    public static func started(fileURL: URL) -> Self {
        .started(generation: .legacy, fileURL: fileURL)
    }

    public static var notificationRecorded: Self {
        .notificationRecorded(generation: .legacy)
    }

    public static func progress(_ progress: CaptureProgress) -> Self {
        .progress(generation: .legacy, progress)
    }

    public static func finished(fileURL: URL) -> Self {
        .finished(generation: .legacy, fileURL: fileURL)
    }

    public static var failed: Self {
        .failed(generation: .legacy)
    }
}

struct ProtocolDetectionResponsePolicy {
    static var timeoutAfter: MonotonicMilliseconds {
        MonotonicMilliseconds(protocolDetectionResponseTimeoutMs())
    }
}

struct IdentificationProbeTransportCoordinator {
    let detectionSession: DeviceDetectionSession

    func subscribe(using sink: any CoreBluetoothOperationSink) {
        sink.subscribe(channel: .bluetooth16(0xffe1))
    }

    func subscribeVesc(using sink: any CoreBluetoothOperationSink) {
        sink.subscribe(channel: .vescNordicUartNotify)
    }

    /// Asks a silent VESC for the startup reads a verified session sends on link-up.
    /// The reply is observed as a detection notification.
    func requestVescIdentification(
        at now: MonotonicMilliseconds,
        writeLimit: TransportWriteLimitBytes,
        using sink: any CoreBluetoothOperationSink
    ) {
        let planner = CoreBluetoothTransportPlanner(writeLimit: writeLimit)
        let outputs = vescIdentificationRequests(monotonicMs: now.dto, maxWriteLen: writeLimit.dto)
        for output in outputs {
            for operation in planner.plan(action: SessionAction(output)) {
                guard case .writeWithoutResponse(let channel, let bytes) = operation else { continue }
                _ = sink.writeWithoutResponse(channel: channel, bytes: bytes)
            }
        }
    }

    @discardableResult
    func notificationsEnabled(
        at now: MonotonicMilliseconds,
        using sink: any CoreBluetoothOperationSink
    ) -> IdentificationProbeOutcome {
        let outcome = detectionSession.beginIdentificationProbe(at: now)
        if case .writes(let writes) = outcome {
            writes.forEach { _ = sink.writeWithoutResponse(channel: $0.channel, bytes: $0.bytes) }
        }
        return outcome
    }

    func observeNotification(channel: BluetoothUuid, bytes: Data) -> DeviceDetectionResolution {
        return detectionSession.observeNotification(bytes: bytes)
    }
}

enum CoreBluetoothRestorationPolicy {
    static let restorationIdentifier = "io.cutout.central"

    static var centralManagerOptions: [String: Any] {
        [CBCentralManagerOptionRestoreIdentifierKey: restorationIdentifier]
    }

    static func selectedPlatformIdentifier(
        savedPlatformIdentifier: String?,
        restoredPlatformIdentifiers: [String]
    ) -> String? {
        guard
            let savedPlatformIdentifier,
            restoredPlatformIdentifiers.contains(savedPlatformIdentifier)
        else {
            return nil
        }
        return savedPlatformIdentifier
    }
}

#if DEBUG
    public enum CutoutSessionTestInitialBluetoothState: Sendable {
        case scanning
        case unavailable
        case permissionDenied
    }

    public struct CutoutSessionTestScript {
        public let candidate: DevicePickerDiscoveryCandidate
        public let protocolNotifications: [Data]
        /// Optional notifications used only to establish protocol identity before
        /// the live notification replay begins.
        public let protocolDetectionNotifications: [Data]?
        /// Applies the decoded notification steps to the production display path.
        /// Most UI fixtures provide a separate presentation snapshot; this opt-in
        /// keeps those fixtures deterministic while allowing raw replay tests to
        /// prove the real parser-to-dashboard boundary.
        public let appliesProtocolNotificationSteps: Bool
        public let protocolNotificationIntervalMilliseconds: UInt64?
        public let telemetry: TelemetrySnapshot?
        public let telemetryUpdate: TelemetrySnapshot?
        public let telemetryUpdateDelayMilliseconds: UInt64
        public let bmsSnapshot: BmsSnapshot?
        public let startsLive: Bool
        public let initialBluetoothState: CutoutSessionTestInitialBluetoothState
        public let failsConnection: Bool
        public let identificationProbeFailure: IdentificationProbeFailure?
        public let detectedSupport: DevicePickerCandidateSupport?
        public let emitsLateLiveAfterFailure: Bool
        public let reconnectsAfterFirstLive: Bool
        public let reconnectAfterLiveMilliseconds: UInt64
        public let reconnectDelayMilliseconds: UInt64
        public let bluetoothLossAfterFirstLiveMilliseconds: UInt64?
        public let emitsStaleTelemetry: Bool
        public let flushCaptureSucceeds: Bool
        public let connectionDelayMilliseconds: UInt64

        public init(
            candidate: DevicePickerDiscoveryCandidate,
            telemetry: TelemetrySnapshot?,
            protocolNotifications: [Data] = [],
            protocolDetectionNotifications: [Data]? = nil,
            appliesProtocolNotificationSteps: Bool = false,
            protocolNotificationIntervalMilliseconds: UInt64? = nil,
            telemetryUpdate: TelemetrySnapshot? = nil,
            telemetryUpdateDelayMilliseconds: UInt64 = 0,
            bmsSnapshot: BmsSnapshot? = nil,
            startsLive: Bool = false,
            initialBluetoothState: CutoutSessionTestInitialBluetoothState = .scanning,
            failsConnection: Bool = false,
            identificationProbeFailure: IdentificationProbeFailure? = nil,
            detectedSupport: DevicePickerCandidateSupport? = nil,
            emitsLateLiveAfterFailure: Bool = false,
            reconnectsAfterFirstLive: Bool = false,
            reconnectAfterLiveMilliseconds: UInt64 = 0,
            reconnectDelayMilliseconds: UInt64 = 1_000,
            bluetoothLossAfterFirstLiveMilliseconds: UInt64? = nil,
            emitsStaleTelemetry: Bool = false,
            flushCaptureSucceeds: Bool = true,
            connectionDelayMilliseconds: UInt64 = 1_000
        ) {
            self.candidate = candidate
            self.protocolNotifications = protocolNotifications
            self.protocolDetectionNotifications = protocolDetectionNotifications
            self.appliesProtocolNotificationSteps = appliesProtocolNotificationSteps
            self.protocolNotificationIntervalMilliseconds = protocolNotificationIntervalMilliseconds
            self.telemetry = telemetry
            self.telemetryUpdate = telemetryUpdate
            self.telemetryUpdateDelayMilliseconds = telemetryUpdateDelayMilliseconds
            self.bmsSnapshot = bmsSnapshot
            self.startsLive = startsLive
            self.initialBluetoothState = initialBluetoothState
            self.failsConnection = failsConnection
            self.identificationProbeFailure = identificationProbeFailure
            self.detectedSupport = detectedSupport
            self.emitsLateLiveAfterFailure = emitsLateLiveAfterFailure
            self.reconnectsAfterFirstLive = reconnectsAfterFirstLive
            self.reconnectAfterLiveMilliseconds = reconnectAfterLiveMilliseconds
            self.reconnectDelayMilliseconds = reconnectDelayMilliseconds
            self.bluetoothLossAfterFirstLiveMilliseconds = bluetoothLossAfterFirstLiveMilliseconds
            self.emitsStaleTelemetry = emitsStaleTelemetry
            self.flushCaptureSucceeds = flushCaptureSucceeds
            self.connectionDelayMilliseconds = connectionDelayMilliseconds
        }
    }

    /// Deterministic transport for exercising the Rust-backed settings path without BLE.
    private final class CutoutSessionTestOperationSink: CoreBluetoothOperationSink {
        private(set) var writes: [(BluetoothUuid, Data)] = []

        func subscribe(channel _: BluetoothUuid) {}

        func writeWithoutResponse(
            channel: BluetoothUuid, bytes: Data, priority _: CoreBluetoothWritePriority,
            isCurrent: @escaping () -> Bool,
            onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
        ) -> CoreBluetoothWriteDisposition {
            guard isCurrent() else {
                onReceipt(.cancelled)
                return .cancelled
            }
            writes.append((channel, bytes))
            onReceipt(.submitted)
            return .submitted
        }

        func disconnect() {}
    }
#endif

struct BoundedDiagnosticLog {
    private let capacity: Int
    private var storage: [String] = []
    private var nextIndex = 0
    private(set) var droppedCount = 0

    init(capacity: Int) {
        precondition(capacity > 0)
        self.capacity = capacity
        storage.reserveCapacity(capacity)
    }

    var values: [String] {
        guard storage.count == capacity else { return storage }
        return Array(storage[nextIndex...]) + Array(storage[..<nextIndex])
    }

    mutating func append(_ value: String) {
        guard storage.count == capacity else {
            storage.append(value)
            return
        }

        storage[nextIndex] = value
        nextIndex = (nextIndex + 1) % capacity
        droppedCount += 1
    }
}

final class WeakCutoutSessionCoreReference: @unchecked Sendable {
    weak var value: CutoutSessionCore?

    init(_ value: CutoutSessionCore) {
        self.value = value
    }
}

public final class CutoutSessionCore: NSObject {
    private static let logger = Logger(subsystem: "io.cutout.mobile", category: "cutout-session-core")

    public var rideSessionStateHandle: CutoutSessionStateHandle { rustSessionState }
    public var connectionSnapshot: ConnectionSnapshot { rustSessionState.connectionAttemptSnapshot() }
    public var rideMapStateHandle: MobileRideMapState? { rideMapStateForInitialization }
    public private(set) var displayState = RideDisplayState()

    /// Native scene availability for presentation scheduling; recording continues independently.
    public func setPresentationActive(_ active: Bool) {
        let changed = presentationActive.withLock { current in
            guard current != active else { return false }
            current = active
            return true
        }
        displayPublisher.setActive(active)
        rideMapSnapshotPublisher.setActive(active)
        rideMapDecisionPublisher.setActive(active)
        // Foreground catch-up replaces retained values before resuming their timers.
        if !active {
            settingsPublisher.setActive(false)
            bmsPublisher.setActive(false)
        } else {
            _ = settingsPublisher
            _ = bmsPublisher
        }
        _ = rideMapErrorPublisher
        // Initialize native mailboxes on the scene caller before producers start.
        _ = locationDemandPublisher
        guard changed else { return }
        let reference = WeakCutoutSessionCoreReference(self)
        bleQueue.async {
            guard let core = reference.value,
                core.presentationActive.withLock({ $0 }) == active
            else { return }
            core.liveOwner?.setPresentationActive(active)
            core.captureProgressTimer?.cancel()
            core.captureProgressTimer = nil
            if active {
                // Owners publish current settings. Disconnected fixtures use Core's snapshot.
                if core.liveOwner == nil { core.publishSettings(core.settings) }
                core.publishBmsSnapshot()
                core.presentationActive.withLock { current in
                    guard current else { return }
                    core.settingsPublisher.setActive(true)
                    core.bmsPublisher.setActive(true)
                }
                if core.captureGeneration != nil {
                    core.publishCaptureProgress()
                    core.startCaptureProgressUpdates()
                }
            }
        }
        if active {
            publishOnMain {
                MainActor.assumeIsolated {
                    guard let core = reference.value else { return }
                    if let receivedAt = core.phoneLocationReceivedAt {
                        core.publishPhoneLocationSnapshot(receivedAt: receivedAt)
                    }
                }
            }
        }
    }
    private let presentationActive = Mutex(true)
    private let logicalRideSnapshot = Mutex<MobileRideMapSnapshotDto?>(nil)
    public private(set) var phase = SessionConnectionPhase.starting
    private var publishedPhaseGeneration: UInt64?
    public var records: [String] { diagnosticLog.values }
    public var droppedRecordCount: Int { diagnosticLog.droppedCount }
    public private(set) var hasObservedSpeedSnapshot = false
    private var storedScanState = DevicePickerScanState(status: .idle, rows: [])
    public var scanState: DevicePickerScanState {
        onBleQueue { storedScanState }
    }
    public private(set) var faultHistoryReadback: FaultHistoryReadback?
    public private(set) var bmsSnapshot: BmsSnapshot?
    @MainActor public private(set) var phoneLocationSnapshot = MobilePhoneLocationSnapshotDto(
        latestSample: nil, gpsSpeed: nil)
    @MainActor private var phoneLocationReceivedAt: MonotonicMilliseconds?
    @MainActor private var locationEnvironmentTask: Task<Void, Never>?
    @MainActor private var pendingLocationEnvironment:
        (generation: UInt64, environment: MobileRideMapLocationEnvironmentDto)?
    @MainActor private var locationEnvironmentGeneration: UInt64 = 0
    @MainActor private var lastLocationAcquisition: MobileRideMapLocationAcquisitionDto?
    @MainActor private var rideMapStorageStatus: (error: MobileRideMapError?, isReady: Bool) = (nil, false)
    private var storedProtocolIdentityCandidate: DevicePickerDiscoveryCandidate?
    public var protocolIdentityCandidate: DevicePickerDiscoveryCandidate? {
        onBleQueue { storedProtocolIdentityCandidate }
    }
    public var isRecordOnlyConnection: Bool {
        onBleQueue { isRecordOnly }
    }
    public var electricUnicycleModel: ElectricUnicycleModel? {
        onBleQueue { selectedModel }
    }
    public var settings: DeviceSettings {
        rustSessionState.settings()
    }

    public var onDisplayStateChange: ((RideDisplayState) -> Void)?
    public var onPhaseChange: ((SessionConnectionPresentation) -> Void)?
    public var onDeviceSessionSnapshotChange: ((MobileDeviceSessionSnapshotDto) -> Void)?
    public var onPhoneDriveSnapshotChange: ((MobilePhoneDriveSnapshotDto) -> Void)?
    public var onReconnectScheduled: ((SessionConnectionRetry) -> Void)?
    public var onRecord: ((String) -> Void)?
    public var onCaptureEvent: ((CaptureEvent) -> Void)?
    public var onScanStateChange: ((DevicePickerScanState) -> Void)?
    public var onSettingsChange: ((DeviceSettings) -> Void)?
    public var onPhoneAlarmActionsAvailable: ((MobilePhoneAlarmActionsDto) -> Void)?
    public var onFaultHistoryReadbackChange: ((FaultHistoryReadback?) -> Void)?
    public var onBmsSnapshotChange: ((BmsSnapshot?) -> Void)?
    public var onPhoneLocationSnapshotChange: ((MobilePhoneLocationSnapshotDto, MonotonicMilliseconds) -> Void)?
    public var onRideMapDecisionChange: ((MobileRideMapSnapshotDto, MobileRideMapDecisionDto) -> Void)?
    public var onRideMapSnapshotChange: ((MobileRideMapSnapshotDto) -> Void)?
    public var onRideMapErrorChange: ((MobileRideMapErrorEvent) -> Void)?
    public var onRideMapAvailabilityChange: ((MobileRideMapAvailability) -> Void)?
    public var onProtocolIdentityCandidateChange: ((DevicePickerDiscoveryCandidate?) -> Void)?
    public var onBluetoothRestorationResolved: ((String?) -> Void)?

    private let clock: MonotonicClock
    private let wallClock: @Sendable () -> Date
    private var diagnosticLog = BoundedDiagnosticLog(capacity: 2_048)
    private let bleQueue: DispatchQueue
    private let bleQueueKey = DispatchSpecificKey<Void>()
    private let rustSessionState: CutoutSessionStateHandle
    private let databaseForCapturePublication: RideDatabaseHandle?
    private let selectedDeviceStore: DevicePickerSelectionStore
    private var vehicleKindRestoreTask: Task<Void, Never>?
    private var vescDrivetrainRestore: (token: ConnectionAttemptToken, task: Task<Void, Never>)?
    private var publishedDeviceSessionSnapshot: MobileDeviceSessionSnapshotDto?
    private let injectedNotificationEffects: CutoutSessionNotificationEffects?
    private let injectedLocationEffects: CutoutSessionLocationEffects?
    private let injectedCaptureRecorder: (any CutoutSessionCaptureRecording)?
    private let injectedDisplayPublisher: (any CutoutSessionDisplayPublishing)?
    private let injectedPhoneLocationAdapter: (any CutoutSessionPhoneLocationAdapting)?
    private let injectedRideMapRecorder: (any CutoutSessionRideMapRecording)?
    private var central: CBCentralManager?
    private var peripheral: CBPeripheral?
    private var connectionAttempt: CoreBluetoothConnectionAttempt?
    private var retiringPeripheralIdentifiers: Set<UUID> = []
    private var connectionDeadlineWorkItem: DispatchWorkItem?
    private var advertisement: CoreBluetoothAdvertisement?
    private var discoveredPeripherals: [CoreBluetoothPeripheralIdentifier: CBPeripheral] = [:]
    private var liveOwner: DeviceSessionTransport?
    private var selectedModel: ElectricUnicycleModel?
    private var selectedRoute: DevicePickerConnectionRoute?
    private var selectedProtocol: DeviceDetectionProtocolFamily?
    private var promotedLiveSession = false
    private var chargeEstimateProfile: ChargeEstimateProfile?
    private var vescBoardProfile: VescBoardProfile?
    private var isRecordOnly = false
    // A retained route selects GATT services; each new attempt still needs wire evidence.
    var isDetectingProtocol: Bool {
        onBleQueue { !isRecordOnly && connectionSnapshot.readiness == .pending }
    }
    private var retainsLiveSession: Bool {
        promotedLiveSession || selectedRoute != nil || isDetectingProtocol
    }

    private func clearPromotedConnection() {
        selectedRoute = nil
        selectedProtocol = nil
        promotedLiveSession = false
    }
    private var subscribedCharacteristics: [BluetoothUuid: CBCharacteristic] = [:]
    private lazy var bluetoothWriteAdapter = CutoutSessionBluetoothWriteAdapter(
        makeCaptureReceipt: { [weak self] channel, bytes, writeID in
            guard let self else { return { _ in true } }
            let recordReceipt = self.captureRecorder.makeWriteReceiptRecorder(
                channel: channel,
                bytes: bytes,
                writeID: writeID
            )
            return { [weak self] disposition in
                guard let self else { return true }
                return self.acceptCaptureWrite(recordReceipt(disposition))
            }
        },
        recordWrite: { [weak self] channel, bytes in
            self?.record("write_without_response=\(channel.coreBluetoothUuid.uuidString) bytes=\(bytes.count)")
        },
        recordWriteWithResponse: { [weak self] channel, bytes in
            self?.record("write_with_response=\(channel.coreBluetoothUuid.uuidString) bytes=\(bytes.count)")
        }
    )
    private var pendingServiceDiscoveries = Set<CBUUID>()
    private var connectionGattInventory: [MobileGattFingerprintDto] = []
    private var suppressReconnect = false
    private var pendingReconnectToken: UInt64?
    private var pendingSavedConnect: (platformIdentifier: String, displayName: String?, generation: UInt64)?
    private var pendingSavedConnectGeneration: UInt64 = 0
    private var pendingSavedConnectTimeoutWorkItem: DispatchWorkItem?
    private let savedVehicleConnectTimeoutMilliseconds: UInt64
    private var admittedRetryTokenForPreparation: ConnectionAttemptToken?
    private let reconnectController: ConnectionReconnectController
    private let reconnectJitter: () -> Double
    private lazy var captureRecorder: any CutoutSessionCaptureRecording =
        injectedCaptureRecorder
        ?? CutoutSessionCaptureRecorder(
            clock: clock,
            wallClock: wallClock,
            database: databaseForCapturePublication,
            publish: { [weak self] event in self?.publishCaptureEvent(event) },
            onWriterCompletion: { [weak self] completion in
                guard let self else { return }
                self.onBleQueue { self.handleCaptureWriterCompletion(completion) }
            }
        )
    private var captureGeneration: CaptureGeneration? { captureRecorder.currentGeneration }
    private var captureProgressTimer: DispatchSourceTimer?
    #if DEBUG
        var captureDirectoryForTesting: URL?
        var captureFinishWriterGate: (() -> Void)? {
            get { captureRecorder.finishWriterGate }
            set { captureRecorder.finishWriterGate = newValue }
        }
    #endif
    private var bmsStorageSessionIdentifier = UUID().uuidString
    private let deviceDetectionSession: DeviceDetectionSession
    private let identificationProbeTransport: IdentificationProbeTransportCoordinator
    private var begodeProbeExpiryWorkItem: DispatchWorkItem?
    private var protocolDetectionExpiryWorkItem: DispatchWorkItem?
    private lazy var displayPublisher: any CutoutSessionDisplayPublishing =
        injectedDisplayPublisher
        ?? CutoutSessionDisplayPublisher(
            clock: clock,
            backgroundIntervalMilliseconds: rustSessionState.rideSessionSnapshot().staleAfterMs / 2,
            onDisplayStateChange: { [weak self] value in
                guard let self else { return }
                self.onDisplayStateChange?(self.displayStateWithLogicalRide(value))
            },
            onRecord: { [weak self] message in
                self?.onRecord?(message)
            }
        )
    private lazy var notificationEffects: CutoutSessionNotificationEffects =
        injectedNotificationEffects
        ?? CutoutSessionNotificationEffects(
            applyActions: { [weak self] actions in
                actions.compactMap { self?.applySessionAction($0) }
            },
            observeRideMapConnection: { [weak self] token, receivedAt, speedObservation in
                self?.observeRideMapConnection(
                    at: receivedAt, token: token, speedObservation: speedObservation)
            },
            persistBmsSamples: { [weak self] observations in
                self?.persistBmsSamples(observations)
            },
            reduceDisplayState: { state, snapshot, receivedAt, updateKind in
                switch updateKind {
                case .linkUp:
                    state.reducingLinkUpSnapshot(snapshot, receivedAt: receivedAt)
                case .notification:
                    state.reducing(snapshot: snapshot, receivedAt: receivedAt)
                }
            }
        )
    private lazy var locationEffects: CutoutSessionLocationEffects =
        injectedLocationEffects
        ?? CutoutSessionLocationEffects(
            recordCaptureUpdate: { [reference = WeakCutoutSessionCoreReference(self)] update in
                reference.value?.captureRecorder.recordLocationUpdate(update)
                    ?? CaptureLocationWriteResult(generation: nil, outcome: .accepted)
            },
            ingestRideMapUpdate: { [reference = WeakCutoutSessionCoreReference(self)] update in
                reference.value?.rideMapRecorder.ingestLocation(update)
            },
            handleCaptureResult: { [reference = WeakCutoutSessionCoreReference(self)] result in
                reference.value?.handleCaptureLocationWriteResult(result)
            }
        )
    private let rideMapStateForInitialization: MobileRideMapState?
    private lazy var rideMapRecorder: any CutoutSessionRideMapRecording = {
        guard let injectedRideMapRecorder else {
            let reference = WeakCutoutSessionCoreReference(self)
            return CutoutSessionRideMapRecorder(
                state: rideMapStateForInitialization,
                clock: clock,
                wallClock: wallClock,
                publishSnapshot: { snapshot in
                    guard let core = reference.value else { return }
                    core.cacheLogicalRideSnapshot(snapshot)
                    core.rideMapSnapshotPublisher.submit(snapshot)
                },
                publishDecisions: { batch in
                    reference.value?.submitRideMapDecisions(batch)
                },
                publishError: { error, context in
                    reference.value?.rideMapErrorPublisher.submit(
                        MobileRideMapErrorEvent(context: context, error: error)
                    )
                },
                publishAvailability: { initializationError, isReady in
                    reference.value?.publishRideMapAvailability(
                        initializationError: initializationError,
                        isReady: isReady
                    )
                },
                recordDiagnostic: { message in
                    reference.value?.recordRideMapDiagnostic(message)
                },
                onLocationDemandChanged: {
                    reference.value?.locationDemandPublisher.submit(true)
                }
            )
        }
        return injectedRideMapRecorder
    }()
    private lazy var rideMapSnapshotPublisher = CutoutMainQueueLatest<MobileRideMapSnapshotDto>(
        intervalMilliseconds: 333
    ) { [reference = WeakCutoutSessionCoreReference(self)] snapshot in
        reference.value?.publishRideMapSnapshot(snapshot)
    }
    private lazy var settingsPublisher = CutoutMainQueueLatest<DeviceSettings> {
        [reference = WeakCutoutSessionCoreReference(self)] value in
        guard let core = reference.value, core.presentationActive.withLock({ $0 }),
            core.connectionSnapshot.revision == value.connection.revision
        else { return }
        core.onSettingsChange?(value)
    }
    private struct BmsPresentation: Sendable {
        let generation: UInt64
        let value: BmsSnapshot?
    }
    private lazy var bmsPublisher = CutoutMainQueueLatest<BmsPresentation> {
        [reference = WeakCutoutSessionCoreReference(self)] presentation in
        guard let core = reference.value, core.presentationActive.withLock({ $0 }),
            core.connectionSnapshot.generation == presentation.generation
        else { return }
        core.onBmsSnapshotChange?(presentation.value)
    }
    private lazy var rideMapDecisionPublisher = CutoutMainQueueLatest<RideMapDecisionBatch>(
        intervalMilliseconds: 333
    ) { [reference = WeakCutoutSessionCoreReference(self)] batch in
        reference.value?.publishRideMapDecisions(batch)
    }
    // Durability failures must remain visible even when a later success replaces presentation.
    private lazy var rideMapErrorPublisher = CutoutMainQueueLatest<MobileRideMapErrorEvent> {
        [reference = WeakCutoutSessionCoreReference(self)] event in
        reference.value?.publishRideMapError(event.error, context: event.context)
    }
    // Acquisition demand must remain live when presentation is inactive.
    private lazy var locationDemandPublisher = CutoutMainQueueLatest<Bool> {
        [reference = WeakCutoutSessionCoreReference(self)] _ in
        reference.value?.publishRideMapAvailabilityOnMain()
    }
    @MainActor private lazy var phoneLocationAdapter: any CutoutSessionPhoneLocationAdapting =
        injectedPhoneLocationAdapter
        ?? CutoutSessionPhoneLocationAdapter(
            clock: clock,
            wallClock: wallClock,
            onSnapshot: { [reference = WeakCutoutSessionCoreReference(self)] snapshot, receivedAt in
                guard let self = reference.value else { return }
                self.phoneLocationSnapshot = snapshot
                self.phoneLocationReceivedAt = receivedAt
                self.publishPhoneLocationSnapshot(receivedAt: receivedAt)
            },
            onLocationUpdate: { [reference = WeakCutoutSessionCoreReference(self)] update in
                reference.value?.handlePhoneLocationUpdate(update)
            },
            onAvailabilityChange: { [reference = WeakCutoutSessionCoreReference(self)] in
                reference.value?.publishRideMapAvailabilityOnMain()
            }
        )
    @MainActor private lazy var rideMapPresentation = CutoutSessionRideMapPresentation(
        onSnapshot: { [weak self] snapshot in
            self?.publishOnMain { self?.onRideMapSnapshotChange?(snapshot) }
        },
        onDecision: { [weak self] snapshot, decision in
            self?.publishOnMain { self?.onRideMapDecisionChange?(snapshot, decision) }
        },
        onError: { [weak self] event in
            self?.publishOnMain { self?.onRideMapErrorChange?(event) }
        },
        onAvailability: { [weak self] availability in
            self?.publishOnMain { self?.onRideMapAvailabilityChange?(availability) }
        }
    )
    private var didResolveBluetoothRestoration = false
    #if DEBUG
        /// Immutable script facts for explicit Simulator fixture diagnostics; never queries transport/storage.
        public var uiTestScriptReadback: String {
            guard let testScript else { return "none" }
            return
                "\(testScript.candidate.platformIdentifier),startsLive=\(testScript.startsLive),bluetooth=\(testScript.initialBluetoothState)"
        }

        private let testScript: CutoutSessionTestScript?
        private var testOperationSink: CutoutSessionTestOperationSink?
        private var testScriptWorkItem: DispatchWorkItem?
        private var testScriptUpdateWorkItem: DispatchWorkItem?
        private var testProtocolNotificationTimer: DispatchSourceTimer?
        private var testScriptDidReconnect = false
    #endif

    deinit {
        vehicleKindRestoreTask?.cancel()
        vescDrivetrainRestore?.task.cancel()
        #if DEBUG
            testProtocolNotificationTimer?.cancel()
        #endif
        connectionDeadlineWorkItem?.cancel()
        protocolDetectionExpiryWorkItem?.cancel()
        pendingSavedConnectTimeoutWorkItem?.cancel()
        captureProgressTimer?.cancel()
    }

    /// Composes transport around a database handle opened off the main actor.
    public convenience init(rideMapState: MobileRideMapState) {
        self.init(
            clock: MonotonicClock(),
            rideMapState: rideMapState,
            database: RustPersistenceStore.shared
        )
    }

    public override convenience init() {
        let rideMapState =
            RustPersistenceStore.shared.map(MobileRideMapState.init(database:))
            ?? MobileRideMapState(storageUnavailable: "Rust ride database is unavailable")
        self.init(
            clock: MonotonicClock(),
            rideMapState: rideMapState,
            database: RustPersistenceStore.shared
        )
    }

    #if DEBUG
        public convenience init(
            testScript: CutoutSessionTestScript,
            suppressNativeLocation: Bool = false,
            rideMapState: MobileRideMapState? = nil,
            database: RideDatabaseHandle? = nil,
            selectedDeviceStore: DevicePickerSelectionStore = DevicePickerSelectionStore()
        ) {
            self.init(
                clock: MonotonicClock(),
                testScript: testScript,
                selectedDeviceStore: selectedDeviceStore,
                rideMapState: rideMapState,
                database: database,
                phoneLocationAdapter: suppressNativeLocation ? CutoutSessionInertPhoneLocationAdapter() : nil
            )
        }

        init(
            clock: MonotonicClock,
            testScript: CutoutSessionTestScript? = nil,
            reconnectScheduler: (any ConnectionReconnectScheduling)? = nil,
            reconnectJitter: @escaping () -> Double = { Double.random(in: 0...1) },
            selectedDeviceStore: DevicePickerSelectionStore = DevicePickerSelectionStore(),
            wallClock: @escaping @Sendable () -> Date = { Date() },
            rideMapState: MobileRideMapState? = nil,
            database: RideDatabaseHandle? = nil,
            notificationEffects: CutoutSessionNotificationEffects? = nil,
            locationEffects: CutoutSessionLocationEffects? = nil,
            captureRecorder: (any CutoutSessionCaptureRecording)? = nil,
            displayPublisher: (any CutoutSessionDisplayPublishing)? = nil,
            phoneLocationAdapter: (any CutoutSessionPhoneLocationAdapting)? = nil,
            rideMapRecorder: (any CutoutSessionRideMapRecording)? = nil,
            savedVehicleConnectTimeoutMilliseconds: UInt64 = 10_000,
            bleQueue: DispatchQueue = DispatchQueue(label: "io.cutout.corebluetooth")
        ) {
            let rustSessionState =
                database.map {
                    CutoutSessionStateHandle.withDatabase(database: $0)
                } ?? CutoutSessionStateHandle()
            self.rustSessionState = rustSessionState
            self.databaseForCapturePublication = database
            let deviceDetectionSession = DeviceDetectionSession(sessionState: rustSessionState)
            self.deviceDetectionSession = deviceDetectionSession
            self.identificationProbeTransport = IdentificationProbeTransportCoordinator(
                detectionSession: deviceDetectionSession
            )
            self.clock = clock
            self.wallClock = wallClock
            self.rideMapStateForInitialization = rideMapState
            self.bleQueue = bleQueue
            self.testScript = testScript
            self.captureDirectoryForTesting = testScript.map { _ in FileManager.default.temporaryDirectory }
            self.reconnectController = ConnectionReconnectController(
                scheduler: reconnectScheduler ?? DispatchQueueReconnectScheduler(queue: bleQueue))
            self.reconnectJitter = reconnectJitter
            self.selectedDeviceStore = selectedDeviceStore
            self.injectedNotificationEffects = notificationEffects
            self.injectedLocationEffects = locationEffects
            self.injectedCaptureRecorder = captureRecorder
            self.injectedDisplayPublisher = displayPublisher
            self.injectedPhoneLocationAdapter = phoneLocationAdapter
            self.injectedRideMapRecorder = rideMapRecorder
            self.savedVehicleConnectTimeoutMilliseconds = savedVehicleConnectTimeoutMilliseconds
            super.init()
            bleQueue.setSpecific(key: bleQueueKey, value: ())
        }
    #else
        init(
            clock: MonotonicClock,
            selectedDeviceStore: DevicePickerSelectionStore = DevicePickerSelectionStore(),
            wallClock: @escaping @Sendable () -> Date = { Date() },
            rideMapState: MobileRideMapState? = nil,
            database: RideDatabaseHandle? = nil
        ) {
            let rustSessionState =
                database.map {
                    CutoutSessionStateHandle.withDatabase(database: $0)
                } ?? CutoutSessionStateHandle()
            self.rustSessionState = rustSessionState
            self.databaseForCapturePublication = database
            let deviceDetectionSession = DeviceDetectionSession(sessionState: rustSessionState)
            self.deviceDetectionSession = deviceDetectionSession
            self.identificationProbeTransport = IdentificationProbeTransportCoordinator(
                detectionSession: deviceDetectionSession
            )
            self.clock = clock
            self.wallClock = wallClock
            let bleQueue = DispatchQueue(label: "io.cutout.corebluetooth")
            self.bleQueue = bleQueue
            self.rideMapStateForInitialization = rideMapState
            self.reconnectController = ConnectionReconnectController(
                scheduler: DispatchQueueReconnectScheduler(queue: bleQueue))
            self.reconnectJitter = { Double.random(in: 0...1) }
            self.selectedDeviceStore = selectedDeviceStore
            self.injectedNotificationEffects = nil
            self.injectedLocationEffects = nil
            self.injectedCaptureRecorder = nil
            self.injectedDisplayPublisher = nil
            self.injectedPhoneLocationAdapter = nil
            self.injectedRideMapRecorder = nil
            self.savedVehicleConnectTimeoutMilliseconds = 10_000
            super.init()
            bleQueue.setSpecific(key: bleQueueKey, value: ())
        }
    #endif

    @MainActor
    public func start() {
        // Own native publication bridges before recorder callbacks can arrive.
        _ = displayPublisher
        _ = rideMapSnapshotPublisher
        _ = rideMapDecisionPublisher
        _ = settingsPublisher
        _ = bmsPublisher
        _ = rideMapErrorPublisher
        _ = locationDemandPublisher
        // Initialize immutable recording sinks before the location owner can call them.
        _ = captureRecorder
        _ = rideMapRecorder
        _ = locationEffects
        phoneLocationAdapter.start()
        let queue = bleQueue
        let reference = WeakCutoutSessionCoreReference(self)
        rideMapRecorder.start {
            queue.async {
                guard let core = reference.value else { return }
                core.observeRideMapConnection(at: core.clock.now(), token: core.connectionSnapshot.token)
            }
        }
        publishRideMapAvailabilityOnMain()
        #if DEBUG
            if let testScript {
                publishOnMain { self.onBluetoothRestorationResolved?(nil) }
                start(testScript: testScript)
                return
            }
        #endif
        return onBleQueue {
            guard central == nil else {
                return
            }
            #if os(iOS)
                central = CBCentralManager(
                    delegate: self,
                    queue: bleQueue,
                    options: CoreBluetoothRestorationPolicy.centralManagerOptions
                )
            #else
                central = CBCentralManager(delegate: self, queue: bleQueue)
            #endif
        }
    }

    func observeAdvertisement(_ advertisement: CoreBluetoothAdvertisement) {
        onBleQueue {
            let advertisement = advertisement.withVescNordicUartFallbackName()
            let snapshot = rustSessionState.observeDiscovery(observation: DiscoveryObservation(advertisement))
            storedScanState = DevicePickerScanState(status: .scanning, discoverySnapshot: snapshot)
            publishScanState()
            fulfillPendingSavedConnectIfMatching(advertisement: advertisement, snapshot: snapshot)
        }
    }

    @discardableResult
    public func connectSavedVehicle(platformIdentifier: String, displayName: String? = nil) -> Bool {
        let trimmedIdentifier = platformIdentifier.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedIdentifier.isEmpty else { return false }
        #if DEBUG
            if let testScript {
                return onBleQueue {
                    connectSavedVehicle(
                        testScript: testScript,
                        platformIdentifier: trimmedIdentifier,
                        displayName: displayName
                    )
                }
            }
        #endif
        return onBleQueue {
            guard rustSessionState.captureLifecycleSnapshot().canPair else { return false }
            cancelPendingSavedConnect()

            if let connected = connectIfDiscoveredOrRetrievedOnBleQueue(
                platformIdentifier: trimmedIdentifier,
                fallbackName: displayName
            ) {
                return connected
            }

            if let central {
                switch central.state {
                case .unauthorized, .poweredOff, .unsupported:
                    return false
                case .unknown, .resetting, .poweredOn:
                    break
                @unknown default:
                    break
                }
            }

            if connectionAttempt != nil || peripheral != nil {
                let sameTarget =
                    connectionAttempt?.token.platformIdentifier == trimmedIdentifier
                    || peripheral?.identifier.uuidString == trimmedIdentifier
                let stagedVescBoardProfile = sameTarget ? vescBoardProfile : nil
                let stagedChargeEstimateProfile = sameTarget ? chargeEstimateProfile : nil
                disconnectAndScanOnBleQueue()
                if sameTarget {
                    vescBoardProfile = stagedVescBoardProfile
                    chargeEstimateProfile = stagedChargeEstimateProfile
                }
            }

            queuePendingSavedConnectOnBleQueue(
                platformIdentifier: trimmedIdentifier,
                displayName: displayName
            )
            return true
        }
    }

    private func connectIfDiscoveredOrRetrievedOnBleQueue(
        platformIdentifier: String,
        fallbackName: String?
    ) -> Bool? {
        assertOnBleQueue()
        let identifier = CoreBluetoothPeripheralIdentifier(platformIdentifier)
        if let peripheral = discoveredPeripherals[identifier] {
            let snapshot = rustSessionState.selectDiscoveredPlatform(platformIdentifier: platformIdentifier)
            let advertisement =
                snapshot.advertisement(platformIdentifier: platformIdentifier)
                ?? CoreBluetoothAdvertisement(
                    peripheralIdentifier: identifier,
                    localName: peripheral.name ?? fallbackName,
                    advertisedServiceUuids: (peripheral.services ?? [])
                        .compactMap { BluetoothUuid(coreBluetoothUuid: $0.uuid) }
                ).withVescNordicUartFallbackName()
            return connectForProtocolDetection(to: peripheral, using: advertisement)
        }

        if let central,
            central.state == .poweredOn,
            let uuid = UUID(uuidString: platformIdentifier),
            let retrieved = central.retrievePeripherals(withIdentifiers: [uuid]).first
        {
            let advertisement = CoreBluetoothAdvertisement(
                peripheralIdentifier: identifier,
                localName: retrieved.name ?? fallbackName,
                advertisedServiceUuids: (retrieved.services ?? [])
                    .compactMap { BluetoothUuid(coreBluetoothUuid: $0.uuid) }
            ).withVescNordicUartFallbackName()
            _ = rustSessionState.observeDiscovery(observation: DiscoveryObservation(advertisement))
            _ = rustSessionState.selectDiscoveredPlatform(platformIdentifier: platformIdentifier)
            discoveredPeripherals[identifier] = retrieved
            return connectForProtocolDetection(to: retrieved, using: advertisement)
        }

        return nil
    }

    private func queuePendingSavedConnectOnBleQueue(
        platformIdentifier: String,
        displayName: String?
    ) {
        assertOnBleQueue()
        cancelPendingSavedConnect()
        pendingSavedConnectGeneration &+= 1
        let generation = pendingSavedConnectGeneration
        pendingSavedConnect = (
            platformIdentifier: platformIdentifier,
            displayName: displayName,
            generation: generation
        )
        cancelPendingReconnect()
        if let central, central.state == .poweredOn {
            if !central.isScanning {
                central.scanForPeripherals(
                    withServices: CoreBluetoothScanPolicy.aeroFalcon.coreBluetoothServiceUuids
                )
                record("central_scan=\(central.isScanning)")
            }
            storedScanState = DevicePickerScanState(
                status: .scanning,
                discoverySnapshot: rustSessionState.discoverySnapshot()
            )
            publishScanState()
        }
        if case .failed = phase {
            setPhase(.scanning)
        }
        let timeout = DispatchWorkItem { [weak self] in
            guard let self,
                let pending = self.pendingSavedConnect,
                pending.generation == generation,
                pending.platformIdentifier == platformIdentifier
            else { return }
            self.cancelPendingSavedConnect()
            self.setPhase(.failed(.connectFailed("Device is no longer available")))
        }
        pendingSavedConnectTimeoutWorkItem = timeout
        bleQueue.asyncAfter(
            deadline: .now() + .milliseconds(Int(clamping: savedVehicleConnectTimeoutMilliseconds)),
            execute: timeout
        )
    }

    private func fulfillPendingSavedConnectIfMatching(
        advertisement: CoreBluetoothAdvertisement,
        snapshot: DiscoverySnapshot
    ) {
        assertOnBleQueue()
        guard let pending = pendingSavedConnect,
            pending.platformIdentifier == advertisement.peripheralIdentifier.rawValue,
            let peripheral = discoveredPeripherals[advertisement.peripheralIdentifier]
        else { return }
        cancelPendingSavedConnect()
        let selected = rustSessionState.selectDiscoveredPlatform(platformIdentifier: pending.platformIdentifier)
        let resolvedAdvertisement =
            selected.advertisement(platformIdentifier: pending.platformIdentifier)
            ?? snapshot.advertisement(platformIdentifier: pending.platformIdentifier)
            ?? advertisement
        if !connectForProtocolDetection(to: peripheral, using: resolvedAdvertisement) {
            setPhase(.failed(.connectFailed("Device is no longer available")))
        }
    }

    private func cancelPendingSavedConnect() {
        assertOnBleQueue()
        pendingSavedConnectTimeoutWorkItem?.cancel()
        pendingSavedConnectTimeoutWorkItem = nil
        pendingSavedConnect = nil
        pendingSavedConnectGeneration &+= 1
    }

    @discardableResult
    public func pair(platformIdentifier: String) -> Bool {
        #if DEBUG
            if let testScript {
                return onBleQueue {
                    cancelPendingSavedConnect()
                    return pair(testScript: testScript, platformIdentifier: platformIdentifier)
                }
            }
        #endif
        return onBleQueue {
            cancelPendingSavedConnect()
            let identifier = CoreBluetoothPeripheralIdentifier(platformIdentifier)
            let snapshot = rustSessionState.selectDiscoveredPlatform(platformIdentifier: platformIdentifier)
            let advertisement = snapshot.advertisement(platformIdentifier: platformIdentifier)
            guard let peripheral = discoveredPeripherals[identifier], let advertisement else {
                return false
            }
            return connectForProtocolDetection(to: peripheral, using: advertisement)
        }
    }

    @discardableResult
    public func pair(platformIdentifier: String, model: ElectricUnicycleModel) -> Bool {
        #if DEBUG
            if let testScript {
                return onBleQueue {
                    cancelPendingSavedConnect()
                    return pair(testScript: testScript, platformIdentifier: platformIdentifier, model: model)
                }
            }
        #endif
        return onBleQueue {
            cancelPendingSavedConnect()
            let identifier = CoreBluetoothPeripheralIdentifier(platformIdentifier)
            let snapshot = rustSessionState.selectDiscoveredPlatform(platformIdentifier: platformIdentifier)
            guard let peripheral = discoveredPeripherals[identifier],
                let advertisement = snapshot.advertisement(platformIdentifier: platformIdentifier)
            else { return false }
            return connectForProtocolDetection(to: peripheral, using: advertisement)
        }
    }

    @discardableResult
    public func probe(platformIdentifier: String) -> Bool {
        #if DEBUG
            if let testScript {
                return onBleQueue {
                    cancelPendingSavedConnect()
                    return pair(testScript: testScript, platformIdentifier: platformIdentifier)
                }
            }
        #endif
        return onBleQueue {
            cancelPendingSavedConnect()
            let identifier = CoreBluetoothPeripheralIdentifier(platformIdentifier)
            let snapshot = rustSessionState.selectDiscoveredPlatform(platformIdentifier: platformIdentifier)
            guard
                let peripheral = discoveredPeripherals[identifier],
                let advertisement = snapshot.advertisement(platformIdentifier: platformIdentifier)
            else {
                return false
            }
            return connectForProtocolDetection(to: peripheral, using: advertisement)
        }
    }

    @discardableResult
    public func recordOnly(platformIdentifier: String, note: String? = nil, annotations: [String] = []) -> Bool {
        #if DEBUG
            if let testScript {
                guard platformIdentifier == testScript.candidate.platformIdentifier else { return false }
                if testScript.startsLive {
                    return onBleQueue {
                        let snapshot = rustSessionState.connectionAttemptSnapshot()
                        guard let token = snapshot.token,
                            token.platformIdentifier == platformIdentifier,
                            snapshot.transport == .connected,
                            snapshot.readiness == .verified,
                            rustSessionState.verifiedConnectionAttemptIsCurrent(token: token)
                        else { return false }
                        return startBorrowedManualCapture(
                            token: token, note: note, annotations: annotations, evidence: "simulator_fixture"
                        )
                    }
                }
                return onBleQueue {
                    guard rustSessionState.captureLifecycleSnapshot().canStart else { return false }
                    isRecordOnly = true
                    guard
                        startCapture(
                            reason: note ?? "record-only", annotations: annotations,
                            evidence: "simulator_fixture", origin: .manual,
                            transportOwnership: .borrowed
                        )
                    else {
                        isRecordOnly = false
                        return false
                    }
                    publishCaptureProgress()
                    return true
                }
            }
        #endif
        return onBleQueue {
            if let active = connectionAttempt, active.peripheral.state != .disconnected {
                guard active.token.platformIdentifier == platformIdentifier,
                    active.peripheral.state == .connected,
                    rustSessionState.connectionAttemptIsCurrent(token: active.token)
                else { return false }
                return startBorrowedManualCapture(
                    token: active.token, note: note, annotations: annotations, evidence: "hardware_tested"
                )
            }
            let identifier = CoreBluetoothPeripheralIdentifier(platformIdentifier)
            cancelPendingSavedConnect()
            let snapshot = rustSessionState.selectDiscoveredPlatform(platformIdentifier: platformIdentifier)
            guard
                let peripheral = discoveredPeripherals[identifier],
                let advertisement = snapshot.advertisement(platformIdentifier: platformIdentifier)
            else {
                return false
            }
            return connectRecordOnly(to: peripheral, using: advertisement, note: note, annotations: annotations)
        }
    }

    /// Starts a manual writer on the BLE owner without taking ownership of its live connection.
    private func startBorrowedManualCapture(
        token: ConnectionAttemptToken,
        note: String?,
        annotations: [String],
        evidence: String
    ) -> Bool {
        guard rustSessionState.captureLifecycleSnapshot().canStart,
            rustSessionState.connectionAttemptSnapshot().token == token
        else { return false }
        let captureAnnotations =
            ["route=record_only"] + annotations
            + (note.map { [pevcapAnnotation(key: "user_note", value: $0)] } ?? [])
        guard
            startCapture(
                reason: note ?? "record-only",
                annotations: captureAnnotations,
                evidence: evidence,
                origin: .manual,
                transportOwnership: .borrowed,
                connectionAttempt: token
            )
        else { return false }
        _ = acceptCaptureWrite(recordCaptureLinkUp())
        publishCaptureProgress()
        return true
    }

    @discardableResult
    public func annotateCapture(label: String) -> Bool {
        annotateCapture(key: "capture_label", value: label)
    }

    /// Applies a complete label transition to the writer that owns this generation.
    public func changeCaptureLabel(
        generation: CaptureGeneration, action: MobileCaptureLabelActionDto
    ) throws -> [MobileCaptureLabelDto] {
        try onBleQueue {
            Result {
                guard captureGeneration == generation, captureRecorder.hasWriter else {
                    throw MobileCaptureAnnotationError.NotRecording
                }
                return try captureRecorder.changeLabel(action)
            }
        }.get()
    }

    public func recordCaptureSettingsObservation(
        generation: CaptureGeneration, draft: MobileCaptureSettingsDraftDto
    ) async throws -> MobileCaptureSettingsObservationDto {
        let write = try onBleQueue {
            Result {
                guard captureGeneration == generation, captureRecorder.hasWriter else {
                    throw MobileCaptureResearchError.NotRecording
                }
                return try captureRecorder.settingsObservationWriter()
            }
        }.get()
        return try await Task.detached(priority: .userInitiated) { try write(draft) }.value
    }

    public func captureSettingsReadbackBatch(
        generation: CaptureGeneration, requests: [MobileCaptureResearchReadbackRequestDto]
    ) async throws -> [MobileCaptureResearchReadbackDto] {
        let read = try onBleQueue {
            Result {
                guard captureGeneration == generation, captureRecorder.hasWriter else {
                    throw MobileCaptureResearchError.NotRecording
                }
                return try captureRecorder.settingsReadbackBatchReader()
            }
        }.get()
        return try await Task.detached(priority: .userInitiated) { try read(requests) }.value
    }

    public func captureSettingsObservations(generation: CaptureGeneration) throws
        -> [MobileCaptureSettingsObservationDto]
    {
        try onBleQueue {
            Result {
                guard captureGeneration == generation, captureRecorder.hasWriter else {
                    throw MobileCaptureResearchError.NotRecording
                }
                return try captureRecorder.settingsObservations()
            }
        }.get()
    }

    @discardableResult
    public func annotateCapture(key: String, value: String) -> Bool {
        onBleQueue {
            let annotation = pevcapAnnotation(key: key, value: value)
            guard captureRecorder.hasWriter else { return false }
            let outcome = captureRecorder.addAnnotation(annotation)
            guard acceptCaptureWrite(outcome) else { return false }
            record(annotation)
            return true
        }
    }

    public nonisolated(nonsending) func flushCapture() async -> Bool {
        await flushCaptureReceipt().decision == .continue
    }

    private struct CaptureFlushReceipt {
        let outcome: MobileCaptureFlushOutcomeDto
        let decision: MobileCaptureWriteDecisionDto
    }

    private nonisolated(nonsending) func flushCaptureReceipt() async -> CaptureFlushReceipt {
        if DispatchQueue.getSpecific(key: bleQueueKey) != nil {
            return flushCaptureOnBleQueue()
        }
        let queuedAt = clock.now()
        return await withCheckedContinuation { continuation in
            let workItem = DispatchWorkItem(qos: .default, flags: .enforceQoS) { [self] in
                let result = flushCaptureOnBleQueue()
                let waitMilliseconds = clock.now().elapsed(since: queuedAt).rawValue
                if waitMilliseconds > 0 {
                    record("ble_queue_wait_ms=\(waitMilliseconds)")
                }
                continuation.resume(returning: result)
            }
            bleQueue.async(execute: workItem)
        }
    }

    private func flushCaptureOnBleQueue() -> CaptureFlushReceipt {
        guard captureRecorder.hasWriter, let generation = captureGeneration else {
            return CaptureFlushReceipt(outcome: .rejected, decision: .rejected)
        }
        let outcome: MobileCaptureFlushOutcomeDto
        #if DEBUG
            outcome = testScript?.flushCaptureSucceeds == false ? .rejected : captureRecorder.flushWriter()
        #else
            outcome = captureRecorder.flushWriter()
        #endif
        let decision = rustSessionState.applyCaptureFlushOutcome(generation: generation.dto, outcome: outcome)
        if decision != .continue {
            publishCaptureProgress()
        }
        return CaptureFlushReceipt(outcome: outcome, decision: decision)
    }

    /// Rust admits the save; native code performs the flush and releases only its owned transport.
    public nonisolated(nonsending) func finishCapture() async -> Bool {
        guard
            let token = onBleQueue({
                guard let generation = captureGeneration,
                    let token = rustSessionState.beginCaptureFinish(generation: generation.dto)
                else { return Optional<MobileCaptureFinishTokenDto>.none }
                publishCaptureProgress()
                return token
            })
        else { return false }
        let receipt = await flushCaptureReceipt()
        return onBleQueue {
            let disposition = rustSessionState.finishCaptureFlush(token: token, outcome: receipt.outcome)
            switch disposition {
            case .rejected:
                publishCaptureProgress()
                return false
            case .writerOnly:
                finishCaptureWriter()
                #if DEBUG
                    if testScript != nil, connectionSnapshot.token == nil {
                        isRecordOnly = false
                        publishConnectionSnapshot()
                    }
                #endif
            case .releaseOwnedTransport(let ownedAttempt):
                // Recheck at the native boundary so a replacement link is never closed.
                guard connectionSnapshot.token == ownedAttempt else {
                    finishCaptureWriter()
                    return true
                }
                disconnectAndScanOnBleQueue()
            }
            return true
        }
    }

    /// Persists diagnostics consent off Main and retires only its automatic writer on the BLE owner.
    public func setAutomaticDiagnosticRecordingEnabled(_ enabled: Bool) async throws {
        let state = rustSessionState
        let withdrawal = try await Task.detached(priority: .userInitiated) {
            try state.setAutomaticDiagnosticRecordingEnabled(enabled: enabled)
        }.value
        guard let withdrawal else { return }
        onBleQueue {
            guard captureGeneration?.dto == withdrawal else { return }
            // Finish retained evidence; the connection and ride have independent ownership.
            finishCaptureWriter()
        }
    }

    public func disconnectAndScan() {
        onBleQueue { disconnectAndScanOnBleQueue() }
    }

    @discardableResult
    public func disconnectAndScan(expectedGeneration: UInt64) -> Bool {
        onBleQueue {
            guard rustSessionState.connectionAttemptSnapshot().generation == expectedGeneration else {
                return false
            }
            disconnectAndScanOnBleQueue()
            return true
        }
    }

    public func submitDeviceSetting(token: ConnectionAttemptToken, id: DeviceSettingID, value: DeviceSettingValue)
        throws
    {
        try onBleQueue {
            Result {
                guard let owner = liveOwner, owner.token == token else {
                    throw DeviceSettingSubmissionError.ConnectionUnavailable
                }
                _ = try owner.submitSetting(id, value: value, at: clock.now())
            }
        }.get()
    }

    public func submitDeviceAction(token: ConnectionAttemptToken, id: DeviceActionID) throws {
        try onBleQueue {
            Result {
                guard let owner = liveOwner, owner.token == token else {
                    throw DeviceActionSubmissionError.ConnectionUnavailable
                }
                _ = try owner.submitAction(id, at: clock.now())
            }
        }.get()
    }

    public func observePhoneDriveContacts(
        token: ConnectionAttemptToken, generation: UInt64, contacts: MobilePhoneDriveContactsDto, observedAtMs: UInt64
    ) -> MobilePhoneDriveSnapshotDto {
        onBleQueue {
            guard let owner = liveOwner, owner.token == token else {
                return rustSessionState.phoneDriveSnapshot()
            }
            return owner.observePhoneDriveContacts(
                generation: generation, contacts: contacts, observedAtMs: observedAtMs)
        }
    }

    public func activatePhoneDrive(
        token: ConnectionAttemptToken, expectedInputGeneration: UInt64
    ) throws -> MobilePhoneDriveSnapshotDto {
        try onBleQueue {
            Result {
                guard let owner = liveOwner, owner.token == token else {
                    throw DeviceSettingSubmissionError.ConnectionUnavailable
                }
                return try owner.activatePhoneDrive(expectedInputGeneration: expectedInputGeneration)
            }
        }.get()
    }

    public func cancelPhoneDrive(reason: MobilePhoneDriveCancelReasonDto) -> MobilePhoneDriveSnapshotDto {
        onBleQueue {
            if let owner = liveOwner { return owner.cancelPhoneDrive(reason) }
            return rustSessionState.cancelPhoneDriveAt(reason: reason, monotonicMs: clock.now().rawValue)
        }
    }
    /// Attempts the generic trip-meter reset action for a new ride when the
    /// selected device profile exposes that capability.
    ///
    /// The wheel has no completion readback for this action, so this reports only
    /// whether the command was accepted by the live transport.
    @discardableResult
    public func resetTripMeterForNewRide(token: ConnectionAttemptToken) -> Bool {
        onBleQueue {
            guard let owner = liveOwner, owner.token == token else { return false }
            do {
                _ = try owner.submitAction(.resetTripMeter, at: clock.now())
                record("trip_meter_reset_on_new_ride=submitted")
                return true
            } catch {
                record("trip_meter_reset_on_new_ride=failed")
                return false
            }
        }
    }

    public func setDeviceControlsValidation(token: ConnectionAttemptToken, authorized: Bool) throws {
        try onBleQueue {
            Result {
                guard let owner = liveOwner, owner.token == token else {
                    throw DeviceSettingSubmissionError.ConnectionUnavailable
                }
                try owner.setValidationAuthorization(authorized, at: clock.now())
            }
        }.get()
    }

    /// Configures the Rust-owned charge estimate profile for the active or next connection.
    public func configureChargeEstimate(profile: ChargeEstimateProfile) {
        onBleQueue {
            chargeEstimateProfile = profile
            liveOwner?.configureChargeEstimate(profile: profile)
        }
    }

    /// Removes the charge estimate profile for the active connection.
    public func clearChargeEstimateProfile() {
        onBleQueue {
            chargeEstimateProfile = nil
            liveOwner?.clearChargeEstimateProfile()
        }
    }

    /// Configures the board and battery facts selected for the next VESC connection.
    public func configureVescBoard(profile: VescBoardProfile) {
        onBleQueue {
            vescBoardProfile = profile
        }
    }

    /// Removes the selected VESC board and battery facts.
    public func clearVescBoardProfile() {
        onBleQueue {
            vescBoardProfile = nil
        }
    }

    /// Saves a user choice for the captured attempt; Rust retains application and Ride admission policy.
    public func selectVehicleKind(
        _ kind: MobileVehicleKindDto, token: ConnectionAttemptToken
    ) async throws -> MobileDeviceSessionSnapshotDto {
        guard let updatedAt = unixMilliseconds(for: wallClock()) else {
            throw DeviceVehicleSelectionError.invalidTimestamp
        }
        let state = rustSessionState
        let snapshot = try await Task.detached(priority: .userInitiated) {
            try state.selectConnectionVehicleKind(token: token, kind: kind, updatedAtMs: updatedAt)
        }.value
        await publishDeviceStateAfterStorage(token: token)
        return snapshot
    }

    /// Loads the captured connection's geometry after its automatic restore effect has settled.
    public func loadVescDrivetrain(token: ConnectionAttemptToken) async throws -> MobileVescDrivetrainDraft? {
        let restore = onBleQueue { vescDrivetrainRestore?.token == token ? vescDrivetrainRestore?.task : nil }
        await restore?.value
        try Task<Never, Never>.checkCancellation()
        let state = rustSessionState
        let restored = try await Task.detached(priority: .utility) {
            try state.restoreConnectionVescDrivetrain(token: token)
        }.value
        await publishDeviceStateAfterStorage(token: token)
        return restored
    }

    /// Rust validates and persists the draft; new geometry applies to future real measurements.
    public func saveVescDrivetrain(
        _ draft: MobileVescDrivetrainDraft, token: ConnectionAttemptToken
    ) async throws -> MobileVescDrivetrainDraft {
        guard let updatedAt = unixMilliseconds(for: wallClock()) else {
            throw DeviceVehicleSelectionError.invalidTimestamp
        }
        let state = rustSessionState
        let saved = try await Task.detached(priority: .userInitiated) {
            try state.saveConnectionVescDrivetrain(token: token, draft: draft, updatedAtMs: updatedAt)
        }.value
        await publishDeviceStateAfterStorage(token: token)
        return saved
    }

    private func publishDeviceStateAfterStorage(token: ConnectionAttemptToken) async {
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            let work = DispatchWorkItem { [self] in
                if rustSessionState.connectionAttemptIsCurrent(token: token) {
                    publishConnectionSnapshot()
                    refreshCanonicalDeviceTelemetry(token: token)
                    publishDisplayState()
                }
                continuation.resume(returning: ())
            }
            bleQueue.async(execute: work)
        }
    }

    /// Replaces the presentation from Rust facts without recording a new observation.
    private func refreshCanonicalDeviceTelemetry(token: ConnectionAttemptToken) {
        assertOnBleQueue()
        guard let canonical = rustSessionState.connectionTelemetrySnapshot(token: token) else { return }
        let snapshot = TelemetrySnapshot(canonical, chargeEstimate: displayState.telemetry?.chargeEstimate)
        displayState = RideDisplayState(
            speed: SpeedReadout(snapshot: snapshot),
            telemetry: snapshot,
            notificationCount: displayState.notificationCount,
            lastUpdate: displayState.lastUpdate,
            logicalRide: displayState.logicalRide
        )
    }

    private func restoreUserVehicleKind(for token: ConnectionAttemptToken) {
        assertOnBleQueue()
        vescDrivetrainRestore?.task.cancel()
        vescDrivetrainRestore = nil
        vehicleKindRestoreTask?.cancel()
        let store = selectedDeviceStore
        let queue = bleQueue
        let reference = WeakCutoutSessionCoreReference(self)
        vehicleKindRestoreTask = Task<Void, Never> {
            await Self.loadAndRestoreVehicleKind(store: store, token: token, queue: queue, reference: reference)
        }
    }

    private static func loadAndRestoreVehicleKind(
        store: DevicePickerSelectionStore,
        token: ConnectionAttemptToken,
        queue: DispatchQueue,
        reference: WeakCutoutSessionCoreReference
    ) async {
        do {
            try Task<Never, Never>.checkCancellation()
            let kind: MobileVehicleKindDto? = try await store.loadUserVehicleKind(for: token.platformIdentifier)
            try Task<Never, Never>.checkCancellation()
            await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
                let work = DispatchWorkItem {
                    defer { continuation.resume(returning: ()) }
                    guard let core = reference.value else { return }
                    if let kind,
                        core.rustSessionState.restoreConnectionVehicleKind(token: token, kind: kind)
                    {
                        core.publishConnectionSnapshot()
                    }
                }
                queue.async(execute: work)
            }
        } catch is CancellationError {
            return
        } catch {
            let work = DispatchWorkItem {
                guard let core = reference.value,
                    core.rustSessionState.connectionAttemptIsCurrent(token: token)
                else { return }
                core.record("vehicle_kind_restore_failed=storage_unavailable")
            }
            queue.async(execute: work)
        }
    }

    /// Waits for the current restore effect, including its attempt-scoped application on the BLE owner.
    func waitForVehicleKindRestoration() async {
        let restore = onBleQueue { vehicleKindRestoreTask }
        await restore?.value
    }

    private func restoreVescDrivetrainIfNeeded(_ snapshot: MobileDeviceSessionSnapshotDto) {
        guard snapshot.identity?.protocol == .vesc,
            snapshot.identity?.vescApplication == .absent,
            let token = snapshot.connection.token,
            vescDrivetrainRestore?.token != token
        else { return }
        vescDrivetrainRestore?.task.cancel()
        let state = rustSessionState
        let queue = bleQueue
        let reference = WeakCutoutSessionCoreReference(self)
        let task = Task<Void, Never> {
            await Self.restoreVescDrivetrain(state: state, token: token, queue: queue, reference: reference)
        }
        vescDrivetrainRestore = (token, task)
    }

    private static func restoreVescDrivetrain(
        state: CutoutSessionStateHandle,
        token: ConnectionAttemptToken,
        queue: DispatchQueue,
        reference: WeakCutoutSessionCoreReference
    ) async {
        do {
            try Task<Never, Never>.checkCancellation()
            let restored: MobileVescDrivetrainDraft? = try await Task.detached(priority: .utility) {
                try state.restoreConnectionVescDrivetrain(token: token)
            }.value
            try Task<Never, Never>.checkCancellation()
            guard restored != nil else { return }
            await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
                let work = DispatchWorkItem {
                    defer { continuation.resume(returning: ()) }
                    guard let core = reference.value,
                        core.rustSessionState.connectionAttemptIsCurrent(token: token)
                    else { return }
                    core.publishConnectionSnapshot()
                    core.refreshCanonicalDeviceTelemetry(token: token)
                    core.publishDisplayState()
                }
                queue.async(execute: work)
            }
        } catch is CancellationError {
            return
        } catch {
            let work = DispatchWorkItem {
                guard let core = reference.value,
                    core.rustSessionState.connectionAttemptIsCurrent(token: token)
                else { return }
                core.record("vesc_drivetrain_restore_failed=not_applied")
            }
            queue.async(execute: work)
        }
    }

    #if DEBUG
        private func start(testScript: CutoutSessionTestScript) {
            onBleQueue {
                testScriptWorkItem?.cancel()
                testScriptUpdateWorkItem?.cancel()
                testScriptDidReconnect = false
                testOperationSink = nil
                liveOwner = nil
                displayState = RideDisplayState()
                publishDisplayState()
                switch testScript.initialBluetoothState {
                case .scanning:
                    break
                case .unavailable:
                    storedScanState = DevicePickerScanState(status: .bluetoothUnavailable, rows: [])
                    publishScanState()
                    setPhase(.bluetoothUnavailable(rawState: 4))
                    return
                case .permissionDenied:
                    storedScanState = .permissionDenied
                    publishScanState()
                    setPhase(.bluetoothPermissionDenied)
                    return
                }
                storedScanState = DevicePickerScanState(status: .idle, rows: [testScript.candidate.pickerRow])
                publishScanState()
                setPhase(.scanning)
                if testScript.startsLive {
                    _ = pair(testScript: testScript, platformIdentifier: testScript.candidate.platformIdentifier)
                }
            }
        }

        private func connectSavedVehicle(
            testScript: CutoutSessionTestScript,
            platformIdentifier: String,
            displayName: String?
        ) -> Bool {
            guard rustSessionState.captureLifecycleSnapshot().canPair else { return false }
            cancelPendingSavedConnect()
            if platformIdentifier == testScript.candidate.platformIdentifier,
                storedScanState.rows.contains(where: { $0.id == platformIdentifier })
            {
                return pair(testScript: testScript, platformIdentifier: platformIdentifier)
            }
            queuePendingSavedConnectOnBleQueue(
                platformIdentifier: platformIdentifier,
                displayName: displayName
            )
            return true
        }

        private func pair(
            testScript: CutoutSessionTestScript,
            platformIdentifier: String,
            model: ElectricUnicycleModel? = nil
        ) -> Bool {
            guard platformIdentifier == testScript.candidate.platformIdentifier else { return false }
            let route: DevicePickerConnectionRoute?
            let candidateModel: ElectricUnicycleModel?
            let detectedProtocol = testScript.candidate.protocolFamily
            switch testScript.candidate.support {
            case .supported(let supportedRoute, let supportedModel):
                if supportedRoute == nil && detectedProtocol?.allowsRoutelessAdmission != true {
                    return false
                }
                route = supportedRoute
                candidateModel = supportedModel
            case .probeRecommended:
                guard case .supported(let detectedRoute, let detectedModel) = testScript.detectedSupport,
                    let detectedRoute
                else { return false }
                route = detectedRoute
                candidateModel = detectedModel
            case .unknownRecordable, .knownUnsupported, .ambiguous, .conflicting,
                .rejectedNoise, .manualEntry, .unsupported:
                return false
            }
            let selectedModel = model ?? candidateModel
            if route == .electricUnicycle, selectedModel == nil, detectedProtocol != .catalog {
                return false
            }

            guard rustSessionState.captureLifecycleSnapshot().canPair else { return false }
            finishCaptureAfterLinkDown()

            self.selectedRoute = route
            self.selectedProtocol = detectedProtocol
            self.promotedLiveSession = true
            self.selectedModel = selectedModel
            testScriptWorkItem?.cancel()
            testScriptUpdateWorkItem?.cancel()
            liveOwner?.invalidate()
            liveOwner = nil
            guard
                let token = rustSessionState.beginConnectionAttempt(
                    platformIdentifier: platformIdentifier, nowMs: clock.now().rawValue
                ).token
            else { return false }
            restoreUserVehicleKind(for: token)
            if let vescBoardProfile {
                _ = rustSessionState.configureConnectionVescProfile(token: token, profile: vescBoardProfile)
            }
            setPhase(.discoveringServices)
            setPhase(.subscribing)
            let work = DispatchWorkItem { [weak self] in
                self?.onBleQueue {
                    self?.finish(testScript: testScript, token: token)
                }
            }
            testScriptWorkItem = work
            bleQueue.asyncAfter(
                deadline: .now() + .milliseconds(Int(clamping: testScript.connectionDelayMilliseconds)),
                execute: work
            )
            return true
        }

        private func finish(testScript: CutoutSessionTestScript, token: ConnectionAttemptToken) {
            guard rustSessionState.connectionAttemptIsCurrent(token: token) else { return }
            if testScript.identificationProbeFailure != nil || testScript.failsConnection {
                connectionLinkDownOnBleQueue(token: token)
                _ = rustSessionState.connectionTransportFailed(token: token)
            }
            if let failure = testScript.identificationProbeFailure {
                setPhase(.failed(.identificationFailed(failure)))
                return
            }
            if testScript.failsConnection {
                setPhase(.failed(.connectFailed("deterministic fixture")))
                guard testScript.emitsLateLiveAfterFailure else { return }
                let work = DispatchWorkItem { [weak self] in
                    self?.onBleQueue {
                        self?.emit(testScript: testScript, token: token)
                    }
                }
                testScriptWorkItem = work
                bleQueue.asyncAfter(deadline: .now() + .milliseconds(500), execute: work)
                return
            }
            _ = rustSessionState.connectionLinkEstablished(token: token)
            for bytes in testScript.protocolDetectionNotifications ?? testScript.protocolNotifications {
                _ = rustSessionState.observeConnectionNotification(token: token, bytes: bytes)
            }
            _ = rustSessionState.resolveDeviceSession(
                token: token, identificationComplete: true, nowMs: clock.now().rawValue
            )
            if rustSessionState.verifiedConnectionAttemptIsCurrent(token: token) {
                let sink = CutoutSessionTestOperationSink()
                testOperationSink = sink
                let advertisement = CoreBluetoothAdvertisement(
                    peripheralIdentifier: CoreBluetoothPeripheralIdentifier(token.platformIdentifier),
                    localName: testScript.candidate.displayName, advertisedServiceUuids: []
                )
                let owner = makeDeviceTransport(token: token, advertisement: advertisement, sink: sink)
                liveOwner = owner
                attachSettingsCallback()
                do {
                    let step = try owner.handleLinkUp(at: clock.now())
                    let channels = step.operations.compactMap { operation -> BluetoothUuid? in
                        guard case .subscribe(let channel) = operation else { return nil }
                        owner.handleNotificationStateUpdate(channel: channel, isNotifying: true, error: nil)
                        return channel
                    }
                    if let channel = channels.first {
                        for bytes in testScript.protocolNotifications {
                            let receivedAt = clock.now()
                            let step = try ingestAcceptedLiveNotification(
                                AcceptedLiveNotificationIngress(
                                    channel: channel,
                                    service: Data(),
                                    bytes: bytes,
                                    receivedAt: receivedAt
                                ),
                                using: owner
                            )
                            if testScript.appliesProtocolNotificationSteps {
                                applyNotificationStep(step, receivedAt: receivedAt)
                            }
                        }
                        repeatTestProtocolNotifications(testScript, token: token, channel: channel)
                    }
                } catch {
                    setPhase(.failed(.sessionFailed(error.sessionMessage)))
                    return
                }
            }
            if testScript.appliesProtocolNotificationSteps {
                if testScript.protocolNotifications.isEmpty {
                    setPhase(.live)
                }
                scheduleTestTelemetryUpdateIfNeeded(testScript, token: token)
                scheduleTestReconnectIfNeeded(testScript, token: token)
                scheduleTestBluetoothLossIfNeeded(testScript, token: token)
                return
            }
            emit(testScript: testScript, token: token)
        }

        private func emit(testScript: CutoutSessionTestScript, token: ConnectionAttemptToken) {
            guard rustSessionState.connectionAttemptIsCurrent(token: token),
                rustSessionState.connectionAttemptSnapshot().transport == .connected
            else { return }
            if testScript.startsLive {
                storedProtocolIdentityCandidate = testScript.candidate
                publishProtocolIdentityCandidate()
            }
            guard let telemetry = testScript.telemetry else {
                setPhase(.live)
                return
            }
            let now = clock.now()
            let receivedAt =
                if testScript.emitsStaleTelemetry {
                    MonotonicMilliseconds(
                        now.rawValue > RideTelemetryFreshnessPolicy.staleAfter.rawValue
                            ? now.rawValue - RideTelemetryFreshnessPolicy.staleAfter.rawValue - 1
                            : 0
                    )
                } else {
                    now
                }
            let actions = testScript.bmsSnapshot.map { [SessionAction.withBmsSnapshot($0)] } ?? []
            applyNotificationStep(
                CoreBluetoothSessionStep(
                    operations: [],
                    snapshot: telemetry,
                    actions: actions,
                    connectionAttempt: token
                ),
                receivedAt: receivedAt
            )
            scheduleTestTelemetryUpdateIfNeeded(testScript, token: token)
            scheduleTestReconnectIfNeeded(testScript, token: token)
            scheduleTestBluetoothLossIfNeeded(testScript, token: token)
        }

        private func repeatTestProtocolNotifications(
            _ script: CutoutSessionTestScript, token: ConnectionAttemptToken, channel: BluetoothUuid
        ) {
            testProtocolNotificationTimer?.cancel()
            testProtocolNotificationTimer = nil
            guard let interval = script.protocolNotificationIntervalMilliseconds, interval > 0 else { return }
            let timer = DispatchSource.makeTimerSource(queue: bleQueue)
            timer.schedule(
                deadline: .now() + .milliseconds(Int(clamping: interval)),
                repeating: .milliseconds(Int(clamping: interval)))
            timer.setEventHandler { [weak self] in
                guard let self else { return }
                guard self.rustSessionState.verifiedConnectionAttemptIsCurrent(token: token),
                    let owner = self.liveOwner, owner.token == token
                else {
                    self.testProtocolNotificationTimer?.cancel()
                    self.testProtocolNotificationTimer = nil
                    return
                }
                do {
                    for bytes in script.protocolNotifications {
                        let at = self.clock.now()
                        self.applyNotificationStep(
                            try self.ingestAcceptedLiveNotification(
                                AcceptedLiveNotificationIngress(
                                    channel: channel, service: Data(), bytes: bytes, receivedAt: at),
                                using: owner
                            ),
                            receivedAt: at
                        )
                    }
                } catch {
                    self.testProtocolNotificationTimer?.cancel()
                    self.testProtocolNotificationTimer = nil
                    self.setPhase(.failed(.notificationIngestFailed(error.sessionMessage)))
                }
            }
            testProtocolNotificationTimer = timer
            timer.resume()
        }

        private func scheduleTestTelemetryUpdateIfNeeded(
            _ testScript: CutoutSessionTestScript, token: ConnectionAttemptToken
        ) {
            guard let telemetry = testScript.telemetryUpdate else { return }
            let update = DispatchWorkItem { [weak self] in
                self?.onBleQueue {
                    guard let self, self.rustSessionState.connectionAttemptIsCurrent(token: token) else { return }
                    self.applyNotificationStep(
                        CoreBluetoothSessionStep(
                            operations: [],
                            snapshot: telemetry,
                            connectionAttempt: token
                        ),
                        receivedAt: self.clock.now()
                    )
                }
            }
            testScriptUpdateWorkItem = update
            bleQueue.asyncAfter(
                deadline: .now() + .milliseconds(Int(clamping: testScript.telemetryUpdateDelayMilliseconds)),
                execute: update
            )
        }

        private func scheduleTestReconnectIfNeeded(_ testScript: CutoutSessionTestScript, token: ConnectionAttemptToken)
        {
            guard testScript.reconnectsAfterFirstLive, !testScriptDidReconnect else { return }
            testScriptDidReconnect = true
            let reconnect = DispatchWorkItem { [weak self] in
                self?.onBleQueue {
                    guard let self, self.rustSessionState.connectionAttemptIsCurrent(token: token) else { return }
                    self.connectionLinkDownOnBleQueue(token: token)
                    self.testScriptUpdateWorkItem?.cancel()
                    guard
                        let retryToken = self.rustSessionState.beginConnectionAttempt(
                            platformIdentifier: token.platformIdentifier, nowMs: self.clock.now().rawValue
                        ).token
                    else { return }
                    self.setPhase(.discoveringServices)
                    self.publishOnMain {
                        self.onReconnectScheduled?(
                            SessionConnectionRetry(
                                platformIdentifier: testScript.candidate.platformIdentifier,
                                attempt: 1,
                                deadline: self.clock.now(),
                                failure: .connectFailed("deterministic reconnect")
                            )
                        )
                    }
                    let resume = DispatchWorkItem { [weak self] in
                        self?.onBleQueue {
                            self?.setPhase(.subscribing)
                            self?.finish(testScript: testScript, token: retryToken)
                        }
                    }
                    self.testScriptWorkItem = resume
                    self.bleQueue.asyncAfter(
                        deadline: .now() + .milliseconds(Int(clamping: testScript.reconnectDelayMilliseconds)),
                        execute: resume
                    )
                }
            }
            testScriptWorkItem = reconnect
            bleQueue.asyncAfter(
                deadline: .now() + .milliseconds(Int(clamping: testScript.reconnectAfterLiveMilliseconds)),
                execute: reconnect
            )
        }

        private func scheduleTestBluetoothLossIfNeeded(
            _ testScript: CutoutSessionTestScript, token: ConnectionAttemptToken
        ) {
            guard let delay = testScript.bluetoothLossAfterFirstLiveMilliseconds else { return }
            let loss = DispatchWorkItem { [weak self] in
                self?.onBleQueue {
                    guard let self, self.rustSessionState.connectionAttemptIsCurrent(token: token) else { return }
                    self.connectionLinkDownOnBleQueue(token: token)
                    self.storedScanState = DevicePickerScanState(status: .bluetoothUnavailable, rows: [])
                    self.publishScanState()
                    self.setPhase(.bluetoothUnavailable(rawState: 4))
                }
            }
            testScriptWorkItem = loss
            bleQueue.asyncAfter(
                deadline: .now() + .milliseconds(Int(clamping: delay)),
                execute: loss
            )
        }
    #endif

    private func disconnectAndScanOnBleQueue() {
        vescDrivetrainRestore?.task.cancel()
        vescDrivetrainRestore = nil
        vehicleKindRestoreTask?.cancel()
        vehicleKindRestoreTask = nil
        liveOwner?.invalidate()
        let phoneAlarmActions = rustSessionState.deactivatePhoneAlarmDevice()
        if !phoneAlarmActions.schedule.isEmpty || !phoneAlarmActions.cancelRequestIds.isEmpty {
            publishOnMain { self.onPhoneAlarmActionsAvailable?(phoneAlarmActions) }
        }
        _ = rustSessionState.disconnectConnectionAttempt()
        connectionDeadlineWorkItem?.cancel()
        connectionAttempt = nil
        publishConnectionSnapshot()
        #if DEBUG
            if testScript != nil { _ = rustSessionState.disconnectConnectionAttempt() }
            testScriptWorkItem?.cancel()
            testScriptWorkItem = nil
            testScriptUpdateWorkItem?.cancel()
            testScriptUpdateWorkItem = nil
        #endif
        suppressReconnect = true
        cancelPendingReconnect()
        cancelPendingSavedConnect()
        #if DEBUG
            if testScript != nil, isRecordOnly, captureRecorder.hasWriter {
                finishCaptureAfterLinkDown()
            } else if testScript != nil, isRecordOnly, captureRecorder.activeFileURL != nil {
                captureRecorder.finishSynthetic()
            } else {
                finishCaptureAfterLinkDown()
            }
        #else
            finishCaptureAfterLinkDown()
        #endif
        isRecordOnly = false
        selectedModel = nil
        clearPromotedConnection()
        chargeEstimateProfile = nil
        vescBoardProfile = nil
        liveOwner = nil
        clearPendingWithoutResponseWrites()
        deviceDetectionSession.reset()
        clearPendingBegodeProbeResponses()
        clearProtocolDetectionExpiry()
        subscribedCharacteristics.removeAll()
        pendingServiceDiscoveries.removeAll()
        connectionGattInventory.removeAll()
        displayState = RideDisplayState()
        hasObservedSpeedSnapshot = false
        clearFaultHistoryReadback()
        clearBmsSnapshot()
        clearProtocolIdentityCandidate()
        publishDisplayState()

        if let peripheral {
            if peripheral.state != .disconnected {
                retiringPeripheralIdentifiers.insert(peripheral.identifier)
            }
            peripheral.delegate = nil
            central?.cancelPeripheralConnection(peripheral)
        }
        peripheral = nil
        advertisement = nil

        #if DEBUG
            if let testScript {
                storedScanState = DevicePickerScanState(status: .idle, rows: [testScript.candidate.pickerRow])
            } else {
                storedScanState = DevicePickerScanState(
                    status: .scanning, discoverySnapshot: rustSessionState.discoverySnapshot())
            }
        #else
            storedScanState = DevicePickerScanState(
                status: .scanning, discoverySnapshot: rustSessionState.discoverySnapshot())
        #endif
        publishScanState()
        setPhase(.scanning)
        central?.scanForPeripherals(withServices: CoreBluetoothScanPolicy.aeroFalcon.coreBluetoothServiceUuids)
    }

    private func connectionLinkDownOnBleQueue(token: ConnectionAttemptToken) {
        let phoneAlarmActions = rustSessionState.deactivatePhoneAlarmDevice()
        publishOnMain { self.onPhoneAlarmActionsAvailable?(phoneAlarmActions) }
        _ = rustSessionState.connectionLinkDown(token: token)
    }

    public func now() -> MonotonicMilliseconds {
        clock.now()
    }

    func applyLinkUpStep(_ step: CoreBluetoothSessionStep) {
        record("link_operations=\(step.operations.map(String.init(describing:)).joined(separator: ","))")
        let linkUpCaptureOutcome = recordCaptureLinkUp()
        let receivedAt = clock.now()
        var captureOutcomes = applyAcceptedSessionStep(step, receivedAt: receivedAt, displayUpdateKind: .linkUp)
        setPhase(.subscribing)
        captureOutcomes.append(linkUpCaptureOutcome)
        applyCaptureWriteOutcomes(captureOutcomes)
    }

    func applyNotificationStep(
        _ step: CoreBluetoothSessionStep,
        receivedAt: MonotonicMilliseconds,
        captureOutcome: MobileCaptureWriteOutcomeDto? = nil
    ) {
        if case .failed = phase {
            return
        }
        cancelPendingReconnect()
        var captureOutcomes = applyAcceptedSessionStep(step, receivedAt: receivedAt, displayUpdateKind: .notification)
        setPhase(.live)
        if let captureOutcome {
            captureOutcomes.append(captureOutcome)
        }
        applyCaptureWriteOutcomes(captureOutcomes)
    }

    private func applyAcceptedSessionStep(
        _ step: CoreBluetoothSessionStep,
        receivedAt: MonotonicMilliseconds,
        displayUpdateKind: RideDisplayUpdateKind
    ) -> [MobileCaptureWriteOutcomeDto] {
        let bmsObservations = step.actions.compactMap { action in
            action.kind == .bmsSnapshot ? action.bmsSnapshot : nil
        }.flatMap(\.rawObservations)
        let captureOutcomes = notificationEffects.applyActions(step.actions)
        let snapshot = step.snapshot
        notificationEffects.observeRideMapConnection(
            step.connectionAttempt,
            receivedAt,
            step.speedObservation
        )
        notificationEffects.persistBmsSamples(bmsObservations)
        displayState = notificationEffects.reduceDisplayState(
            displayState,
            snapshot,
            receivedAt,
            displayUpdateKind
        )
        hasObservedSpeedSnapshot = hasObservedSpeedSnapshot || snapshot?.speed?.value != nil
        publishDeviceSessionSnapshot(rustSessionState.deviceSessionSnapshot())
        publishDisplayState()
        publishPhoneAlarmActionsAvailable()
        return captureOutcomes
    }

    private func applySessionAction(_ action: SessionAction) -> MobileCaptureWriteOutcomeDto? {
        switch action.kind {

        case .faultHistoryReadback:
            faultHistoryReadback = action.faultHistoryReadback
            publishFaultHistoryReadback()
            return nil
        case .bmsSnapshot:
            guard let snapshot = action.bmsSnapshot, snapshot != bmsSnapshot else {
                return nil
            }
            bmsSnapshot = snapshot
            publishBmsSnapshot()
            return nil
        case .event:
            return applyProtocolIdentityModelId(action.veteranProtocolModelId)
        case .subscribe, .write, .disconnect, .notificationIngest:
            return nil
        }
    }

    private func applyProtocolIdentityModelId(_ modelId: UInt16?) -> MobileCaptureWriteOutcomeDto? {
        let discovery = rustSessionState.discoverySnapshot()
        switch (modelId, advertisement ?? discovery.selectedAdvertisement ?? discovery.lastAdvertisement) {
        case (.some(let modelId), .some(let advertisement)):
            let candidate = mobileDiscoveryCandidateFromVeteranProtocolIdentity(
                platformIdentifier: advertisement.peripheralIdentifier.rawValue,
                displayName: advertisement.localName
                    ?? protocolIdentityFallbackDisplayName(protocolFamily: .veteranLeaperkimNosfet),
                modelId: modelId
            )
            let pickerCandidate = DevicePickerDiscoveryCandidate(candidate: candidate)
            storedProtocolIdentityCandidate = pickerCandidate
            publishProtocolIdentityCandidate()
            record("protocol_identity=\(candidate.detail)")
            return updateCaptureIdentity()
        case (.none, _), (_, .none):
            return nil
        }
    }

    private func clearFaultHistoryReadback() {
        guard faultHistoryReadback != nil else {
            return
        }
        faultHistoryReadback = nil
        publishFaultHistoryReadback()
    }

    private func clearBmsSnapshot() {
        guard bmsSnapshot != nil else {
            return
        }
        bmsSnapshot = nil
        publishBmsSnapshot()
    }

    private func clearProtocolIdentityCandidate() {
        guard protocolIdentityCandidate != nil else {
            return
        }
        storedProtocolIdentityCandidate = nil
        publishProtocolIdentityCandidate()
    }

    private func publishDetectionIdentityCandidate(_ resolution: DeviceDetectionResolution) {
        guard
            resolution.protocolFamily != nil
                || resolution.protocolConflict
                || resolution.modelBanner != nil
                || resolution.firmwareBanner != nil
                || resolution.imuBanner != nil
                || resolution.missingProbeResponse != nil
                || resolution.malformedProbeResponse != nil
        else {
            return
        }
        let discovery = rustSessionState.discoverySnapshot()
        guard let advertisement = advertisement ?? discovery.selectedAdvertisement ?? discovery.lastAdvertisement else {
            return
        }
        let candidate = resolution.discoveryCandidate(
            platformIdentifier: advertisement.peripheralIdentifier.rawValue,
            displayName: advertisement.localName
                ?? protocolIdentityFallbackDisplayName(
                    protocolFamily: resolution.protocolFamily,
                    catalogProtocolID: resolution.catalogProtocolID
                )
        )
        guard candidate.isPickerCandidate else {
            return
        }
        let pickerCandidate = DevicePickerDiscoveryCandidate(candidate: candidate)
        if let outcome = updateCaptureIdentity() {
            _ = acceptCaptureWrite(outcome)
        }
        guard pickerCandidate != protocolIdentityCandidate else {
            return
        }
        storedProtocolIdentityCandidate = pickerCandidate
        publishProtocolIdentityCandidate()
        record("protocol_identity=\(candidate.detail)")
    }

    private func setPhase(_ phase: SessionConnectionPhase) {
        if case .failed = phase, let token = connectionSnapshot.token {
            liveOwner?.invalidate()
            let wasPending = connectionSnapshot.readiness == .pending
            _ = rustSessionState.connectionTransportFailed(token: token)
            publishConnectionSnapshot()
            if wasPending {
                recordUnresolvedProtocolDetection(.unsupported, on: peripheral?.state == .connected ? peripheral : nil)
                return
            }
        }
        let connection = connectionSnapshot
        let generation = connection.generation
        guard self.phase != phase || publishedPhaseGeneration != generation else { return }
        self.phase = phase
        publishedPhaseGeneration = generation
        let presentation = SessionConnectionPresentation(
            phase: phase, isRecordOnly: isRecordOnly, connection: connection)
        let value = settings
        let originatedOnMain = Thread.isMainThread
        settingsPublisher.beginRequiredWork(value)
        // Publish the phase first so the app model can accept the dependent
        // settings snapshot only after it has entered the live link.
        publishOnMain {
            defer { self.settingsPublisher.finishRequiredWork(deliverImmediately: originatedOnMain) }
            guard self.connectionSnapshot.generation == generation else { return }
            self.onPhaseChange?(presentation)
        }
    }

    func acceptsConnectionCallback(_ peripheral: CBPeripheral, token: ConnectionAttemptToken) -> Bool {
        assertOnBleQueue()
        return self.peripheral === peripheral
            && connectionAttempt?.token == token
            && !retiringPeripheralIdentifiers.contains(peripheral.identifier)
            && rustSessionState.connectionAttemptIsCurrent(token: token)
    }

    private func publishConnectionSnapshot() {
        publishDeviceSessionSnapshot(rustSessionState.deviceSessionSnapshot())
    }

    private func publishDeviceSessionSnapshot(_ snapshot: MobileDeviceSessionSnapshotDto) {
        if promotedLiveSession, let route = DevicePickerConnectionRoute(vehicleKind: snapshot.identity?.vehicleKind) {
            selectedRoute = route
        }
        guard snapshot == rustSessionState.deviceSessionSnapshot() else { return }
        restoreVescDrivetrainIfNeeded(snapshot)
        if let outcome = updateCaptureIdentity() { _ = acceptCaptureWrite(outcome) }
        guard snapshot != publishedDeviceSessionSnapshot else { return }
        publishedDeviceSessionSnapshot = snapshot
        publishOnMain { [weak self] in
            guard let self, self.rustSessionState.deviceSessionSnapshot() == snapshot else { return }
            self.onDeviceSessionSnapshotChange?(snapshot)
        }
    }

    private func prepareConnectionAttempt(to peripheral: CBPeripheral) {
        assertOnBleQueue()
        let previous = self.peripheral
        let previousPlatformIdentifier =
            connectionAttempt?.token.platformIdentifier ?? previous?.identifier.uuidString
        if let previousPlatformIdentifier,
            previousPlatformIdentifier != peripheral.identifier.uuidString
        {
            vescBoardProfile = nil
            chargeEstimateProfile = nil
        }
        liveOwner?.invalidate()
        liveOwner = nil
        let snapshot: ConnectionSnapshot
        if let retryToken = admittedRetryTokenForPreparation {
            admittedRetryTokenForPreparation = nil
            guard retryToken.platformIdentifier == peripheral.identifier.uuidString,
                connectionSnapshot.token == retryToken
            else { return }
            snapshot = connectionSnapshot
        } else {
            snapshot = rustSessionState.beginConnectionAttempt(
                platformIdentifier: peripheral.identifier.uuidString,
                nowMs: clock.now().rawValue
            )
        }
        guard let token = snapshot.token else { return }
        restoreUserVehicleKind(for: token)
        if let vescBoardProfile {
            _ = rustSessionState.configureConnectionVescProfile(token: token, profile: vescBoardProfile)
        }
        connectionDeadlineWorkItem?.cancel()
        clearProtocolDetectionExpiry()
        clearPendingBegodeProbeResponses()
        connectionGattInventory.removeAll()
        subscribedCharacteristics.removeAll()
        pendingServiceDiscoveries.removeAll()
        clearPendingWithoutResponseWrites()
        connectionAttempt = CoreBluetoothConnectionAttempt(token: token, peripheral: peripheral, owner: self)
        if let previous,
            previous.state == .connected || previous.state == .connecting || previous.state == .disconnecting
        {
            retiringPeripheralIdentifiers.insert(previous.identifier)
            previous.delegate = nil
            central?.cancelPeripheralConnection(previous)
        }
        let work = DispatchWorkItem { [weak self] in
            guard let self, self.rustSessionState.connectionAttemptIsCurrent(token: token),
                self.connectionSnapshot.readiness == .pending
            else { return }
            self.finishConnectionDetectionAtDeadline(token: token, on: self.peripheral)
        }
        connectionDeadlineWorkItem = work
        let now = clock.now().rawValue
        let deadline = snapshot.deadlineMs ?? now
        let delay = deadline > now ? deadline - now : 0
        bleQueue.asyncAfter(deadline: .now() + .milliseconds(Int(clamping: delay)), execute: work)
        publishConnectionSnapshot()
    }

    func prepareRestoredConnection(from restoredPlatformIdentifiers: [String]) -> String? {
        guard
            let selectedIdentifier = CoreBluetoothRestorationPolicy.selectedPlatformIdentifier(
                savedPlatformIdentifier: selectedDeviceStore.platformIdentifier,
                restoredPlatformIdentifiers: restoredPlatformIdentifiers
            )
        else {
            return nil
        }
        rustSessionState.setDeviceConnectionIntent(intent: .reconnect)
        return selectedIdentifier
    }

    private func startPreparedConnection() {
        guard let attempt = connectionAttempt,
            rustSessionState.connectionAttemptIsCurrent(token: attempt.token),
            !retiringPeripheralIdentifiers.contains(attempt.peripheral.identifier)
        else { return }
        attempt.peripheral.delegate = attempt
        central?.connect(attempt.peripheral)
    }

    private func drainRetiredConnection(_ peripheral: CBPeripheral) -> Bool {
        guard retiringPeripheralIdentifiers.remove(peripheral.identifier) != nil else { return false }
        // Start after the terminal callback's queue turn, so a same-device retry cannot
        // receive the previous attempt's queued native completion as its own.
        if connectionAttempt?.peripheral.identifier == peripheral.identifier {
            let reference = WeakCutoutSessionCoreReference(self)
            bleQueue.async { reference.value?.startPreparedConnection() }
        }
        return true
    }

    private func connectRecordOnly(
        to peripheral: CBPeripheral, using advertisement: CoreBluetoothAdvertisement, note: String?,
        annotations: [String]
    ) -> Bool {
        guard rustSessionState.captureLifecycleSnapshot().canStart else { return false }
        cancelPendingReconnect()
        rustSessionState.setDeviceConnectionIntent(intent: .recordOnly)
        prepareConnectionAttempt(to: peripheral)
        suppressReconnect = false
        isRecordOnly = true
        self.peripheral = peripheral
        self.advertisement = advertisement
        selectedModel = nil
        clearPromotedConnection()
        liveOwner = nil
        deviceDetectionSession.reset()
        _ = deviceDetectionSession.observeAdvertisement(name: advertisement.localName.map { Data($0.utf8) })
        guard let ownedConnectionAttempt = connectionAttempt?.token,
            startCapture(
                reason: "record-only",
                annotations: ["route=record_only"] + annotations
                    + (note.map {
                        [pevcapAnnotation(key: "user_note", value: $0)]
                    } ?? []),
                origin: .manual,
                transportOwnership: .captureOwned,
                connectionAttempt: ownedConnectionAttempt
            )
        else {
            isRecordOnly = false
            return false
        }
        clearFaultHistoryReadback()
        clearBmsSnapshot()
        clearProtocolIdentityCandidate()
        setPhase(.discoveringServices)
        central?.stopScan()
        startPreparedConnection()
        return true
    }

    @discardableResult
    private func connectForProtocolDetection(
        to peripheral: CBPeripheral,
        using advertisement: CoreBluetoothAdvertisement,
        intent: DeviceConnectionIntentDto = .use
    ) -> Bool {
        guard rustSessionState.captureLifecycleSnapshot().canPair else { return false }
        finishCaptureAfterLinkDown()
        cancelPendingReconnect()
        rustSessionState.setDeviceConnectionIntent(intent: intent)
        prepareConnectionAttempt(to: peripheral)
        suppressReconnect = false
        isRecordOnly = false
        clearProtocolDetectionExpiry()
        self.peripheral = peripheral
        self.advertisement = advertisement
        selectedModel = nil
        clearPromotedConnection()
        liveOwner = nil
        deviceDetectionSession.reset()
        _ = deviceDetectionSession.observeAdvertisement(name: advertisement.localName.map { Data($0.utf8) })
        clearFaultHistoryReadback()
        clearBmsSnapshot()
        clearProtocolIdentityCandidate()
        setPhase(.discoveringServices)
        central?.stopScan()
        startPreparedConnection()
        return true
    }

    private func makeDeviceTransport(
        token: ConnectionAttemptToken,
        advertisement: CoreBluetoothAdvertisement,
        sink: CoreBluetoothOperationSink,
        writeLimit: TransportWriteLimitBytes = TransportWriteLimitBytes(23)
    ) -> DeviceSessionTransport {
        let owner = DeviceSessionTransport(
            state: rustSessionState, token: token, advertisement: advertisement,
            writeLimit: writeLimit, operationSink: sink,
            queue: bleQueue, clock: clock
        )
        owner.onDeviceSessionSnapshotChange = { [weak self, weak owner] snapshot in
            guard let self, let owner, self.liveOwner === owner else { return }
            self.publishDeviceSessionSnapshot(snapshot)
        }
        owner.onPhoneDriveSnapshotChange = { [weak self, weak owner] snapshot in
            guard let self, let owner, self.liveOwner === owner else { return }
            self.publishOnMain { [weak self] in self?.onPhoneDriveSnapshotChange?(snapshot) }
        }
        owner.onSubscriptionFailure = { [weak self] channel, error in
            guard let self, self.liveOwner?.token == token else { return }
            _ = self.rustSessionState.connectionTransportFailed(token: token)
            self.publishConnectionSnapshot()
            self.cancelFailedConnectionAttempt()
            self.setPhase(
                .failed(
                    .notificationFailed(
                        error?.sessionMessage ?? "notifications disabled for \(channel)"
                    )))
        }
        owner.setPresentationActive(presentationActive.withLock { $0 })
        if let chargeEstimateProfile { owner.configureChargeEstimate(profile: chargeEstimateProfile) }
        return owner
    }

    private func buildOwner(for peripheral: CBPeripheral) {
        guard liveOwner == nil, let advertisement, let token = connectionSnapshot.token,
            rustSessionState.verifiedConnectionAttemptIsCurrent(token: token)
        else { return }
        do {
            bmsStorageSessionIdentifier = UUID().uuidString
            let owner = makeDeviceTransport(
                token: token,
                advertisement: advertisement,
                sink: self,
                writeLimit: TransportWriteLimitBytes(
                    UInt16(clamping: peripheral.maximumWriteValueLength(for: .withoutResponse))
                )
            )
            liveOwner = owner
            attachSettingsCallback()
            owner.recordInventory(CoreBluetoothGattInventory(services: peripheral.services ?? []))
            applyLinkUpStep(try owner.handleLinkUp(at: clock.now()))
        } catch {
            setPhase(.failed(.sessionFailed(error.sessionMessage)))
        }
    }

    private func handleDisconnect(from peripheral: CBPeripheral, error: Error?) {
        guard let attempt = connectionAttempt,
            acceptsConnectionCallback(peripheral, token: attempt.token)
        else {
            return
        }
        let wasDetecting = connectionSnapshot.readiness == .pending
        liveOwner?.invalidate()
        connectionLinkDownOnBleQueue(token: attempt.token)
        connectionDeadlineWorkItem?.cancel()
        publishConnectionSnapshot()
        if wasDetecting, !rustSessionState.shouldRetryIdentification() {
            recordUnresolvedProtocolDetection(.unsupported, on: nil)
            finishCaptureAfterLinkDown()
            return
        }
        handleTransportTermination(
            platformIdentifier: peripheral.identifier.uuidString,
            error: error,
            reconnect: { [weak self, weak peripheral] in
                guard let self, let peripheral else { return }
                self.prepareConnectionAttempt(to: peripheral)
                _ = self.deviceDetectionSession.observeAdvertisement(
                    name: self.advertisement?.localName.map { Data($0.utf8) })
                self.startPreparedConnection()
            }
        )
    }

    func handleTransportTermination(
        platformIdentifier: String,
        error: Error?,
        reconnect: @escaping () -> Void
    ) {
        onBleQueue {
            handleTransportTerminationOnBleQueue(
                platformIdentifier: platformIdentifier,
                error: error,
                reconnect: reconnect
            )
        }
    }

    func recoverConnection(after failure: SessionConnectionFailure, disconnect: () -> Void) {
        onBleQueue {
            record("connection_attempt_failed=\(failure)")
            clearProtocolDetectionExpiry()
            clearPendingBegodeProbeResponses()
            clearPendingWithoutResponseWrites()
            liveOwner = nil
            setPhase(.discoveringServices)
            disconnect()
        }
    }

    private func handleTransportTerminationOnBleQueue(
        platformIdentifier: String,
        error: Error?,
        reconnect: @escaping () -> Void
    ) {
        record("disconnected=\(platformIdentifier) error=\(String(describing: error))")
        #if DEBUG
            testScriptWorkItem?.cancel()
            testScriptWorkItem = nil
            testScriptUpdateWorkItem?.cancel()
            testScriptUpdateWorkItem = nil
        #endif
        clearProtocolDetectionExpiry()
        markOutstandingBegodeProbeResponsesMissing()
        finishCaptureAfterLinkDown()
        let wasRecordOnlyConnection = isRecordOnly
        isRecordOnly = false
        liveOwner = nil
        if let token = connectionAttempt?.token {
            _ = rustSessionState.resetDeviceDetectionLinkForAttempt(token: token)
        }
        subscribedCharacteristics.removeAll()
        clearPendingWithoutResponseWrites()
        pendingServiceDiscoveries.removeAll()

        guard !suppressReconnect else {
            suppressReconnect = false
            return
        }

        guard !wasRecordOnlyConnection else {
            setPhase(.scanning)
            central?.scanForPeripherals(withServices: CoreBluetoothScanPolicy.aeroFalcon.coreBluetoothServiceUuids)
            return
        }

        scheduleReconnect(
            error: error,
            reconnect: reconnect
        )
    }

    private func scheduleReconnect(
        error: Error?,
        reconnect: @escaping () -> Void
    ) {
        rustSessionState.setDeviceConnectionIntent(intent: .reconnect)
        let connectionGeneration = connectionSnapshot.generation
        guard let token = connectionAttempt?.token ?? connectionSnapshot.token else { return }
        let jitter = reconnectJitter()
        let normalizedJitter = jitter.isFinite ? min(max(jitter, 0), 1) : 0.5
        let decision = rustSessionState.requestConnectionRetry(
            token: token,
            nowMs: clock.now().rawValue,
            jitterPermille: UInt16((normalizedJitter * 1_000).rounded())
        )
        switch decision {
        case .scheduled(let retry):
            pendingReconnectToken = retry.token
            let delay = scheduleReconnectTimer(
                retry,
                connectionGeneration: connectionGeneration,
                reconnect: reconnect
            )

            setPhase(.discoveringServices)
            publishConnectionSnapshot()

            let retryEvent = SessionConnectionRetry(
                platformIdentifier: retry.platformIdentifier,
                attempt: Int(retry.attempt),
                deadline: MonotonicMilliseconds(retry.deadlineMs),
                failure: .connectFailed(error.sessionMessage)
            )
            publishOnMain {
                guard self.connectionSnapshot.generation == connectionGeneration else { return }
                self.onReconnectScheduled?(retryEvent)
            }
            record("reconnect_attempt=\(retry.attempt) delay_ms=\(delay)")
        case .exhausted:
            pendingReconnectToken = nil
            reconnectController.cancel()
            rustSessionState.setDeviceConnectionIntent(intent: .recordOnly)
            setPhase(.failed(.connectFailed(error.sessionMessage)))
            central?.scanForPeripherals(withServices: CoreBluetoothScanPolicy.aeroFalcon.coreBluetoothServiceUuids)
        case .rejected:
            break
        }
    }

    @discardableResult
    private func scheduleReconnectTimer(
        _ retry: MobileConnectionRetryDto,
        connectionGeneration: UInt64,
        reconnect: @escaping () -> Void
    ) -> UInt64 {
        let now = clock.now().rawValue
        let delay = retry.deadlineMs > now ? retry.deadlineMs - now : 0
        _ = reconnectController.schedule(after: delay) { [weak self] in
            guard let self else { return }
            self.onBleQueue {
                guard !self.suppressReconnect,
                    self.connectionSnapshot.generation == connectionGeneration
                else {
                    _ = self.rustSessionState.cancelConnectionRetry(token: retry.token)
                    self.pendingReconnectToken = nil
                    return
                }
                guard
                    let admitted = self.rustSessionState.admitConnectionRetry(
                        token: retry.token,
                        nowMs: self.clock.now().rawValue
                    ), let admittedToken = admitted.token
                else {
                    guard self.rustSessionState.connectionRetryDeadline(token: retry.token) != nil else {
                        self.pendingReconnectToken = nil
                        return
                    }
                    self.scheduleReconnectTimer(
                        retry,
                        connectionGeneration: connectionGeneration,
                        reconnect: reconnect
                    )
                    return
                }
                self.pendingReconnectToken = nil
                self.admittedRetryTokenForPreparation = admittedToken
                if let peripheral = self.peripheral {
                    self.connectionAttempt = CoreBluetoothConnectionAttempt(
                        token: admittedToken,
                        peripheral: peripheral,
                        owner: self
                    )
                }
                self.publishConnectionSnapshot()
                reconnect()
                self.admittedRetryTokenForPreparation = nil
            }
        }
        return delay
    }

    private func cancelPendingReconnect() {
        reconnectController.cancel()
        if let token = pendingReconnectToken {
            _ = rustSessionState.cancelConnectionRetry(token: token)
            pendingReconnectToken = nil
        }
    }

    private func record(_ message: String) {
        #if DEBUG
            if message.hasPrefix("central_") || message.hasPrefix("scan_") || message.hasPrefix("candidate="),
                ProcessInfo.processInfo.environment["CUTOUT_BLE_DIAGNOSTICS"] == "1"
            {
                print(message)
            }
        #endif
        diagnosticLog.append(message)
        guard presentationActive.withLock({ $0 }), onRecord != nil else { return }
        publishOnMain { self.onRecord?(message) }
    }

    private func recordRideMapDiagnostic(_ message: String) {
        let reference = WeakCutoutSessionCoreReference(self)
        bleQueue.async {
            reference.value?.record(message)
        }
    }

    private func publishOnMain(_ work: @escaping () -> Void) {
        if Thread.isMainThread {
            work()
        } else {
            DispatchQueue.main.async(execute: DispatchWorkItem(block: work))
        }
    }

    private func onBleQueue<T>(_ work: () -> T) -> T {
        if DispatchQueue.getSpecific(key: bleQueueKey) != nil {
            return work()
        }
        let queuedAt = clock.now()
        return bleQueue.sync {
            let result = work()
            let waitMilliseconds = clock.now().elapsed(since: queuedAt).rawValue
            if waitMilliseconds > 0 {
                record("ble_queue_wait_ms=\(waitMilliseconds)")
            }
            return result
        }
    }

    private func publishDisplayState() {
        let value = displayState
        let queuedAt = clock.now()
        displayPublisher.submit(value, queuedAt: queuedAt)
    }

    private func publishScanState() {
        let value = scanState
        let generation = connectionSnapshot.generation
        publishOnMain {
            guard self.connectionSnapshot.generation == generation else { return }
            self.onScanStateChange?(value)
        }
    }

    private func publishSettings(_ value: DeviceSettings, deliverImmediately: Bool? = nil) {
        settingsPublisher.submit(value, deliverImmediately: deliverImmediately ?? Thread.isMainThread)
    }

    private func publishPhoneAlarmActionsAvailable() {
        let actions = rustSessionState.drainPhoneAlarmActions()
        guard !actions.schedule.isEmpty || !actions.cancelRequestIds.isEmpty else { return }
        publishOnMain { self.onPhoneAlarmActionsAvailable?(actions) }
    }

    private func attachSettingsCallback() {
        guard let owner = liveOwner else { return }
        owner.onSettingsChange = { [weak self, weak owner] state in
            guard let self, let owner, self.liveOwner === owner else { return }
            self.publishSettings(state)
        }
    }

    private func publishFaultHistoryReadback() {
        let value = faultHistoryReadback
        publishOnMain { self.onFaultHistoryReadbackChange?(value) }
    }

    private func publishBmsSnapshot() {
        bmsPublisher.submit(
            BmsPresentation(generation: connectionSnapshot.generation, value: bmsSnapshot),
            deliverImmediately: Thread.isMainThread)
    }

    @MainActor
    private func publishPhoneLocationSnapshot(receivedAt: MonotonicMilliseconds) {
        guard presentationActive.withLock({ $0 }) else { return }
        let value = phoneLocationSnapshot
        publishOnMain { self.onPhoneLocationSnapshotChange?(value, receivedAt) }
    }

    private func publishProtocolIdentityCandidate() {
        #if DEBUG
            if testScript == nil {
                storedScanState = DevicePickerScanState(
                    status: storedScanState.status,
                    discoverySnapshot: rustSessionState.discoverySnapshot()
                )
            }
        #else
            storedScanState = DevicePickerScanState(
                status: storedScanState.status,
                discoverySnapshot: rustSessionState.discoverySnapshot()
            )
        #endif
        publishScanState()
        let value = protocolIdentityCandidate
        let generation = connectionSnapshot.generation
        publishOnMain {
            guard self.connectionSnapshot.generation == generation else { return }
            self.onProtocolIdentityCandidateChange?(value)
        }
    }

    private func publishCaptureEvent(_ event: CaptureEvent) {
        let lifecycle = rustSessionState.captureLifecycleSnapshot()
        publishOnMain {
            if case .progress = event, self.presentationActive.withLock({ $0 }) == false { return }
            self.onCaptureEvent?(.lifecycle(lifecycle))
            self.onCaptureEvent?(event)
        }
    }

    private func publishCaptureProgress() {
        guard let generation = captureGeneration else { return }
        if let status = captureRecorder.writerStatus() {
            _ = rustSessionState.applyCaptureWriterStatus(generation: generation.dto, status: status)
        }
        captureRecorder.publishProgress()
    }

    private func publishCaptureFailure() {
        captureRecorder.publishFailure()
    }

    private func observeRideMapConnection(
        at receivedAt: MonotonicMilliseconds,
        token: ConnectionAttemptToken?,
        speedObservation: MobileRideMapSpeedObservationDto? = nil
    ) {
        guard let token else { return }
        let queue = bleQueue
        let reference = WeakCutoutSessionCoreReference(self)
        rideMapRecorder.observeConnection(
            at: receivedAt,
            token: token,
            speedObservation: speedObservation,
            connectionState: rustSessionState,
            resetTripMeter: { token in
                queue.async {
                    reference.value?.resetTripMeterForNewRide(token: token)
                }
            }
        )
    }

    private func persistBmsSamples(_ observations: [BmsRawVoltageObservation]) {
        rideMapRecorder.persistBmsSamples(
            observations,
            deviceIdentity: protocolIdentityCandidate?.platformIdentifier
                ?? peripheral?.identifier.uuidString,
            sessionIdentifier: bmsStorageSessionIdentifier
        )
    }

    func displayStateWithLogicalRide(_ state: RideDisplayState) -> RideDisplayState {
        state.withLogicalRide(logicalRideSnapshot.withLock { $0 })
    }

    func cacheLogicalRideSnapshot(_ snapshot: MobileRideMapSnapshotDto) {
        logicalRideSnapshot.withLock { current in
            if let current {
                guard snapshot.revision >= current.revision else { return }
                if snapshot.revision == current.revision {
                    let incomingDuration = snapshot.liveActivityStatistics?.durationMilliseconds ?? 0
                    let currentDuration = current.liveActivityStatistics?.durationMilliseconds ?? 0
                    guard incomingDuration >= currentDuration else { return }
                }
            }
            current = snapshot
        }
    }

    private func submitRideMapDecisions(_ batch: RideMapDecisionBatch) {
        var presentation: [MobileRideMapOutcomeDto] = []
        for outcome in batch.outcomes {
            cacheLogicalRideSnapshot(outcome.snapshot)
            switch outcome.decision {
            case .storageError(let message):
                rideMapErrorPublisher.submit(
                    MobileRideMapErrorEvent(
                        context: MobileRideMapErrorContext(snapshot: outcome.snapshot),
                        error: .storageError(message)
                    ))
            case .pending, .accepted, .rejected, .ignored:
                presentation.append(outcome)
            }
        }
        if !presentation.isEmpty {
            rideMapDecisionPublisher.submit(RideMapDecisionBatch(outcomes: presentation))
        }
    }

    @MainActor
    private func publishRideMapDecisions(_ batch: RideMapDecisionBatch) {
        for outcome in batch.outcomes {
            switch outcome.decision {
            case .storageError(let message):
                publishRideMapError(
                    .storageError(message),
                    context: MobileRideMapErrorContext(snapshot: outcome.snapshot)
                )
            case .pending, .accepted, .rejected, .ignored:
                rideMapPresentation.publishDecision(outcome.decision, for: outcome.snapshot)
            }
        }
    }

    @MainActor
    private func publishRideMapSnapshot(_ snapshot: MobileRideMapSnapshotDto) {
        rideMapPresentation.publishSnapshot(snapshot)
        publishRideMapAvailabilityOnMain()
    }

    @MainActor
    private func publishRideMapError(
        _ error: MobileRideMapError,
        context: MobileRideMapErrorContext
    ) {
        let event = MobileRideMapErrorEvent(context: context, error: error)
        rideMapPresentation.publishError(event)
    }

    private func publishRideMapAvailability(
        initializationError: MobileRideMapError?,
        isReady: Bool
    ) {
        let reference = WeakCutoutSessionCoreReference(self)
        Task { @MainActor in
            guard let core = reference.value else { return }
            core.rideMapStorageStatus = (initializationError, isReady)
            core.publishRideMapAvailabilityOnMain()
        }
    }

    @MainActor
    func publishRideMapAvailabilityOnMain() {
        let authorization: MobileRideMapLocationAuthorizationDto
        switch phoneLocationAdapter.authorizationStatus {
        case .notDetermined:
            authorization = .notDetermined
        case .denied:
            authorization = .denied
        case .restricted:
            authorization = .restricted
        case .authorizedWhenInUse:
            authorization = .whenInUse
        case .authorizedAlways:
            authorization = .always
        @unknown default:
            authorization = .restricted
        }
        locationEnvironmentGeneration &+= 1
        guard let servicesEnabled = phoneLocationAdapter.servicesEnabled,
            let state = rideMapStateForInitialization
        else {
            pendingLocationEnvironment = nil
            lastLocationAcquisition = nil
            phoneLocationAdapter.updateDemand(.idle)
            publishRideMapAvailability(lastLocationAcquisition)
            return
        }
        pendingLocationEnvironment = (
            locationEnvironmentGeneration,
            MobileRideMapLocationEnvironmentDto(
                authorization: authorization, servicesEnabled: servicesEnabled, temporarilyUnavailable: false)
        )
        guard locationEnvironmentTask == nil else { return }
        locationEnvironmentTask = Task { [weak self] in
            while let pending = self?.takePendingLocationEnvironment() {
                let acquisition = await state.observeLocationEnvironmentAsync(pending.environment)
                guard let self else { return }
                guard pending.generation == self.locationEnvironmentGeneration else { continue }
                self.lastLocationAcquisition = acquisition
                self.phoneLocationAdapter.updateDemand(acquisition?.demand ?? .idle)
                self.publishRideMapAvailability(acquisition)
            }
            self?.locationEnvironmentTask = nil
        }
    }

    @MainActor
    private func takePendingLocationEnvironment()
        -> (generation: UInt64, environment: MobileRideMapLocationEnvironmentDto)?
    {
        defer { pendingLocationEnvironment = nil }
        return pendingLocationEnvironment
    }

    @MainActor
    private func publishRideMapAvailability(_ acquisition: MobileRideMapLocationAcquisitionDto?) {
        let availability: MobileRideMapAvailability
        if rideMapStorageStatus.error != nil {
            availability = .storageUnavailable
        } else if !rideMapStorageStatus.isReady {
            availability = .checking
        } else {
            switch acquisition?.availability {
            case .checking:
                availability = .checking
            case .ready:
                availability = .ready
            case .permissionRequired:
                availability = .permissionRequired
            case .denied:
                availability = .denied
            case .restricted:
                availability = .restricted
            case .servicesDisabled:
                availability = .servicesDisabled
            case .temporarilyUnavailable:
                availability = .locationUnavailable
            case nil:
                availability = .checking
            }
        }
        rideMapPresentation.publishAvailability(availability)
    }

    func captureFrame(
        direction: String,
        characteristic: CBUUID,
        service: CBUUID? = nil,
        bytes: Data,
        telemetry: RawTelemetryReadback? = nil,
        semanticTelemetry: MobileTelemetrySnapshotDto? = nil,
        captureNotificationEvidence: MobileCaptureNotificationEvidenceDto = .unclassified,
        receivedAt: MonotonicMilliseconds? = nil
    ) -> MobileCaptureWriteOutcomeDto? {
        guard let channel = BluetoothUuid(coreBluetoothUuid: characteristic) else {
            return nil
        }

        switch direction {
        case "notify":
            guard let serviceUuid = service.flatMap(BluetoothUuid.init(coreBluetoothUuid:)) else {
                record("capture_error=notification_missing_service characteristic=\(characteristic.uuidString)")
                return .failed
            }
            let outcome = captureRecorder.recordNotification(
                characteristic: channel,
                service: serviceUuid,
                bytes: bytes,
                telemetry: telemetry,
                semanticTelemetry: semanticTelemetry,
                receivedAt: receivedAt ?? clock.now(),
                evidence: captureNotificationEvidence
            )
            if case .accepted = outcome {
                record("capture_queue_depth=\(captureRecorder.writerStatus()?.queuedMessages ?? 0)")
            }
            return outcome
        default:
            return nil
        }
    }

    @discardableResult
    private func startCapture(
        reason: String,
        annotations extraAnnotations: [String] = [],
        evidence: String = "hardware_tested",
        origin: MobileCaptureOriginDto,
        transportOwnership: MobileCaptureTransportOwnershipDto = .borrowed,
        connectionAttempt: ConnectionAttemptToken? = nil
    ) -> Bool {
        guard
            let identity = rustSessionState.beginConsentedCapture(
                origin: origin,
                transportOwnership: transportOwnership,
                connectionAttempt: connectionAttempt
            )
        else { return false }
        let generation = CaptureGeneration(rawValue: identity.value)
        var directory = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        #if DEBUG
            directory = captureDirectoryForTesting ?? directory
        #endif
        let started = captureRecorder.start(
            generation: generation,
            platformIdentifier: connectionSnapshot.token?.platformIdentifier
                ?? advertisement?.peripheralIdentifier.rawValue ?? "ios",
            advertisedServices: advertisement?.advertisedServiceUuids ?? [],
            directory: directory,
            reason: reason,
            annotations: extraAnnotations,
            evidence: evidence,
            origin: origin,
            advertisedName: advertisement?.localName
        )
        guard started else {
            record("capture_error=writer_start_failed")
            _ = rustSessionState.captureWriterStartFailed(generation: identity)
            publishCaptureEvent(.failed(generation: generation))
            return false
        }
        _ = rustSessionState.captureWriterStarted(generation: identity)
        observeDiagnosticCaptureLocation(generation: generation, active: true)
        captureRecorder.publishStarted()
        startCaptureProgressUpdates()
        if let fileURL = captureRecorder.activeFileURL { record("capture_file=\(fileURL.path)") }
        if let outcome = updateCaptureIdentity() {
            _ = acceptCaptureWrite(outcome)
        }
        return true
    }

    /// Refreshes the existing typed snapshot even while the Bluetooth link is quiet.
    /// Scheduling is native; byte counts and writer health still come from Rust.
    private func startCaptureProgressUpdates() {
        guard presentationActive.withLock({ $0 }) else { return }
        captureProgressTimer?.cancel()
        let timer = DispatchSource.makeTimerSource(queue: bleQueue)
        timer.schedule(deadline: .now() + .seconds(1), repeating: .seconds(1))
        timer.setEventHandler { [weak self] in
            guard let self, self.presentationActive.withLock({ $0 }) else { return }
            self.publishCaptureProgress()
        }
        captureProgressTimer = timer
        timer.resume()
    }

    private func cancelFailedConnectionAttempt() {
        connectionDeadlineWorkItem?.cancel()
        connectionDeadlineWorkItem = nil
        liveOwner?.invalidate()
        liveOwner = nil
        if let attempt = connectionAttempt {
            attempt.peripheral.delegate = nil
            if attempt.peripheral.state != .disconnected {
                retiringPeripheralIdentifiers.insert(attempt.peripheral.identifier)
                central?.cancelPeripheralConnection(attempt.peripheral)
            }
        }
        connectionAttempt = nil
        peripheral = nil
    }

    private func acceptCaptureWrite(_ outcome: MobileCaptureWriteOutcomeDto) -> Bool {
        let decision = rustSessionState.applyCaptureWriteOutcome(
            generation: captureGeneration?.dto,
            outcome: outcome
        )
        switch decision {
        case .continue:
            return true
        case .admissionLost:
            publishCaptureProgress()
            return false
        case .rejected, .staleFailure:
            return false
        case .failWriter:
            failCaptureWriteAfterRustDecision()
            return false
        }
    }

    private func applyCaptureWriteOutcomes(_ outcomes: [MobileCaptureWriteOutcomeDto]) {
        guard let generation = captureGeneration else { return }
        for outcome in outcomes {
            let decision = rustSessionState.applyCaptureWriteOutcome(
                generation: generation.dto,
                outcome: outcome
            )
            switch decision {
            case .failWriter:
                failCaptureWriteAfterRustDecision()
                return
            case .admissionLost:
                publishCaptureProgress()
            case .continue, .rejected, .staleFailure:
                break
            }
        }
    }

    private func acceptCaptureWrite(_ accepted: Bool) -> Bool {
        guard !accepted else { return true }
        failCaptureWrite()
        return false
    }

    private func failCaptureWrite() {
        let status = captureRecorder.writerStatus()
        record("capture_error=writer_failed \(status?.lastError ?? "unknown")")
        failCaptureWriter(message: "capture writer queue overrun")
    }

    private func failCaptureWriteAfterRustDecision() {
        let status = captureRecorder.writerStatus()
        record("capture_error=writer_failed \(status?.lastError ?? "unknown")")
        publishAdmittedCaptureFailure(message: "capture writer queue overrun")
    }

    private func failCaptureWriter(message: String) {
        guard
            let generation = captureGeneration,
            rustSessionState.captureWriterFailed(generation: generation.dto)
        else {
            return
        }
        publishAdmittedCaptureFailure(message: message)
    }

    private func publishAdmittedCaptureFailure(message: String) {
        record("capture_error=writer_failed reason=\(message)")
        publishCaptureFailure()
        finishCaptureWriter(priorWriteOutcome: .failed)
    }

    private func finishCaptureAfterLinkDown() {
        guard captureRecorder.hasWriter else { return }
        let outcome = captureRecorder.recordLinkDown()
        finishCaptureWriter(priorWriteOutcome: outcome)
    }

    private func recordCaptureLinkUp() -> MobileCaptureWriteOutcomeDto {
        let maxWriteLength = peripheral.map {
            UInt16(clamping: $0.maximumWriteValueLength(for: .withoutResponse))
        }
        return captureRecorder.recordLinkUp(maxWriteLength: maxWriteLength)
    }

    private func finishCaptureWriter(
        priorWriteOutcome: MobileCaptureWriteOutcomeDto = .accepted
    ) {
        guard let completedCaptureGeneration = captureGeneration, captureRecorder.hasWriter else { return }
        captureProgressTimer?.cancel()
        captureProgressTimer = nil
        publishCaptureProgress()
        _ = rustSessionState.retireCaptureWriter(generation: completedCaptureGeneration.dto)
        observeDiagnosticCaptureLocation(generation: completedCaptureGeneration, active: false)
        captureRecorder.finish(publishesResult: true, priorWriteOutcome: priorWriteOutcome)
    }

    private func observeDiagnosticCaptureLocation(generation: CaptureGeneration, active: Bool) {
        guard let rideMapStateForInitialization else { return }
        do {
            _ = try rideMapStateForInitialization.observeDiagnosticCaptureLocation(
                generation: generation.dto,
                active: active
            )
        } catch {
            Self.logger.error(
                "Failed to observe diagnostic capture location: \(error.localizedDescription, privacy: .public)")
        }
        let reference = WeakCutoutSessionCoreReference(self)
        Task { @MainActor in
            reference.value?.publishRideMapAvailabilityOnMain()
        }
    }

    private func handleCaptureWriterCompletion(_ completion: CaptureWriterCompletion) {
        let decision = rustSessionState.completeCaptureWriter(
            generation: completion.generation.dto,
            completion: completion.completion,
            priorWriteOutcome: completion.priorWriteOutcome
        )
        switch decision {
        case .rejected:
            return
        case .publishArtifact(let artifact, let databasePublicationFailed):
            if databasePublicationFailed {
                record("capture_warning=database_publication_failed; saved_file_retained=true")
            }
            publishCaptureEvent(
                .finished(
                    generation: completion.generation, fileURL: URL(fileURLWithPath: artifact.path),
                    artifactId: artifact.id.value
                ))
        case .publishDatabase(let outcome, let databasePublicationFailed):
            if databasePublicationFailed {
                record("capture_warning=database_publication_failed; database_capture_retained=true")
            }
            publishCaptureEvent(.databaseFinished(generation: completion.generation, outcome: outcome))
        case .publishFailure:
            record("capture_error=writer_finish_failed")
            publishCaptureEvent(.failed(generation: completion.generation))
        }
    }

    #if DEBUG
        func finishConnectionDetectionAtDeadlineForTesting() {
            onBleQueue {
                guard let token = self.connectionSnapshot.token else { return }
                self.finishConnectionDetectionAtDeadline(token: token, on: self.peripheral)
            }
        }

        func publishConnectionSnapshotForTesting() {
            onBleQueue { publishConnectionSnapshot() }
        }

        func deliverAcceptedNotificationForTesting(
            token: ConnectionAttemptToken, channel: CBUUID, service: CBUUID, bytes: Data
        ) {
            onBleQueue {
                guard rustSessionState.connectionAttemptIsCurrent(token: token),
                    let uuid = BluetoothUuid(coreBluetoothUuid: channel)
                else { return }
                receiveAcceptedNotification(
                    token: token, channel: uuid, characteristic: channel,
                    service: service, value: bytes, notificationPeripheral: nil)
            }
        }

        func finishCaptureForTesting(priorWriteOutcome: MobileCaptureWriteOutcomeDto = .accepted) {
            onBleQueue {
                self.finishCaptureWriter(priorWriteOutcome: priorWriteOutcome)
            }
        }

        func acceptCaptureWriteOutcomeForTesting(_ outcome: MobileCaptureWriteOutcomeDto) -> Bool {
            onBleQueue { acceptCaptureWrite(outcome) }
        }
    #endif

    private func captureElapsedMilliseconds() -> UInt64 {
        captureRecorder.elapsedMilliseconds()
    }

    func captureElapsedMilliseconds(since captureStartedAt: MonotonicMilliseconds) -> UInt64 {
        captureRecorder.elapsedMilliseconds(since: captureStartedAt)
    }

    private func updateCaptureIdentity(
        token capturedToken: ConnectionAttemptToken? = nil
    ) -> MobileCaptureWriteOutcomeDto? {
        guard let token = capturedToken ?? connectionSnapshot.token else { return nil }
        return captureRecorder.updateIdentity(from: rustSessionState, token: token)
    }
}

func pevcapAnnotation(key: String, value: String) -> String {
    formatPevcapAnnotation(key: key, value: value)
}

func sanitizedPevcapAnnotation(_ annotation: String) -> String {
    sanitizePevcapAnnotation(annotation: annotation)
}

extension DiscoverySnapshot {
    fileprivate var selectedAdvertisement: CoreBluetoothAdvertisement? {
        selectedPlatformIdentifier.flatMap(advertisement(platformIdentifier:))
    }

    fileprivate var lastAdvertisement: CoreBluetoothAdvertisement? {
        observations.last.map(CoreBluetoothAdvertisement.init(discoveryObservation:))
    }

    fileprivate func advertisement(platformIdentifier: String) -> CoreBluetoothAdvertisement? {
        observations
            .last { $0.platformIdentifier == platformIdentifier }
            .map(CoreBluetoothAdvertisement.init(discoveryObservation:))
    }
}

extension CoreBluetoothAdvertisement {
    fileprivate func withVescNordicUartFallbackName() -> Self {
        guard
            localName?.isEmpty != false,
            advertisedServiceUuids.contains(.vescNordicUartService)
        else {
            return self
        }
        return Self(
            peripheralIdentifier: peripheralIdentifier,
            localName: protocolIdentityFallbackDisplayName(protocolFamily: .vesc),
            advertisedServiceUuids: advertisedServiceUuids,
            manufacturerData: manufacturerData,
            rssiDbm: rssiDbm
        )
    }
}

extension CutoutSessionCore {
    fileprivate func restoreSelectedPeripheral(from restoredPeripherals: [CBPeripheral]) {
        assertOnBleQueue()
        let restoredIdentifiers = restoredPeripherals.map(\.identifier.uuidString)
        guard
            let selectedIdentifier = prepareRestoredConnection(from: restoredIdentifiers),
            let restoredPeripheral = restoredPeripherals.first(where: {
                $0.identifier.uuidString == selectedIdentifier
            })
        else {
            record("central_restore=no_selected_peripheral")
            return
        }

        let restoredAdvertisement = CoreBluetoothAdvertisement(
            peripheralIdentifier: CoreBluetoothPeripheralIdentifier(selectedIdentifier),
            localName: restoredPeripheral.name,
            advertisedServiceUuids: (restoredPeripheral.services ?? [])
                .compactMap { BluetoothUuid(coreBluetoothUuid: $0.uuid) }
        ).withVescNordicUartFallbackName()
        let discovery = rustSessionState.observeDiscovery(
            observation: DiscoveryObservation(restoredAdvertisement)
        )
        _ = rustSessionState.selectDiscoveredPlatform(
            platformIdentifier: selectedIdentifier
        )

        discoveredPeripherals[restoredAdvertisement.peripheralIdentifier] = restoredPeripheral
        prepareConnectionAttempt(to: restoredPeripheral)
        advertisement = restoredAdvertisement
        peripheral = restoredPeripheral
        clearPromotedConnection()
        selectedModel = nil
        isRecordOnly = false
        suppressReconnect = false
        restoredPeripheral.delegate = connectionAttempt
        deviceDetectionSession.reset()
        _ = deviceDetectionSession.observeAdvertisement(
            name: restoredAdvertisement.localName.map { Data($0.utf8) }
        )
        record(
            "central_restore=selected state=\(restoredPeripheral.state.rawValue) observations=\(discovery.observations.count)"
        )

        switch restoredPeripheral.state {
        case .connected:
            if let token = connectionAttempt?.token {
                _ = rustSessionState.connectionLinkEstablished(token: token)
                publishConnectionSnapshot()
            }
            guard prepareRestoredRide() else { return }
            if central?.state == .poweredOn {
                resumeConnectedPeripheral(restoredPeripheral)
            } else {
                setPhase(.discoveringServices)
            }
        case .connecting:
            guard prepareRestoredRide() else { return }
            setPhase(.discoveringServices)
        case .disconnected, .disconnecting:
            record("central_restore=selected_not_connected")
            _ = rustSessionState.disconnectConnectionAttempt()
            cancelFailedConnectionAttempt()
            publishConnectionSnapshot()
            advertisement = nil
            clearPromotedConnection()
            selectedModel = nil
        @unknown default:
            record("central_restore=unknown_peripheral_state")
        }
    }

    @discardableResult
    fileprivate func prepareRestoredRide() -> Bool {
        clearFaultHistoryReadback()
        clearBmsSnapshot()
        clearProtocolIdentityCandidate()
        return true
    }

    fileprivate func resumeConnectedPeripheral(_ peripheral: CBPeripheral) {
        assertOnBleQueue()
        guard liveOwner == nil else { return }
        setPhase(.discoveringServices)
        let services = peripheral.services ?? []
        guard !services.isEmpty else {
            peripheral.discoverServices(nil)
            return
        }

        pendingServiceDiscoveries = Set(services.map(\.uuid))
        for service in services {
            guard let characteristics = service.characteristics, !characteristics.isEmpty else {
                peripheral.discoverCharacteristics(nil, for: service)
                continue
            }
            for characteristic in characteristics {
                if let channel = BluetoothUuid(coreBluetoothUuid: characteristic.uuid) {
                    bindDiscoveredCharacteristic(channel, characteristic)
                }
            }
            recordGattFingerprints(service: service)
            pendingServiceDiscoveries.remove(service.uuid)
        }
        guard pendingServiceDiscoveries.isEmpty else { return }
        if let token = connectionAttempt?.token {
            _ = rustSessionState.observeConnectionGatt(token: token, fingerprints: connectionGattInventory)
        }
        if isDetectingProtocol {
            beginProtocolDetection(on: peripheral)
        } else {
            buildOwner(for: peripheral)
        }
    }
}

extension CutoutSessionCore: CBCentralManagerDelegate {
    public func centralManager(
        _: CBCentralManager,
        willRestoreState dict: [String: Any]
    ) {
        assertOnBleQueue()
        let restoredPeripherals = dict[CBCentralManagerRestoredStatePeripheralsKey] as? [CBPeripheral] ?? []
        record("central_restore=callback peripherals=\(restoredPeripherals.count)")
        restoreSelectedPeripheral(from: restoredPeripherals)
    }

    public func centralManagerDidUpdateState(_ central: CBCentralManager) {
        resolveBluetoothRestorationIfNeeded()
        handleCentralState(central.state) {
            central.scanForPeripherals(withServices: CoreBluetoothScanPolicy.aeroFalcon.coreBluetoothServiceUuids)
            record("central_scan=\(central.isScanning)")
        }
    }

    private func resolveBluetoothRestorationIfNeeded() {
        assertOnBleQueue()
        guard didResolveBluetoothRestoration == false else { return }
        didResolveBluetoothRestoration = true
        let restoredPlatformIdentifier: String? =
            if let peripheral,
                retainsLiveSession,
                peripheral.state == .connected || peripheral.state == .connecting
            {
                peripheral.identifier.uuidString
            } else {
                nil
            }
        publishBluetoothRestoration(restoredPlatformIdentifier)
    }

    func publishBluetoothRestoration(_ restoredPlatformIdentifier: String?) {
        let presentation = onBleQueue {
            SessionConnectionPresentation(
                phase: phase, isRecordOnly: isRecordOnly, connection: connectionSnapshot)
        }
        publishOnMain {
            guard self.connectionSnapshot.generation == presentation.connection.generation else { return }
            self.onBluetoothRestorationResolved?(restoredPlatformIdentifier)
            if restoredPlatformIdentifier != nil {
                guard self.connectionSnapshot.generation == presentation.connection.generation else { return }
                self.onPhaseChange?(presentation)
            }
        }
    }

    func handleCentralState(_ state: CBManagerState, startScan: () -> Void) {
        onBleQueue {
            handleCentralStateOnBleQueue(state, startScan: startScan)
        }
    }

    private func handleCentralStateOnBleQueue(_ state: CBManagerState, startScan: () -> Void) {
        assertOnBleQueue()
        record("central_state=\(state.rawValue)")
        guard state == .poweredOn else {
            cancelPendingReconnect()
            if state != .unknown && state != .resetting {
                cancelPendingSavedConnect()
            }
            if let token = connectionSnapshot.token {
                connectionLinkDownOnBleQueue(token: token)
                connectionDeadlineWorkItem?.cancel()
                publishConnectionSnapshot()
            }
            storedScanState =
                state == .unauthorized
                ? .permissionDenied
                : DevicePickerScanState(status: .bluetoothUnavailable, rows: [])
            publishScanState()
            setPhase(
                state == .unauthorized
                    ? .bluetoothPermissionDenied
                    : .bluetoothUnavailable(rawState: state.rawValue)
            )
            return
        }
        if let peripheral, retainsLiveSession {
            switch peripheral.state {
            case .connected:
                if connectionSnapshot.transport != .connected, let advertisement {
                    connectForProtocolDetection(
                        to: peripheral,
                        using: advertisement,
                        intent: .reconnect
                    )
                    return
                }
                resumeConnectedPeripheral(peripheral)
                record("central_state=restored_session")
                return
            case .connecting:
                record("central_state=restored_session")
                return
            case .disconnected, .disconnecting:
                if let advertisement {
                    connectForProtocolDetection(
                        to: peripheral,
                        using: advertisement,
                        intent: .reconnect
                    )
                    return
                }
            @unknown default:
                break
            }
        }
        storedScanState = DevicePickerScanState(
            status: .scanning,
            discoverySnapshot: rustSessionState.discoverySnapshot()
        )
        publishScanState()
        setPhase(.scanning)
        let services = CoreBluetoothScanPolicy.aeroFalcon.coreBluetoothServiceUuids
        record("scan_supported_services=\(services.map(\.uuidString).joined(separator: ","))")
        startScan()
        if let pending = pendingSavedConnect {
            if let connected = connectIfDiscoveredOrRetrievedOnBleQueue(
                platformIdentifier: pending.platformIdentifier,
                fallbackName: pending.displayName
            ) {
                cancelPendingSavedConnect()
                if !connected {
                    setPhase(.failed(.connectFailed("Device is no longer available")))
                }
            }
        }
    }

    public func centralManager(
        _ central: CBCentralManager,
        didDiscover peripheral: CBPeripheral,
        advertisementData: [String: Any],
        rssi: NSNumber
    ) {
        assertOnBleQueue()
        let advertisement = CoreBluetoothAdvertisement(
            peripheral: peripheral,
            advertisementData: advertisementData,
            rssi: rssi
        )
        discoveredPeripherals[advertisement.peripheralIdentifier] = peripheral
        observeAdvertisement(advertisement)
        let advertisedServices = advertisement.advertisedServiceUuids.map { $0.coreBluetoothUuid.uuidString }.joined(
            separator: ",")
        let candidate = [
            "candidate=\(advertisement.peripheralIdentifier.rawValue)",
            "name=\(advertisement.localName ?? "")",
            "model=\(advertisement.modelHint)",
            "services=\(advertisedServices)",
            "rssi=\(rssi)",
        ].joined(separator: " ")
        record(candidate)
    }

    public func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        assertOnBleQueue()
        guard central === self.central, let attempt = connectionAttempt,
            acceptsConnectionCallback(peripheral, token: attempt.token)
        else { return }
        _ = rustSessionState.connectionLinkEstablished(token: attempt.token)
        publishConnectionSnapshot()
        setPhase(.discoveringServices)
        peripheral.delegate = attempt
        if isRecordOnly || isDetectingProtocol {
            _ = acceptCaptureWrite(recordCaptureLinkUp())
        }
        peripheral.discoverServices(nil)
    }

    public func centralManager(_ central: CBCentralManager, didFailToConnect peripheral: CBPeripheral, error: Error?) {
        assertOnBleQueue()
        guard central === self.central else { return }
        if drainRetiredConnection(peripheral) { return }
        record("connect_failed=\(peripheral.identifier.uuidString) error=\(String(describing: error))")
        handleDisconnect(from: peripheral, error: error)
    }

    public func centralManager(
        _ central: CBCentralManager,
        didDisconnectPeripheral peripheral: CBPeripheral,
        error: Error?
    ) {
        assertOnBleQueue()
        guard central === self.central else { return }
        if drainRetiredConnection(peripheral) { return }
        handleDisconnect(from: peripheral, error: error)
    }
}

extension CutoutSessionCore: CBPeripheralDelegate {
    public func peripheralIsReady(toSendWriteWithoutResponse peripheral: CBPeripheral) {
        assertOnBleQueue()
        guard self.peripheral === peripheral else { return }
        flushPendingWithoutResponseWrites()
    }

    public func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: Error?) {
        assertOnBleQueue()
        if let error {
            setPhase(.failed(.serviceDiscoveryFailed(error.sessionMessage)))
            return
        }
        let services = peripheral.services ?? []
        if services.isEmpty {
            if let token = connectionAttempt?.token {
                _ = rustSessionState.observeConnectionGatt(token: token, fingerprints: [])
            }
            recordUnresolvedProtocolDetection(.unsupported, on: peripheral)
            return
        }
        record("services=\(services.map { $0.uuid.uuidString }.joined(separator: ","))")
        pendingServiceDiscoveries = Set(services.map(\.uuid))
        services.forEach {
            peripheral.discoverCharacteristics(nil, for: $0)
        }
    }

    public func peripheral(
        _ peripheral: CBPeripheral,
        didDiscoverCharacteristicsFor service: CBService,
        error: Error?
    ) {
        assertOnBleQueue()
        if let error {
            setPhase(.failed(.characteristicDiscoveryFailed(error.sessionMessage)))
            return
        }
        service.characteristics?.forEach { characteristic in
            if let channel = BluetoothUuid(coreBluetoothUuid: characteristic.uuid) {
                bindDiscoveredCharacteristic(channel, characteristic)
            }
        }
        recordGattFingerprints(service: service)
        pendingServiceDiscoveries.remove(service.uuid)
        if pendingServiceDiscoveries.isEmpty, let token = connectionAttempt?.token {
            _ = rustSessionState.observeConnectionGatt(token: token, fingerprints: connectionGattInventory)
        }
        if isRecordOnly {
            subscribeRecordOnlyCharacteristics(service.characteristics ?? [], on: peripheral)
            if pendingServiceDiscoveries.isEmpty {
                if let token = connectionAttempt?.token {
                    _ = rustSessionState.connectionTransportFailed(token: token)
                    publishConnectionSnapshot()
                }
                setPhase(.live)
            }
            return
        }
        if isDetectingProtocol {
            if pendingServiceDiscoveries.isEmpty {
                beginProtocolDetection(on: peripheral)
            }
            return
        }
        if pendingServiceDiscoveries.isEmpty {
            buildOwner(for: peripheral)
        }
    }

    public func peripheral(
        _: CBPeripheral,
        didUpdateValueFor characteristic: CBCharacteristic,
        error: Error?
    ) {
        assertOnBleQueue()
        guard let channel = BluetoothUuid(coreBluetoothUuid: characteristic.uuid) else {
            return
        }
        switch coreBluetoothCallbackDisposition(
            subscribed: subscribedCharacteristics[channel],
            callback: characteristic,
            error: error
        ) {
        case .ignored:
            record(
                "notification_ignored=unbound_characteristic service=\(characteristic.service?.uuid.uuidString ?? "unknown") characteristic=\(characteristic.uuid.uuidString)"
            )
            return
        case .failed(let error):
            setPhase(.failed(.notificationFailed(error.sessionMessage)))
            return
        case .accepted:
            break
        }
        guard let value = characteristic.value else {
            return
        }
        receiveAcceptedNotification(
            token: connectionAttempt?.token ?? connectionSnapshot.token,
            channel: channel, characteristic: characteristic.uuid,
            service: characteristic.service?.uuid, value: value,
            notificationPeripheral: characteristic.service?.peripheral)
    }

    /// Observation may retire this callback's token; retain it through capture reconciliation.
    private func receiveAcceptedNotification(
        token: ConnectionAttemptToken?, channel: BluetoothUuid, characteristic: CBUUID,
        service: CBUUID?, value: Data, notificationPeripheral: CBPeripheral?
    ) {
        let receivedAt = clock.now()
        let serviceBytes = service.flatMap { BluetoothUuid(coreBluetoothUuid: $0)?.bytes } ?? Data()
        let detectionResolution = observeDetectionNotification(
            channel: channel, service: serviceBytes, bytes: value, token: token)
        var detectionCaptureOutcomes: [MobileCaptureWriteOutcomeDto] = []
        if detectionResolution.protocolConflict,
            let outcome = captureFrame(
                direction: "notify", characteristic: characteristic, service: service,
                bytes: value, receivedAt: receivedAt)
        {
            detectionCaptureOutcomes.append(outcome)
        }
        if let token, let outcome = updateCaptureIdentity(token: token) {
            detectionCaptureOutcomes.append(outcome)
        }
        applyCaptureWriteOutcomes(detectionCaptureOutcomes)
        if detectionResolution.protocolConflict {
            setPhase(.failed(.identificationFailed(.conflictingEvidence)))
            finishCaptureAfterLinkDown()
            return
        }
        if isDetectingProtocol {
            guard promoteProtocolDetectionIfResolved(detectionResolution, on: notificationPeripheral) == .promoted
            else {
                if let outcome = captureFrame(
                    direction: "notify",
                    characteristic: characteristic,
                    service: service,
                    bytes: value
                ) {
                    _ = acceptCaptureWrite(outcome)
                }
                publishCaptureProgress()
                if isDetectingProtocol, channel.bluetooth16Value == 0xffe1,
                    deviceDetectionSession.nextBegodeProbeExpiry() == nil
                {
                    finishProtocolDetectionOrRecord(
                        detectionResolution,
                        on: notificationPeripheral
                    )
                }
                return
            }
        }
        if isRecordOnly {
            if let outcome = captureFrame(
                direction: "notify",
                characteristic: characteristic,
                service: service,
                bytes: value
            ) {
                _ = acceptCaptureWrite(outcome)
            }
            record("record_only_notification=\(characteristic.uuidString) bytes=\(value.count)")
            publishCaptureProgress()
            return
        }
        guard let liveOwner else {
            return
        }
        do {
            let receivedAt = clock.now()
            let ingestStartedAt = receivedAt
            let step = try ingestAcceptedLiveNotification(
                AcceptedLiveNotificationIngress(
                    channel: channel, service: serviceBytes, bytes: value, receivedAt: receivedAt),
                using: liveOwner
            )
            let ingestFinishedAt = clock.now()
            let ingestMilliseconds =
                ingestFinishedAt.rawValue >= ingestStartedAt.rawValue
                ? ingestFinishedAt.rawValue - ingestStartedAt.rawValue
                : 0
            let captureOutcome = captureFrame(
                direction: "notify",
                characteristic: characteristic,
                service: service,
                bytes: value,
                telemetry: step.actions.compactMap(\.rawTelemetry).last,
                semanticTelemetry: step.semanticTelemetry,
                captureNotificationEvidence: step.captureNotificationEvidence,
                receivedAt: receivedAt
            )
            record("notification=\(characteristic.uuidString) bytes=\(value.count)")
            publishCaptureProgress()
            record("speed=\(step.snapshot?.speed.map { String($0.value) } ?? "nil")")
            record("voltage=\(step.snapshot?.voltage.map { String($0.value) } ?? "nil")")
            record("battery_estimated=\(step.snapshot?.batteryLevelEstimated.map { String($0.value) } ?? "nil")")
            record("live_records=\(liveOwner.records.count)")
            record("notification_ingest_ms=\(ingestMilliseconds)")
            record("rust_decode_ms=\(ingestMilliseconds)")
            applyNotificationStep(step, receivedAt: receivedAt, captureOutcome: captureOutcome)
            if captureOutcome != nil, captureOutcome != .accepted {
                record("display_reduction_preserved_after_capture_failure=true")
            }
        } catch {
            record("notification_ingest_error=\(error)")
            setPhase(.failed(.notificationIngestFailed(error.sessionMessage)))
        }
    }

    private func ingestAcceptedLiveNotification(
        _ ingress: AcceptedLiveNotificationIngress,
        using owner: DeviceSessionTransport
    ) throws -> CoreBluetoothSessionStep {
        try owner.handleNotification(
            bytes: ingress.bytes,
            channel: ingress.channel,
            service: ingress.service,
            at: ingress.receivedAt
        )
    }

    public func peripheral(
        _: CBPeripheral,
        didUpdateNotificationStateFor characteristic: CBCharacteristic,
        error: Error?
    ) {
        assertOnBleQueue()
        guard let channel = BluetoothUuid(coreBluetoothUuid: characteristic.uuid) else {
            return
        }
        switch coreBluetoothCallbackDisposition(
            subscribed: subscribedCharacteristics[channel],
            callback: characteristic,
            error: error
        ) {
        case .ignored:
            record(
                "notification_state_ignored=unbound_characteristic service=\(characteristic.service?.uuid.uuidString ?? "unknown") characteristic=\(characteristic.uuid.uuidString)"
            )
            return
        case .failed(let error):
            setPhase(.failed(.notificationFailed(error.sessionMessage)))
            return
        case .accepted:
            break
        }
        if isDetectingProtocol, channel.bluetooth16Value == 0xffe1, characteristic.isNotifying {
            startEucProtocolDetection(on: characteristic.service?.peripheral)
            return
        }
        if isDetectingProtocol, channel == .vescNordicUartNotify, characteristic.isNotifying {
            requestVescIdentification(on: characteristic.service?.peripheral)
            return
        }
        liveOwner?.handleNotificationStateUpdate(
            channel: channel,
            isNotifying: characteristic.isNotifying,
            error: error
        )
    }
}

extension CutoutSessionCore {
    fileprivate func bindDiscoveredCharacteristic(_ channel: BluetoothUuid, _ characteristic: CBCharacteristic) {
        guard let existing = subscribedCharacteristics[channel] else {
            subscribedCharacteristics[channel] = characteristic
            return
        }
        if let preferredData = mobilePreferredSubscriptionService(channel: channel.bytes),
            let preferredUuid = BluetoothUuid(preferredData)
        {
            let preferredCbUuid = preferredUuid.coreBluetoothUuid
            if characteristic.service?.uuid == preferredCbUuid {
                subscribedCharacteristics[channel] = characteristic
                return
            }
            if existing.service?.uuid == preferredCbUuid {
                return
            }
        }
        guard preferredServiceUuid(for: selectedProtocol, route: selectedRoute) == characteristic.service?.uuid else {
            return
        }
        if existing.service?.uuid != characteristic.service?.uuid {
            subscribedCharacteristics[channel] = characteristic
        }
    }

    fileprivate func preferredServiceUuid(
        for protocolFamily: DeviceDetectionProtocolFamily?,
        route: DevicePickerConnectionRoute?
    ) -> CBUUID? {
        switch protocolFamily {
        case .vesc:
            return BluetoothUuid.vescNordicUartService.coreBluetoothUuid
        case .veteranLeaperkimNosfet, .begodeGotway:
            return BluetoothUuid.bluetooth16(0xffe0).coreBluetoothUuid
        case .backfire, .catalog:
            return nil
        case nil:
            switch route {
            case .electricUnicycle:
                return BluetoothUuid.bluetooth16(0xffe0).coreBluetoothUuid
            case .onewheel, .eskate, .scooter, nil:
                return nil
            }
        }
    }

    private func subscribePassiveObservationChannels(on peripheral: CBPeripheral) -> Bool {
        let fingerprints = subscribedCharacteristics.compactMap {
            channel, characteristic -> MobileGattFingerprintDto? in
            guard let serviceUuid = characteristic.service.flatMap({ BluetoothUuid(coreBluetoothUuid: $0.uuid) })
            else { return nil }
            return MobileGattFingerprintDto(
                service: serviceUuid.bytes,
                characteristic: channel.bytes,
                roles: characteristic.mobileGattRoles,
                verification: .sourceVerified
            )
        }
        var didSubscribe = false
        for channelBytes in mobileDiscoverySubscriptionChannels(fingerprints: fingerprints) {
            guard let channel = BluetoothUuid(channelBytes),
                channel != .bluetooth16(0xffe1),
                channel != .vescNordicUartNotify,
                let characteristic = subscribedCharacteristics[channel]
            else { continue }
            let requiresNotify = mobileSubscriptionRequiresNotify(channel: channel.bytes)
            let properties = characteristic.properties
            let subscribable =
                properties.contains(.notify)
                || (!requiresNotify && properties.contains(.indicate))
            guard subscribable else { continue }
            if !characteristic.isNotifying {
                peripheral.setNotifyValue(true, for: characteristic)
            }
            didSubscribe = true
        }
        return didSubscribe
    }

    fileprivate func assertOnBleQueue() {
        dispatchPrecondition(condition: .onQueue(bleQueue))
    }
}

extension CutoutSessionCore: CoreBluetoothOperationSink {
    public func subscribe(channel: BluetoothUuid) {
        guard let characteristic = subscribedCharacteristics[channel] else {
            setPhase(.failed(.missingNotifyChannel))
            return
        }
        let requiresNotify = mobileSubscriptionRequiresNotify(channel: channel.bytes)
        let properties = characteristic.properties
        guard
            properties.contains(.notify)
                || (!requiresNotify && properties.contains(.indicate))
        else {
            setPhase(.failed(.missingNotifyChannel))
            return
        }
        if characteristic.isNotifying {
            // Protocol detection owns the initial subscription. The live owner
            // must adopt it without waiting for a second state-change callback.
            liveOwner?.handleNotificationStateUpdate(channel: channel, isNotifying: true, error: nil)
            return
        }
        peripheral?.setNotifyValue(true, for: characteristic)
    }

    public func writeWithoutResponse(
        channel: BluetoothUuid, bytes: Data, priority: CoreBluetoothWritePriority, isCurrent: @escaping () -> Bool,
        onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition {
        submitCharacteristicWrite(
            channel: channel, bytes: bytes, writeType: .withoutResponse,
            priority: priority, isCurrent: isCurrent, onReceipt: onReceipt
        )
    }

    public func writeWithResponse(
        channel: BluetoothUuid, bytes: Data, priority: CoreBluetoothWritePriority, isCurrent: @escaping () -> Bool,
        onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition {
        submitCharacteristicWrite(
            channel: channel, bytes: bytes, writeType: .withResponse,
            priority: priority, isCurrent: isCurrent, onReceipt: onReceipt
        )
    }

    private func submitCharacteristicWrite(
        channel: BluetoothUuid, bytes: Data, writeType: CBCharacteristicWriteType,
        priority: CoreBluetoothWritePriority, isCurrent: @escaping () -> Bool,
        onReceipt: @escaping (CoreBluetoothWriteDisposition) -> Void
    ) -> CoreBluetoothWriteDisposition {
        observeDetectionProbeWrite(channel: channel, bytes: bytes)
        guard let characteristic = subscribedCharacteristics[channel] else {
            setPhase(.failed(.missingWriteChannel))
            onReceipt(.rejected)
            return .rejected
        }
        let requiredProperty: CBCharacteristicProperties =
            writeType == .withResponse ? .write : .writeWithoutResponse
        guard characteristic.properties.contains(requiredProperty) else {
            setPhase(.failed(.missingWriteChannel))
            onReceipt(.rejected)
            return .rejected
        }
        guard let peripheral else {
            onReceipt(.rejected)
            return .rejected
        }
        guard isCurrent() else {
            onReceipt(.cancelled)
            return .cancelled
        }
        return bluetoothWriteAdapter.submit(
            channel: channel,
            bytes: bytes,
            writeType: writeType,
            priority: priority,
            peripheral: peripheral,
            characteristic: characteristic,
            isCurrent: { [weak self] in
                self?.peripheral === peripheral && isCurrent()
            },
            onReceipt: onReceipt
        )
    }

    public func canSubmitWithoutResponse() -> Bool {
        peripheral?.canSendWriteWithoutResponse ?? false
    }

    private func flushPendingWithoutResponseWrites() {
        guard let peripheral else { return }
        bluetoothWriteAdapter.flush(peripheral: peripheral) { [weak self] in
            self?.peripheral === peripheral
        }
    }

    public func peripheralIsReadyToSendWithoutResponse() {
        flushPendingWithoutResponseWrites()
    }

    public func clearPendingWithoutResponseWrites() {
        bluetoothWriteAdapter.clear()
    }

    public func disconnect() {
        guard let peripheral else {
            return
        }
        central?.cancelPeripheralConnection(peripheral)
    }

}

extension CutoutSessionCore {
    func recordGattFingerprints(service: CBService) {
        guard let serviceUuid = BluetoothUuid(coreBluetoothUuid: service.uuid) else {
            return
        }
        connectionGattInventory.removeAll { $0.service == serviceUuid.bytes }
        for characteristic in service.characteristics ?? [] {
            guard let characteristicUuid = BluetoothUuid(coreBluetoothUuid: characteristic.uuid) else {
                continue
            }
            let fingerprint = MobileGattFingerprintDto(
                service: serviceUuid.bytes,
                characteristic: characteristicUuid.bytes,
                roles: characteristic.mobileGattRoles,
                verification: .hardwareVerified
            )
            connectionGattInventory.append(fingerprint)
            guard acceptCaptureWrite(captureRecorder.addGattFingerprint(fingerprint)) else { return }
        }
    }

    func subscribeRecordOnlyCharacteristics(_ characteristics: [CBCharacteristic], on peripheral: CBPeripheral) {
        characteristics
            .filter { characteristic in
                guard let channel = BluetoothUuid(coreBluetoothUuid: characteristic.uuid),
                    let service = characteristic.service.flatMap({
                        BluetoothUuid(coreBluetoothUuid: $0.uuid)
                    })
                else {
                    return characteristic.properties.contains(.notify)
                        || characteristic.properties.contains(.indicate)
                }
                return mobileCaptureSubscriptionPermitted(
                    fingerprint: MobileGattFingerprintDto(
                        service: service.bytes,
                        characteristic: channel.bytes,
                        roles: characteristic.mobileGattRoles,
                        verification: .hardwareVerified
                    ))
            }
            .forEach { peripheral.setNotifyValue(true, for: $0) }
    }

    func observeDetectionProbeWrite(channel: BluetoothUuid, bytes: Data) {
        guard channel.bluetooth16Value == 0xffe1,
            let probe = deviceDetectionSession.observeBegodeProbeWrite(bytes: bytes, at: clock.now())
        else {
            return
        }

        scheduleBegodeProbeExpiry()
        switch probe {
        case .begodeName:
            annotateDetection("begode_probe_write=model")
        case .begodeFirmware:
            annotateDetection("begode_probe_write=firmware")
        case .begodeImu:
            annotateDetection("begode_probe_write=imu")
        }
    }

    @discardableResult
    func observeDetectionNotification(
        channel: BluetoothUuid, service: Data = Data(), bytes: Data,
        token capturedToken: ConnectionAttemptToken? = nil
    ) -> DeviceDetectionResolution {
        let previous = deviceDetectionSession.resolution
        let current: DeviceDetectionResolution
        if let token = capturedToken ?? connectionAttempt?.token,
            let resolution = rustSessionState.observeConnectionNotificationOnChannel(
                token: token, channel: channel.bytes, service: service, bytes: bytes)
        {
            current = DeviceDetectionResolution(resolution)
        } else if connectionAttempt == nil {
            // Standalone decoder fixtures have no platform connection attempt.
            current = identificationProbeTransport.observeNotification(channel: channel, bytes: bytes)
        } else {
            return previous
        }
        if channel.bluetooth16Value == 0xffe1 {
            advanceIdentificationQueries()
            scheduleBegodeProbeExpiry()
            if current.modelBanner != nil, current.modelBanner != previous.modelBanner {
                annotateDetection("begode_probe_response=model")
            }
            if current.firmwareBanner != nil, current.firmwareBanner != previous.firmwareBanner {
                annotateDetection("begode_probe_response=firmware")
            }
            if current.imuBanner != nil, current.imuBanner != previous.imuBanner {
                annotateDetection("begode_probe_response=imu")
            }
        }
        publishDetectionIdentityCandidate(current)
        guard channel.bluetooth16Value == 0xffe1,
            current.malformedProbeResponse != previous.malformedProbeResponse,
            let malformedProbeResponse = current.malformedProbeResponse
        else {
            return current
        }
        switch malformedProbeResponse {
        case .begodeName:
            annotateDetection("begode_probe_malformed=model")
        case .begodeFirmware:
            annotateDetection("begode_probe_malformed=firmware")
        case .begodeImu:
            annotateDetection("begode_probe_malformed=imu")
        }
        return current
    }

    func expireOutstandingBegodeProbeResponses() {
        onBleQueue {
            let expired = deviceDetectionSession.expireBegodeProbeResponses(at: clock.now())
            publishMissingBegodeProbeResponses(expired)
            advanceIdentificationQueries()
            scheduleBegodeProbeExpiry()
            if !expired.isEmpty, begodeProbeExpiryWorkItem == nil, let peripheral {
                finishProtocolDetectionOrRecord(deviceDetectionSession.resolution, on: peripheral)
            }
        }
    }

    func markOutstandingBegodeProbeResponsesMissing() {
        let missing = deviceDetectionSession.markBegodeProbeResponsesMissing()
        publishMissingBegodeProbeResponses(missing)
        clearPendingBegodeProbeResponses()
    }

    private func advanceIdentificationQueries() {
        guard isDetectingProtocol || liveOwner != nil else { return }
        // Rust owns family eligibility, ordering and pending-response state.
        // Native code only executes the next admitted query on this attempt.
        identificationProbeTransport.notificationsEnabled(at: clock.now(), using: self)
    }

    private func publishMissingBegodeProbeResponses(_ probes: [DeviceDetectionPendingProbe]) {
        for (probe, label) in [
            (DeviceDetectionPendingProbe.begodeName, "model"),
            (.begodeFirmware, "firmware"),
            (.begodeImu, "imu"),
        ] where probes.contains(probe) {
            annotateDetection("begode_probe_missing=\(label)")
        }
        guard !probes.isEmpty else {
            return
        }
        publishDetectionIdentityCandidate(deviceDetectionSession.resolution)
    }

    private func clearPendingBegodeProbeResponses() {
        begodeProbeExpiryWorkItem?.cancel()
        begodeProbeExpiryWorkItem = nil
    }

    private func promoteProtocolDetectionIfResolved(
        _ resolution: DeviceDetectionResolution,
        on peripheral: CBPeripheral?,
        allowClosestMatch: Bool = false
    ) -> ProtocolDetectionResolutionOutcome {
        guard isDetectingProtocol, let peripheral, let advertisement else {
            return .pending
        }
        guard let token = connectionAttempt?.token else { return .pending }
        let candidate = rustSessionState.connectionAdmissionCandidate(
            platformIdentifier: advertisement.peripheralIdentifier.rawValue,
            displayName: advertisement.localName
                ?? protocolIdentityFallbackDisplayName(
                    protocolFamily: resolution.protocolFamily,
                    catalogProtocolID: resolution.catalogProtocolID
                ),
            allowClosestMatch: allowClosestMatch
        )
        let (identificationComplete, candidateRoute, candidateModel, failure):
            (
                Bool, DevicePickerConnectionRoute?, ElectricUnicycleModel?, IdentificationProbeFailure
            ) =
                switch DevicePickerCandidateSupport(candidate) {
                case .supported(let route, let model):
                    // Resolve exactly once from the Rust-owned candidate and retain its route/model.
                    (true, route, model, .unsupported)
                case .conflicting:
                    (allowClosestMatch, nil, nil, .conflictingEvidence)
                case .probeRecommended, .unknownRecordable, .knownUnsupported, .ambiguous, .rejectedNoise,
                    .manualEntry, .unsupported:
                    (allowClosestMatch, nil, nil, .unsupported)
                }
        let resolved = rustSessionState.resolveDeviceSession(
            token: token, identificationComplete: identificationComplete, nowMs: clock.now().rawValue
        )
        let outcome = handleProtocolDetectionResolution(
            resolved, resolution: resolution, failure: failure,
            candidateRoute: candidateRoute, candidateModel: candidateModel, on: peripheral
        )
        guard outcome == .pending, allowClosestMatch else { return outcome }
        recordUnresolvedProtocolDetection(failure, on: peripheral)
        return .resolved
    }

    private enum ProtocolDetectionResolutionOutcome: Equatable {
        case pending
        case promoted
        case resolved
    }

    /// Applies Rust's readiness/token result once for both ordinary and deadline paths.
    private func handleProtocolDetectionResolution(
        _ resolved: MobileDeviceSessionSnapshotDto,
        resolution: DeviceDetectionResolution,
        failure: IdentificationProbeFailure,
        candidateRoute: DevicePickerConnectionRoute? = nil,
        candidateModel: ElectricUnicycleModel? = nil,
        on peripheral: CBPeripheral?
    ) -> ProtocolDetectionResolutionOutcome {
        guard let token = resolved.connection.token,
            connectionAttempt?.token == token,
            rustSessionState.connectionAttemptIsCurrent(token: token)
        else { return .pending }
        switch resolved.connection.readiness {
        case .verified:
            guard rustSessionState.verifiedConnectionAttemptIsCurrent(token: token) else { return .resolved }
            guard let peripheral else {
                connectionDeadlineWorkItem?.cancel()
                clearProtocolDetectionExpiry()
                publishConnectionSnapshot()
                return .resolved
            }
            return promoteVerifiedProtocolDetection(
                resolved, resolution: resolution, candidateRoute: candidateRoute,
                candidateModel: candidateModel, on: peripheral
            ) ? .promoted : .resolved
        case .recordOnly:
            recordUnresolvedProtocolDetection(failure, on: peripheral)
            return .resolved
        case .pending:
            return .pending
        case .disconnected, .failed, .conflicted:
            return .resolved
        }
    }

    /// A Rust verified token is the only authority that can promote a live session.
    private func promoteVerifiedProtocolDetection(
        _ resolved: MobileDeviceSessionSnapshotDto,
        resolution: DeviceDetectionResolution,
        candidateRoute: DevicePickerConnectionRoute?,
        candidateModel: ElectricUnicycleModel?,
        on peripheral: CBPeripheral
    ) -> Bool {
        guard let token = resolved.connection.token,
            connectionAttempt?.token == token,
            rustSessionState.verifiedConnectionAttemptIsCurrent(token: token)
        else { return false }
        connectionDeadlineWorkItem?.cancel()
        publishConnectionSnapshot()
        clearProtocolDetectionExpiry()
        let identityRoute = resolved.identity.flatMap { DevicePickerConnectionRoute(vehicleKind: $0.vehicleKind) }
        let route = candidateRoute ?? identityRoute
        let family = resolution.protocolFamily
        selectedRoute = route
        selectedProtocol = family
        promotedLiveSession = true
        selectedModel = candidateModel
        if let family { annotateDetection("protocol_detection_resolved=\(family.detectionAnnotation)") }
        if let route { annotateDetection("route=\(route.rawValue)") }
        buildOwner(for: peripheral)
        return liveOwner != nil
    }

    private func finishConnectionDetectionAtDeadline(token: ConnectionAttemptToken, on peripheral: CBPeripheral?) {
        guard rustSessionState.connectionAttemptIsCurrent(token: token), connectionSnapshot.token == token else {
            return
        }
        let resolution = deviceDetectionSession.resolution
        let resolved = rustSessionState.resolveDeviceSession(
            token: token, identificationComplete: true, nowMs: clock.now().rawValue
        )
        let outcome = handleProtocolDetectionResolution(
            resolved, resolution: resolution, failure: .timedOut, on: peripheral
        )
        guard outcome == .pending else { return }
        if connectionSnapshot.readiness == .pending {
            let expired = rustSessionState.expireConnectionAttempt(token: token, nowMs: clock.now().rawValue)
            _ = handleProtocolDetectionResolution(
                rustSessionState.deviceSessionSnapshot(), resolution: resolution,
                failure: .timedOut, on: peripheral
            )
            if expired.readiness == .recordOnly { publishConnectionSnapshot() }
        }
    }

    private func finishProtocolDetectionOrRecord(
        _ resolution: DeviceDetectionResolution,
        on peripheral: CBPeripheral?
    ) {
        // Transport setup and unanswered probes are not protocol identity.
        // Leave this attempt pending so a valid frame can promote it; the
        // connection deadline owns the capture-only fallback if no protocol
        // evidence ever arrives.
        guard isDetectingProtocol else { return }
        switch ProtocolDetectionFinishDecision(resolution: resolution) {
        case .awaitPassiveEvidence:
            return
        case .evaluateResolvedEvidence:
            break
        }

        guard
            promoteProtocolDetectionIfResolved(
                resolution, on: peripheral, allowClosestMatch: true
            ) == .pending
        else {
            return
        }

        recordUnresolvedProtocolDetection(.unsupported, on: peripheral)
    }

    private func requestVescIdentification(on peripheral: CBPeripheral?) {
        let reported = peripheral?.maximumWriteValueLength(for: .withoutResponse) ?? 20
        let limit = TransportWriteLimitBytes(UInt16(clamping: max(reported, 20)))
        identificationProbeTransport.requestVescIdentification(
            at: clock.now(),
            writeLimit: limit,
            using: self
        )
    }

    private func beginProtocolDetection(on peripheral: CBPeripheral) {
        setPhase(.subscribing)
        var subscribed = false
        if let characteristic = subscribedCharacteristics[.bluetooth16(0xffe1)] {
            if characteristic.isNotifying {
                startEucProtocolDetection(on: peripheral)
            } else {
                identificationProbeTransport.subscribe(using: self)
            }
            subscribed = true
        }
        if let characteristic = subscribedCharacteristics[.vescNordicUartNotify] {
            scheduleProtocolDetectionExpiry(on: peripheral)
            if characteristic.isNotifying {
                requestVescIdentification(on: peripheral)
            } else {
                identificationProbeTransport.subscribeVesc(using: self)
            }
            subscribed = true
        }
        if subscribePassiveObservationChannels(on: peripheral) {
            subscribed = true
        }
        if !subscribed {
            recordUnresolvedProtocolDetection(.unsupported, on: peripheral)
        }
    }

    private func startEucProtocolDetection(on peripheral: CBPeripheral?) {
        switch identificationProbeTransport.notificationsEnabled(at: clock.now(), using: self) {
        case .noProbeNeeded:
            if promoteProtocolDetectionIfResolved(deviceDetectionSession.resolution, on: peripheral) == .pending {
                finishProtocolDetectionOrRecord(deviceDetectionSession.resolution, on: peripheral)
            }
        case .unsupported:
            finishProtocolDetectionOrRecord(deviceDetectionSession.resolution, on: peripheral)
        case .writes, .alreadyPending:
            break
        }
    }

    func recordUnresolvedProtocolDetection(
        _ failure: IdentificationProbeFailure,
        on peripheral: CBPeripheral?
    ) {
        onBleQueue {
            if rustSessionState.shouldRetryIdentification() {
                annotateDetection("protocol_detection_retry=\(failure)")
                recoverConnection(after: .identificationFailed(failure)) {
                    if let peripheral { self.central?.cancelPeripheralConnection(peripheral) }
                }
                return
            }
            enterUnresolvedCapture(failure, on: peripheral)
        }
    }

    private func enterUnresolvedCapture(
        _ failure: IdentificationProbeFailure,
        on peripheral: CBPeripheral?
    ) {
        if let token = connectionSnapshot.token, connectionSnapshot.readiness == .pending {
            _ = rustSessionState.connectionTransportFailed(token: token)
        }
        connectionDeadlineWorkItem?.cancel()
        publishConnectionSnapshot()
        isRecordOnly = true
        clearProtocolDetectionExpiry()
        clearPendingBegodeProbeResponses()
        clearPromotedConnection()
        selectedModel = nil
        liveOwner = nil
        annotateDetection("protocol_detection_unresolved=\(failure)")
        if let peripheral {
            peripheral.services?.forEach {
                subscribeRecordOnlyCharacteristics($0.characteristics ?? [], on: peripheral)
            }
        }
        setPhase(.live)
    }

    private func scheduleBegodeProbeExpiry() {
        begodeProbeExpiryWorkItem?.cancel()
        guard
            let deadline = deviceDetectionSession.nextBegodeProbeExpiry()
        else {
            begodeProbeExpiryWorkItem = nil
            return
        }

        let now = clock.now().rawValue
        let delay = deadline.rawValue > now ? deadline.rawValue - now : 0
        let generation = connectionSnapshot.generation
        let work = DispatchWorkItem { [weak self] in
            guard let self, self.connectionSnapshot.generation == generation else { return }
            self.expireOutstandingBegodeProbeResponses()
        }
        begodeProbeExpiryWorkItem = work
        bleQueue.asyncAfter(
            deadline: .now() + .milliseconds(Int(clamping: delay)),
            execute: work
        )
    }

    private func scheduleProtocolDetectionExpiry(on peripheral: CBPeripheral) {
        protocolDetectionExpiryWorkItem?.cancel()
        let delay = ProtocolDetectionResponsePolicy.timeoutAfter.rawValue
        let generation = connectionSnapshot.generation
        let work = DispatchWorkItem { [weak self, weak peripheral] in
            guard let self, self.connectionSnapshot.generation == generation,
                self.isDetectingProtocol
            else { return }
            if let peripheral,
                self.subscribedCharacteristics[.vescNordicUartNotify]?.isNotifying == true,
                self.deviceDetectionSession.resolution.protocolFamily == nil
            {
                self.record("protocol_detection_vesc_reprobe=true")
                self.requestVescIdentification(on: peripheral)
                self.scheduleProtocolDetectionExpiry(on: peripheral)
                return
            }
            self.finishProtocolDetectionOrRecord(self.deviceDetectionSession.resolution, on: peripheral)
        }
        protocolDetectionExpiryWorkItem = work
        bleQueue.asyncAfter(
            deadline: .now() + .milliseconds(Int(clamping: delay)),
            execute: work
        )
    }

    private func clearProtocolDetectionExpiry() {
        protocolDetectionExpiryWorkItem?.cancel()
        protocolDetectionExpiryWorkItem = nil
    }

    func annotateDetection(_ annotation: String) {
        guard acceptCaptureWrite(captureRecorder.addAnnotation(annotation)) else { return }
        record(annotation)
    }
}

extension CutoutSessionCore {
    #if DEBUG
        @MainActor
        public func refreshPhoneLocationAuthorizationForTesting() {
            phoneLocationAdapter.refreshAuthorizationForTesting()
        }

        @MainActor
        public func deliverPhoneLocationsForTesting(_ locations: [CLLocation]) {
            _ = captureRecorder
            _ = rideMapRecorder
            _ = locationEffects
            phoneLocationAdapter.deliverLocationsForTesting(locations)
        }
    #endif

    func handlePhoneLocationUpdate(_ update: PhoneLocationUpdate) {
        locationEffects.ingest(update)
    }

    func handleCaptureLocationWriteResult(_ captureResult: CaptureLocationWriteResult) {
        guard let generation = captureResult.generation else { return }
        let reference = WeakCutoutSessionCoreReference(self)
        bleQueue.async { [reference, generation, outcome = captureResult.outcome] in
            guard let core = reference.value, core.captureGeneration == generation else { return }
            let decision = core.rustSessionState.applyCaptureWriteOutcome(generation: generation.dto, outcome: outcome)
            switch decision {
            case .continue, .staleFailure:
                break
            case .failWriter:
                core.failCaptureWriteAfterRustDecision()
            case .admissionLost:
                core.publishCaptureProgress()
                core.record("capture_warning=location_batch_rejected")
            case .rejected:
                core.record("capture_warning=location_batch_rejected")
            }
        }
    }

    public func startRideMapGpsOnly(
        atMs: UInt64,
        musicHistoryPolicy: MobileMusicHistoryPolicyDto
    ) async throws -> MobileRideMapSnapshotDto {
        let snapshot = try await rideMapRecorder.startGpsOnly(atMs: atMs, musicHistoryPolicy: musicHistoryPolicy)
        cacheLogicalRideSnapshot(snapshot)
        return snapshot
    }

    public func pauseRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws
        -> MobileRideMapSnapshotDto
    {
        let snapshot = try await rideMapRecorder.pause(expected: expected, atMs: atMs)
        cacheLogicalRideSnapshot(snapshot)
        return snapshot
    }

    public func resumeRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws
        -> MobileRideMapSnapshotDto
    {
        let snapshot = try await rideMapRecorder.resume(expected: expected, atMs: atMs)
        cacheLogicalRideSnapshot(snapshot)
        return snapshot
    }

    public func stopRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws
        -> MobileRideMapSnapshotDto
    {
        let snapshot = try await rideMapRecorder.stop(expected: expected, atMs: atMs)
        cacheLogicalRideSnapshot(snapshot)
        return snapshot
    }

    public func saveRideMap(expected: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto {
        let snapshot = try await rideMapRecorder.save(expected: expected)
        cacheLogicalRideSnapshot(snapshot)
        return snapshot
    }

    public func discardRideMap(expected: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto {
        let snapshot = try await rideMapRecorder.discard(expected: expected)
        cacheLogicalRideSnapshot(snapshot)
        return snapshot
    }

    /// Waits for ride-map writes already queued in Rust, leaving the active ride unchanged.
    public func checkpointRideMap() async throws {
        try await rideMapRecorder.checkpoint()
    }

    /// Settles pending writes before explicit transport teardown, keeping the GPS ride active.
    public func prepareRideMapForDisconnect(
        expectedRecordingToken: MobileRideMapRecordingTokenDto?,
        connectionGeneration: UInt64
    ) async throws {
        guard connectionSnapshot.generation == connectionGeneration else {
            throw MobileRideMapError.staleConnection
        }
        try await rideMapRecorder.prepareForDisconnect(expected: expectedRecordingToken)
    }

    /// Clears the Rust-owned location context before starting a new capture.
    @MainActor
    public func resetRideMapLocationAdmission() {
        phoneLocationAdapter.clear()
    }
}

func unixMilliseconds(for date: Date) -> UInt64? {
    wallClockUnixMilliseconds(seconds: date.timeIntervalSince1970)?.milliseconds
}

func bmsStorageSamples(
    observations: [BmsRawVoltageObservation],
    wallClockMilliseconds: UInt64,
    sessionIdentifier: String
) -> [MobileStoredBmsVoltageSampleDto] {
    observations.map { observation in
        MobileStoredBmsVoltageSampleDto(
            sessionIdentifier: sessionIdentifier,
            eventSequence: observation.eventSequence,
            monotonicMilliseconds: observation.observedAtMilliseconds,
            wallClockMilliseconds: wallClockMilliseconds,
            observationIndex: observation.observationIndex,
            packIndex: observation.packIndex,
            packObservationIndex: observation.packObservationIndex,
            voltage: observation.voltage
        )
    }
}
extension CBCharacteristic {
    fileprivate var mobileGattRoles: [MobileGattRoleDto] {
        var roles: [MobileGattRoleDto] = []
        if properties.contains(.read) {
            roles.append(.read)
        }
        if properties.contains(.write) {
            roles.append(.write)
        }
        if properties.contains(.writeWithoutResponse) {
            roles.append(.writeWithoutResponse)
        }
        if properties.contains(.notify) {
            roles.append(.notify)
        }
        if properties.contains(.indicate) {
            roles.append(.indicate)
        }
        return roles
    }
}

struct MonotonicClock: Sendable {
    private let source: @Sendable () -> MonotonicMilliseconds

    init(
        now: @escaping @Sendable () -> MonotonicMilliseconds = {
            MonotonicMilliseconds(UInt64(ProcessInfo.processInfo.systemUptime * 1_000))
        }
    ) {
        source = now
    }

    func now() -> MonotonicMilliseconds {
        source()
    }
}

extension Optional where Wrapped == Error {
    fileprivate var sessionMessage: String {
        map(String.init(describing:)) ?? "unknown error"
    }
}

extension Error {
    fileprivate var sessionMessage: String {
        String(describing: self)
    }
}

extension Data {
    fileprivate var hexString: String {
        map { String(format: "%02x", $0) }.joined()
    }
}
