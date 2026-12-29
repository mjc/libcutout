import CutoutMobile
import CutoutMobileFFI
import Foundation
import Observation

@MainActor
protocol DeviceLinkReading: AnyObject {
    func currentLink() -> MobileLinkViewDto
    var scanState: DevicePickerScanState { get }
    var protocolIdentityCandidate: DevicePickerDiscoveryCandidate? { get }
}

@MainActor
protocol CutoutSessionDriving: DeviceLinkReading {
    var onPhoneAlarmActionsAvailable: ((MobilePhoneAlarmActionsDto) -> Void)? { get set }
    var rideSessionStateHandle: CutoutSessionStateHandle { get }
    func projectProgress(_ event: SessionConnectionPresentation) -> MobileLinkViewDto
    var usesRustSessionCockpitTracking: Bool { get }
    /// The Rust-backed map adapter is optional while persistence is unavailable.
    var rideMapStateHandle: MobileRideMapState? { get }
    var onDeviceSessionSnapshotChange: ((MobileDeviceSessionSnapshotDto) -> Void)? { get set }
    var onPhoneDriveSnapshotChange: ((MobilePhoneDriveSnapshotDto) -> Void)? { get set }
    var onDisplayStateChange: ((RideDisplayState) -> Void)? { get set }
    var onPhaseChange: ((SessionConnectionPresentation) -> Void)? { get set }
    var onReconnectScheduled: ((SessionConnectionRetry) -> Void)? { get set }
    var onCaptureEvent: ((CaptureEvent) -> Void)? { get set }
    var onScanStateChange: ((DevicePickerScanState) -> Void)? { get set }
    var onSettingsChange: ((DeviceSettings) -> Void)? { get set }
    var onFaultHistoryReadbackChange: ((FaultHistoryReadback?) -> Void)? { get set }
    var onBmsSnapshotChange: ((BmsSnapshot?) -> Void)? { get set }
    var onPhoneLocationSnapshotChange: ((MobilePhoneLocationSnapshotDto, MonotonicMilliseconds) -> Void)? { get set }
    var onRideMapDecisionChange: ((MobileRideMapSnapshotDto, MobileRideMapDecisionDto) -> Void)? { get set }
    var onRideMapSnapshotChange: ((MobileRideMapSnapshotDto) -> Void)? { get set }
    var onRideMapErrorChange: ((MobileRideMapErrorEvent) -> Void)? { get set }
    var onRideMapAvailabilityChange: ((MobileRideMapAvailability) -> Void)? { get set }
    var onProtocolIdentityCandidateChange: ((DevicePickerDiscoveryCandidate?) -> Void)? { get set }
    var onBluetoothRestorationResolved: ((String?) -> Void)? { get set }
    var electricUnicycleModel: ElectricUnicycleModel? { get }
    var settings: DeviceSettings { get }

    func setPresentationActive(_ active: Bool)
    func start()
    func pair(platformIdentifier: String) -> Bool
    func pair(platformIdentifier: String, model: ElectricUnicycleModel) -> Bool
    func connectSavedVehicle(platformIdentifier: String, displayName: String?) -> Bool
    func probe(platformIdentifier: String) -> Bool
    func recordOnly(platformIdentifier: String, note: String?, annotations: [String]) -> Bool
    func changeCaptureLabel(generation: CaptureGeneration, action: MobileCaptureLabelActionDto) throws
        -> [MobileCaptureLabelDto]
    func recordCaptureSettingsObservation(
        generation: CaptureGeneration, draft: MobileCaptureSettingsDraftDto
    ) async throws -> MobileCaptureSettingsObservationDto
    func captureSettingsObservations(generation: CaptureGeneration) throws -> [MobileCaptureSettingsObservationDto]
    func captureSettingsReadbackBatch(
        generation: CaptureGeneration, requests: [MobileCaptureResearchReadbackRequestDto]
    ) async throws -> [MobileCaptureResearchReadbackDto]
    func annotateCapture(key: String, value: String) -> Bool
    func flushCapture() async -> Bool
    func finishCapture() async -> Bool
    func setAutomaticDiagnosticRecordingEnabled(_ enabled: Bool) async throws
    func beginNearbyScan()
    func disconnectAndScan()
    func disconnectAndScan(expectedGeneration: UInt64) -> Bool
    func submitDeviceSetting(token: ConnectionAttemptToken, id: DeviceSettingID, value: DeviceSettingValue) throws
    func submitDeviceAction(token: ConnectionAttemptToken, id: DeviceActionID) throws
    func setDeviceControlsValidation(token: ConnectionAttemptToken, authorized: Bool) throws
    func observePhoneDriveContacts(
        token: ConnectionAttemptToken, generation: UInt64, contacts: MobilePhoneDriveContactsDto, observedAtMs: UInt64
    ) -> MobilePhoneDriveSnapshotDto
    func activatePhoneDrive(
        token: ConnectionAttemptToken, expectedInputGeneration: UInt64
    ) throws -> MobilePhoneDriveSnapshotDto
    func cancelPhoneDrive(reason: MobilePhoneDriveCancelReasonDto) -> MobilePhoneDriveSnapshotDto
    func selectVehicleKind(_ kind: MobileVehicleKindDto, token: ConnectionAttemptToken) async throws
        -> MobileDeviceSessionSnapshotDto
    func loadVescDrivetrain(token: ConnectionAttemptToken) async throws -> MobileVescDrivetrainDraft?
    func saveVescDrivetrain(_ draft: MobileVescDrivetrainDraft, token: ConnectionAttemptToken) async throws
        -> MobileVescDrivetrainDraft
    func now() -> MonotonicMilliseconds
    @discardableResult
    func resetTripMeterForNewRide(token: ConnectionAttemptToken) -> Bool

