import CutoutMobile
import CutoutMobileFFI
import Foundation
import OSLog
import Observation

enum DevicePairOutcome {
    case ignored
    case unavailable
    case accepted(DevicePickerRow)
    case refused
}

/// App-lifetime presentation of the one Rust-backed device session.
@MainActor
@Observable
final class DevicePresentationModel {
    private static let logger = Logger(subsystem: "lol.cutout.app", category: "device-presentation")

    private let selectedDeviceStore: DevicePickerSelectionStore
    private var vehicleNameCache = [String: String]()
    private(set) var savedPlatformIdentifier: String?
    @ObservationIgnored private var selectionRestoreTask: Task<Void, Never>?
    @ObservationIgnored private var nameRestoreTask: Task<Void, Never>?
    @ObservationIgnored private var pendingNameRestore: String?
    @ObservationIgnored private var namePersistenceTask: Task<Void, Never>?
    @ObservationIgnored private var pendingNamePersistence: (identity: String, name: String)?
    @ObservationIgnored private var activeNamePersistenceCompletion: DispatchSemaphore?
    private var selectionRestored: Bool

    var protocolIdentityCandidate: DevicePickerDiscoveryCandidate?

    init(
        selectedDeviceStore: DevicePickerSelectionStore = DevicePickerSelectionStore(),
        restoredSelection: DevicePickerSelectionSnapshot? = nil
    ) {
        self.selectedDeviceStore = selectedDeviceStore
        let selection = restoredSelection ?? selectedDeviceStore.immediateSelection
        selectionRestored = restoredSelection != nil || !selectedDeviceStore.requiresDatabaseLoad
        savedPlatformIdentifier = selection.platformIdentifier
        if let identity = selection.platformIdentifier, let name = selection.displayName {
            vehicleNameCache[identity] = name
        }
        hasSavedDevice = selection.platformIdentifier != nil
    }

    deinit {
        selectionRestoreTask?.cancel()
        nameRestoreTask?.cancel()
        namePersistenceTask?.cancel()
    }

    @discardableResult
    func restoreSavedSelection(onRestored: @escaping @MainActor () -> Void = {}) -> Task<Void, Never>? {
        guard !selectionRestored else { return nil }
        if let selectionRestoreTask { return selectionRestoreTask }
        let store = selectedDeviceStore
        let task = Task { [weak self, store] in
            let selection = await store.load()
            guard let self, !Task.isCancelled else { return }
            selectionRestoreTask = nil
            selectionRestored = true
            savedPlatformIdentifier = selection.platformIdentifier
            hasSavedDevice = selection.platformIdentifier != nil
            if let identity = selection.platformIdentifier, let name = selection.displayName,
                vehicleNameCache[identity] == nil
            {
                vehicleNameCache[identity] = name
            }
            onRestored()
        }
        selectionRestoreTask = task
        return task
    }

    func restoreVehicleName(for identity: String) {
        guard vehicleName(for: identity) == nil else { return }
        pendingNameRestore = identity
        guard nameRestoreTask == nil else { return }
        let store = selectedDeviceStore
        nameRestoreTask = Task { [weak self, store] in
            while let identity = self?.takePendingNameRestore() {
                let name = await store.loadDisplayName(for: identity)
                guard !Task.isCancelled else { return }
                self?.applyRestoredName(name, for: identity)
            }
        }
    }

    private func takePendingNameRestore() -> String? {
        let identity = pendingNameRestore
        pendingNameRestore = nil
        if identity == nil { nameRestoreTask = nil }
        return identity
    }

    private func applyRestoredName(_ name: String?, for identity: String) {
        guard let name, vehicleNameCache[identity] == nil else { return }
        vehicleNameCache[identity] = name
        if let selection = connectionState.selection,
            selection.platformIdentifier == identity,
            selection.title == localizedAppText("setup.device")
        {
            connectionState = connectionState.replacingSelection(
                with: ConnectionSelection(
                    platformIdentifier: identity,
                    title: name,
                    route: selection.route,
                    protocolFamily: selection.protocolFamily
                ))
        }
    }

    func waitForVehicleNameRestoration() async {
        await nameRestoreTask?.value
    }

