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
    var savedPlatformIdentifier: String? { link.savedIdentifier }
    var hasSavedDevice: Bool { savedPlatformIdentifier != nil }
    private func setSavedIdentifier(_ identifier: String?) {
        session.setSavedLink(identifier: identifier)
        refreshLink()
    }

    @ObservationIgnored private var selectionRestoreTask: Task<Void, Never>?
    @ObservationIgnored private var nameRestoreTask: Task<Void, Never>?
    @ObservationIgnored private var pendingNameRestore: String?
    @ObservationIgnored private var namePersistenceTask: Task<Void, Never>?
    @ObservationIgnored private var pendingNamePersistence: (identity: String, name: String)?
    @ObservationIgnored private var activeNamePersistenceCompletion: DispatchSemaphore?
    private var selectionRestored: Bool

    var protocolIdentityCandidate: DevicePickerDiscoveryCandidate? {
        access(keyPath: \.protocolIdentityCandidate)
        guard let value = source?.protocolIdentityCandidate else { return nil }
        if let id = link.platformIdentifier, id.caseInsensitiveCompare(value.platformIdentifier) != .orderedSame {
            return nil
        }
        return value
    }

    init(
        session: CutoutSessionStateHandle = CutoutSessionStateHandle(),
        source: (any DeviceLinkReading)? = nil,
        selectedDeviceStore: DevicePickerSelectionStore = DevicePickerSelectionStore(),
        restoredSelection: DevicePickerSelectionSnapshot? = nil
    ) {
        self.session = session
        self.source = source
        self.selectedDeviceStore = selectedDeviceStore
        let selection = restoredSelection ?? selectedDeviceStore.immediateSelection
        selectionRestored = restoredSelection != nil || !selectedDeviceStore.requiresDatabaseLoad
        session.setSavedLink(identifier: selection.platformIdentifier)
        if let identity = selection.platformIdentifier, let name = selection.displayName {
            session.rememberLinkName(identifier: identity, name: name)
        }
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
            setSavedIdentifier(selection.platformIdentifier)
            if let identity = selection.platformIdentifier, let name = selection.displayName,
                session.linkName(identifier: identity) == nil
            {
                session.rememberLinkName(identifier: identity, name: name)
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
        guard let name, session.linkName(identifier: identity) == nil else { return }
        session.rememberLinkName(identifier: identity, name: name)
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
    let session: CutoutSessionStateHandle
    let source: (any DeviceLinkReading)?

    var link: MobileLinkViewDto {
        access(keyPath: \.link)
        return source?.currentLink() ?? session.linkView()
    }

    var scanState: DevicePickerScanState? {
        access(keyPath: \.scanState)
        let scan = source?.scanState
        let view = link
        if view.unavailableSelection {
            return .failed(localizedAppText("picker.error.device_no_longer_available"), rows: scan?.rows ?? [])
        }
        if view.stage == .failed {
            return .failed(Self.phase(view).displayText, rows: scan?.rows ?? [])
        }
        return scan
    }

    var phase: SessionConnectionPhase { Self.phase(link) }

    private static func phase(_ view: MobileLinkViewDto) -> SessionConnectionPhase {
        switch view.stage {
        case .starting, .identified: return .starting
        case .scanning: return .scanning
        case .permissionDenied: return .bluetoothPermissionDenied
        case .unavailable:
            if case .unavailable(let raw) = view.diagnostic { return .bluetoothUnavailable(rawState: Int(raw)) }
            return .bluetoothUnavailable(rawState: 0)
        case .connecting:
            if case .connecting(let model) = view.diagnostic { return .connecting(model: ElectricUnicycleModel(model)) }
            return .discoveringServices
        case .discovering, .retrying: return .discoveringServices
        case .subscribing: return .subscribing
        case .live, .capturing: return .live
        case .failed: return .failed(view.diagnostic?.failure ?? .identificationFailed(.timedOut))
        }
    }

    var connectionState: ConnectionState {
        let view = link
        guard let id = view.platformIdentifier else { return .picker }
        let identity = view.session.connection.token.flatMap { token in
            id.caseInsensitiveCompare(token.platformIdentifier) == .orderedSame ? view.session.identity : nil
        }
        let hint: DevicePickerConnectionRoute? =
            switch view.label?.route {
            case .electricUnicycle: .electricUnicycle
            case .onewheel: .onewheel
            case .eskate: .eskate
            case .scooter: .scooter
            case nil: nil
            }
        let selection = ConnectionSelection(
            platformIdentifier: id,
            title: view.label?.title ?? vehicleName(for: id) ?? localizedAppText("setup.device"),
            route: identity.map { DevicePickerConnectionRoute(vehicleKind: $0.vehicleKind) } ?? hint,
            protocolFamily: (identity?.protocol ?? view.label?.family).map(DeviceDetectionProtocolFamily.init))
        switch view.stage {
        case .live: return .connected(selection)
        case .failed: return .failed(selection, view.diagnostic?.failure ?? .identificationFailed(.timedOut))
        case .retrying:
            if let retry = view.retry {
                return .retrying(
                    selection,
                    retry: SessionConnectionRetry(
                        platformIdentifier: retry.platformIdentifier, attempt: Int(retry.attempt),
                        deadline: MonotonicMilliseconds(retry.deadlineMs),
                        failure: view.diagnostic?.failure ?? .identificationFailed(.timedOut)))
            }
            return .connecting(selection, phase: Self.phase(view))
        case .connecting, .discovering, .subscribing: return .connecting(selection, phase: Self.phase(view))
        case .identified: return .identified(selection)
        case .starting, .scanning, .permissionDenied, .unavailable, .capturing: return .picker
        }
    }

    // Callbacks invalidate observations. A delayed callback never writes an old view back.
    func refreshLink() {
        if let token = vescMotorConfigurationToken, token != link.session.connection.token {
            clearVescMotorConfiguration()
        }
        withMutation(keyPath: \.link) {}
    }

    func scanChanged() {
        _ = session.applyLinkEvent(event: .scanUpdated)
        withMutation(keyPath: \.scanState) {}
    }

    func restoreTarget(_ identifier: String) {
        let view = session.applyLinkEvent(event: .identify(identifier: identifier))
        if view.accepted { refreshLink() }
    }

    var faultHistoryReadback: FaultHistoryReadback?
    var bmsSnapshot: BmsSnapshot?
    var phoneLocationReadback = PhoneLocationReadback(
        snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
    )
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
        session.rememberLinkName(identifier: identity, name: name)
        selectedDeviceStore.save(platformIdentifier: identity, displayName: name)
        setSavedIdentifier(identity)
    }

    @discardableResult
    func applyProtocolIdentityCandidate(
        _ candidate: DevicePickerDiscoveryCandidate?,
        allowsRidePresentation: Bool
    ) -> Bool {
        guard allowsRidePresentation, let selection = Self.connectionSelection(from: candidate) else {
            withMutation(keyPath: \.protocolIdentityCandidate) {}
            return true
        }
        let view = session.observeLink(
            event: .identify(identifier: selection.platformIdentifier), label: selection.linkLabel, diagnostic: nil)
        guard view.accepted, let candidate else { return false }
        withMutation(keyPath: \.protocolIdentityCandidate) {}
        if let displayName = Self.meaningfulDeviceName(
            candidate.displayName,
            identity: candidate.platformIdentifier
        ), persistedVehicleName(for: candidate.platformIdentifier) != displayName {
            rememberProtocolVehicleName(displayName, for: candidate.platformIdentifier)
        }

        refreshLink()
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
        _ = session.applyLinkEvent(event: .clear)
        settings = nil
        refreshLink()
    }

    func present(_ view: MobileLinkViewDto) {
        guard view.accepted else { return }
        refreshLink()
        if view.stage != .live { settings = nil }
    }

    func scheduleRetry(_ retry: SessionConnectionRetry) {
        present(
            session.observeLink(
                event: .retry(identifier: retry.platformIdentifier),
                label: nil, diagnostic: retry.failure.linkDiagnostic))
    }

    func pair(
        platformIdentifier: String,
        mayRetryCurrentSelection: Bool,
        persistAcceptedSelection: Bool = true,
        performPair: (DevicePickerRow) -> Bool
    ) -> DevicePairOutcome {
        let rows = scanState?.rows ?? []
        guard let selectedRow = rows.first(where: { $0.id.caseInsensitiveCompare(platformIdentifier) == .orderedSame })
        else {
            _ = session.applyLinkEvent(
                event: .progress(connection: session.connectionAttemptSnapshot(), stage: .scanning))
            present(session.applyLinkEvent(event: .refused))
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
        let view = session.observeLink(
            event: .select(identifier: selection.platformIdentifier, allowRepeat: mayRetryCurrentSelection),
            label: selection.linkLabel, diagnostic: nil)
        guard view.accepted else { return .ignored }
        present(view)
        guard performConnect() else {
            let failure = SessionConnectionFailure.connectFailed(
                localizedAppText("picker.error.device_no_longer_available")
            )
            if saved {
                present(
                    session.observeLink(
                        event: .progress(
                            connection: session.connectionAttemptSnapshot(), stage: .failed),
                        label: nil, diagnostic: failure.linkDiagnostic))
            } else {
                clearSelection()
            }
            present(session.applyLinkEvent(event: .refused))
            return .refused
        }

        guard persistAcceptedSelection else {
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
                setSavedIdentifier(selection.platformIdentifier)
            }
        } else if let displayName, displayName != persistedVehicleName(for: selection.platformIdentifier) {
            rememberVehicleName(displayName, for: selection.platformIdentifier)
        }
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
        setSavedIdentifier(nil)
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
        if let name = session.linkName(identifier: identity) {
            return name
        }
        guard let name = selectedDeviceStore.immediateDisplayName(for: identity) else { return nil }
        session.rememberLinkName(identifier: identity, name: name)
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
        session.rememberLinkName(identifier: identity, name: name)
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