    func observeBatteryEstimatorProjection(
        after snapshot: MobileBatteryEstimatorProjectionSnapshotDto?,
        using observer: MobileBatteryEstimatorObserver
    ) async -> MobileBatteryEstimatorProjectionSnapshotDto?
    func batteryEstimatorPreferences() -> MobileBatteryEstimatorPreferencesDto?
    func syncBatteryEstimator(deviceIdentity: String) throws
    func saveBatteryEstimatorPreferences(
        deviceIdentity: String,
        preferences: MobileBatteryEstimatorPreferencesDto
    ) throws
    func persistBatteryEstimatorState(deviceIdentity: String, updatedAtMs: UInt64) throws

    func resetRideMapLocationAdmission()
    func startRideMapGpsOnly(atMs: UInt64, musicHistoryPolicy: MobileMusicHistoryPolicyDto) async throws
        -> MobileRideMapSnapshotDto
    func pauseRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws -> MobileRideMapSnapshotDto
    func prepareRideMapForDisconnect(
        expectedRecordingToken: MobileRideMapRecordingTokenDto?,
        connectionGeneration: UInt64
    ) async throws
    func resumeRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws -> MobileRideMapSnapshotDto
    func stopRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws -> MobileRideMapSnapshotDto
    func saveRideMap(expected: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto
    func discardRideMap(expected: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto
    func checkpointRideMap() async throws
}

extension ConnectionSelection {
    var linkLabel: MobileLinkLabelDto {
        let kind: DiscoveryConnectionRoute? =
            switch route {
            case .electricUnicycle: .electricUnicycle
            case .onewheel: .onewheel
            case .eskate: .eskate
            case .scooter: .scooter
            case nil: nil
            }
        return MobileLinkLabelDto(title: title, route: kind, family: protocolFamily?.dto)
    }
}

extension SessionConnectionPhase {
    var linkDiagnostic: MobileLinkDiagnosticDto? {
        switch self {
        case .bluetoothUnavailable(let raw): .unavailable(raw: Int32(clamping: raw))
        case .connecting(let model): .connecting(model: model.dto)
        case .failed(let failure): failure.linkDiagnostic
        default: nil
        }
    }
}

extension SessionConnectionFailure {
    var linkDiagnostic: MobileLinkDiagnosticDto {
        switch self {
        case .missingNotifyChannel: .missingNotifyChannel
        case .missingWriteChannel: .missingWriteChannel
        case .sessionFailed(let message): .sessionFailed(message: message)
        case .connectFailed(let message): .connectFailed(message: message)
        case .serviceDiscoveryFailed(let message): .serviceDiscoveryFailed(message: message)
        case .characteristicDiscoveryFailed(let message): .characteristicDiscoveryFailed(message: message)
        case .notificationFailed(let message): .notificationFailed(message: message)
        case .notificationIngestFailed(let message): .notificationIngestFailed(message: message)
        case .identificationFailed(.timedOut): .timedOut
        case .identificationFailed(.malformedResponse): .malformedResponse
        case .identificationFailed(.conflictingEvidence): .conflictingEvidence
        case .identificationFailed(.unsupported): .unsupported
        }
    }
}

extension MobileLinkDiagnosticDto {
    var failure: SessionConnectionFailure? {
        switch self {
        case .missingNotifyChannel: .missingNotifyChannel
        case .missingWriteChannel: .missingWriteChannel
        case .sessionFailed(let message): .sessionFailed(message)
        case .connectFailed(let message): .connectFailed(message)
        case .serviceDiscoveryFailed(let message): .serviceDiscoveryFailed(message)
        case .characteristicDiscoveryFailed(let message): .characteristicDiscoveryFailed(message)
        case .notificationFailed(let message): .notificationFailed(message)
        case .notificationIngestFailed(let message): .notificationIngestFailed(message)
        case .timedOut: .identificationFailed(.timedOut)
        case .malformedResponse: .identificationFailed(.malformedResponse)
        case .conflictingEvidence: .identificationFailed(.conflictingEvidence)
        case .unsupported: .identificationFailed(.unsupported)
        case .connecting, .unavailable: nil
        }
    }
}

extension SessionConnectionPresentation {
    var linkEvent: MobileLinkEventDto {
        let stage: MobileLinkStageDto =
            switch phase {
            case .starting: .starting
            case .scanning: .scanning
            case .bluetoothPermissionDenied: .permissionDenied
            case .bluetoothUnavailable: .unavailable
            case .connecting: .connecting
            case .discoveringServices: .discovering
            case .subscribing: .subscribing
            case .live: isRecordOnly ? .capturing : .live
            case .failed: .failed
            }
        return .progress(connection: connection, stage: stage)
    }

}

extension CutoutSessionDriving {
    func projectProgress(_ event: SessionConnectionPresentation) -> MobileLinkViewDto {
        rideSessionStateHandle.observeLink(event: event.linkEvent, label: nil, diagnostic: event.phase.linkDiagnostic)
    }

    func currentLink() -> MobileLinkViewDto { rideSessionStateHandle.linkView() }
    var scanState: DevicePickerScanState {
        DevicePickerScanState(status: .idle, discoverySnapshot: rideSessionStateHandle.discoverySnapshot())
    }

    func beginNearbyScan() {}

    func observeBatteryEstimatorProjection(
        after snapshot: MobileBatteryEstimatorProjectionSnapshotDto?,
        using observer: MobileBatteryEstimatorObserver
    ) async -> MobileBatteryEstimatorProjectionSnapshotDto? {
        await withTaskCancellationHandler {
            await observer.next(
                afterGeneration: snapshot?.generation,
                afterSummaryRevision: snapshot?.summaryRevision,
                afterDetailsRevision: snapshot?.detailsRevision,
                nowMs: now().rawValue
            )
        } onCancel: {
            observer.cancel()
        }
    }
}

extension CutoutSessionCore: CutoutSessionDriving {
    var usesRustSessionCockpitTracking: Bool { true }

    func batteryEstimatorPreferences() -> MobileBatteryEstimatorPreferencesDto? {
        rideSessionStateHandle.deviceBatteryEstimatorPreferences()
    }

    func syncBatteryEstimator(deviceIdentity: String) throws {
        try rideSessionStateHandle.syncDeviceBatteryEstimatorFromDatabase(deviceIdentity: deviceIdentity)
    }

    func saveBatteryEstimatorPreferences(
        deviceIdentity: String,
        preferences: MobileBatteryEstimatorPreferencesDto
    ) throws {
        try rideSessionStateHandle.saveDeviceBatteryEstimatorPreferences(
            deviceIdentity: deviceIdentity,
            preferences: preferences
        )
    }

    func persistBatteryEstimatorState(deviceIdentity: String, updatedAtMs: UInt64) throws {
        try rideSessionStateHandle.persistDeviceBatteryEstimatorState(
            deviceIdentity: deviceIdentity,
            updatedAtMs: updatedAtMs
        )
    }
}

extension CutoutSessionDriving {
    var usesRustSessionCockpitTracking: Bool { false }

    var onPhoneDriveSnapshotChange: ((MobilePhoneDriveSnapshotDto) -> Void)? {
        get { nil }
        set {}
    }

    func activatePhoneDrive(
        token: ConnectionAttemptToken, expectedInputGeneration: UInt64
    ) throws -> MobilePhoneDriveSnapshotDto {
        try rideSessionStateHandle.activatePhoneDrive(
            token: token, expectedInputGeneration: expectedInputGeneration, monotonicMs: now().rawValue)
    }

    func observePhoneDriveContacts(
        token: ConnectionAttemptToken, generation: UInt64, contacts: MobilePhoneDriveContactsDto, observedAtMs: UInt64
    ) -> MobilePhoneDriveSnapshotDto {
        _ = rideSessionStateHandle.observePhoneDriveContactsAt(
            token: token, generation: generation, contacts: contacts,
            observedAtMs: observedAtMs, monotonicMs: now().rawValue
        )
        return rideSessionStateHandle.phoneDriveSnapshot()
    }

    func cancelPhoneDrive(reason: MobilePhoneDriveCancelReasonDto) -> MobilePhoneDriveSnapshotDto {
        rideSessionStateHandle.cancelPhoneDriveAt(reason: reason, monotonicMs: now().rawValue)
    }

    var onDeviceSessionSnapshotChange: ((MobileDeviceSessionSnapshotDto) -> Void)? {
        get { nil }
        set {}
    }

    func setAutomaticDiagnosticRecordingEnabled(_ enabled: Bool) async throws {
        let state = rideSessionStateHandle
        _ = try await Task.detached(priority: .userInitiated) {
            try state.setAutomaticDiagnosticRecordingEnabled(enabled: enabled)
        }.value
    }

    func setPresentationActive(_ active: Bool) {}
    func connectSavedVehicle(platformIdentifier: String, displayName: String?) -> Bool {
        pair(platformIdentifier: platformIdentifier)
    }
    func checkpointRideMap() async throws {}
    func prepareRideMapForDisconnect(
        expectedRecordingToken: MobileRideMapRecordingTokenDto?,
        connectionGeneration: UInt64
    ) async throws {}

    func disconnectAndScan(expectedGeneration: UInt64) -> Bool {
        guard connectionSnapshot.generation == expectedGeneration else { return false }
        disconnectAndScan()
        return true
    }

    var connectionSnapshot: ConnectionSnapshot {
        rideSessionStateHandle.connectionAttemptSnapshot()
    }
    var onPhoneAlarmActionsAvailable: ((MobilePhoneAlarmActionsDto) -> Void)? {
        get { nil }
        set {}
    }

    func setDeviceControlsValidation(token: ConnectionAttemptToken, authorized: Bool) throws {
        throw DeviceSettingSubmissionError.ConnectionUnavailable
    }

    func selectVehicleKind(_ kind: MobileVehicleKindDto, token: ConnectionAttemptToken) async throws
        -> MobileDeviceSessionSnapshotDto
    {
        throw DeviceVehicleSelectionError.connectionUnavailable
    }

    func loadVescDrivetrain(token: ConnectionAttemptToken) async throws -> MobileVescDrivetrainDraft? { nil }

    func saveVescDrivetrain(_ draft: MobileVescDrivetrainDraft, token: ConnectionAttemptToken) async throws
        -> MobileVescDrivetrainDraft
    {
        throw MobileVescDrivetrainError.ConnectionUnavailable
    }

    var rideMapStateHandle: MobileRideMapState? { nil }

    @discardableResult
    func resetTripMeterForNewRide(token: ConnectionAttemptToken) -> Bool { false }

    func batteryEstimatorPreferences() -> MobileBatteryEstimatorPreferencesDto? { nil }
    func syncBatteryEstimator(deviceIdentity: String) throws {}
    func saveBatteryEstimatorPreferences(
        deviceIdentity: String,
        preferences: MobileBatteryEstimatorPreferencesDto
    ) throws {}
    func persistBatteryEstimatorState(deviceIdentity: String, updatedAtMs: UInt64) throws {}

    var rideMapStorageError: String? {
        guard let state = rideMapStateHandle else { return "Rust ride database is unavailable" }
        guard case .storageError(let message)? = state.initializationError else { return nil }
        return message
    }

    var rideMapAvailability: MobileRideMapAvailability {
        guard let state = rideMapStateHandle else { return .storageUnavailable }
        if rideMapStorageError != nil { return .storageUnavailable }
        return state.isReady ? .ready : .checking
    }

    private func requireRideMapState() throws -> MobileRideMapState {
        guard let state = rideMapStateHandle else {
            throw MobileRideMapError.storageError("Rust ride database is unavailable")
        }
        return state
    }

    func resetRideMapLocationAdmission() {}

    func startRideMapGpsOnly(atMs: UInt64) throws -> MobileRideMapSnapshotDto {
        try requireRideMapState().startGpsOnly(atMs: atMs)
    }

    func pauseRideMap(atMs: UInt64) throws -> MobileRideMapSnapshotDto {
        try requireRideMapState().pause(atMs: atMs)
    }

    func resumeRideMap(atMs: UInt64) throws -> MobileRideMapSnapshotDto {
        try requireRideMapState().resume(atMs: atMs)
    }

    func stopRideMap(atMs: UInt64) throws -> MobileRideMapSnapshotDto {
        try requireRideMapState().stop(atMs: atMs)
    }

    func saveRideMap() throws -> MobileRideMapSnapshotDto {
        try requireRideMapState().save()
    }

    func discardRideMap() throws -> MobileRideMapSnapshotDto {
        try requireRideMapState().discard()
    }
}

/// Routes long-lived feature models (`PhoneDriveModel`) to whichever session driver is active.
@MainActor
final class SessionDriverProxy: CutoutSessionDriving {
    var current: any CutoutSessionDriving
    // Demo replaces Ride, while the picker continues to list physical peripherals.
    private let scanner: any DeviceLinkReading

    init(current: any CutoutSessionDriving) {
        self.scanner = current
        self.current = current
    }

    var onPhoneAlarmActionsAvailable: ((MobilePhoneAlarmActionsDto) -> Void)? {
        get { current.onPhoneAlarmActionsAvailable }
        set { current.onPhoneAlarmActionsAvailable = newValue }
    }
    var rideSessionStateHandle: CutoutSessionStateHandle { current.rideSessionStateHandle }
    func currentLink() -> MobileLinkViewDto { current.currentLink() }
    var scanState: DevicePickerScanState { scanner.scanState }
    var usesRustSessionCockpitTracking: Bool { current.usesRustSessionCockpitTracking }
    var rideMapStateHandle: MobileRideMapState? { current.rideMapStateHandle }
    var onDeviceSessionSnapshotChange: ((MobileDeviceSessionSnapshotDto) -> Void)? {
        get { current.onDeviceSessionSnapshotChange }
        set { current.onDeviceSessionSnapshotChange = newValue }
    }
    var onPhoneDriveSnapshotChange: ((MobilePhoneDriveSnapshotDto) -> Void)? {
        get { current.onPhoneDriveSnapshotChange }
        set { current.onPhoneDriveSnapshotChange = newValue }
    }
    var onDisplayStateChange: ((RideDisplayState) -> Void)? {
        get { current.onDisplayStateChange }
        set { current.onDisplayStateChange = newValue }
    }
    var onPhaseChange: ((SessionConnectionPresentation) -> Void)? {
        get { current.onPhaseChange }
        set { current.onPhaseChange = newValue }
    }
    var onReconnectScheduled: ((SessionConnectionRetry) -> Void)? {
        get { current.onReconnectScheduled }
        set { current.onReconnectScheduled = newValue }
    }
    var onCaptureEvent: ((CaptureEvent) -> Void)? {
        get { current.onCaptureEvent }
        set { current.onCaptureEvent = newValue }
    }
    var onScanStateChange: ((DevicePickerScanState) -> Void)? {
        get { current.onScanStateChange }
        set { current.onScanStateChange = newValue }
    }
    var onSettingsChange: ((DeviceSettings) -> Void)? {
        get { current.onSettingsChange }
        set { current.onSettingsChange = newValue }
    }
    var onFaultHistoryReadbackChange: ((FaultHistoryReadback?) -> Void)? {
        get { current.onFaultHistoryReadbackChange }
        set { current.onFaultHistoryReadbackChange = newValue }
    }
    var onBmsSnapshotChange: ((BmsSnapshot?) -> Void)? {
        get { current.onBmsSnapshotChange }
        set { current.onBmsSnapshotChange = newValue }
    }
    var onPhoneLocationSnapshotChange: ((MobilePhoneLocationSnapshotDto, MonotonicMilliseconds) -> Void)? {
        get { current.onPhoneLocationSnapshotChange }
        set { current.onPhoneLocationSnapshotChange = newValue }
    }
    var onRideMapDecisionChange: ((MobileRideMapSnapshotDto, MobileRideMapDecisionDto) -> Void)? {
        get { current.onRideMapDecisionChange }
        set { current.onRideMapDecisionChange = newValue }
    }
    var onRideMapSnapshotChange: ((MobileRideMapSnapshotDto) -> Void)? {
        get { current.onRideMapSnapshotChange }
        set { current.onRideMapSnapshotChange = newValue }
    }
    var onRideMapErrorChange: ((MobileRideMapErrorEvent) -> Void)? {
        get { current.onRideMapErrorChange }
        set { current.onRideMapErrorChange = newValue }
    }
    var onRideMapAvailabilityChange: ((MobileRideMapAvailability) -> Void)? {
        get { current.onRideMapAvailabilityChange }
        set { current.onRideMapAvailabilityChange = newValue }
    }
    var onProtocolIdentityCandidateChange: ((DevicePickerDiscoveryCandidate?) -> Void)? {
        get { current.onProtocolIdentityCandidateChange }
        set { current.onProtocolIdentityCandidateChange = newValue }
    }
    var onBluetoothRestorationResolved: ((String?) -> Void)? {
        get { current.onBluetoothRestorationResolved }
        set { current.onBluetoothRestorationResolved = newValue }
    }
    var protocolIdentityCandidate: DevicePickerDiscoveryCandidate? { current.protocolIdentityCandidate }
    var electricUnicycleModel: ElectricUnicycleModel? { current.electricUnicycleModel }
    var settings: DeviceSettings { current.settings }

    func setPresentationActive(_ active: Bool) { current.setPresentationActive(active) }
    func start() { current.start() }
    func pair(platformIdentifier: String) -> Bool { current.pair(platformIdentifier: platformIdentifier) }
    func pair(platformIdentifier: String, model: ElectricUnicycleModel) -> Bool {
        current.pair(platformIdentifier: platformIdentifier, model: model)
    }
    func connectSavedVehicle(platformIdentifier: String, displayName: String?) -> Bool {
        current.connectSavedVehicle(platformIdentifier: platformIdentifier, displayName: displayName)
    }
    func probe(platformIdentifier: String) -> Bool { current.probe(platformIdentifier: platformIdentifier) }
    func recordOnly(platformIdentifier: String, note: String?, annotations: [String]) -> Bool {
        current.recordOnly(platformIdentifier: platformIdentifier, note: note, annotations: annotations)
    }
    func changeCaptureLabel(generation: CaptureGeneration, action: MobileCaptureLabelActionDto) throws
        -> [MobileCaptureLabelDto]
    {
        try current.changeCaptureLabel(generation: generation, action: action)
    }
    func recordCaptureSettingsObservation(
        generation: CaptureGeneration, draft: MobileCaptureSettingsDraftDto
    ) async throws -> MobileCaptureSettingsObservationDto {
        try await current.recordCaptureSettingsObservation(generation: generation, draft: draft)
    }
    func captureSettingsObservations(generation: CaptureGeneration) throws -> [MobileCaptureSettingsObservationDto] {
        try current.captureSettingsObservations(generation: generation)
    }
    func captureSettingsReadbackBatch(
        generation: CaptureGeneration, requests: [MobileCaptureResearchReadbackRequestDto]
    ) async throws -> [MobileCaptureResearchReadbackDto] {
        try await current.captureSettingsReadbackBatch(generation: generation, requests: requests)
    }
    func annotateCapture(key: String, value: String) -> Bool {
        current.annotateCapture(key: key, value: value)
    }
    func flushCapture() async -> Bool { await current.flushCapture() }
    func finishCapture() async -> Bool { await current.finishCapture() }
    func setAutomaticDiagnosticRecordingEnabled(_ enabled: Bool) async throws {
        try await current.setAutomaticDiagnosticRecordingEnabled(enabled)
    }
    func disconnectAndScan() { current.disconnectAndScan() }
    func beginNearbyScan() { current.beginNearbyScan() }
    func disconnectAndScan(expectedGeneration: UInt64) -> Bool {
        current.disconnectAndScan(expectedGeneration: expectedGeneration)
    }
    func submitDeviceSetting(token: ConnectionAttemptToken, id: DeviceSettingID, value: DeviceSettingValue) throws {
        try current.submitDeviceSetting(token: token, id: id, value: value)
    }
    func submitDeviceAction(token: ConnectionAttemptToken, id: DeviceActionID) throws {
        try current.submitDeviceAction(token: token, id: id)
    }
    func setDeviceControlsValidation(token: ConnectionAttemptToken, authorized: Bool) throws {
        try current.setDeviceControlsValidation(token: token, authorized: authorized)
    }
    func observePhoneDriveContacts(
        token: ConnectionAttemptToken, generation: UInt64, contacts: MobilePhoneDriveContactsDto, observedAtMs: UInt64
    ) -> MobilePhoneDriveSnapshotDto {
        current.observePhoneDriveContacts(
            token: token, generation: generation, contacts: contacts, observedAtMs: observedAtMs)
    }
    func activatePhoneDrive(
        token: ConnectionAttemptToken, expectedInputGeneration: UInt64
    ) throws -> MobilePhoneDriveSnapshotDto {
        try current.activatePhoneDrive(token: token, expectedInputGeneration: expectedInputGeneration)
    }
    func cancelPhoneDrive(reason: MobilePhoneDriveCancelReasonDto) -> MobilePhoneDriveSnapshotDto {
        current.cancelPhoneDrive(reason: reason)
    }
    func selectVehicleKind(_ kind: MobileVehicleKindDto, token: ConnectionAttemptToken) async throws
        -> MobileDeviceSessionSnapshotDto
    {
        try await current.selectVehicleKind(kind, token: token)
    }
    func loadVescDrivetrain(token: ConnectionAttemptToken) async throws -> MobileVescDrivetrainDraft? {
        try await current.loadVescDrivetrain(token: token)
    }
    func saveVescDrivetrain(_ draft: MobileVescDrivetrainDraft, token: ConnectionAttemptToken) async throws
        -> MobileVescDrivetrainDraft
    {
        try await current.saveVescDrivetrain(draft, token: token)
    }
    func now() -> MonotonicMilliseconds { current.now() }
    @discardableResult
    func resetTripMeterForNewRide(token: ConnectionAttemptToken) -> Bool {
        current.resetTripMeterForNewRide(token: token)
    }
    func batteryEstimatorPreferences() -> MobileBatteryEstimatorPreferencesDto? {
        current.batteryEstimatorPreferences()
    }
    func syncBatteryEstimator(deviceIdentity: String) throws {
        try current.syncBatteryEstimator(deviceIdentity: deviceIdentity)
    }
    func saveBatteryEstimatorPreferences(
        deviceIdentity: String,
        preferences: MobileBatteryEstimatorPreferencesDto
    ) throws {
        try current.saveBatteryEstimatorPreferences(deviceIdentity: deviceIdentity, preferences: preferences)
    }
    func persistBatteryEstimatorState(deviceIdentity: String, updatedAtMs: UInt64) throws {
        try current.persistBatteryEstimatorState(deviceIdentity: deviceIdentity, updatedAtMs: updatedAtMs)
    }
    func resetRideMapLocationAdmission() { current.resetRideMapLocationAdmission() }
    func startRideMapGpsOnly(atMs: UInt64, musicHistoryPolicy: MobileMusicHistoryPolicyDto) async throws
        -> MobileRideMapSnapshotDto
    {
        try await current.startRideMapGpsOnly(atMs: atMs, musicHistoryPolicy: musicHistoryPolicy)
    }
    func pauseRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws -> MobileRideMapSnapshotDto {
        try await current.pauseRideMap(expected: expected, atMs: atMs)
    }
    func prepareRideMapForDisconnect(
        expectedRecordingToken: MobileRideMapRecordingTokenDto?,
        connectionGeneration: UInt64
    ) async throws {
        try await current.prepareRideMapForDisconnect(
            expectedRecordingToken: expectedRecordingToken,
            connectionGeneration: connectionGeneration
        )
    }
    func resumeRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws -> MobileRideMapSnapshotDto {
        try await current.resumeRideMap(expected: expected, atMs: atMs)
    }
    func stopRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws -> MobileRideMapSnapshotDto {
        try await current.stopRideMap(expected: expected, atMs: atMs)
    }
    func saveRideMap(expected: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto {
        try await current.saveRideMap(expected: expected)
    }
    func discardRideMap(expected: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto {
        try await current.discardRideMap(expected: expected)
    }
    func checkpointRideMap() async throws { try await current.checkpointRideMap() }
}

/// Fake-Rust-device session driver backing Demo Mode with `MobileFakeDemoDevice` and zero SQLite writes.
@MainActor
@Observable
final class DemoFakeSessionDriver: CutoutSessionDriving {
    static let tickIntervalMs: UInt64 = 250
    static let staleAfterMs: UInt64 = RideTelemetryFreshnessPolicy.staleAfter.rawValue
    static let defaultDropoutDurationMs: UInt64 = 3_500

    let profile: MobileDemoVehicleProfileDto
    let fakeDevice: MobileFakeDemoDevice

    private(set) var elapsedMs: UInt64
    private(set) var latestFrame: MobileDemoTelemetryFrameDto
    private(set) var headroomProjection: MobileHeadroomTraceProjectionDto
    private(set) var sessionPeaks: MobileRideSessionPeaksDto
    private(set) var displayState = RideDisplayState()
    private(set) var isTelemetryLost = false
    private(set) var isParked = false
    private(set) var isCharging = false

    var alarmHeadroomPermille: UInt16 {
        didSet {
            headroomProjection = fakeDevice.headroomTrace(
                nowMs: elapsedMs,
                staleAfterMs: Self.staleAfterMs,
                alarmThresholdPermille: alarmHeadroomPermille
            )
        }
    }

    @ObservationIgnored private var dropoutWindows: [(startMs: UInt64, endMs: UInt64)] = []
    @ObservationIgnored private var tickerTask: Task<Void, Never>?
    @ObservationIgnored private let onExit: (@MainActor () -> Void)?

    @ObservationIgnored var onPhoneAlarmActionsAvailable: ((MobilePhoneAlarmActionsDto) -> Void)?
    @ObservationIgnored var onDeviceSessionSnapshotChange: ((MobileDeviceSessionSnapshotDto) -> Void)?
    @ObservationIgnored var onPhoneDriveSnapshotChange: ((MobilePhoneDriveSnapshotDto) -> Void)?
    @ObservationIgnored var onDisplayStateChange: ((RideDisplayState) -> Void)?
    @ObservationIgnored var onPhaseChange: ((SessionConnectionPresentation) -> Void)?
    @ObservationIgnored var onReconnectScheduled: ((SessionConnectionRetry) -> Void)?
    @ObservationIgnored var onCaptureEvent: ((CaptureEvent) -> Void)?
    @ObservationIgnored var onScanStateChange: ((DevicePickerScanState) -> Void)?
    @ObservationIgnored var onSettingsChange: ((DeviceSettings) -> Void)?
    @ObservationIgnored var onFaultHistoryReadbackChange: ((FaultHistoryReadback?) -> Void)?
    @ObservationIgnored var onBmsSnapshotChange: ((BmsSnapshot?) -> Void)?
    @ObservationIgnored var onPhoneLocationSnapshotChange:
        ((MobilePhoneLocationSnapshotDto, MonotonicMilliseconds) -> Void)?
    @ObservationIgnored var onRideMapDecisionChange: ((MobileRideMapSnapshotDto, MobileRideMapDecisionDto) -> Void)?
    @ObservationIgnored var onRideMapSnapshotChange: ((MobileRideMapSnapshotDto) -> Void)?
    @ObservationIgnored var onRideMapErrorChange: ((MobileRideMapErrorEvent) -> Void)?
    @ObservationIgnored var onRideMapAvailabilityChange: ((MobileRideMapAvailability) -> Void)?
    @ObservationIgnored var onProtocolIdentityCandidateChange: ((DevicePickerDiscoveryCandidate?) -> Void)?
    @ObservationIgnored var onBluetoothRestorationResolved: ((String?) -> Void)?

    init(
        profile: MobileDemoVehicleProfileDto,
        baseMonotonicMs: UInt64 = UInt64(max(0, ProcessInfo.processInfo.systemUptime * 1_000)),
        alarmHeadroomPermille: UInt16 = 200,
        initialElapsedMs: UInt64 = 0,
        onExit: (@MainActor () -> Void)? = nil
    ) {
        let device = MobileFakeDemoDevice.withBaseMs(profile: profile, baseMonotonicMs: baseMonotonicMs)
        self.profile = profile
        self.fakeDevice = device
        self.elapsedMs = initialElapsedMs
        self.alarmHeadroomPermille = alarmHeadroomPermille
        self.onExit = onExit
        self.latestFrame = device.latestFrame()
        self.headroomProjection = device.headroomTrace(
            nowMs: initialElapsedMs,
            staleAfterMs: Self.staleAfterMs,
            alarmThresholdPermille: alarmHeadroomPermille
        )
        self.sessionPeaks = device.sessionPeaks()
        step(toMs: initialElapsedMs)
    }

    isolated deinit {
        tickerTask?.cancel()
    }

    var rideSessionStateHandle: CutoutSessionStateHandle { fakeDevice.sessionState() }
    var usesRustSessionCockpitTracking: Bool { false }
    var rideMapStateHandle: MobileRideMapState? { nil }
    var protocolIdentityCandidate: DevicePickerDiscoveryCandidate? { nil }
    var electricUnicycleModel: ElectricUnicycleModel? {
        profile == .electricUnicycle ? .aero : nil
    }
    var settings: DeviceSettings { fakeDevice.sessionState().settings() }
    var token: ConnectionAttemptToken { fakeDevice.token() }
    var bmsSnapshot: BmsSnapshot? {
        fakeDevice.sessionState().bmsSnapshot().map(BmsSnapshot.init)
    }

    var warningTitle: String? {
        guard !isTelemetryLost, latestFrame.warningActive else { return nil }
        if latestFrame.warningMessage == "Reduce acceleration" || latestFrame.warningMessage == nil {
            return pevLocalizedText("euc.warning.reduce_acceleration")
        }
        return latestFrame.warningMessage
    }

    func now() -> MonotonicMilliseconds {
        MonotonicMilliseconds(fakeDevice.monotonicMs())
    }

    func start() {
        guard tickerTask == nil else { return }
        tickerTask = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                do {
                    try await Task.sleep(for: .milliseconds(Self.tickIntervalMs))
                } catch {
                    return
                }
                guard let self, !Task.isCancelled else { return }
                self.advance(byMs: Self.tickIntervalMs)
            }
        }
    }

    func stop() {
        tickerTask?.cancel()
        tickerTask = nil
    }

    func advance(byMs deltaMs: UInt64 = DemoFakeSessionDriver.tickIntervalMs) {
        step(toMs: elapsedMs &+ deltaMs)
    }

    func step(toMs targetElapsedMs: UInt64) {
        elapsedMs = targetElapsedMs
        let stepDto = fakeDevice.step(elapsedMs: targetElapsedMs, alarmHeadroomPermille: alarmHeadroomPermille)
        let projection = fakeDevice.headroomTrace(
            nowMs: targetElapsedMs,
            staleAfterMs: Self.staleAfterMs,
            alarmThresholdPermille: alarmHeadroomPermille
        )
        headroomProjection = projection
        sessionPeaks = fakeDevice.sessionPeaks()
        latestFrame = fakeDevice.latestFrame()

        let insideDropout = dropoutWindows.contains { window in
            targetElapsedMs >= window.startMs && targetElapsedMs < window.endMs
        }
        isTelemetryLost = projection.isStale || insideDropout

        let telemetry = TelemetrySnapshot(stepDto.telemetry)
        let nextSpeed: SpeedReadout =
            telemetry.speed != nil ? SpeedReadout(snapshot: telemetry) : displayState.speed
        let nextUpdate: MonotonicMilliseconds? =
            insideDropout
            ? displayState.lastUpdate
            : (telemetry.at ?? MonotonicMilliseconds(fakeDevice.monotonicMs()))
        let nextCount = insideDropout ? displayState.notificationCount : (displayState.notificationCount &+ 1)

        displayState = RideDisplayState(
            speed: nextSpeed,
            telemetry: telemetry,
            notificationCount: nextCount,
            lastUpdate: nextUpdate,
            logicalRide: nil
        )
        publishSessionOutputs(sessionSnapshot: stepDto.session)
    }

    func stepSimulation() {
        step(toMs: elapsedMs)
    }

    func setParked(_ parked: Bool) {
        isParked = parked
        fakeDevice.setParked(parked: parked)
        stepSimulation()
    }

    var supportsCharging: Bool {
        profile == .vescBalanceBoard
    }

    func setCharging(_ charging: Bool) {
        guard supportsCharging else { return }
        fakeDevice.setCharging(charging: charging)
        isCharging = fakeDevice.isCharging()
        stepSimulation()
    }

    func injectDropout(durationMs: UInt64 = DemoFakeSessionDriver.defaultDropoutDurationMs) {
        guard durationMs > 0 else { return }
        let startMs = elapsedMs
        fakeDevice.injectDropout(startMs: startMs, durationMs: durationMs)
        dropoutWindows.append((startMs: startMs, endMs: startMs &+ durationMs))
        headroomProjection = fakeDevice.headroomTrace(
            nowMs: elapsedMs,
            staleAfterMs: Self.staleAfterMs,
            alarmThresholdPermille: alarmHeadroomPermille
        )
        isTelemetryLost = true
        onDisplayStateChange?(displayState)
    }

    func reset() {
        fakeDevice.reset()
        dropoutWindows.removeAll()
        isParked = false
        isCharging = false
        fakeDevice.setParked(parked: false)
        if supportsCharging {
            fakeDevice.setCharging(charging: false)
        }
        displayState = RideDisplayState()
        step(toMs: 0)
    }

    private func publishSessionOutputs(sessionSnapshot: MobileDeviceSessionSnapshotDto? = nil) {
        let state = fakeDevice.sessionState()
        onDeviceSessionSnapshotChange?(sessionSnapshot ?? state.deviceSessionSnapshot())
        onDisplayStateChange?(displayState)
        onSettingsChange?(state.settings())
        onBmsSnapshotChange?(state.bmsSnapshot().map(BmsSnapshot.init))
        onPhoneDriveSnapshotChange?(state.phoneDriveSnapshot())
    }

    func disconnectAndScan() {
        stop()
        onExit?()
    }

    func submitDeviceSetting(token: ConnectionAttemptToken, id: DeviceSettingID, value: DeviceSettingValue) throws {
        _ = try fakeDevice.sessionState().submitSetting(
            token: token,
            id: id,
            value: value,
            monotonicMs: fakeDevice.monotonicMs()
        )
        stepSimulation()
    }

    func submitDeviceAction(token: ConnectionAttemptToken, id: DeviceActionID) throws {
        _ = try fakeDevice.sessionState().submitAction(
            token: token,
            id: id,
            monotonicMs: fakeDevice.monotonicMs()
        )
        stepSimulation()
    }

    func selectVehicleKind(_ kind: MobileVehicleKindDto, token: ConnectionAttemptToken) async throws
        -> MobileDeviceSessionSnapshotDto
    {
        let updatedAt = UInt64(max(0, Date().timeIntervalSince1970 * 1_000))
        let snapshot = try fakeDevice.sessionState().selectConnectionVehicleKind(
            token: token,
            kind: kind,
            updatedAtMs: updatedAt
        )
        publishSessionOutputs(sessionSnapshot: snapshot)
        return snapshot
    }

    func loadVescDrivetrain(token: ConnectionAttemptToken) async throws -> MobileVescDrivetrainDraft? {
        try fakeDevice.sessionState().restoreConnectionVescDrivetrain(token: token)
    }

    func saveVescDrivetrain(_ draft: MobileVescDrivetrainDraft, token: ConnectionAttemptToken) async throws
        -> MobileVescDrivetrainDraft
    {
        let updatedAt = UInt64(max(0, Date().timeIntervalSince1970 * 1_000))
        let saved = try fakeDevice.sessionState().saveConnectionVescDrivetrain(
            token: token,
            draft: draft,
            updatedAtMs: updatedAt
        )
        stepSimulation()
        return saved
    }

    // MARK: - Live-only / persistence-backed capabilities (no-op or unavailable in Demo Mode)

    func pair(platformIdentifier: String) -> Bool { false }
    func pair(platformIdentifier: String, model: ElectricUnicycleModel) -> Bool { false }
    func probe(platformIdentifier: String) -> Bool { false }
    func recordOnly(platformIdentifier: String, note: String?, annotations: [String]) -> Bool { false }
    func changeCaptureLabel(generation: CaptureGeneration, action: MobileCaptureLabelActionDto) throws
        -> [MobileCaptureLabelDto]
    {
        throw MobileCaptureAnnotationError.NotRecording
    }
    func recordCaptureSettingsObservation(
        generation: CaptureGeneration, draft: MobileCaptureSettingsDraftDto
    ) async throws -> MobileCaptureSettingsObservationDto {
        throw MobileCaptureResearchError.NotRecording
    }
    func captureSettingsObservations(generation: CaptureGeneration) throws -> [MobileCaptureSettingsObservationDto] {
        throw MobileCaptureResearchError.NotRecording
    }
    func captureSettingsReadbackBatch(
        generation: CaptureGeneration, requests: [MobileCaptureResearchReadbackRequestDto]
    ) async throws -> [MobileCaptureResearchReadbackDto] {
        throw MobileCaptureResearchError.NotRecording
    }
    func annotateCapture(key: String, value: String) -> Bool { false }
    func flushCapture() async -> Bool { false }
    func finishCapture() async -> Bool { false }

    func startRideMapGpsOnly(atMs: UInt64, musicHistoryPolicy: MobileMusicHistoryPolicyDto) async throws
        -> MobileRideMapSnapshotDto
    {
        throw MobileRideMapError.storageError("Demo mode is isolated from ride storage")
    }
    func pauseRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws -> MobileRideMapSnapshotDto {
        throw MobileRideMapError.storageError("Demo mode is isolated from ride storage")
    }
    func resumeRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws -> MobileRideMapSnapshotDto {
        throw MobileRideMapError.storageError("Demo mode is isolated from ride storage")
    }
    func stopRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws -> MobileRideMapSnapshotDto {
        throw MobileRideMapError.storageError("Demo mode is isolated from ride storage")
    }
    func saveRideMap(expected: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto {
        throw MobileRideMapError.storageError("Demo mode is isolated from ride storage")
    }
    func discardRideMap(expected: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto {
        throw MobileRideMapError.storageError("Demo mode is isolated from ride storage")
    }
}