    var deviceSessionSnapshot: MobileDeviceSessionSnapshotDto? {
        didSet {
            if oldValue?.connection.token != deviceSessionSnapshot?.connection.token {
                vescMotorConfiguration = nil
                vescMotorConfigurationToken = nil
                vescMotorConfigurationRevision = nil
            }
        }
    }
    private(set) var vescMotorConfiguration: MobileVescMotorConfigurationDto?
    private var vescMotorConfigurationToken: ConnectionAttemptToken?
    private var vescMotorConfigurationRevision: UInt64?

    func applyVescMotorConfiguration(
        _ configuration: MobileVescMotorConfigurationDto?, token: ConnectionAttemptToken, revision: UInt64
    ) {
        guard deviceSessionSnapshot?.connection.token == token,
            deviceSessionSnapshot?.vescMotorConfigurationRevision == revision
        else { return }
        vescMotorConfiguration = configuration
        vescMotorConfigurationToken = token
        vescMotorConfigurationRevision = revision
    }

    func needsVescMotorConfiguration(token: ConnectionAttemptToken, revision: UInt64) -> Bool {
        vescMotorConfigurationToken != token || vescMotorConfigurationRevision != revision
    }

    func clearVescMotorConfiguration() {
        vescMotorConfiguration = nil
        vescMotorConfigurationToken = nil
        vescMotorConfigurationRevision = nil
    }

    /// Only a resolved user association has a vehicle-type edit control in Tune.
    var editableVehicleKindToken: ConnectionAttemptToken? {
        guard phase == .live, let snapshot = deviceSessionSnapshot,
            let identity = snapshot.identity,
            identity.protocol == .vesc, identity.vescApplication == .absent,
            identity.classificationRequirement == .resolved,
            identity.classificationProvenance == .userProvided
        else { return nil }
        return snapshot.connection.token
    }

    var displayState = RideDisplayState()
    private var pickerPhase = SessionConnectionPhase.starting
    var phase: SessionConnectionPhase {
        switch connectionState {
        case .picker, .identified: pickerPhase
        case .connecting(_, let phase): phase
        case .retrying: .discoveringServices
        case .connected: .live
        case .failed(_, let failure): .failed(failure)
        }
    }
    var scanState: DevicePickerScanState?
    private var attempt = ConnectionState.picker

    // Discovery can supply a name or a provisional family. Only the matching
    // Rust session can classify a verified vehicle, regardless of callback order.
    var connectionState: ConnectionState {
        get {
            guard let selection = attempt.selection,
                let snapshot = deviceSessionSnapshot, snapshot.connection.readiness == .verified,
                snapshot.connection.token?.platformIdentifier == selection.platformIdentifier,
                let identity = snapshot.identity
            else { return attempt }
            let route = DevicePickerConnectionRoute(vehicleKind: identity.vehicleKind)
            let family = DeviceDetectionProtocolFamily(identity.protocol)
            guard selection.route != route || selection.protocolFamily != family else { return attempt }
            return attempt.replacingSelection(
                with: ConnectionSelection(
                    platformIdentifier: selection.platformIdentifier, title: selection.title,
                    route: route, protocolFamily: family))
        }
        set { attempt = newValue }
    }
    var faultHistoryReadback: FaultHistoryReadback?
    var bmsSnapshot: BmsSnapshot?
    var phoneLocationReadback = PhoneLocationReadback(
        snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
    )
    var hasSavedDevice = false
    var settings: DeviceSettings?

    var rideMapVehicleIdentity: String? {
        connectionState.selection?.platformIdentifier ?? savedPlatformIdentifier
    }

    var rideMapVehicleName: String? {
        guard let identity = rideMapVehicleIdentity else {
            return connectionState.selection?.title
        }
        if let name = vehicleName(for: identity) {
            return name
        }
        if let candidate = protocolIdentityCandidate,
            candidate.platformIdentifier == identity,
            candidate.displayName != identity,
            !candidate.displayName.isEmpty
        {
            return candidate.displayName
        }
        return Self.meaningfulDeviceName(connectionState.selection?.title, identity: identity)
            ?? Self.meaningfulDeviceName(
                scanState?.rows.first(where: { $0.id == identity })?.title,
                identity: identity
            )
    }

    func rideMapVehicleName(for identity: String?) -> String? {
        guard let identity else { return nil }
        if let name = vehicleName(for: identity) {
            return name
        }
        return identity == rideMapVehicleIdentity ? rideMapVehicleName : nil
    }

