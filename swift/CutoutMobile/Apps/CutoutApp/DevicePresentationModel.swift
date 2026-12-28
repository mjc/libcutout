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
        session: CutoutSessionStateHandle = CutoutSessionStateHandle(),
        selectedDeviceStore: DevicePickerSelectionStore = DevicePickerSelectionStore(),
        restoredSelection: DevicePickerSelectionSnapshot? = nil
    ) {
        self.session = session
        link = session.linkView()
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
    }

    func waitForVehicleNameRestoration() async {
        await nameRestoreTask?.value
    }

    var deviceSessionSnapshot: MobileDeviceSessionSnapshotDto? {
        let snapshot = link.session
        return snapshot.connection.token != nil || snapshot.identity != nil ? snapshot : nil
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
    private let session: CutoutSessionStateHandle
    private(set) var link: MobileLinkViewDto
    var scanState: DevicePickerScanState?
    // Native labels and framework diagnostics have no authority over the link.
    private var label: ConnectionSelection?
    private var diagnostic: SessionConnectionPhase?
    private var retryLabel: SessionConnectionRetry?

    var phase: SessionConnectionPhase {
        switch link.stage {
        case .starting, .identified: .starting
        case .scanning: .scanning
        case .permissionDenied: .bluetoothPermissionDenied
        case .unavailable: diagnostic ?? .bluetoothUnavailable(rawState: 0)
        case .connecting:
            if case .connecting(let model) = diagnostic { .connecting(model: model) } else { .discoveringServices }
        case .discovering, .retrying: .discoveringServices
        case .subscribing: .subscribing
        case .live, .capturing: .live
        case .failed: .failed(displayFailure)
        }
    }

    private var displayFailure: SessionConnectionFailure {
        if case .failed(let failure) = diagnostic { return failure }
        return .identificationFailed(.timedOut)
    }

    var connectionState: ConnectionState {
        guard let id = link.platformIdentifier else { return .picker }
        let hint = label?.matches(id) == true ? label : nil
        let identity =
            link.session.connection.token.map { token in
                id.caseInsensitiveCompare(token.platformIdentifier) == .orderedSame ? link.session.identity : nil
            } ?? nil
        let route = identity.map { DevicePickerConnectionRoute(vehicleKind: $0.vehicleKind) } ?? hint?.route
        let selection = ConnectionSelection(
            platformIdentifier: id,
            title: hint?.title ?? vehicleName(for: id) ?? localizedAppText("setup.device"),
            route: route,
            protocolFamily: identity.map { DeviceDetectionProtocolFamily($0.protocol) } ?? hint?.protocolFamily)
        switch link.stage {
        case .live: return .connected(selection)
        case .failed: return .failed(selection, displayFailure)
        case .retrying:
            if let retryLabel { return .retrying(selection, retry: retryLabel) }
            return .connecting(selection, phase: phase)
        case .connecting, .discovering, .subscribing: return .connecting(selection, phase: phase)
        case .identified: return .identified(selection)
        case .starting, .scanning, .permissionDenied, .unavailable, .capturing: return .picker
        }
    }

    func render(_ view: MobileLinkViewDto, label: ConnectionSelection? = nil) {
        if let label { self.label = label }
        if link.session.connection.token != view.session.connection.token {
            clearVescMotorConfiguration()
        }
        link = view
    }

    func refreshLink() { render(session.linkView()) }

    func setAutoPairAllowed(_ allowed: Bool) {
        _ = session.applyLinkEvent(event: .autoPair(allowed: allowed))
    }

    func restoreTarget(_ identifier: String) {
        let view = session.applyLinkEvent(event: .identify(identifier: identifier))
        if view.accepted { render(view) }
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
        guard allowsRidePresentation, let selection = Self.connectionSelection(from: candidate) else {
            protocolIdentityCandidate = candidate
            return true
        }
        let view = session.applyLinkEvent(event: .identify(identifier: selection.platformIdentifier))
        guard view.accepted, let candidate else { return false }
        protocolIdentityCandidate = candidate
        if let displayName = Self.meaningfulDeviceName(
            candidate.displayName,
            identity: candidate.platformIdentifier
        ), persistedVehicleName(for: candidate.platformIdentifier) != displayName {
            rememberProtocolVehicleName(displayName, for: candidate.platformIdentifier)
        }

        let resolvedSelection = ConnectionSelection(
            platformIdentifier: connectionState.selection?.platformIdentifier ?? selection.platformIdentifier,
            title: connectionState.selection?.title ?? selection.title,
            route: selection.route,
            protocolFamily: selection.protocolFamily
        )
        render(view, label: resolvedSelection)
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

    func clearSelection() {
        label = nil
        diagnostic = nil
        retryLabel = nil
        protocolIdentityCandidate = nil
        settings = nil
        render(session.applyLinkEvent(event: .clear))
    }

    func present(_ view: MobileLinkViewDto, diagnostic: SessionConnectionPhase) {
        self.diagnostic = diagnostic
        render(view)
        if case .failed = diagnostic {
            scanState = .failed(diagnostic.displayText, rows: scanState?.rows ?? [])
        }
        if view.stage != .live { settings = nil }
    }

    func scheduleRetry(_ retry: SessionConnectionRetry) {
        let view = session.applyLinkEvent(event: .retry(identifier: retry.platformIdentifier))
        guard view.accepted else { return }
        retryLabel = retry
        render(view)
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
        let view = session.applyLinkEvent(
            event: .select(
                identifier: selection.platformIdentifier, allowRepeat: mayRetryCurrentSelection))
        guard view.accepted else { return .ignored }
        diagnostic = nil
        retryLabel = nil
        render(view, label: selection)
        settings = nil
        protocolIdentityCandidate = nil
        if case .failed = scanState?.status {
            scanState = DevicePickerScanState(status: .scanning, rows: scanState?.rows ?? [])
        }

        guard performConnect() else {
            let failure = SessionConnectionFailure.connectFailed(
                localizedAppText("picker.error.device_no_longer_available")
            )
            if saved {
                present(
                    session.applyLinkEvent(
                        event: .progress(
                            connection: session.connectionAttemptSnapshot(), stage: .failed)),
                    diagnostic: .failed(failure))
            } else {
                clearSelection()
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