    func persistedVehicleName(for identity: String) -> String? {
        vehicleName(for: identity)
    }

    func rememberVehicleName(_ name: String, for identity: String) {
        vehicleNameCache[identity] = name
        selectedDeviceStore.save(platformIdentifier: identity, displayName: name)
        savedPlatformIdentifier = identity
    }

    @discardableResult
    func applyProtocolIdentityCandidate(
        _ candidate: DevicePickerDiscoveryCandidate?,
        allowsRidePresentation: Bool
    ) -> Bool {
        if let candidate, let selectedIdentifier = connectionState.selection?.platformIdentifier,
            selectedIdentifier != candidate.platformIdentifier
        {
            return false
        }
        protocolIdentityCandidate = candidate
        guard allowsRidePresentation, let candidate else { return true }

        guard let selection = Self.connectionSelection(from: candidate) else { return true }

        if let displayName = Self.meaningfulDeviceName(
            candidate.displayName,
            identity: candidate.platformIdentifier
        ), persistedVehicleName(for: candidate.platformIdentifier) != displayName {
            rememberProtocolVehicleName(displayName, for: candidate.platformIdentifier)
        }

        let resolvedSelection = ConnectionSelection(
            platformIdentifier: selection.platformIdentifier,
            title: connectionState.selection?.title ?? selection.title,
            route: selection.route,
            protocolFamily: selection.protocolFamily
        )
        connectionState = connectionState.replacingSelection(with: resolvedSelection)
        return true
    }

    static func connectionSelection(from candidate: DevicePickerDiscoveryCandidate?) -> ConnectionSelection? {
        guard let candidate, candidate.support.isSupported else { return nil }
        let route = candidate.support.connectionRoute
        let protocolFamily = candidate.protocolFamily
        guard route != nil || (protocolFamily?.allowsRoutelessAdmission == true)
        else {
            return nil
        }
        return ConnectionSelection(
            platformIdentifier: candidate.platformIdentifier,
            title: candidate.displayName,
            route: route,
            protocolFamily: protocolFamily
        )
    }

    func resetConnection(to phase: SessionConnectionPhase) {
        connectionState = .picker
        pickerPhase = phase
        protocolIdentityCandidate = nil
        deviceSessionSnapshot = nil
        settings = nil
    }

    enum PhaseEffect {
        case ignored, applied, disconnectUnidentified
    }

    /// A phase describes transport progress for one Rust attempt. A verified live
    /// callback is sufficient even if the main actor never saw the subscription.
    func receive(
        _ event: SessionConnectionPresentation, current: MobileDeviceSessionSnapshotDto,
        allowsRestoration: Bool
    ) -> PhaseEffect {
        let connection = current.connection
        guard event.connection.generation == connection.generation,
            event.connection.token == connection.token
        else { return .ignored }
        let selection = connectionState.selection
        if let token = connection.token, let selection,
            selection.platformIdentifier != token.platformIdentifier,
            event.phase.supportsLiveActivity
        {
            return .ignored
        }

        switch event.phase {
        case .starting, .scanning:
            switch connectionState {
            case .picker: pickerPhase = event.phase
            case .failed: return .applied
            default: return .ignored
            }
        case .bluetoothUnavailable, .bluetoothPermissionDenied:
            resetConnection(to: event.phase)
        case .failed(let failure):
            guard let selection else { return .ignored }
            connectionState = .failed(selection, failure)
            scanState = .failed(event.phase.displayText, rows: scanState?.rows ?? [])
        case .connecting, .discoveringServices, .subscribing:
            if case .failed = connectionState { return .ignored }
            if connectionState.isConnected, connection.readiness == .verified { return .ignored }
            if let selection {
                connectionState = .connecting(selection, phase: event.phase)
            } else {
                guard allowsRestoration else { return .ignored }
                pickerPhase = event.phase
            }
        case .live:
            if case .failed = connectionState { return .ignored }
            if event.isRecordOnly {
                guard let selection else {
                    resetConnection(to: .live)
                    return .applied
                }
                connectionState = .failed(selection, .identificationFailed(.timedOut))
                return .disconnectUnidentified
            }
            if let token = connection.token {
                guard connection.readiness == .verified, current.identity != nil else { return .ignored }
                guard selection != nil || allowsRestoration else { return .ignored }
                connectionState = .connected(
                    selection
                        ?? ConnectionSelection(
                            platformIdentifier: token.platformIdentifier,
                            title: persistedVehicleName(for: token.platformIdentifier)
                                ?? localizedAppText("setup.device"),
                            route: nil))
            } else {
                // Offline fixture transports have no Rust attempt token.
                switch connectionState {
                case .connecting(let selected, .subscribing), .identified(let selected):
                    connectionState = .connected(selected)
                default: return .ignored
                }
            }
        }
        deviceSessionSnapshot = current
        return .applied
    }

    func scheduleRetry(_ retry: SessionConnectionRetry) {
        guard let selection = connectionState.selection,
            selection.platformIdentifier == retry.platformIdentifier
        else { return }
        connectionState = .retrying(selection, retry: retry)
        settings = nil
    }

    func pair(
        platformIdentifier: String,
        mayRetryCurrentSelection: Bool,
        persistAcceptedSelection: Bool = true,
        performPair: (DevicePickerRow) -> Bool
    ) -> DevicePairOutcome {
        let rows = scanState?.rows ?? []
        guard let selectedRow = rows.first(where: { $0.id == platformIdentifier }) else {
            pickerPhase = .scanning
            scanState = .failed(
                localizedAppText("picker.error.device_no_longer_available"),
                rows: rows
            )
            return .unavailable
        }
        guard selectedRow.canConnect else { return .ignored }

        let selection = ConnectionSelection(
            platformIdentifier: selectedRow.id,
            title: selectedRow.title,
            route: selectedRow.connectionRoute
                ?? (selectedRow.protocolFamily == nil ? .electricUnicycle : nil),
            protocolFamily: selectedRow.protocolFamily
        )
        let accepted = beginConnection(
            selection: selection, mayRetryCurrentSelection: mayRetryCurrentSelection,
            persistAcceptedSelection: persistAcceptedSelection, saved: false
        ) { performPair(selectedRow) }
        switch accepted {
        case .ignored: return .ignored
        case .refused: return .refused
        case .accepted: return .accepted(selectedRow)
        }
    }

    func beginSavedVehicleConnection(
        selection: ConnectionSelection,
        mayRetryCurrentSelection: Bool,
        persistAcceptedSelection: Bool = true,
        performConnect: () -> Bool
    ) -> Bool {
        beginConnection(
            selection: selection, mayRetryCurrentSelection: mayRetryCurrentSelection,
            persistAcceptedSelection: persistAcceptedSelection, saved: true, performConnect: performConnect
        ) == .accepted
    }

    private enum Admission { case ignored, refused, accepted }

    private func beginConnection(
        selection: ConnectionSelection, mayRetryCurrentSelection: Bool,
        persistAcceptedSelection: Bool, saved: Bool, performConnect: () -> Bool
    ) -> Admission {
        switch connectionState {
        case .connecting, .retrying, .connected:
            let isSameSelection = connectionState.selection?.platformIdentifier == selection.platformIdentifier
            guard !isSameSelection || mayRetryCurrentSelection else { return .ignored }
        case .picker, .identified, .failed:
            break
        }

        settings = nil
        protocolIdentityCandidate = nil
        deviceSessionSnapshot = nil
        if case .failed = scanState?.status {
            scanState = DevicePickerScanState(status: .scanning, rows: scanState?.rows ?? [])
        }
        connectionState = .connecting(selection, phase: .discoveringServices)

        guard performConnect() else {
            let failure = SessionConnectionFailure.connectFailed(
                localizedAppText("picker.error.device_no_longer_available")
            )
            if saved {
                connectionState = .failed(selection, failure)
            } else {
                resetConnection(to: .scanning)
            }
            scanState = .failed(
                localizedAppText("picker.error.device_no_longer_available"),
                rows: scanState?.rows ?? []
            )
            return .refused
        }

        guard persistAcceptedSelection else {
            hasSavedDevice = savedPlatformIdentifier != nil
            return .accepted
        }
        retireSelectionRestoration()
        let displayName = Self.meaningfulDeviceName(
            selection.title,
            identity: selection.platformIdentifier
        )
        let selectionChanged = savedPlatformIdentifier != selection.platformIdentifier
        if selectionChanged {
            if let displayName {
                rememberVehicleName(displayName, for: selection.platformIdentifier)
            } else {
                selectedDeviceStore.save(platformIdentifier: selection.platformIdentifier)
                savedPlatformIdentifier = selection.platformIdentifier
            }
        } else if let displayName, displayName != persistedVehicleName(for: selection.platformIdentifier) {
            rememberVehicleName(displayName, for: selection.platformIdentifier)
        }
        hasSavedDevice = true
        return .accepted
    }

    func forgetSavedDevice() {
        retireSelectionRestoration()
        do {
            try selectedDeviceStore.clear()
        } catch {
            Self.logger.error(
                "Failed to clear saved device selection: \(String(describing: error), privacy: .public)"
            )
        }
        savedPlatformIdentifier = nil
        hasSavedDevice = false
    }

    var selectedRideTitle: String? { connectionState.selection?.title }
    var selectedRideIdentifier: String? { connectionState.selection?.platformIdentifier }
    var selectedConnectionRoute: DevicePickerConnectionRoute? { connectionState.selection?.route }
    var selectedProtocolFamily: DeviceDetectionProtocolFamily? { connectionState.selection?.protocolFamily }
    var speed: SpeedReadout { displayState.speed }
    var rideState: EucRideScreenState { EucRideScreenState(phase: phase, displayState: displayState) }
    var eucRidePresentationState: EucRideScreenState? {
        guard selectedRideTitle != nil || phase != .starting || displayState.notificationCount != 0 else {
            return nil
        }
        return rideState
    }
    func vescRideSnapshot(titleOverride: String? = nil) -> VescRideSnapshot? {
        VescRideSnapshot(
            displayState: displayState,
            title: titleOverride ?? selectedRideTitle,
            identity: deviceSessionSnapshot?.identity,
            connectedPlatformIdentifier: selectedRideIdentifier
        )
    }

    var vescRideSnapshot: VescRideSnapshot? {
        vescRideSnapshot(titleOverride: nil)
    }
    var connectionStatusText: String { connectionState.statusText ?? phase.displayText }

    private func vehicleName(for identity: String) -> String? {
        if let name = vehicleNameCache[identity] {
            return name
        }
        guard let name = selectedDeviceStore.immediateDisplayName(for: identity) else { return nil }
        vehicleNameCache[identity] = name
        return name
    }

    private func retireSelectionRestoration() {
        // Pair/forget already owns synchronous persistence. Finish the off-Main name
        // receipt before settling its latest pending value at an identity change.
        if let completion = activeNamePersistenceCompletion {
            completion.wait()
            completion.signal()
        }
        if let effect = pendingNamePersistence {
            selectedDeviceStore.saveDisplayName(effect.name, for: effect.identity)
            pendingNamePersistence = nil
        }
        selectionRestoreTask?.cancel()
        selectionRestoreTask = nil
        selectionRestored = true
    }

    private func rememberProtocolVehicleName(_ name: String, for identity: String) {
        vehicleNameCache[identity] = name
        guard selectedDeviceStore.requiresDatabaseLoad else {
            selectedDeviceStore.saveDisplayName(name, for: identity)
            return
        }
        pendingNamePersistence = (identity, name)
        guard namePersistenceTask == nil else { return }
        let store = selectedDeviceStore
        namePersistenceTask = Task { [weak self, store] in
            while let effect = self?.takePendingNamePersistence() {
                guard !Task.isCancelled else { return }
                let completion = DispatchSemaphore(value: 0)
                self?.activeNamePersistenceCompletion = completion
                await store.saveDisplayNameAsync(effect.name, for: effect.identity) { completion.signal() }
                self?.activeNamePersistenceCompletion = nil
            }
        }
    }

    private func takePendingNamePersistence() -> (identity: String, name: String)? {
        let effect = pendingNamePersistence
        pendingNamePersistence = nil
        if effect == nil { namePersistenceTask = nil }
        return effect
    }

    func waitForProtocolNamePersistence() async {
        await namePersistenceTask?.value
    }

    static func meaningfulDeviceName(_ candidate: String?, identity: String) -> String? {
        guard let candidate, !candidate.isEmpty, candidate != identity else { return nil }
        return candidate
    }
}
