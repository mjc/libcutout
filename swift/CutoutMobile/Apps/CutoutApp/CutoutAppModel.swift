import CutoutMobile
import CutoutMobileFFI
import Foundation
import OSLog
import Observation

private enum RideSessionRestorationState {
    case complete
    case awaitingBluetooth
    case awaitingSnapshot(platformIdentifier: String)
    case recovering
    case markerReadFailed
}

private struct PendingBluetoothRestoration {
    let platformIdentifier: String?
}

struct MusicHistoryQueryResult: Equatable, Sendable {
    let events: [MobileMusicRideEventDto]
    let state: MobileMusicHistoryStateDto?
    let error: MobileRideMapError?
}

typealias RideHistoryQueryProvider = @MainActor () -> (any RideHistoryQuerying)?
typealias RideHistoryDateProvider = @MainActor () -> Date

@MainActor
@Observable
final class CutoutAppModel {

    let device: DevicePresentationModel
    let phoneDrive: PhoneDriveModel
    var displayState: RideDisplayState { device.displayState }
    var phase: SessionConnectionPhase { device.phase }
    var devicePickerScanState: DevicePickerScanState? { device.scanState }
    var connectionState: ConnectionState { device.connectionState }
    var faultHistoryReadback: FaultHistoryReadback? { device.faultHistoryReadback }
    var bmsSnapshot: BmsSnapshot? { device.bmsSnapshot }
    var phoneLocationReadback: PhoneLocationReadback { device.phoneLocationReadback }
    private(set) var mapLocationSample: MobilePhoneLocationSampleDto?
    let liveRide: LiveRideModel
    let chargingStops: ChargingStopPromptModel
    let music: MusicFeatureModel
    private(set) var liveActivityError: LiveActivityRideLifecycleError?
    private(set) var rideMapCheckpointError: MobileRideMapError?
    private(set) var autoConnectEnabled: Bool
    private(set) var rideAutostartEnabled: Bool?
    private(set) var rideAutostartSettingsBusy = false
    private(set) var rideAutostartSettingsError = false
    private(set) var automaticDiagnosticRecordingEnabled: Bool?
    private(set) var diagnosticSettingsBusy = false
    private(set) var diagnosticSettingsError = false
    let capture: CaptureFeatureModel
    private(set) var captureSubmissionBatch: CaptureSubmissionBatchModel?
    var isRecordOnlyCapture: Bool { capture.isManualCapture }
    var hasSavedDevice: Bool { device.hasSavedDevice }
    var settings: DeviceSettings? { device.settings }
    private(set) var phoneAlarmSettings: MobilePhoneAlarmPreferencesDto?
    private(set) var phoneAlarmAuthorization = PhoneRideAlarmAuthorization.unavailable
    private(set) var phoneAlarmDeliveryError: String?
    private(set) var phoneAlarmPreviewSentCount: UInt64 = 0
    private var rideMapCheckpointTask: Task<Void, Never>?
    private var rideMapCheckpointLease: RideBackgroundTask?
    private var rideMapCheckpointGeneration: UInt64 = 0
    private(set) var cameraMediaReferences: [CameraMediaReference] = []
    @ObservationIgnored private var retainedCameraRouteSession: CameraRouteSessionModel?

    private var fallbackCockpitTracker: MobileRideCockpitTracker?
    private(set) var demoDriver: DemoFakeSessionDriver?
    var isDemoActive: Bool { demoDriver != nil }
    var isDemoTelemetryLost: Bool { demoDriver?.isTelemetryLost ?? false }
    var isDemoParked: Bool { demoDriver?.isParked ?? false }
    var isDemoCharging: Bool { demoDriver?.isCharging ?? false }
    var demoSupportsCharging: Bool { demoDriver?.supportsCharging ?? false }
    @ObservationIgnored private var lastLivePhase = SessionConnectionPhase.starting
    private(set) var rideDisplayPreferences: MobileRideDisplayPreferencesDto
    private(set) var horizonScenePreferences = MobileHorizonScenePreferencesDto(season: .summer, skyTime: .sunset)
    let rideEfficiencyTracker = MobileRideEfficiencyTrackerHandle()
    let horizonOperatingTracker = MobileHorizonOperatingTrackerHandle()
    @ObservationIgnored private var lastHorizonOperatingInput: MobileHorizonOperatingInputDto?
    @ObservationIgnored private(set) var horizonOperatingProjection: MobileHorizonOperatingProjectionDto?
    private(set) var isRideDisplayPreferencesLoading = false
    private(set) var rideDisplayPreferencesLoadError: String?
    private(set) var rideDisplayPreferencesError: String?
    private static let logger = Logger(subsystem: "lol.cutout.app", category: "battery-estimator")

    private(set) var batterySetup: MobileBatterySetupDto?
    private(set) var batteryEstimatorSummary: MobileBatteryEstimatorSummaryDto?
    private(set) var batteryEstimatorDetails: MobileBatteryEstimatorDetailsDto?
    private(set) var batteryEstimatorPreferences: MobileBatteryEstimatorPreferencesDto?
    private(set) var batteryEstimatorError: String?
    @ObservationIgnored private var batterySetupConnectionToken: ConnectionAttemptToken?
    @ObservationIgnored private var batterySetupRestoreToken: ConnectionAttemptToken?
    @ObservationIgnored private var batterySetupRestoreTask: Task<Void, Never>?
    @ObservationIgnored private var batterySetupRestoreGeneration: UInt64 = 0
    @ObservationIgnored private var batterySetupPackRevision: UInt64?
    @ObservationIgnored private var batterySetupPollKey: BatterySetupPollKey?
    private static let batteryEstimatorPersistIntervalMs: UInt64 = 60_000
    @ObservationIgnored private var batteryEstimatorSyncedToken: ConnectionAttemptToken?
    @ObservationIgnored private var batteryEstimatorActiveIdentity: String?
    @ObservationIgnored private var batteryEstimatorSyncedPackRevision: UInt64?
    @ObservationIgnored private var batteryEstimatorSyncedVescConfigRevision: UInt64?
    @ObservationIgnored private var batteryEstimatorSyncTask: Task<Void, Never>?
    @ObservationIgnored private var batteryEstimatorPeriodicSaveTask: Task<Void, Never>?
    @ObservationIgnored private var batteryEstimatorLastPersistMs: UInt64 = 0
    @ObservationIgnored private var batteryEstimatorObservationTask: Task<Void, Never>?
    @ObservationIgnored private var batteryEstimatorObserver: MobileBatteryEstimatorObserver?
    @ObservationIgnored private var batteryEstimatorObservationHandle: ObjectIdentifier?
    @ObservationIgnored private var batteryEstimatorObservationGeneration: UInt64 = 0
    @ObservationIgnored private var batteryEstimatorSyncGeneration: UInt64 = 0
    @ObservationIgnored private var batteryEstimatorMutationGeneration: UInt64 = 0

    private struct BatterySetupPollKey: Equatable {
        let token: ConnectionAttemptToken
        let operatingState: RideOperatingState
        let packCapacityWh: UInt32?
        let bmsSeriesGroups: Int
        let movingBySpeed: Bool?
    }
    @ObservationIgnored private var rideDisplayPreferencesLoadTask: Task<Void, Never>?
    @ObservationIgnored private var rideDisplayPreferencesSaveTask: Task<Void, Never>?
    @ObservationIgnored private var horizonScenePreferencesSaveTask: Task<Void, Never>?
    @ObservationIgnored private var horizonScenePreferencesSaveGenerations: [String: UInt64] = [:]
    @ObservationIgnored private var pendingHorizonScenes: [String: MobileHorizonScenePreferencesDto] = [:]
    @ObservationIgnored private var committedHorizonScenes: [String: MobileHorizonScenePreferencesDto] = [:]
    @ObservationIgnored private var rideDisplayPreferencesSavingIdentity: String?
    @ObservationIgnored private var committedRideDisplayPreferencesByIdentity:
        [String: MobileRideDisplayPreferencesDto] = [:]
    @ObservationIgnored private var rideDisplayPreferencesGeneration: UInt64 = 0
    @ObservationIgnored private var rideDisplayPreferencesSaveGenerations: [String: UInt64] = [:]
    @ObservationIgnored private var activeCockpitDeviceIdentity: String?
    @ObservationIgnored private var activeCockpitVehicleKind: MobileVehicleKindDto = .unknown
    @ObservationIgnored private var activeCockpitPresentationVehicleKind: MobileVehicleKindDto = .unknown

    private(set) var garageVehicles: [MobileGarageVehicleDto] = []
    private(set) var garageError: String?
    private let garageDatabaseOverride: RideDatabaseHandle?
    private let usesDefaultPersistenceStore: Bool
    @ObservationIgnored private var garageTask: Task<Void, Never>?
    @ObservationIgnored private var garageGeneration: UInt64 = 0
    @ObservationIgnored private var garageSnapshotRecorder: MobileGarageSnapshotRecorder?
    @ObservationIgnored private var lastGarageObservationAtMs: UInt64 = 0
    @ObservationIgnored private var lastGarageObservationBattery: UInt8?
    @ObservationIgnored private var lastGarageObservationVoltage: UInt32?
    @ObservationIgnored private var lastGarageObservationIdentifier: String?
    @ObservationIgnored private var lastGarageObservationConnected = false

    func garageNickname(for platformIdentifier: String?) -> String? {
        guard let platformIdentifier else { return nil }
        let trimmed =
            garageVehicles
            .first { $0.platformIdentifier == platformIdentifier }?
            .nickname?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed?.isEmpty == false ? trimmed : nil
    }

    var selectedRideTitle: String? {
        if let demoDriver {
            return device.selectedRideTitle ?? demoDriver.latestFrame.displayName
        }
        return garageNickname(for: currentCockpitDeviceIdentity) ?? device.selectedRideTitle
    }

    /// The private-send review survives leaving the sheet. A finished send starts a new one.
    func captureSubmissionBatchReview(
        onTerminalUpdate: @escaping @MainActor () -> Void
    ) -> CaptureSubmissionBatchModel {
        if let captureSubmissionBatch, !captureSubmissionBatch.didFinishSend {
            captureSubmissionBatch.replaceTerminalUpdate(onTerminalUpdate)
            captureSubmissionBatch.ensureReviewStarted()
            return captureSubmissionBatch
        }
        let review = CaptureSubmissionBatchModel(
            adapter: .live,
            onTerminalUpdate: onTerminalUpdate
        )
        review.ensureReviewStarted()
        captureSubmissionBatch = review
        return review
    }

    /// Supplies the active capture identity to the camera route without
    /// giving the view ownership of capture state.
    var currentCameraCaptureIdentity: () -> (fileName: String, generation: CaptureGeneration)? {
        { [weak self] in
            guard
                let self,
                let fileName = self.capture.fileName,
                let generation = self.capture.activeGeneration
            else {
                return nil
            }
            return (fileName, generation)
        }
    }

    #if DEBUG
        /// Existing native/Rust receipts for explicitly requested UI-test diagnostics.
        /// The snapshot is memory-only; this getter does not enqueue persistence or transport work.
        private var uiTestLifecycleReadbackRevision: UInt64 = 0

        var uiTestLifecycleReadback: String {
            _ = uiTestLifecycleReadbackRevision
            let session = core.rideSessionStateHandle.rideSessionSnapshot()
            let activityID: String?
            switch session.activity {
            case .active(let identifier), .stale(let identifier): activityID = identifier
            case .absent, .starting, .ending, .ended, .unavailable: activityID = nil
            }
            let script = (core as? CutoutSessionCore)?.uiTestScriptReadback ?? "injected"
            return "fixture=\(String(describing: Self.uiTestFixture));script=\(script);"
                + "phase=\(phase);session=\(session.phase);activity=\(session.activity);"
                + "activityAcknowledged=\(activityID?.isEmpty == false);"
                + "activityEnded=\(session.activity == .ended);"
                + "restoration=\(rideSessionRestorationState);error=\(String(describing: liveActivityError))"
        }
    #endif

    /// Exposes Rust-owned camera/session state to the camera route.
    var cameraSessionStateHandle: CutoutSessionStateHandle {
        core.rideSessionStateHandle
    }

    func cameraRouteSession() -> CameraRouteSessionModel {
        if let retainedCameraRouteSession {
            return retainedCameraRouteSession
        }
        let session = CameraRouteSessionModel(
            annotateCapture: { [weak self] key, value in
                self?.annotateCapture(key: key, value: value)
            },
            recordMediaReference: { [weak self] fileName, generation, provenance, localURL in
                self?.recordCameraMediaReference(
                    captureFileName: fileName,
                    captureGeneration: generation,
                    provenance: provenance,
                    localURL: localURL
                )
            },
            currentCaptureIdentity: currentCameraCaptureIdentity,
            sessionState: cameraSessionStateHandle
        )
        retainedCameraRouteSession = session
        return session
    }

    var lastSavedRide: MobileRideMapHistorySummaryDto? {
        rideHistory.rides.first
    }

    func loadDevicesTabState() async {
        if rideHistory.rides.isEmpty && !rideHistory.isLoading && core.rideMapStateHandle != nil {
            rideHistory.reload()
        }
        if !rideHistory.rides.isEmpty {
            rideHistory.loadRouteThumbnailsIfNeeded()
        }
    }

    func setAutoConnectEnabled(_ enabled: Bool) {
        selectedDeviceStore.setAutoConnectEnabled(enabled)
        autoConnectEnabled = enabled
    }

    func startScanningForNearbyVehicles() {
        switch phase {
        case .bluetoothPermissionDenied, .bluetoothUnavailable:
            return
        case .live, .connecting, .discoveringServices, .subscribing, .failed:
            permitsStoredDeviceAutoPairing = false
            device.connectionState = .picker
            device.phase = .scanning
            clearSettings()
            core.disconnectAndScan()
        case .starting, .scanning:
            guard device.scanState?.status != .scanning else { return }
            core.disconnectAndScan()
        }
    }

    var phoneAlarmAuthorizationText: String {
        switch phoneAlarmAuthorization {
        case .unavailable:
            localizedAppText("phone_alarm.authorization.unavailable")
        case .notDetermined:
            localizedAppText("phone_alarm.authorization.not_determined")
        case .denied:
            localizedAppText("phone_alarm.authorization.denied")
        case .permitted(let alerts, let sounds, let quietly):
            if quietly {
                localizedAppText("phone_alarm.authorization.quiet")
            } else if alerts, sounds {
                localizedAppText("phone_alarm.authorization.alerts_and_sound")
            } else if alerts {
                localizedAppText("phone_alarm.authorization.alerts_no_sound")
            } else {
                localizedAppText("phone_alarm.authorization.no_alerts")
            }
        }
    }

    func setPhoneAlarmsEnabled(_ enabled: Bool, deviceIdentity: String) async {
        if enabled, !phoneAlarmAuthorization.capability.canSchedule {
            await requestPhoneAlarmAuthorization()
            guard phoneAlarmAuthorization.capability.canSchedule else { return }
        }
        do {
            applyPhoneAlarmActions(
                try core.rideSessionStateHandle.setPhoneAlarmEnabled(
                    deviceIdentity: deviceIdentity,
                    enabled: enabled
                ))
            syncPhoneAlarmPreferences()
            phoneAlarmDeliveryError = nil
        } catch {
            syncPhoneAlarmPreferences()
            phoneAlarmDeliveryError = Self.phoneAlarmErrorText(error)
        }
    }

    func setPhoneAlarmPwmDutyPercent(_ percent: Int, deviceIdentity: String) {
        guard let percent = UInt8(exactly: percent) else { return }
        do {
            applyPhoneAlarmActions(
                try core.rideSessionStateHandle.setPhoneAlarmPwmDutyPercent(
                    deviceIdentity: deviceIdentity,
                    dutyPercent: percent
                ))
            syncPhoneAlarmPreferences()
            phoneAlarmDeliveryError = nil
        } catch {
            syncPhoneAlarmPreferences()
            phoneAlarmDeliveryError = Self.phoneAlarmErrorText(error)
        }
    }

    func requestPhoneAlarmAuthorization() async {
        phoneAlarmAuthorizationTask?.cancel()
        phoneAlarmAuthorizationGeneration &+= 1
        let generation = phoneAlarmAuthorizationGeneration
        let task = Task { @MainActor [weak self] in
            guard let self else { return }
            let authorization = await phoneAlarmDelivery.requestAuthorization()
            guard !Task.isCancelled, generation == phoneAlarmAuthorizationGeneration else { return }
            applyPhoneAlarmAuthorization(authorization)
        }
        phoneAlarmAuthorizationTask = task
        await task.value
    }

    func refreshPhoneAlarmAuthorization() {
        phoneAlarmAuthorizationTask?.cancel()
        phoneAlarmAuthorizationGeneration &+= 1
        let generation = phoneAlarmAuthorizationGeneration
        let phoneAlarmDelivery = self.phoneAlarmDelivery
        phoneAlarmAuthorizationTask = Task { @MainActor [weak self, phoneAlarmDelivery] in
            let authorization = await phoneAlarmDelivery.authorizationStatus()
            guard let self, !Task.isCancelled, generation == self.phoneAlarmAuthorizationGeneration else { return }
            self.applyPhoneAlarmAuthorization(authorization)
        }
    }

    private func applyPhoneAlarmAuthorization(_ authorization: PhoneRideAlarmAuthorization) {
        phoneAlarmAuthorization = authorization
        applyPhoneAlarmActions(
            core.rideSessionStateHandle.setPhoneAlarmDeliveryCapability(
                capability: authorization.capability
            ))
    }

    private func syncPhoneAlarmPreferences() {
        if let error = core.rideSessionStateHandle.phoneAlarmActivationError() {
            phoneAlarmSettings = nil
            phoneAlarmDeliveryError = Self.phoneAlarmErrorText(error)
            return
        }
        phoneAlarmSettings = core.rideSessionStateHandle.phoneAlarmPreferences()
        if phoneAlarmSettings != nil {
            phoneAlarmDeliveryError = nil
        }
    }

    private func drainPhoneAlarmActions() {
        applyPhoneAlarmActions(core.rideSessionStateHandle.drainPhoneAlarmActions())
    }

    func applyPhoneAlarmActions(_ actions: MobilePhoneAlarmActionsDto) {
        if !actions.cancelRequestIds.isEmpty {
            phoneAlarmDelivery.cancel(requestIDs: actions.cancelRequestIds)
        }
        actions.schedule.forEach(schedulePhoneAlarmDelivery)
        if core.rideSessionStateHandle.phoneAlarmPreferences() == nil {
            phoneAlarmSettings = nil
        }
    }

    private func schedulePhoneAlarmDelivery(_ request: MobilePhoneAlarmDeliveryRequestDto) {
        Task { @MainActor [weak self] in
            guard let self else { return }
            do {
                try await phoneAlarmDelivery.deliver(request)
                let accepted = core.rideSessionStateHandle.completePhoneAlarmDelivery(
                    requestId: request.id,
                    delivered: true,
                    monotonicMilliseconds: core.now().rawValue
                )
                if !accepted {
                    phoneAlarmDelivery.cancel(requestIDs: [request.id])
                } else {
                    phoneAlarmDeliveryError = nil
                    #if os(iOS)
                        let alert = PhoneRideAlarmAlert(event: request.event)
                        let critical = if case .controllerWarning = request.event { false } else { true }
                        watch?.publish(notice: .init(title: alert.title, body: alert.body, critical: critical))
                    #endif
                }
            } catch {
                let accepted = core.rideSessionStateHandle.completePhoneAlarmDelivery(
                    requestId: request.id,
                    delivered: false,
                    monotonicMilliseconds: core.now().rawValue
                )
                if accepted {
                    phoneAlarmDeliveryError = Self.phoneAlarmErrorText(error)
                }
            }
        }
    }

    @discardableResult
    func previewPhoneAlarm() async -> Bool {
        if phoneAlarmAuthorization == .notDetermined {
            await requestPhoneAlarmAuthorization()
        }
        let dutyPercent = phoneAlarmSettings?.pwmDutyPercent ?? 80
        let headroomPercent = phoneAlarmSettings?.pwmHeadroomPercent ?? 20
        let requestID = UInt64.max - (phoneAlarmPreviewSentCount % 1_000)
        let request = MobilePhoneAlarmDeliveryRequestDto(
            id: requestID,
            event: .pwmDuty(dutyPercent: dutyPercent, headroomPercent: headroomPercent),
            playsSound: phoneAlarmAuthorization.capability.playsSound
        )
        do {
            try await phoneAlarmDelivery.deliver(request)
            phoneAlarmPreviewSentCount &+= 1
            phoneAlarmDeliveryError = nil
            return true
        } catch {
            phoneAlarmDeliveryError = Self.phoneAlarmErrorText(error)
            return false
        }
    }

    static func phoneAlarmErrorText(_ error: any Error) -> String {
        guard let error = error as? MobilePhoneAlarmError else {
            return error.localizedDescription
        }
        let key =
            switch error {
            case .NoActiveDevice: "phone_alarm.error.no_active_device"
            case .InvalidDeviceIdentity: "phone_alarm.error.invalid_device_identity"
            case .InvalidPwmDutyThreshold: "phone_alarm.error.invalid_pwm_duty"
            case .InvalidPwmHeadroomThreshold: "phone_alarm.error.invalid_pwm_headroom"
            case .TooManyDevices: "phone_alarm.error.too_many_devices"
            case .DeviceIdentityChanged: "phone_alarm.error.device_changed"
            case .StorageFailure: "phone_alarm.error.storage_failure"
            }
        return localizedAppText(key)
    }

    var selectedRideIdentifier: String? { device.selectedRideIdentifier }
    var selectedConnectionRoute: DevicePickerConnectionRoute? { device.selectedConnectionRoute }
    var selectedProtocolFamily: DeviceDetectionProtocolFamily? { device.selectedProtocolFamily }
    var speed: SpeedReadout { device.speed }
    var rideMapSpeed: SpeedReadout {
        SpeedReadout(millimetersPerSecond: liveRide.snapshot?.liveSpeed?.millimetresPerSecond)
    }

    var currentMonotonicTime: MonotonicMilliseconds {
        activeCore.now()
    }

    var rideState: EucRideScreenState { device.rideState }
    var eucRidePresentationState: EucRideScreenState? { device.eucRidePresentationState }
    var vescRideSnapshot: VescRideSnapshot? {
        device.vescRideSnapshot(
            titleOverride: isDemoActive ? selectedRideTitle : garageNickname(for: currentCockpitDeviceIdentity)
        )
    }
    var connectionStatusText: String { device.connectionStatusText }

    func selectVehicleKind(_ kind: VehicleKind, token: ConnectionAttemptToken) async throws {
        _ = try await activeCore.selectVehicleKind(kind, token: token)
        device.deviceSessionSnapshot = activeCore.rideSessionStateHandle.deviceSessionSnapshot()
        refreshRideDisplayPreferencesForActiveDevice()
    }

    /// Verified vehicle kind from the active device session identity; `.unknown` when absent or unclassified.
    var currentCockpitVehicleKind: MobileVehicleKindDto {
        Self.verifiedSessionVehicleKind(sessionSnapshot: device.deviceSessionSnapshot)
    }

    /// Vehicle kind for default/saved ride-display preference lookup, permitting route fallback before classification settles.
    private var rideDisplayPreferenceLookupVehicleKind: MobileVehicleKindDto {
        Self.preferenceLookupVehicleKind(
            sessionSnapshot: device.deviceSessionSnapshot,
            connectionRoute: device.selectedConnectionRoute
        )
    }

    private static let defaultRideDisplayDeviceIdentity = "default"

    var currentCockpitDeviceIdentity: String? {
        device.rideMapVehicleIdentity ?? device.selectedRideIdentifier
    }

    var effectiveRideDisplayDeviceIdentity: String {
        guard let identity = currentCockpitDeviceIdentity?.trimmingCharacters(in: .whitespacesAndNewlines),
            !identity.isEmpty
        else {
            return Self.defaultRideDisplayDeviceIdentity
        }
        return identity
    }

    var batteryCapacitySummary: String {
        guard let wattHours = batterySetup?.capacityWh else {
            return localizedAppText("battery.setup.unavailable")
        }
        return "\(wattHours) Wh"
    }

    func loadBatterySetup(token: ConnectionAttemptToken) -> MobileBatterySetupDto? {
        guard device.deviceSessionSnapshot?.connection.token == token,
            device.deviceSessionSnapshot?.connection.readiness == .verified
        else { return nil }
        let value = activeCore.rideSessionStateHandle.connectionBatterySetup(token: token)
        applyBatterySetup(value)
        return value
    }

    func saveBatterySetup(token: ConnectionAttemptToken, draft: MobileBatteryDraftDto) async throws
        -> MobileBatterySetupDto
    {
        let state = activeCore.rideSessionStateHandle
        let result = try await Task.detached(priority: .userInitiated) {
            try state.saveConnectionBatterySetup(token: token, draft: draft)
        }.value
        guard device.deviceSessionSnapshot?.connection.token == token else {
            throw MobileBatterySetupError.Stale
        }
        applyBatterySetup(result)
        return result
    }

    func resetBatterySetup(token: ConnectionAttemptToken, expectedRevision: UInt64) async throws
        -> MobileBatterySetupDto
    {
        let state = activeCore.rideSessionStateHandle
        let result = try await Task.detached(priority: .userInitiated) {
            try state.resetConnectionBatterySetup(token: token, expectedRevision: expectedRevision)
        }.value
        guard device.deviceSessionSnapshot?.connection.token == token else {
            throw MobileBatterySetupError.Stale
        }
        applyBatterySetup(result)
        return result
    }

    private func restoreBatterySetupIfNeeded(_ snapshot: MobileDeviceSessionSnapshotDto) {
        let currentToken = snapshot.connection.token
        if batterySetupConnectionToken != currentToken {
            persistBatteryEstimatorStateIfNeeded(force: true)
            batterySetupRestoreGeneration &+= 1
            batterySetupRestoreTask?.cancel()
            batterySetupRestoreTask = nil
            batterySetup = nil
            batterySetupPackRevision = nil
            batterySetupPollKey = nil
            batterySetupConnectionToken = currentToken
            batterySetupRestoreToken = nil
            resetBatteryEstimatorState()
        } else if snapshot.connection.readiness != .verified,
            batteryEstimatorActiveIdentity != nil
        {
            persistBatteryEstimatorStateIfNeeded(force: true)
            resetBatteryEstimatorState()
        }
        guard let token = currentToken,
            snapshot.connection.readiness == .verified,
            snapshot.identity != nil
        else { return }
        if batterySetupRestoreToken != token {
            batterySetupRestoreTask?.cancel()
            batterySetupRestoreGeneration &+= 1
            let generation = batterySetupRestoreGeneration
            batterySetupRestoreToken = token
            let state = activeCore.rideSessionStateHandle
            batterySetupRestoreTask = Task { [weak self] in
                let result: Result<MobileBatterySetupDto, Error>
                do {
                    result = .success(
                        try await Task.detached(priority: .utility) {
                            try state.restoreConnectionBatterySetup(token: token)
                        }.value)
                } catch {
                    result = .failure(error)
                }
                guard let self, self.batterySetupRestoreGeneration == generation else { return }
                guard !Task.isCancelled,
                    self.device.deviceSessionSnapshot?.connection.token == token,
                    self.device.deviceSessionSnapshot?.connection.readiness == .verified,
                    self.device.deviceSessionSnapshot?.identity != nil
                else {
                    self.batterySetupRestoreToken = nil
                    self.batterySetupRestoreTask = nil
                    return
                }
                switch result {
                case .success(let setup):
                    self.applyBatterySetup(setup)
                case .failure:
                    self.applyBatterySetup(state.connectionBatterySetup(token: token))
                    self.batterySetupRestoreToken = nil
                }
                self.batterySetupRestoreTask = nil
                self.syncBatteryEstimatorIfNeeded(
                    for: token,
                    snapshot: self.device.deviceSessionSnapshot ?? snapshot
                )
            }
            return
        }
        if batterySetupRestoreTask == nil {
            syncBatteryEstimatorIfNeeded(for: token, snapshot: snapshot)
        }
    }

    private func applyBatterySetup(_ value: MobileBatterySetupDto?) {
        if let revision = value?.packRevision,
            let appliedRevision = batterySetupPackRevision,
            revision < appliedRevision
        {
            return
        }
        var revisionChanged = false
        if let revision = value?.packRevision, batterySetupPackRevision != revision {
            rideEfficiencyTracker.reset()
            resetHorizonOperatingState()
            batterySetupPackRevision = revision
            revisionChanged = true
        }
        batterySetup = value
        startBatteryEstimatorObservationIfNeeded()
        if revisionChanged,
            let snapshot = device.deviceSessionSnapshot,
            let token = snapshot.connection.token,
            snapshot.connection.readiness == .verified,
            batterySetupRestoreTask == nil
        {
            syncBatteryEstimatorIfNeeded(for: token, snapshot: snapshot)
        }
    }

    private var verifiedBatteryEstimatorDeviceIdentity: String? {
        guard !isDemoActive,
            let snapshot = device.deviceSessionSnapshot,
            snapshot.connection.readiness == .verified,
            let token = snapshot.connection.token
        else { return nil }
        let trimmed = token.platformIdentifier.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    private func resetBatteryEstimatorState() {
        batteryEstimatorSyncGeneration &+= 1
        batteryEstimatorObservationGeneration &+= 1
        batteryEstimatorMutationGeneration &+= 1
        batteryEstimatorSyncTask?.cancel()
        batteryEstimatorSyncTask = nil
        batteryEstimatorPeriodicSaveTask?.cancel()
        batteryEstimatorPeriodicSaveTask = nil
        batteryEstimatorObserver?.cancel()
        batteryEstimatorObserver = nil
        batteryEstimatorObservationTask?.cancel()
        batteryEstimatorObservationTask = nil
        batteryEstimatorObservationHandle = nil
        batteryEstimatorSyncedToken = nil
        batteryEstimatorActiveIdentity = nil
        batteryEstimatorSyncedPackRevision = nil
        batteryEstimatorSyncedVescConfigRevision = nil
        batteryEstimatorLastPersistMs = 0
        batteryEstimatorSummary = nil
        batteryEstimatorDetails = nil
        batteryEstimatorPreferences = nil
        batteryEstimatorError = nil
    }

    private func syncBatteryEstimatorIfNeeded(
        for token: ConnectionAttemptToken,
        snapshot: MobileDeviceSessionSnapshotDto
    ) {
        guard !isDemoActive,
            snapshot.connection.readiness == .verified,
            snapshot.connection.token == token
        else { return }
        let identity = token.platformIdentifier.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !identity.isEmpty else { return }
        let packRevision = batterySetupPackRevision
        let vescConfigRevision = snapshot.vescMotorConfigurationRevision
        guard
            batteryEstimatorSyncedToken != token
                || batteryEstimatorSyncedPackRevision != packRevision
                || batteryEstimatorSyncedVescConfigRevision != vescConfigRevision
        else { return }
        batteryEstimatorSyncTask?.cancel()
        batteryEstimatorSyncGeneration &+= 1
        let generation = batteryEstimatorSyncGeneration
        let mutationGeneration = batteryEstimatorMutationGeneration
        batteryEstimatorSyncedToken = token
        batteryEstimatorActiveIdentity = identity
        batteryEstimatorSyncedPackRevision = packRevision
        batteryEstimatorSyncedVescConfigRevision = vescConfigRevision
        let driver = core
        batteryEstimatorSyncTask = Task { @MainActor [weak self] in
            defer {
                if let self, self.batteryEstimatorSyncGeneration == generation {
                    self.batteryEstimatorSyncTask = nil
                }
            }
            do {
                try driver.syncBatteryEstimator(deviceIdentity: identity)
                guard let self, !Task.isCancelled,
                    self.batteryEstimatorSyncGeneration == generation,
                    self.batteryEstimatorMutationGeneration == mutationGeneration,
                    self.device.deviceSessionSnapshot?.connection.token == token
                else { return }
                self.startBatteryEstimatorObservationIfNeeded()
                let preferences = driver.batteryEstimatorPreferences()
                self.batteryEstimatorPreferences = preferences
                self.batteryEstimatorError = nil
                if preferences?.enabled == true {
                    self.startBatteryEstimatorPeriodicSaveIfNeeded(identity: identity, token: token)
                } else {
                    self.batteryEstimatorPeriodicSaveTask?.cancel()
                    self.batteryEstimatorPeriodicSaveTask = nil
                }
            } catch {
                guard let self, !Task.isCancelled,
                    self.batteryEstimatorSyncGeneration == generation,
                    self.batteryEstimatorMutationGeneration == mutationGeneration,
                    self.device.deviceSessionSnapshot?.connection.token == token
                else { return }
                Self.logger.error(
                    "Failed to sync battery estimator for device: \(error.localizedDescription, privacy: .public)"
                )
                self.batteryEstimatorSyncedToken = nil
                self.startBatteryEstimatorObservationIfNeeded()
                self.batteryEstimatorPreferences = driver.batteryEstimatorPreferences()
            }
        }
    }

    private func startBatteryEstimatorPeriodicSaveIfNeeded(
        identity: String,
        token: ConnectionAttemptToken
    ) {
        batteryEstimatorPeriodicSaveTask?.cancel()
        batteryEstimatorPeriodicSaveTask = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(60))
                guard let self, !Task.isCancelled,
                    self.device.deviceSessionSnapshot?.connection.token == token,
                    self.verifiedBatteryEstimatorDeviceIdentity == identity
                else { return }
                self.persistBatteryEstimatorStateIfNeeded(force: false)
            }
        }
    }

    private func persistBatteryEstimatorStateIfNeeded(force: Bool) {
        guard !isDemoActive,
            let identity = verifiedBatteryEstimatorDeviceIdentity ?? batteryEstimatorActiveIdentity
        else { return }
        let enabled =
            batteryEstimatorPreferences?.enabled
            ?? activeCore.batteryEstimatorPreferences()?.enabled
            ?? false
        guard enabled else { return }
        let updatedAtMs = UInt64(max(0, Date().timeIntervalSince1970 * 1_000))
        if !force, updatedAtMs >= batteryEstimatorLastPersistMs,
            updatedAtMs - batteryEstimatorLastPersistMs < Self.batteryEstimatorPersistIntervalMs
        {
            return
        }
        do {
            try core.persistBatteryEstimatorState(deviceIdentity: identity, updatedAtMs: updatedAtMs)
            batteryEstimatorLastPersistMs = updatedAtMs
        } catch {
            Self.logger.error(
                "Failed to persist battery estimator state: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    func startBatteryEstimatorObservationIfNeeded() {
        let driver = activeCore
        let handleIdentifier = ObjectIdentifier(driver.rideSessionStateHandle)
        guard
            batteryEstimatorObservationHandle != handleIdentifier
                || batteryEstimatorObservationTask == nil
        else { return }

        batteryEstimatorObserver?.cancel()
        batteryEstimatorObserver = nil
        batteryEstimatorObservationTask?.cancel()
        batteryEstimatorObservationGeneration &+= 1
        let generation = batteryEstimatorObservationGeneration
        let observer = driver.rideSessionStateHandle.createBatteryEstimatorObserver()
        batteryEstimatorObserver = observer
        batteryEstimatorObservationHandle = handleIdentifier
        batteryEstimatorObservationTask = Task { @MainActor [weak self, driver, observer] in
            defer { observer.cancel() }
            var cursor: MobileBatteryEstimatorProjectionSnapshotDto?
            while !Task.isCancelled {
                guard let snapshot = await driver.observeBatteryEstimatorProjection(after: cursor, using: observer)
                else { return }
                guard let self, !Task.isCancelled,
                    self.batteryEstimatorObservationGeneration == generation,
                    self.batteryEstimatorObservationHandle == handleIdentifier
                else { return }
                let generationChanged: Bool
                if let previous = cursor {
                    if snapshot.generation < previous.generation {
                        continue
                    }
                    generationChanged = snapshot.generation > previous.generation
                } else {
                    generationChanged = true
                }
                let summaryAdvanced =
                    generationChanged || snapshot.summaryRevision > (cursor?.summaryRevision ?? 0)
                let detailsAdvanced =
                    generationChanged || snapshot.detailsRevision > (cursor?.detailsRevision ?? 0)
                if summaryAdvanced {
                    self.batteryEstimatorSummary = snapshot.summary
                }
                if detailsAdvanced {
                    self.batteryEstimatorDetails = snapshot.details
                }
                if summaryAdvanced || detailsAdvanced {
                    cursor = snapshot
                }
            }
        }
    }

    func setBatteryEstimatorEnabled(_ enabled: Bool) async -> Bool {
        await persistBatteryEstimatorPreferences { preferences in
            preferences.enabled = enabled
        }
    }

    func setBatteryEstimatorChemistry(_ chemistry: MobileBatteryEstimatorChemistryDto?) async -> Bool {
        let normalized: MobileBatteryEstimatorChemistryDto? = chemistry == .unknown ? nil : chemistry
        return await persistBatteryEstimatorPreferences { preferences in
            preferences.chemistryOverride = normalized
        }
    }

    private func persistBatteryEstimatorPreferences(
        _ mutate: (inout MobileBatteryEstimatorPreferencesDto) -> Void
    ) async -> Bool {
        guard let identity = verifiedBatteryEstimatorDeviceIdentity,
            let expectedToken = device.deviceSessionSnapshot?.connection.token
        else {
            Self.logger.error("Cannot save battery estimator preferences without a verified device connection")
            batteryEstimatorError = localizedAppText("battery.estimator.save_error")
            return false
        }
        var updated =
            batteryEstimatorPreferences
            ?? activeCore.batteryEstimatorPreferences()
            ?? MobileBatteryEstimatorPreferencesDto(
                enabled: false,
                mode: .esr,
                chemistryOverride: nil,
                esrOverrideMilliohms: nil,
                ocvLearningEnabled: true,
                updatedAtMs: 0
            )
        if updated.chemistryOverride == .unknown {
            updated.chemistryOverride = nil
        }
        mutate(&updated)
        updated.updatedAtMs = UInt64(max(0, Date().timeIntervalSince1970 * 1_000))
        batteryEstimatorMutationGeneration &+= 1
        do {
            try activeCore.saveBatteryEstimatorPreferences(
                deviceIdentity: identity,
                preferences: updated
            )
            guard device.deviceSessionSnapshot?.connection.token == expectedToken else {
                return false
            }
            startBatteryEstimatorObservationIfNeeded()
            let savedPreferences = activeCore.batteryEstimatorPreferences() ?? updated
            batteryEstimatorPreferences = savedPreferences
            batteryEstimatorActiveIdentity = identity
            batteryEstimatorError = nil
            if savedPreferences.enabled {
                startBatteryEstimatorPeriodicSaveIfNeeded(identity: identity, token: expectedToken)
            } else {
                batteryEstimatorPeriodicSaveTask?.cancel()
                batteryEstimatorPeriodicSaveTask = nil
            }
            return true
        } catch {
            Self.logger.error(
                "Failed to save battery estimator preferences: \(error.localizedDescription, privacy: .public)"
            )
            guard device.deviceSessionSnapshot?.connection.token == expectedToken else {
                return false
            }
            batteryEstimatorError = localizedAppText("battery.estimator.save_error")
            return false
        }
    }

    private func refreshBatterySetupWhenEvidenceChanges(from displayState: RideDisplayState) {
        guard phase == .live, let token = device.deviceSessionSnapshot?.connection.token,
            device.deviceSessionSnapshot?.connection.readiness == .verified,
            device.deviceSessionSnapshot?.identity != nil,
            let telemetry = displayState.telemetry
        else { return }
        let key = BatterySetupPollKey(
            token: token,
            operatingState: telemetry.operatingState,
            packCapacityWh: telemetry.packCapacityWh,
            bmsSeriesGroups: device.bmsSnapshot?.groups.count ?? 0,
            movingBySpeed: telemetry.speed.map { $0.value.magnitude >= 500 }
        )
        guard key != batterySetupPollKey else { return }
        batterySetupPollKey = key
        guard batterySetupRestoreTask == nil, batterySetupRestoreToken == token else { return }
        _ = loadBatterySetup(token: token)
    }

    var cockpitSessionPeaks: MobileRideSessionPeaksDto {
        if let demoDriver {
            return demoDriver.sessionPeaks
        }
        if activeCore.usesRustSessionCockpitTracking {
            return activeCore.rideSessionStateHandle.deviceCockpitSessionPeaks()
        }
        return cockpitFallbackTracker().sessionPeaks()
    }

    var cockpitRideDistanceMillimetres: UInt64? {
        if let demoDriver {
            return demoDriver.latestFrame.tripDistanceMm
        }
        if let recording = currentRecordingSnapshot,
            recording.state.isOpen,
            recording.summary.pointCount > 0,
            let distance = recording.liveActivityStatistics?.distanceMillimetres,
            let selectedRideIdentifier,
            recordingMatchesConnectedVehicle(
                associatedVehicle: recording.associatedVehicle,
                connectedPlatformId: selectedRideIdentifier
            )
        {
            return distance
        }
        return vescRideSnapshot?.tripDistance?.value
    }

    func startDemoSession(
        profile: MobileDemoVehicleProfileDto,
        baseMonotonicMs: UInt64? = nil,
        initialElapsedMs: UInt64 = 0
    ) {
        demoDriver?.stop()

        let kind = DemoVehicleProfileCatalog.vehicleKind(for: profile)
        let defaultPreferences = mobileDefaultRideDisplayPreferences(vehicleKind: kind)
        let driver = DemoFakeSessionDriver(
            profile: profile,
            baseMonotonicMs: baseMonotonicMs ?? core.now().rawValue,
            alarmHeadroomPermille: defaultPreferences.alarmHeadroomPermille,
            initialElapsedMs: initialElapsedMs,
            onExit: { [weak self] in
                self?.exitDemoSession()
            }
        )
        demoDriver = driver
        sessionProxy.current = driver

        driver.onDisplayStateChange = { [weak self, weak driver] displayState in
            guard let self, let driver, self.demoDriver === driver else { return }
            self.device.displayState = displayState
            self.observeCockpitTelemetry(from: displayState)
            #if os(iOS)
                self.watch?.publish()
            #endif
        }
        driver.onDeviceSessionSnapshotChange = { [weak self, weak driver] snapshot in
            guard let self, let driver, self.demoDriver === driver else { return }
            self.device.deviceSessionSnapshot = snapshot
            self.phoneDrive.refresh()
        }
        driver.onSettingsChange = { [weak self, weak driver] snapshot in
            guard let self, let driver, self.demoDriver === driver else { return }
            self.device.settings = snapshot
        }
        driver.onBmsSnapshotChange = { [weak self, weak driver] bmsSnapshot in
            guard let self, let driver, self.demoDriver === driver else { return }
            self.device.bmsSnapshot = bmsSnapshot
        }
        driver.onPhoneDriveSnapshotChange = { [weak self, weak driver] _ in
            guard let self, let driver, self.demoDriver === driver else { return }
            self.phoneDrive.refresh()
        }

        let sessionSnapshot = driver.rideSessionStateHandle.deviceSessionSnapshot()
        let route = DevicePickerConnectionRoute(vehicleKind: Self.vehicleKind(for: kind))
        let protocolFamily = Self.demoProtocolFamily(for: sessionSnapshot, profile: profile)
        let selection = ConnectionSelection(
            platformIdentifier: driver.token.platformIdentifier,
            title: driver.latestFrame.displayName,
            route: route,
            protocolFamily: protocolFamily
        )

        rideDisplayPreferencesLoadTask?.cancel()
        rideDisplayPreferencesLoadTask = nil
        rideDisplayPreferencesSaveTask?.cancel()
        rideDisplayPreferencesSaveTask = nil
        isRideDisplayPreferencesLoading = false
        rideDisplayPreferencesLoadError = nil
        rideDisplayPreferencesError = nil
        activeCockpitDeviceIdentity = driver.token.platformIdentifier
        activeCockpitVehicleKind = kind
        activeCockpitPresentationVehicleKind = kind
        rideEfficiencyTracker.reset()
        resetHorizonOperatingState()
        resetBatteryEstimatorState()
        latestPlatformDisplayState = nil
        horizonScenePreferences = .init(season: .summer, skyTime: .sunset)
        rideDisplayPreferences = defaultPreferences

        device.protocolIdentityCandidate = nil
        device.faultHistoryReadback = nil
        device.phase = .live
        device.deviceSessionSnapshot = sessionSnapshot
        device.connectionState = .connected(selection)
        device.settings = driver.settings
        device.bmsSnapshot = driver.bmsSnapshot
        device.displayState = driver.displayState
        phoneDrive.refresh()
        driver.start()
        #if os(iOS)
            watch?.publish(force: true)
        #endif
    }

    func exitDemoSession(restorePickerState: Bool = true) {
        guard let driver = demoDriver else { return }
        rideEfficiencyTracker.reset()
        resetHorizonOperatingState()
        latestPlatformDisplayState = nil
        driver.stop()
        demoDriver = nil
        sessionProxy.current = core
        if restorePickerState {
            resetBatteryEstimatorState()
            device.phase = lastLivePhase
            device.connectionState = .picker
            device.protocolIdentityCandidate = core.protocolIdentityCandidate
            device.deviceSessionSnapshot = core.rideSessionStateHandle.deviceSessionSnapshot()
            device.settings = nil
            device.bmsSnapshot = nil
            device.faultHistoryReadback = nil
            device.displayState = RideDisplayState()
            phoneDrive.refresh()
            refreshRideDisplayPreferencesForActiveDevice(force: true)
            #if os(iOS)
                watch?.publish(force: true)
            #endif
        }
    }

    func demoInjectDropout(durationMs: UInt64 = DemoFakeSessionDriver.defaultDropoutDurationMs) {
        demoDriver?.injectDropout(durationMs: durationMs)
    }

    func demoStep(toMs targetElapsedMs: UInt64) {
        demoDriver?.step(toMs: targetElapsedMs)
    }

    func demoAdvance(byMs deltaMs: UInt64 = DemoFakeSessionDriver.tickIntervalMs) {
        demoDriver?.advance(byMs: deltaMs)
    }

    func setDemoParked(_ parked: Bool) {
        demoDriver?.setParked(parked)
    }

    func setDemoCharging(_ charging: Bool) {
        demoDriver?.setCharging(charging)
    }

    private static func demoProtocolFamily(
        for snapshot: MobileDeviceSessionSnapshotDto,
        profile: MobileDemoVehicleProfileDto
    ) -> DeviceDetectionProtocolFamily? {
        switch snapshot.identity?.protocol {
        case .veteranLeaperkimNosfet?: .veteranLeaperkimNosfet
        case .begodeGotway?: .begodeGotway
        case .vesc?: .vesc
        case .backfire?: .backfire
        case .catalog?: .catalog
        case nil:
            switch profile {
            case .electricUnicycle: .veteranLeaperkimNosfet
            case .vescBalanceBoard, .electricSkateboard, .electricScooter, .electricMotorcycle: .vesc
            case .electricBike: .catalog
            }
        }
    }

    func cockpitHeadroomProjection(
        at now: MonotonicMilliseconds,
        staleAfter: MonotonicMilliseconds = RideTelemetryFreshnessPolicy.staleAfter
    ) -> MobileHeadroomTraceProjectionDto {
        if let demoDriver {
            return demoDriver.headroomProjection
        }
        if activeCore.usesRustSessionCockpitTracking {
            return activeCore.rideSessionStateHandle.deviceCockpitHeadroomTrace(
                nowMs: now.rawValue,
                staleAfterMs: staleAfter.rawValue,
                alarmThresholdPermille: rideDisplayPreferences.alarmHeadroomPermille
            )
        }
        return cockpitFallbackTracker().projectHeadroomTrace(
            nowMs: now.rawValue,
            staleAfterMs: staleAfter.rawValue,
            alarmThresholdPermille: rideDisplayPreferences.alarmHeadroomPermille)
    }

    func saveRideDisplayPreferences(_ preferences: MobileRideDisplayPreferencesDto) {
        saveRideDisplayPreferences(preferences, expectedDeviceIdentity: nil)
    }

    func saveHorizonScenePreferences(
        _ preferences: MobileHorizonScenePreferencesDto,
        expectedDeviceIdentity: String? = nil
    ) {
        let identity = effectiveRideDisplayDeviceIdentity
        guard expectedDeviceIdentity == nil || expectedDeviceIdentity == identity else { return }
        horizonScenePreferences = preferences
        guard !isDemoActive else { return }
        let generation = (horizonScenePreferencesSaveGenerations[identity] ?? 0) &+ 1
        horizonScenePreferencesSaveGenerations[identity] = generation
        pendingHorizonScenes[identity] = preferences
        let priorSave = horizonScenePreferencesSaveTask
        let databaseOverride = garageDatabaseOverride
        let usesDefaultStore = usesDefaultPersistenceStore
        let saveTask = Task { @MainActor [weak self] in
            guard let self else { return }
            _ = await priorSave?.value
            guard !Task.isCancelled, self.horizonScenePreferencesSaveGenerations[identity] == generation else { return }
            do {
                let database: RideDatabaseHandle?
                if let databaseOverride {
                    database = databaseOverride
                } else if usesDefaultStore {
                    database = try await RustPersistenceStore.open()
                } else {
                    database = nil
                }
                guard let database else {
                    self.pendingHorizonScenes[identity] = nil
                    return
                }
                let saved = try await Task.detached(priority: .userInitiated) {
                    try database.saveHorizonScenePreferences(deviceIdentity: identity, preferences: preferences)
                }.value
                self.committedHorizonScenes[identity] = saved
                guard self.horizonScenePreferencesSaveGenerations[identity] == generation else { return }
                self.pendingHorizonScenes[identity] = nil
                guard !self.isDemoActive, self.effectiveRideDisplayDeviceIdentity == identity,
                    self.horizonScenePreferencesSaveGenerations[identity] == generation
                else { return }
                self.horizonScenePreferences = saved
            } catch {
                guard self.horizonScenePreferencesSaveGenerations[identity] == generation else { return }
                self.pendingHorizonScenes[identity] = nil
                guard !self.isDemoActive, self.effectiveRideDisplayDeviceIdentity == identity else { return }
                self.horizonScenePreferences =
                    self.committedHorizonScenes[identity]
                    ?? .init(season: .summer, skyTime: .sunset)
                self.rideDisplayPreferencesError = error.localizedDescription
            }
        }
        horizonScenePreferencesSaveTask = saveTask
    }

    func saveRideDisplayPreferences(
        _ preferences: MobileRideDisplayPreferencesDto,
        expectedDeviceIdentity: String?
    ) {
        let identity = effectiveRideDisplayDeviceIdentity
        if let expectedDeviceIdentity {
            guard expectedDeviceIdentity == identity, !isRideDisplayPreferencesLoading else {
                return
            }
        }
        let normalized = mobileNormalizeRideDisplayPreferences(preferences: preferences)
        rideDisplayPreferences = normalized
        isRideDisplayPreferencesLoading = false
        rideDisplayPreferencesError = nil
        rideDisplayPreferencesLoadError = nil
        if let demoDriver {
            demoDriver.alarmHeadroomPermille = normalized.alarmHeadroomPermille
            #if os(iOS)
                watch?.publish(force: true)
            #endif
            return
        }
        rideDisplayPreferencesLoadTask?.cancel()
        rideDisplayPreferencesLoadTask = nil
        rideDisplayPreferencesGeneration &+= 1
        let saveGeneration = (rideDisplayPreferencesSaveGenerations[identity] ?? 0) &+ 1
        rideDisplayPreferencesSaveGenerations[identity] = saveGeneration
        activeCockpitDeviceIdentity = identity
        activeCockpitVehicleKind = rideDisplayPreferenceLookupVehicleKind
        rideDisplayPreferencesSavingIdentity = identity
        let vehicleKindAtSave = rideDisplayPreferenceLookupVehicleKind
        let overrideDatabase = garageDatabaseOverride
        let usesDefaultStore = usesDefaultPersistenceStore

        let priorSave = rideDisplayPreferencesSaveTask
        let saveTask = Task { @MainActor [weak self] in
            // Serialize persistence writes so rapid customization taps commit in order without
            // allowing edits on a different vehicle to drop an already-queued save.
            _ = await priorSave?.value
            guard let self, !Task.isCancelled,
                self.rideDisplayPreferencesSaveGenerations[identity] == saveGeneration
            else {
                return
            }
            do {
                let database: RideDatabaseHandle?
                if let overrideDatabase {
                    database = overrideDatabase
                } else if usesDefaultStore {
                    database = try await RustPersistenceStore.open()
                } else {
                    database = nil
                }
                guard let database else {
                    #if os(iOS)
                        watch?.publish(force: true)
                    #endif
                    return
                }
                let saved = try await Task.detached(priority: .userInitiated) {
                    try database.saveRideDisplayPreferences(
                        deviceIdentity: identity,
                        preferences: normalized
                    )
                }.value
                self.committedRideDisplayPreferencesByIdentity[identity] = saved
                guard !Task.isCancelled,
                    self.effectiveRideDisplayDeviceIdentity == identity,
                    self.rideDisplayPreferencesSaveGenerations[identity] == saveGeneration
                else { return }
                self.rideDisplayPreferences = saved
                self.rideDisplayPreferencesError = nil
                #if os(iOS)
                    watch?.publish(force: true)
                #endif
            } catch {
                guard !Task.isCancelled,
                    self.effectiveRideDisplayDeviceIdentity == identity,
                    self.rideDisplayPreferencesSaveGenerations[identity] == saveGeneration
                else { return }
                // Restore the last committed durable value rather than an intermediate optimistic edit.
                self.rideDisplayPreferences =
                    self.committedRideDisplayPreferencesByIdentity[identity]
                    ?? mobileDefaultRideDisplayPreferences(vehicleKind: vehicleKindAtSave)
                self.rideDisplayPreferencesError = error.localizedDescription
                #if os(iOS)
                    watch?.publish(force: true)
                #endif
            }
        }
        rideDisplayPreferencesSaveTask = saveTask
        Task { @MainActor [weak self] in
            await saveTask.value
            if let self, self.rideDisplayPreferencesSaveTask == saveTask {
                self.rideDisplayPreferencesSaveTask = nil
                self.rideDisplayPreferencesSavingIdentity = nil
            }
        }
    }

    func loadRideDisplayPreferencesForSetup() {
        refreshRideDisplayPreferencesForActiveDevice(force: true)
    }

    func waitForRideDisplayPreferences() async {
        await rideDisplayPreferencesSaveTask?.value
        await horizonScenePreferencesSaveTask?.value
        await rideDisplayPreferencesLoadTask?.value
    }

    private func refreshRideDisplayPreferencesForActiveDevice(force: Bool = false) {
        guard !isDemoActive else {
            isRideDisplayPreferencesLoading = false
            return
        }
        let identity = effectiveRideDisplayDeviceIdentity
        let kind = rideDisplayPreferenceLookupVehicleKind
        let presentationKind = currentCockpitVehicleKind
        guard
            force || identity != activeCockpitDeviceIdentity || kind != activeCockpitVehicleKind
                || presentationKind != activeCockpitPresentationVehicleKind
        else { return }

        let previousIdentity = activeCockpitDeviceIdentity
        let previousKind = activeCockpitVehicleKind
        let identityChanged = previousIdentity != identity
        let vehicleChanged = previousKind != kind
        let presentationVehicleChanged = activeCockpitPresentationVehicleKind != presentationKind
        activeCockpitDeviceIdentity = identity
        activeCockpitVehicleKind = kind
        activeCockpitPresentationVehicleKind = presentationKind
        if identityChanged || vehicleChanged || presentationVehicleChanged {
            rideEfficiencyTracker.reset()
            resetHorizonOperatingState()
        }

        if !identityChanged,
            rideDisplayPreferencesSaveTask != nil,
            rideDisplayPreferencesSavingIdentity == identity,
            rideDisplayPreferencesLoadTask == nil
        {
            // Preserve the user's in-flight edit for this same vehicle while kind metadata finishes settling.
            return
        }

        let overrideDatabase = garageDatabaseOverride
        let usesDefaultStore = usesDefaultPersistenceStore
        if identityChanged {
            rideDisplayPreferences =
                committedRideDisplayPreferencesByIdentity[identity]
                ?? mobileDefaultRideDisplayPreferences(vehicleKind: kind)
            horizonScenePreferences =
                pendingHorizonScenes[identity] ?? committedHorizonScenes[identity]
                ?? .init(season: .summer, skyTime: .sunset)
        }
        rideDisplayPreferencesError = nil
        rideDisplayPreferencesLoadError = nil
        rideDisplayPreferencesLoadTask?.cancel()
        rideDisplayPreferencesLoadTask = nil
        rideDisplayPreferencesGeneration &+= 1
        let generation = rideDisplayPreferencesGeneration
        let pendingSave = rideDisplayPreferencesSaveTask
        let pendingSceneSave = horizonScenePreferencesSaveTask
        let sceneGeneration = horizonScenePreferencesSaveGenerations[identity]
        guard overrideDatabase != nil || usesDefaultStore else {
            isRideDisplayPreferencesLoading = false
            return
        }
        isRideDisplayPreferencesLoading = true

        rideDisplayPreferencesLoadTask = Task { @MainActor [weak self] in
            // Commit any queued pre-connection ("default") edit before resolving the active device.
            _ = await pendingSave?.value
            _ = await pendingSceneSave?.value
            guard let self, !Task.isCancelled, self.rideDisplayPreferencesGeneration == generation else {
                return
            }
            defer {
                if self.rideDisplayPreferencesGeneration == generation {
                    self.rideDisplayPreferencesLoadTask = nil
                }
            }
            do {
                let database: RideDatabaseHandle
                if let overrideDatabase {
                    database = overrideDatabase
                } else {
                    database = try await RustPersistenceStore.open()
                }
                let loaded = try await Task.detached(priority: .userInitiated) {
                    try database.rideDisplayPreferences(
                        deviceIdentity: identity,
                        vehicleKind: kind
                    )
                }.value
                let loadedScene = try await Task.detached(priority: .userInitiated) {
                    try database.horizonScenePreferences(deviceIdentity: identity)
                }.value
                guard !Task.isCancelled,
                    self.rideDisplayPreferencesGeneration == generation,
                    self.activeCockpitDeviceIdentity == identity,
                    self.activeCockpitVehicleKind == kind
                else { return }
                self.committedRideDisplayPreferencesByIdentity[identity] = loaded
                self.rideDisplayPreferences = loaded
                if self.horizonScenePreferencesSaveGenerations[identity] == sceneGeneration,
                    self.pendingHorizonScenes[identity] == nil
                {
                    self.committedHorizonScenes[identity] = loadedScene
                    self.horizonScenePreferences = loadedScene
                }
                self.rideDisplayPreferencesError = nil
                self.rideDisplayPreferencesLoadError = nil
                self.isRideDisplayPreferencesLoading = false
            } catch {
                guard !Task.isCancelled, self.rideDisplayPreferencesGeneration == generation else { return }
                self.isRideDisplayPreferencesLoading = false
                self.rideDisplayPreferencesLoadError = error.localizedDescription
            }
        }
    }

    func resetHorizonOperatingState() {
        horizonOperatingTracker.reset()
        lastHorizonOperatingInput = nil
        horizonOperatingProjection = nil
    }

    func resolveHorizonOperatingProjection(
        vehicleKind: MobileVehicleKindDto,
        telemetry: TelemetrySnapshot?,
        batteryPercent: Int?,
        footpad: FootpadTelemetry?,
        isRefloatPackage: Bool,
        isStale: Bool,
        connectionPhase: SessionConnectionPhase,
        isDemoActive: Bool = false,
        freshReadingsAt: MonotonicMilliseconds? = nil
    ) -> MobileHorizonOperatingProjectionDto {
        let connectionState: MobileHorizonConnectionStateDto =
            if isDemoTelemetryLost || isDemoActive {
                .demo(isLost: isDemoTelemetryLost)
            } else {
                switch connectionPhase {
                case .starting, .scanning, .connecting, .discoveringServices, .subscribing:
                    .connecting
                case .bluetoothPermissionDenied, .bluetoothUnavailable, .failed:
                    .disconnected
                case .live:
                    if telemetry?.hasVisibleRideValues == true {
                        .verifiedTelemetry(isStale: isStale)
                    } else {
                        .waitingForData
                    }
                }
            }
        let condition = mobileResolveHorizonConnectionCondition(state: connectionState)
        let resolvedKind = mobileResolveHorizonVehicleKind(
            vehicleKind: vehicleKind,
            isRefloatPackage: isRefloatPackage,
            hasFootpad: footpad != nil
        )
        let isMetricFresh: (MonotonicMilliseconds?) -> Bool = { stamp in
            guard let freshReadingsAt, let fallback = telemetry?.at ?? freshReadingsAt as MonotonicMilliseconds? else {
                return true
            }
            return RideDisplayPolicy.telemetryIsFresh(observedAt: stamp ?? fallback, now: freshReadingsAt)
        }
        let footpadActive =
            telemetry?.footpadContactObservedAt != nil
            && isMetricFresh(telemetry?.footpadContactObservedAt)
            && (footpad?.contactState == .left
                || footpad?.contactState == .right
                || footpad?.contactState == .both)
        let speedMmPerS =
            isMetricFresh(telemetry?.speedObservedAt)
            ? telemetry?.speed.map { RideCockpitTelemetryFormatter.unsignedSpeedMagnitude(from: $0.value) }
            : nil
        let operatingPowerMw = resolvedHorizonOperatingPower(
            telemetry: telemetry,
            now: freshReadingsAt ?? telemetry?.at ?? core.now()
        )
        let input = makeHorizonOperatingInput(
            condition: condition,
            vehicleKind: resolvedKind,
            operatingState: telemetry?.operatingState,
            chargeMode: telemetry?.chargeMode,
            speedMmPerS: speedMmPerS,
            powerMilliwatts: operatingPowerMw,
            batteryPercent: batteryPercent.map { UInt8(clamping: max(0, min(100, $0))) },
            isRefloatPackage: isRefloatPackage,
            footpadActive: footpadActive
        )
        if lastHorizonOperatingInput == input, let cached = horizonOperatingProjection {
            return cached
        }
        let next = horizonOperatingTracker.update(input: input)
        lastHorizonOperatingInput = input
        horizonOperatingProjection = next
        return next
    }

    /// Uses the same freshness, domain and current-sign checks as the Horizon power rail before
    /// allowing signed watts to influence the operating-state subtitle.
    private func resolvedHorizonOperatingPower(
        telemetry: TelemetrySnapshot?,
        now: MonotonicMilliseconds
    ) -> Int64? {
        guard let telemetry else { return nil }
        let projection = mobileProjectHorizonPowerFlow(input: horizonPowerFlowInput(telemetry: telemetry, now: now))
        return switch projection.state {
        case .draw, .coasting, .regen, .charging, .idle, .stoppedZero:
            projection.powerMilliwatts
        case .unknownDirection, .unavailable:
            nil
        }
    }

    private func horizonPowerFlowInput(
        telemetry: TelemetrySnapshot,
        now: MonotonicMilliseconds
    ) -> MobileHorizonPowerFlowInputDto {
        let presentation = telemetry.powerPresentation
        let source: MobileRiderPowerSourceDto?
        switch presentation {
        case .calculatedPackCurrent: source = .calculatedPackCurrent
        case .calculated: source = .calculated
        case .estimated: source = .estimated
        case .reported: source = .reported
        case .unavailable: source = nil
        }
        return MobileHorizonPowerFlowInputDto(
            powerMilliwatts: presentation.power?.value,
            powerSource: source,
            powerDomain: telemetry.powerDomain,
            powerObservedAtMs: telemetry.powerObservedAt?.rawValue,
            reportedPowerFallbackMilliwatts: telemetry.reportedPowerFallback?.value,
            reportedPowerFallbackObservedAtMs: telemetry.reportedPowerFallbackObservedAt?.rawValue,
            batteryCurrent: telemetry.batteryCurrent,
            batteryCurrentObservedAtMs: telemetry.batteryCurrentObservedAt?.rawValue,
            voltageObservedAtMs: telemetry.voltageObservedAt?.rawValue,
            operatingState: telemetry.operatingState,
            speedMmPerS: telemetry.speed.map {
                RideCockpitTelemetryFormatter.unsignedSpeedMagnitude(from: $0.value)
            },
            speedObservedAtMs: telemetry.speedObservedAt?.rawValue,
            nowMs: now.rawValue
        )
    }

    private func observeCockpitTelemetry(from displayState: RideDisplayState) {
        refreshBatterySetupWhenEvidenceChanges(from: displayState)
        if verifiedBatteryEstimatorDeviceIdentity != nil {
            startBatteryEstimatorObservationIfNeeded()
        }
        guard phase == .live, let telemetry = displayState.telemetry, telemetry.hasVisibleRideValues
        else {
            rideEfficiencyTracker.pause()
            return
        }
        let now = demoDriver?.now() ?? core.now()
        let snapshotAt = telemetry.at ?? displayState.lastUpdate ?? now
        let observedAt = snapshotAt.rawValue
        if !activeCore.usesRustSessionCockpitTracking, demoDriver == nil {
            cockpitFallbackTracker().observeValues(
                values: RideCockpitTelemetryFormatter.trackerValues(from: telemetry),
                observedAtMs: observedAt
            )
        }

        let batteryReading = RideCockpitTelemetryFormatter.horizonBatteryReading(
            telemetry: telemetry,
            now: now
        )
        let batteryObservedAt = batteryReading.flatMap { reading in
            reading.isEstimated
                ? telemetry.batteryLevelEstimatedObservedAt
                : telemetry.batteryLevelReportedObservedAt
        }
        let session = device.deviceSessionSnapshot
        _ = rideEfficiencyTracker.observeHorizon(
            input: horizonPowerFlowInput(telemetry: telemetry, now: now),
            scope: MobileRideEfficiencyScopeDto(
                attempt: session?.connection.token,
                vehicleKind: currentCockpitVehicleKind,
                packRevision: batterySetupPackRevision,
                vescApplication: session?.identity?.protocol == .vesc ? session?.identity?.vescApplication : nil
            ),
            chargeMode: telemetry.chargeMode?.mobileValue,
            batteryPercent: batteryReading.map { UInt8(clamping: $0.percent) },
            packCapacityWh: telemetry.packCapacityWh,
            batteryObservedAtMs: batteryObservedAt?.rawValue
        )
        if !isDemoActive { maybePersistGarageSnapshot(from: displayState) }
    }

    private func cockpitFallbackTracker() -> MobileRideCockpitTracker {
        if let fallbackCockpitTracker { return fallbackCockpitTracker }
        let tracker = MobileRideCockpitTracker()
        fallbackCockpitTracker = tracker
        return tracker
    }

    private func resetCockpitTracking() {
        if activeCore.usesRustSessionCockpitTracking {
            activeCore.rideSessionStateHandle.resetDeviceCockpit()
        } else if demoDriver == nil {
            fallbackCockpitTracker?.reset()
        }
    }

    @discardableResult
    func refreshGarageVehicles() -> Task<Void, Never> {
        enqueueGarageOperation { database in
            try database.listGarageVehicles()
        }
    }

    @discardableResult
    func renameGarageVehicle(platformIdentifier: String, nickname: String?) -> Task<Void, Never> {
        let trimmed = nickname?.trimmingCharacters(in: .whitespacesAndNewlines)
        let normalizedNickname = trimmed?.isEmpty == false ? trimmed : nil
        return enqueueGarageOperation { database in
            try database.renameGarageVehicle(
                platformIdentifier: platformIdentifier,
                nickname: normalizedNickname
            )
            return try database.listGarageVehicles()
        }
    }

    @discardableResult
    func removeGarageVehicle(platformIdentifier: String) -> Task<Void, Never> {
        return enqueueGarageOperation { database in
            try database.removeGarageVehicle(platformIdentifier: platformIdentifier)
            return try database.listGarageVehicles()
        }
    }

    private func enqueueGarageOperation(
        _ operation: @escaping @Sendable (RideDatabaseHandle) throws -> [MobileGarageVehicleDto]
    ) -> Task<Void, Never> {
        garageGeneration &+= 1
        let generation = garageGeneration
        let priorTask = garageTask
        let overrideDatabase = garageDatabaseOverride
        let usesDefaultStore = usesDefaultPersistenceStore
        let task = Task { @MainActor [weak self] in
            _ = await priorTask?.value
            guard let self, !Task.isCancelled else { return }
            do {
                let database: RideDatabaseHandle?
                if let overrideDatabase {
                    database = overrideDatabase
                } else if usesDefaultStore {
                    database = try await RustPersistenceStore.open()
                } else {
                    database = nil
                }
                guard let database else { return }
                let updated = try await Task.detached(priority: .userInitiated) {
                    try operation(database)
                }.value
                guard !Task.isCancelled, self.garageGeneration == generation else { return }
                self.garageVehicles = updated
                self.garageError = nil
            } catch {
                guard !Task.isCancelled, self.garageGeneration == generation else { return }
                self.garageError = "Garage snapshot failed: \(error.localizedDescription)"
            }
        }
        garageTask = task
        return task
    }

    private func flushGarageSnapshotOnDisconnect() async {
        guard garageDatabaseOverride != nil || usesDefaultPersistenceStore,
            device.selectedRideIdentifier?.isEmpty == false
        else { return }
        do {
            let database: RideDatabaseHandle?
            if let garageDatabaseOverride {
                database = garageDatabaseOverride
            } else if usesDefaultPersistenceStore {
                database = try await RustPersistenceStore.open()
            } else {
                database = nil
            }
            guard let database else { return }
            let recorder = garageSnapshotRecorder ?? database.garageSnapshotRecorder()
            garageSnapshotRecorder = recorder
            let wallNowMs = UInt64(max(0, Date().timeIntervalSince1970 * 1_000))
            let monotonicNowMs = core.now().rawValue
            let outcome = try await Task.detached(priority: .userInitiated) {
                try recorder.disconnect(wallNowMs: wallNowMs, monotonicNowMs: monotonicNowMs)
            }.value
            guard case .recorded(_) = outcome else { return }
            let updated = try await Task.detached(priority: .userInitiated) {
                try database.listGarageVehicles()
            }.value
            garageVehicles = updated
            garageError = nil
        } catch {
            garageError = "Garage disconnect snapshot failed: \(error.localizedDescription)"
        }
    }

    private func maybePersistGarageSnapshot(from displayState: RideDisplayState) {
        guard !isDemoActive else { return }
        guard garageDatabaseOverride != nil || usesDefaultPersistenceStore else { return }
        guard phase == .live, !isRecordOnlyCapture,
            let platformIdentifier = device.selectedRideIdentifier, !platformIdentifier.isEmpty,
            let telemetry = displayState.telemetry, telemetry.hasVisibleRideValues
        else { return }

        let monotonicNow = core.now().rawValue
        let wallNow = UInt64(max(0, Date().timeIntervalSince1970 * 1_000))
        let snapshotAt = telemetry.at ?? displayState.lastUpdate
        let vehicleKind = currentCockpitVehicleKind
        let candidateName = (device.rideMapVehicleName ?? device.selectedRideTitle ?? platformIdentifier)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let displayName = candidateName.isEmpty ? platformIdentifier : candidateName
        let battery = RideCockpitTelemetryFormatter.horizonBatteryReading(
            telemetry: telemetry,
            now: MonotonicMilliseconds(monotonicNow)
        )
        let voltage = telemetry.voltage.flatMap { $0.value >= 0 ? UInt32($0.value) : nil }
        let observation = MobileGarageSnapshotObservationDto(
            platformIdentifier: platformIdentifier,
            displayName: displayName,
            vehicleKind: vehicleKind,
            connected: true,
            wallNowMs: wallNow,
            monotonicNowMs: monotonicNow,
            batteryPercent: battery.map { UInt8(clamping: $0.percent) },
            voltageMv: voltage,
            odometerMm: telemetry.distance?.value,
            batteryFresh: battery != nil,
            voltageFresh: voltage != nil
                && RideDisplayPolicy.telemetryIsFresh(
                    observedAt: telemetry.voltageObservedAt ?? snapshotAt,
                    now: MonotonicMilliseconds(monotonicNow)),
            telemetryObservedAtMs: snapshotAt?.rawValue,
            voltageObservedAtMs: telemetry.voltageObservedAt?.rawValue
        )
        // The display publisher runs several times a second. Content changes to the fields the
        // garage records are admitted immediately; timestamp-only refreshes wait for the interval.
        let contentChanged =
            observation.batteryPercent != lastGarageObservationBattery
            || observation.voltageMv != lastGarageObservationVoltage
            || observation.platformIdentifier != lastGarageObservationIdentifier
            || observation.connected != lastGarageObservationConnected
        guard contentChanged || monotonicNow &- lastGarageObservationAtMs >= 1_000 else { return }
        lastGarageObservationAtMs = monotonicNow
        lastGarageObservationBattery = observation.batteryPercent
        lastGarageObservationVoltage = observation.voltageMv
        lastGarageObservationIdentifier = observation.platformIdentifier
        lastGarageObservationConnected = observation.connected
        let priorTask = garageTask
        let overrideDatabase = garageDatabaseOverride
        let usesDefaultStore = usesDefaultPersistenceStore
        garageGeneration &+= 1
        let generation = garageGeneration
        let task = Task { @MainActor [weak self] in
            _ = await priorTask?.value
            guard let self, !Task.isCancelled else { return }
            do {
                let database: RideDatabaseHandle?
                if let overrideDatabase {
                    database = overrideDatabase
                } else if usesDefaultStore {
                    database = try await RustPersistenceStore.open()
                } else {
                    database = nil
                }
                guard let database else { return }
                let recorder = self.garageSnapshotRecorder ?? database.garageSnapshotRecorder()
                self.garageSnapshotRecorder = recorder
                let outcome = try await Task.detached(priority: .userInitiated) {
                    try recorder.recordObservation(observation: observation)
                }.value
                let didPersist: Bool
                switch outcome {
                case .recorded(_), .switched(_, _): didPersist = true
                case .unchanged: didPersist = false
                }
                guard didPersist else { return }
                let updated = try await Task.detached(priority: .userInitiated) {
                    try database.listGarageVehicles()
                }.value
                guard !Task.isCancelled, self.garageGeneration == generation else { return }
                self.garageVehicles = updated
                self.garageError = nil
            } catch {
                guard !Task.isCancelled, self.garageGeneration == generation else { return }
                self.garageError = "Garage snapshot failed: \(error.localizedDescription)"
            }
        }
        garageTask = task
    }

    private static func verifiedSessionVehicleKind(
        sessionSnapshot: MobileDeviceSessionSnapshotDto?
    ) -> MobileVehicleKindDto {
        guard let identity = sessionSnapshot?.identity else { return .unknown }
        return mobileResolveHorizonVehicleKind(
            vehicleKind: identity.vehicleKind,
            isRefloatPackage: identity.protocol == .vesc
                && (identity.vescApplication == .refloat || identity.vescApplication == .float),
            hasFootpad: false
        )
    }

    private static func preferenceLookupVehicleKind(
        sessionSnapshot: MobileDeviceSessionSnapshotDto?,
        connectionRoute: DevicePickerConnectionRoute?
    ) -> MobileVehicleKindDto {
        let verified = verifiedSessionVehicleKind(sessionSnapshot: sessionSnapshot)
        if verified != .unknown {
            return verified
        }
        switch connectionRoute {
        case .electricUnicycle?: return .electricUnicycle
        case .onewheel?: return .onewheel
        case .eskate?: return .eskate
        case .scooter?: return .scooter
        case nil: return .unknown
        }
    }

    func makeVescDrivetrainEditor() -> VescDrivetrainEditor? {
        guard let snapshot = device.deviceSessionSnapshot,
            snapshot.identity?.protocol == .vesc,
            snapshot.identity?.vescApplication == .absent,
            let token = snapshot.connection.token
        else { return nil }
        let driver = activeCore
        let editor = VescDrivetrainEditor(
            token: token,
            currentConnectionToken: { [weak self] in self?.device.deviceSessionSnapshot?.connection.token },
            load: { [weak self] token in
                if let saved = try await driver.loadVescDrivetrain(token: token) { return saved }
                guard let self, self.device.deviceSessionSnapshot?.connection.token == token,
                    self.device.deviceSessionSnapshot?.identity?.vescApplication == .absent
                else { return nil }
                return self.device.vescMotorConfiguration?.drivetrainDraft
            },
            save: { token, draft in try await driver.saveVescDrivetrain(draft, token: token) }
        )
        activeVescDrivetrainEditor = editor
        if let configuration = device.vescMotorConfiguration,
            device.deviceSessionSnapshot?.connection.token == token
        {
            editor.applySuggestion(configuration.drivetrainDraft)
        }
        return editor
    }

    @ObservationIgnored private var activeVescDrivetrainEditor: VescDrivetrainEditor?

    private func refreshVescMotorConfiguration(for snapshot: MobileDeviceSessionSnapshotDto) {
        guard snapshot.identity?.protocol == .vesc, let token = snapshot.connection.token else {
            device.clearVescMotorConfiguration()
            activeVescDrivetrainEditor = nil
            return
        }
        let revision = snapshot.vescMotorConfigurationRevision
        guard snapshot.identity?.vescApplication == .absent else {
            activeVescDrivetrainEditor = nil
            if device.needsVescMotorConfiguration(token: token, revision: revision) {
                let configuration = activeCore.rideSessionStateHandle.connectionVescMotorConfiguration(token: token)
                device.applyVescMotorConfiguration(configuration, token: token, revision: revision)
            }
            return
        }
        guard device.needsVescMotorConfiguration(token: token, revision: revision) else { return }
        let configuration = activeCore.rideSessionStateHandle.connectionVescMotorConfiguration(token: token)
        device.applyVescMotorConfiguration(configuration, token: token, revision: revision)
        if activeVescDrivetrainEditor?.token == token {
            activeVescDrivetrainEditor?.applySuggestion(configuration?.drivetrainDraft)
        } else {
            activeVescDrivetrainEditor = nil
        }
        if snapshot.connection.readiness == .verified,
            batterySetupRestoreTask == nil,
            batterySetupRestoreToken == token
        {
            syncBatteryEstimatorIfNeeded(for: token, snapshot: snapshot)
        }
    }

    func annotateCapture(key: String, value: String) {
        _ = core.annotateCapture(key: key, value: value)
    }

    /// Records a completed camera download against the capture identity that
    /// was captured when the operation started.
    func recordCameraMediaReference(
        captureFileName: String,
        captureGeneration: CaptureGeneration,
        provenance: MobileCameraMediaProvenanceDto,
        localURL: URL
    ) {
        guard !captureFileName.isEmpty else { return }
        guard capture.activeGeneration == captureGeneration else { return }
        guard captureFileName == capture.fileName else { return }
        guard provenance.rideCaptureFileName == captureFileName else { return }
        let sessionState = core.rideSessionStateHandle
        let provenanceRecords = sessionState.cameraMediaProvenance()
        guard
            let retainedProvenance = provenanceRecords.first(where: {
                $0 == provenance
                    && $0.source == .novatekR3Pro
                    && $0.rideCaptureFileName == captureFileName
            })
        else {
            return
        }

        let reference = CameraMediaReference(provenance: retainedProvenance, localURL: localURL)
        guard capture.activeGeneration == captureGeneration,
            captureFileName == capture.fileName
        else { return }
        if let existingIndex = cameraMediaReferences.firstIndex(where: {
            $0.source.mobileDto == retainedProvenance.source
                && $0.rideCaptureFileName == retainedProvenance.rideCaptureFileName
                && $0.cameraPath == retainedProvenance.cameraPath
        }) {
            cameraMediaReferences[existingIndex] = reference
        } else {
            cameraMediaReferences.append(reference)
        }
        cameraMediaReferences.removeAll { reference in
            !provenanceRecords.contains { retained in
                reference.source.mobileDto == retained.source
                    && reference.rideCaptureFileName == retained.rideCaptureFileName
                    && reference.cameraPath == retained.cameraPath
            }
        }
    }

    private let core: any CutoutSessionDriving
    private let sessionProxy: SessionDriverProxy
    private var activeCore: any CutoutSessionDriving { demoDriver ?? core }
    let rideHistory: RideHistoryModel
    private let liveActivityCoordinator: LiveActivityRideLifecycleCoordinator
    private let rideSessionMarkerStore: RideSessionMarkerStore
    private let phoneAlarmDelivery: any PhoneRideAlarmDelivering
    private var liveActivityIdentity: LiveActivityRideIdentity?
    private var liveActivityGlyph = LiveActivityRideGlyph.electricUnicycle
    @ObservationIgnored private var latestPlatformDisplayState: RideDisplayState?
    private var lastLiveActivitySnapshot: LiveActivityRideSnapshot?
    private var lastLiveActivityUpdate: MonotonicMilliseconds?
    private var liveActivityRequestID: UInt64 = 0
    private var hasStarted = false
    private let selectedDeviceStore: DevicePickerSelectionStore
    private var permitsStoredDeviceAutoPairing = true
    private var rideSessionRestorationState = RideSessionRestorationState.complete
    private var restorationMarkerAtLaunch: Data?
    @ObservationIgnored private var restorationMarkerLoadTask: Task<Void, Never>?
    @ObservationIgnored private var pendingBluetoothRestoration: PendingBluetoothRestoration?
    private var rideMapRestoreTask: Task<Void, Never>?
    private var musicHistoryRestoreTask: Task<Void, Never>?
    private var musicHistoryRestoreGeneration: UInt64 = 0
    private var phoneAlarmAuthorizationTask: Task<Void, Never>?
    private var phoneAlarmAuthorizationGeneration: UInt64 = 0
    @ObservationIgnored private var websiteScreenshotRideFeed: Task<Void, Never>?

    isolated deinit {
        demoDriver?.stop()
        batteryEstimatorObserver?.cancel()
        batteryEstimatorObservationTask?.cancel()
        batteryEstimatorSyncTask?.cancel()
        batteryEstimatorPeriodicSaveTask?.cancel()
        rideMapRestoreTask?.cancel()
        musicHistoryRestoreTask?.cancel()
        restorationMarkerLoadTask?.cancel()
        rideDisplayPreferencesLoadTask?.cancel()
        rideDisplayPreferencesSaveTask?.cancel()
        garageTask?.cancel()
        websiteScreenshotRideFeed?.cancel()
        stopMusicMonitoring()
    }

    /// Opens and restores durable state before constructing the main-actor presentation model.
    ///
    /// Database creation, migration, and ride recovery happen inside Rust and are deliberately
    /// kept off the main actor. The synchronous convenience initializer remains for deterministic
    /// tests and injected drivers; the application uses this path.
    static func open() async throws -> CutoutAppModel {
        let database = try await RustPersistenceStore.open()
        try Task.checkCancellation()
        #if DEBUG
            try await RideCaptureRecovery.runIfRequested(database: database)
            try await CutoutUITestSavedRideFixture.runIfRequested(database: database)
            try await CutoutUITestChargingFixture.runIfRequested(database: database)
            try await CutoutUITestLiveRouteFixture.runIfRequested(database: database)
            #if os(iOS) && targetEnvironment(simulator)
                try await CutoutWebsiteScreenshotFixture.runIfRequested(database: database)
            #endif
        #endif
        #if DEBUG
            let state: MobileRideMapState
            if uiTestFixture == .rideMapStorageUnavailable {
                state = MobileRideMapState.uiTestStorageUnavailable(
                    message: "UI test forced ride-map storage failure"
                )
            } else {
                state = MobileRideMapState(database: database)
            }
        #else
            let state = MobileRideMapState(database: database)
        #endif
        let now = UInt64(ProcessInfo.processInfo.systemUptime * 1_000)
        if state.initializationError == nil {
            _ = try await state.restoreCommand(atMs: now)
        }
        let selectedDeviceStore = DevicePickerSelectionStore()
        let restoredDeviceSelection = await selectedDeviceStore.load()
        let initialGarageVehicles: [MobileGarageVehicleDto]
        let initialGarageError: String?
        do {
            initialGarageVehicles = try await Task.detached(priority: .userInitiated) {
                try database.listGarageVehicles()
            }.value
            initialGarageError = nil
        } catch {
            initialGarageVehicles = []
            initialGarageError = "Garage snapshot failed: \(error.localizedDescription)"
        }
        try Task.checkCancellation()
        #if DEBUG && os(iOS) && targetEnvironment(simulator)
            let websiteScreenshotRideFeed = try await CutoutWebsiteScreenshotFixture.prepareRideTrackingIfRequested(
                state: state
            )
        #else
            let websiteScreenshotRideFeed: Task<Void, Never>? = nil
        #endif
        let historyQueryProvider: RideHistoryQueryProvider?
        #if DEBUG && os(iOS) && targetEnvironment(simulator)
            historyQueryProvider = CutoutUITestHistoryQueryFixture.provider(
                base: state
            )
        #else
            historyQueryProvider = nil
        #endif
        #if DEBUG
            let permitsStoredDeviceAutoPairing = uiTestFixture == nil
        #else
            let permitsStoredDeviceAutoPairing = true
        #endif
        return CutoutAppModel(
            core: makeSessionDriver(rideMapState: state, database: database),
            permitsStoredDeviceAutoPairing: permitsStoredDeviceAutoPairing,
            selectedDeviceStore: selectedDeviceStore,
            restoredDeviceSelection: restoredDeviceSelection,
            rideSessionMarkerStore: RideSessionMarkerStore(),
            liveActivityManager: makeLiveActivityManager(),
            musicHistoryPolicyStore: MusicHistoryPolicyStore(),
            musicProviderSelectionStore: MusicProviderSelectionStore(),
            musicMonitoringPreferenceStore: MusicMonitoringPreferenceStore(),
            phoneAlarmDelivery: makePhoneRideAlarmDelivery(),
            rideHistoryQueryProvider: historyQueryProvider,
            websiteScreenshotRideFeed: websiteScreenshotRideFeed,
            garageDatabase: database,
            usesDefaultPersistenceStore: true,
            initialGarageVehicles: initialGarageVehicles,
            initialGarageError: initialGarageError
        )
    }

    convenience init() {
        #if DEBUG
            let permitsStoredDeviceAutoPairing = Self.uiTestFixture == nil
        #else
            let permitsStoredDeviceAutoPairing = true
        #endif
        self.init(
            core: Self.makeSessionDriver(),
            permitsStoredDeviceAutoPairing: permitsStoredDeviceAutoPairing,
            selectedDeviceStore: DevicePickerSelectionStore(),
            rideSessionMarkerStore: RideSessionMarkerStore(),
            liveActivityManager: Self.makeLiveActivityManager(),
            musicHistoryPolicyStore: MusicHistoryPolicyStore(),
            musicProviderSelectionStore: MusicProviderSelectionStore(),
            musicMonitoringPreferenceStore: MusicMonitoringPreferenceStore(),
            phoneAlarmDelivery: makePhoneRideAlarmDelivery(),
            rideHistoryQueryProvider: nil,
            usesDefaultPersistenceStore: true
        )
    }

    convenience init(
        core: any CutoutSessionDriving,
        selectedDeviceStore: DevicePickerSelectionStore = DevicePickerSelectionStore(),
        rideSessionMarkerStore: RideSessionMarkerStore = RideSessionMarkerStore(),
        liveActivityManager: any LiveActivityRideLifecycleManaging = LiveActivityRideActivityKitManager(),
        musicHistoryPolicyStore: MusicHistoryPolicyStore = MusicHistoryPolicyStore(),
        musicProviderSelectionStore: MusicProviderSelectionStore = MusicProviderSelectionStore(),
        musicMonitoringPreferenceStore: MusicMonitoringPreferenceStore = MusicMonitoringPreferenceStore(),
        appleMusicMonitor: (any AppleMusicMonitorDriving)? = nil,
        phoneAlarmDelivery: any PhoneRideAlarmDelivering = makePhoneRideAlarmDelivery(),
        rideHistoryQueryProvider: RideHistoryQueryProvider? = nil,
        rideHistoryDateProvider: @escaping RideHistoryDateProvider = { Date() },
        garageDatabase: RideDatabaseHandle? = nil
    ) {
        self.init(
            core: core,
            permitsStoredDeviceAutoPairing: true,
            selectedDeviceStore: selectedDeviceStore,
            rideSessionMarkerStore: rideSessionMarkerStore,
            liveActivityManager: liveActivityManager,
            musicHistoryPolicyStore: musicHistoryPolicyStore,
            musicProviderSelectionStore: musicProviderSelectionStore,
            musicMonitoringPreferenceStore: musicMonitoringPreferenceStore,
            appleMusicMonitor: appleMusicMonitor,
            phoneAlarmDelivery: phoneAlarmDelivery,
            rideHistoryQueryProvider: rideHistoryQueryProvider,
            rideHistoryDateProvider: rideHistoryDateProvider,
            garageDatabase: garageDatabase,
            usesDefaultPersistenceStore: false
        )
    }

    private init(
        core: any CutoutSessionDriving,
        permitsStoredDeviceAutoPairing: Bool,
        selectedDeviceStore: DevicePickerSelectionStore,
        restoredDeviceSelection: DevicePickerSelectionSnapshot? = nil,
        rideSessionMarkerStore: RideSessionMarkerStore,
        liveActivityManager: any LiveActivityRideLifecycleManaging,
        musicHistoryPolicyStore: MusicHistoryPolicyStore,
        musicProviderSelectionStore: MusicProviderSelectionStore,
        musicMonitoringPreferenceStore: MusicMonitoringPreferenceStore,
        appleMusicMonitor: (any AppleMusicMonitorDriving)? = nil,
        phoneAlarmDelivery: any PhoneRideAlarmDelivering,
        rideHistoryQueryProvider: RideHistoryQueryProvider?,
        rideHistoryDateProvider: @escaping RideHistoryDateProvider = { Date() },
        websiteScreenshotRideFeed: Task<Void, Never>? = nil,
        garageDatabase: RideDatabaseHandle? = nil,
        usesDefaultPersistenceStore: Bool = false,
        initialGarageVehicles: [MobileGarageVehicleDto] = [],
        initialGarageError: String? = nil
    ) {
        let rideHistory = RideHistoryModel(
            stateProvider: rideHistoryQueryProvider ?? { core.rideMapStateHandle },
            dateProvider: rideHistoryDateProvider,
            storageErrorProvider: { core.rideMapStorageError }
        )
        let proxy = SessionDriverProxy(current: core)
        self.sessionProxy = proxy
        device = DevicePresentationModel(
            selectedDeviceStore: selectedDeviceStore, restoredSelection: restoredDeviceSelection)
        phoneDrive = PhoneDriveModel(core: proxy)
        device.protocolIdentityCandidate = core.protocolIdentityCandidate
        let initialSessionSnapshot = core.rideSessionStateHandle.deviceSessionSnapshot()
        device.deviceSessionSnapshot = initialSessionSnapshot
        let initialVehicleKind = Self.preferenceLookupVehicleKind(
            sessionSnapshot: initialSessionSnapshot,
            connectionRoute: device.selectedConnectionRoute
        )
        activeCockpitDeviceIdentity =
            (device.rideMapVehicleIdentity ?? device.selectedRideIdentifier)
            .flatMap { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : $0 }
            ?? Self.defaultRideDisplayDeviceIdentity
        activeCockpitVehicleKind = initialVehicleKind
        rideDisplayPreferences = mobileDefaultRideDisplayPreferences(vehicleKind: initialVehicleKind)
        self.rideHistory = rideHistory
        self.selectedDeviceStore = selectedDeviceStore
        self.autoConnectEnabled = selectedDeviceStore.autoConnectEnabled
        self.permitsStoredDeviceAutoPairing = permitsStoredDeviceAutoPairing
        self.core = core
        self.websiteScreenshotRideFeed = websiteScreenshotRideFeed
        self.garageDatabaseOverride = garageDatabase
        self.usesDefaultPersistenceStore = usesDefaultPersistenceStore
        self.garageVehicles = initialGarageVehicles
        self.garageError = initialGarageError
        chargingStops = ChargingStopPromptModel(
            state: core.rideMapStateHandle, session: core.rideSessionStateHandle,
            now: { core.now().rawValue }
        )
        liveRide = LiveRideModel(
            state: core.rideMapStateHandle,
            storageError: core.rideMapStorageError,
            availability: core.rideMapAvailability,
            now: { core.now().rawValue },
            executeCommand: { command in
                switch command {
                case .startGpsOnly(let atMs, let musicHistoryPolicy):
                    try await core.startRideMapGpsOnly(atMs: atMs, musicHistoryPolicy: musicHistoryPolicy)
                case .pause(let expected, let atMs):
                    try await core.pauseRideMap(expected: expected, atMs: atMs)
                case .resume(let expected, let atMs):
                    try await core.resumeRideMap(expected: expected, atMs: atMs)
                case .stop(let expected, let atMs):
                    try await core.stopRideMap(expected: expected, atMs: atMs)
                case .save(let expected):
                    try await core.saveRideMap(expected: expected)
                case .discard(let expected):
                    try await core.discardRideMap(expected: expected)
                }
            }
        )
        capture = CaptureFeatureModel(
            sessionState: core.rideSessionStateHandle,
            flush: { await core.flushCapture() },
            finish: { await core.finishCapture() },
            changeCaptureLabel: { try core.changeCaptureLabel(generation: $0, action: $1) },
            saveSettingsObservation: { try await core.recordCaptureSettingsObservation(generation: $0, draft: $1) },
            readSettingsObservations: { try core.captureSettingsObservations(generation: $0) },
            readSettingsReadback: {
                try await core.captureSettingsReadbackBatch(generation: $0, requests: $1)
            }
        )
        liveActivityCoordinator = LiveActivityRideLifecycleCoordinator(
            manager: liveActivityManager,
            sessionState: core.rideSessionStateHandle,
            markerStore: rideSessionMarkerStore
        )
        self.rideSessionMarkerStore = rideSessionMarkerStore
        self.phoneAlarmDelivery = phoneAlarmDelivery
        var musicMonitor = appleMusicMonitor
        var musicCommandHandler: MusicProviderCommandHandler?
        #if DEBUG
            if Self.uiTestFixture != nil, let fixture = CutoutUITestMusicMonitor.resolve() {
                musicMonitor = fixture
                musicCommandHandler = { _, command in fixture.perform(command) }
            }
        #endif
        self.music = MusicFeatureModel(
            providerSelectionStore: musicProviderSelectionStore,
            historyPolicyStore: musicHistoryPolicyStore,
            monitoringPreferenceStore: musicMonitoringPreferenceStore,
            rideMapState: core.rideMapStateHandle,
            monotonicNow: { core.now().rawValue },
            invalidateHistoryForDeletion: { rideHistory.invalidateForMusicDeletion() },
            selectedHistoryRideID: { rideHistory.selectedRideID },
            clearSelectedHistoryMusic: { rideHistory.clearMusicMetadata() },
            removeSelectedSpotifyHistory: { rideHistory.removeSpotifyMusicMetadata() },
            setRideHistoryError: { rideHistory.setError($0) },
            appleMonitor: musicMonitor,
            providerCommandHandler: musicCommandHandler
        )
        restoreRideMapState()
        CutoutSessionCallbackRegistrar(core: core).install(
            .init(
                displayState: { [weak self] displayState in
                    guard let self, !self.isDemoActive else { return }
                    self.latestPlatformDisplayState = displayState
                    if self.liveRide.isSceneActive { self.device.displayState = displayState }
                    self.observeCockpitTelemetry(from: displayState)
                    #if os(iOS)
                        self.watch?.publish()
                    #endif
                    self.syncLiveActivity()
                },
                phase: { [weak self] phase in
                    guard let self else { return }
                    self.lastLivePhase = phase.phase
                    if self.isDemoActive {
                        guard phase.phase.preemptsDemoSession else { return }
                        self.exitDemoSession(restorePickerState: false)
                    }
                    self.handlePhaseChange(phase)
                    #if os(iOS)
                        self.watch?.publish(force: true)
                    #endif
                    self.syncLiveActivity()
                },
                reconnectScheduled: { [weak self] retry in
                    guard let self, !self.isDemoActive else { return }
                    self.handleReconnectScheduled(retry)
                },
                captureEvent: { [weak self] event in
                    self?.applyCaptureEvent(event)
                },
                scanState: { [weak self] scanState in
                    self?.handleScanStateChange(scanState)
                },
                settings: { [weak self] snapshot in
                    guard let self, !self.isDemoActive, self.phase == .live,
                        self.core.rideSessionStateHandle.connectionAttemptSnapshot().revision
                            == snapshot.connection.revision
                    else { return }
                    self.device.settings = snapshot
                },
                faultHistory: { [weak self] faultHistoryReadback in
                    guard let self, !self.isDemoActive else { return }
                    self.device.faultHistoryReadback = faultHistoryReadback
                },
                bmsSnapshot: { [weak self] bmsSnapshot in
                    guard let self, !self.isDemoActive else { return }
                    self.device.bmsSnapshot = bmsSnapshot
                    if let displayState = self.latestPlatformDisplayState {
                        self.refreshBatterySetupWhenEvidenceChanges(from: displayState)
                    }
                },
                phoneLocation: { [weak self] snapshot, receivedAt in
                    self?.mapLocationSample = snapshot.latestSample
                    self?.device.phoneLocationReadback = PhoneLocationReadback(
                        snapshot: snapshot, receivedAt: receivedAt)
                },
                rideMapDecision: { [weak self] snapshot, decision in
                    self?.liveRide.applyDecision(snapshot: snapshot, decision: decision)
                },
                rideMapSnapshot: { [weak self] snapshot in
                    guard let self else { return }
                    let previousRideID = self.liveRide.snapshot?.rideID
                    self.liveRide.applySnapshot(snapshot)
                    if self.liveRide.snapshot?.rideID == snapshot.rideID, previousRideID != snapshot.rideID {
                        self.restoreMusicHistory(for: snapshot.rideID)
                    }
                },
                rideMapError: { [weak self] event in
                    self?.liveRide.applyError(event)
                },
                rideMapAvailability: { [weak self] availability in
                    self?.liveRide.setAvailability(availability)
                },
                deviceSession: { [weak self] snapshot in
                    guard let self, !self.isDemoActive else { return }
                    self.device.deviceSessionSnapshot = snapshot
                    self.refreshVescMotorConfiguration(for: snapshot)
                    self.restoreBatterySetupIfNeeded(snapshot)
                    if self.batterySetupRestoreTask == nil,
                        let token = snapshot.connection.token,
                        self.batterySetupRestoreToken == token
                    {
                        _ = self.loadBatterySetup(token: token)
                    }
                    self.refreshRideDisplayPreferencesForActiveDevice()
                    self.phoneDrive.refresh()
                    self.syncLiveActivity()
                },
                phoneDrive: { [weak self] _ in
                    guard let self, !self.isDemoActive else { return }
                    self.phoneDrive.refresh()
                },
                protocolIdentity: { [weak self] candidate in
                    guard let self, !self.isDemoActive else { return }
                    self.applyProtocolIdentityCandidate(candidate)
                },
                bluetoothRestoration: { [weak self] platformIdentifier in
                    guard let self, !self.isDemoActive else { return }
                    self.handleBluetoothRestorationResolved(platformIdentifier)
                },
                phoneAlarmActions: { [weak self] actions in
                    self?.applyPhoneAlarmActions(actions)
                }
            )
        )
        if let snapshot = device.deviceSessionSnapshot {
            refreshVescMotorConfiguration(for: snapshot)
            restoreBatterySetupIfNeeded(snapshot)
        }
        syncPhoneAlarmPreferences()
        drainPhoneAlarmActions()
        refreshPhoneAlarmAuthorization()
        device.restoreSavedSelection { [weak self] in
            guard let self else { return }
            self.refreshRideDisplayPreferencesForActiveDevice()
            if let scanState = device.scanState {
                handleScanStateChange(scanState)
            }
        }
        if garageDatabaseOverride != nil || usesDefaultPersistenceStore {
            refreshRideDisplayPreferencesForActiveDevice(force: true)
        }
    }

    private func stopMusicMonitoring() {
        music.stopMonitoring()
    }

    private func beginMusicMonitoring() {
        music.beginMonitoring()
    }

    private func restoreRideMapState() {
        guard rideMapRestoreTask == nil else { return }
        let restoration = liveRide.restore()
        rideMapRestoreTask = Task { [weak self] in
            await restoration?.value
            guard !Task.isCancelled, let self else { return }
            self.rideMapRestoreTask = nil
            self.restoreMusicHistory(for: self.liveRide.snapshot?.rideID)
        }
    }

    private func restoreMusicHistory(for restoredRideID: String?) {
        guard let state = core.rideMapStateHandle else { return }
        musicHistoryRestoreTask?.cancel()
        musicHistoryRestoreGeneration &+= 1
        let historyGeneration = musicHistoryRestoreGeneration
        let historyRevision = music.historyReadbackRevision
        guard let restoredRideID, !restoredRideID.isEmpty else {
            music.rideMapClosed()
            return
        }
        musicHistoryRestoreTask = Task { @MainActor [weak self] in
            do {
                let history = try await state.currentMusicHistoryAsync()
                guard
                    !Task.isCancelled,
                    let self,
                    self.musicHistoryRestoreGeneration == historyGeneration,
                    self.liveRide.snapshot?.rideID == restoredRideID
                else { return }
                self.music.synchronizeHistory(history, ifCurrentRevision: historyRevision)
            } catch {
                guard
                    !Task.isCancelled,
                    let self,
                    self.musicHistoryRestoreGeneration == historyGeneration,
                    self.music.historyReadbackRevision == historyRevision,
                    self.liveRide.snapshot?.rideID == restoredRideID
                else { return }
                self.music.setHistoryPersistenceError(appRideMapError(error))
            }
        }
    }

    func start(sceneIsActive: Bool = true) {
        guard hasStarted == false else { return }
        hasStarted = true
        liveRide.setSceneActive(sceneIsActive)
        core.setPresentationActive(sceneIsActive)
        permitsStoredDeviceAutoPairing = false
        rideSessionRestorationState = .awaitingBluetooth
        if rideSessionMarkerStore.requiresDatabaseLoad {
            beginStartupMarkerLoad()
        } else {
            restorationMarkerAtLaunch = rideSessionMarkerStore.marker
        }
        core.start()
        music.start(sceneIsActive: sceneIsActive)
        if garageDatabaseOverride != nil || usesDefaultPersistenceStore {
            _ = refreshGarageVehicles()
        }
    }

    private func beginStartupMarkerLoad() {
        guard restorationMarkerLoadTask == nil else { return }
        let store = rideSessionMarkerStore
        restorationMarkerLoadTask = Task { [weak self, store] in
            do {
                let marker = try await store.load()
                guard let self, !Task.isCancelled else { return }
                restorationMarkerLoadTask = nil
                guard case .awaitingBluetooth = rideSessionRestorationState else { return }
                restorationMarkerAtLaunch = marker
                if let pending = pendingBluetoothRestoration {
                    pendingBluetoothRestoration = nil
                    handleBluetoothRestorationResolved(pending.platformIdentifier)
                }
            } catch {
                guard let self, !Task.isCancelled else { return }
                restorationMarkerLoadTask = nil
                guard case .awaitingBluetooth = rideSessionRestorationState else { return }
                rideSessionRestorationState = .markerReadFailed
                liveActivityError = .requestFailed
            }
        }
    }

    /// Accepted native user actions retire callbacks belonging to the startup restoration.
    private func retireStartupRestoration() {
        restorationMarkerLoadTask?.cancel()
        restorationMarkerLoadTask = nil
        pendingBluetoothRestoration = nil
        restorationMarkerAtLaunch = nil
        rideSessionRestorationState = .complete
    }

    func loadRideAutostartSetting() async {
        guard !rideAutostartSettingsBusy else { return }
        guard let state = core.rideMapStateHandle else {
            rideAutostartSettingsError = true
            return
        }
        rideAutostartSettingsBusy = true
        defer { rideAutostartSettingsBusy = false }
        do {
            rideAutostartEnabled = try await Task.detached(priority: .userInitiated) {
                try state.rideAutostartEnabled()
            }.value
            rideAutostartSettingsError = false
        } catch {
            rideAutostartSettingsError = true
        }
    }

    func loadDiagnosticRecordingSetting() async {
        guard !diagnosticSettingsBusy else { return }
        diagnosticSettingsBusy = true
        defer { diagnosticSettingsBusy = false }
        let state = core.rideSessionStateHandle
        do {
            automaticDiagnosticRecordingEnabled = try await Task.detached(priority: .userInitiated) {
                try state.automaticDiagnosticRecordingEnabled()
            }.value
            diagnosticSettingsError = false
        } catch {
            diagnosticSettingsError = true
        }
    }

    @discardableResult
    func setAutomaticDiagnosticRecordingEnabled(_ enabled: Bool) async -> Bool {
        guard !diagnosticSettingsBusy, automaticDiagnosticRecordingEnabled != nil else { return false }
        diagnosticSettingsBusy = true
        defer { diagnosticSettingsBusy = false }
        do {
            try await core.setAutomaticDiagnosticRecordingEnabled(enabled)
            automaticDiagnosticRecordingEnabled = enabled
            diagnosticSettingsError = false
            return true
        } catch {
            diagnosticSettingsError = true
            return false
        }
    }

    @discardableResult
    func setRideAutostartEnabled(_ enabled: Bool) async -> Bool {
        guard !rideAutostartSettingsBusy else { return false }
        guard rideAutostartEnabled != nil, let state = core.rideMapStateHandle else {
            rideAutostartSettingsError = true
            return false
        }
        rideAutostartSettingsBusy = true
        defer { rideAutostartSettingsBusy = false }
        do {
            // Await the durable result even if Setup closes while SQLite commits.
            try await Task.detached(priority: .userInitiated) {
                try state.setRideAutostartEnabled(enabled)
            }.value
            rideAutostartEnabled = enabled
            rideAutostartSettingsError = false
            return true
        } catch {
            rideAutostartSettingsError = true
            return false
        }
    }

    @discardableResult
    func startGpsOnlyRide() async -> Bool {
        let connectionToken = core.connectionSnapshot.token
        let started = await applyRideMapCommand(
            .startGpsOnly(
                atMs: currentMonotonicTime.rawValue,
                musicHistoryPolicy: music.historyPolicyStore.policy
            ))
        guard started else { return false }
        if let connectionToken {
            _ = core.resetTripMeterForNewRide(token: connectionToken)
        }
        core.resetRideMapLocationAdmission()
        if let error = await music.adoptHistoryForNewRideAsync() {
            liveRide.setError(error)
            guard await core.rideMapStateHandle?.currentSnapshotAsync() != nil else {
                return false
            }
        }
        return true
    }

    @discardableResult
    func pauseRideMap() async -> Bool {
        guard let expected = rideMapCommandToken() else { return false }
        return await applyRideMapCommand(.pause(expected: expected, atMs: currentMonotonicTime.rawValue))
    }

    @discardableResult
    func resumeRideMap() async -> Bool {
        guard let expected = rideMapCommandToken() else { return false }
        return await applyRideMapCommand(.resume(expected: expected, atMs: currentMonotonicTime.rawValue))
    }

    @discardableResult
    func stopRideMap() async -> Bool {
        guard let expected = rideMapCommandToken() else { return false }
        let stopped = await applyRideMapCommand(.stop(expected: expected, atMs: currentMonotonicTime.rawValue))
        if stopped {
            liveRide.invalidateProjection(clearPoints: false)
        }
        return stopped
    }

    func refreshRideMapDuration() {
        liveRide.refreshDuration()
    }

    @discardableResult
    func saveRideMap() async -> Bool {
        guard let expected = rideMapCommandToken() else { return false }
        #if os(iOS)
            let finished = liveRide.snapshot
        #endif
        guard await applyRideMapCommand(.save(expected: expected)) else {
            return false
        }
        #if os(iOS)
            if let finished {
                let now = Date()
                var result = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
                result.setRide(finished, useMetricUnits: rideDisplayPreferences.useMetricUnits)
                let body = [result.distance, result.duration, result.average].compactMap { $0 }.joined(separator: " · ")
                watch?.publish(
                    notice: .init(
                        title: "Ride saved",
                        body: body,
                        critical: false,
                        saved: true,
                        distance: result.distance,
                        duration: result.duration,
                        average: result.average
                    )
                )
            }
        #endif
        liveRide.invalidateProjection(clearPoints: false)
        music.rideMapClosed()
        reloadRideHistory()
        return true
    }

    @discardableResult
    func discardRideMap() async -> Bool {
        guard let expected = rideMapCommandToken() else { return false }
        guard await applyRideMapCommand(.discard(expected: expected)) else {
            return false
        }
        liveRide.invalidateProjection(clearPoints: true)
        music.rideMapClosed()
        rideHistory.clearRouteProjection()
        reloadRideHistory()
        return true
    }

    private func reloadRideHistory() {
        rideHistory.reload()
    }

    private func applyRideMapCommand(_ command: LiveRideCommand) async -> Bool {
        guard await liveRide.perform(command) != nil else { return false }
        lastLiveActivityUpdate = nil
        syncLiveActivity()
        return true
    }

    private func rideMapCommandToken() -> MobileRideMapCommandTokenDto? {
        guard let token = liveRide.snapshot?.commandToken else {
            liveRide.setError(.noActiveRide)
            return nil
        }
        return token
    }

    func submitDeviceSetting(token: ConnectionAttemptToken, id: DeviceSettingID, value: DeviceSettingValue) throws {
        try activeCore.submitDeviceSetting(token: token, id: id, value: value)
    }

    func submitDeviceAction(token: ConnectionAttemptToken, id: DeviceActionID) throws {
        try activeCore.submitDeviceAction(token: token, id: id)
    }

    func pair(platformIdentifier: String, isAutomatic: Bool = false) -> Bool {
        guard core.rideSessionStateHandle.captureLifecycleSnapshot().canPair else { return false }
        let outcome = device.pair(
            platformIdentifier: platformIdentifier,
            mayRetryCurrentSelection: liveActivityError != nil,
            persistAcceptedSelection: !isAutomatic
        ) { selectedRow in
            liveActivityError = nil
            permitsStoredDeviceAutoPairing = true
            return capture.requestStart(device: CaptureDeviceIdentity(row: selectedRow), description: nil) {
                core.pair(platformIdentifier: platformIdentifier)
            }
        }
        switch outcome {
        case .ignored, .unavailable:
            return false
        case .refused:
            permitsStoredDeviceAutoPairing = false
            return false
        case .accepted(let selectedRow):
            exitDemoSession(restorePickerState: false)
            resetCockpitTracking()
            refreshRideDisplayPreferencesForActiveDevice()
            retireStartupRestoration()
            syncPhoneAlarmPreferences()
            drainPhoneAlarmActions()
            liveActivityIdentity = liveActivityIdentity(for: selectedRow)
            liveActivityGlyph = liveActivityGlyph(for: selectedRow)
            syncLiveActivity()
            return true
        }
    }

    @discardableResult
    func connectGarageVehicle(_ vehicle: MobileGarageVehicleDto) -> Bool {
        if let row = devicePickerScanState?.rows.first(where: {
            $0.id.caseInsensitiveCompare(vehicle.platformIdentifier) == .orderedSame
        }),
            row.canConnect
        {
            return pair(platformIdentifier: row.id)
        }
        guard core.rideSessionStateHandle.captureLifecycleSnapshot().canPair else { return false }
        let trimmedName = vehicle.displayName.trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedTitle = trimmedName.isEmpty ? vehicle.platformIdentifier : trimmedName
        let vehicleKind = Self.vehicleKind(for: vehicle.vehicleKind)
        let route =
            DevicePickerConnectionRoute(vehicleKind: vehicleKind)
            ?? (vehicleKind == .unknown ? .electricUnicycle : nil)
        let selection = ConnectionSelection(
            platformIdentifier: vehicle.platformIdentifier,
            title: resolvedTitle,
            route: route,
            protocolFamily: nil
        )
        let captureIdentity = CaptureDeviceIdentity(
            platformIdentifier: vehicle.platformIdentifier,
            title: resolvedTitle
        )
        let accepted = device.beginSavedVehicleConnection(
            selection: selection,
            mayRetryCurrentSelection: liveActivityError != nil
        ) {
            liveActivityError = nil
            permitsStoredDeviceAutoPairing = true
            return capture.requestStart(device: captureIdentity, description: nil) {
                core.connectSavedVehicle(
                    platformIdentifier: vehicle.platformIdentifier,
                    displayName: resolvedTitle
                )
            }
        }
        guard accepted else {
            permitsStoredDeviceAutoPairing = false
            return false
        }
        exitDemoSession(restorePickerState: false)
        resetCockpitTracking()
        refreshRideDisplayPreferencesForActiveDevice()
        retireStartupRestoration()
        syncPhoneAlarmPreferences()
        drainPhoneAlarmActions()
        liveActivityIdentity =
            opensBoardRideShell(route: route, protocolFamily: nil)
            ? vescRideIdentity(using: resolvedTitle)
            : .device(resolvedTitle)
        liveActivityGlyph = LiveActivityRideGlyph(vehicleKind: vehicleKind)
        syncLiveActivity()
        return true
    }

    private static func vehicleKind(for kind: MobileVehicleKindDto) -> VehicleKind {
        switch kind {
        case .electricUnicycle: .electricUnicycle
        case .onewheel: .onewheel
        case .eskate: .eskate
        case .scooter: .scooter
        case .ebike: .ebike
        case .emoto: .emoto
        case .unknown: .unknown
        }
    }

    func recordOnly(platformIdentifier: String, deviceKind: String) -> Bool {
        guard core.rideSessionStateHandle.captureLifecycleSnapshot().canStart else { return false }
        let trimmedKind = deviceKind.trimmingCharacters(in: .whitespacesAndNewlines)
        let annotationKind =
            trimmedKind
            .replacingOccurrences(of: "\n", with: " ")
            .replacingOccurrences(of: "\r", with: " ")
            .replacingOccurrences(of: "=", with: " ")
        let annotations = annotationKind.isEmpty ? [] : ["capture_description=\(annotationKind)"]
        let captureIdentity = devicePickerScanState?.rows.first { $0.id == platformIdentifier }.map(
            CaptureDeviceIdentity.init)
        let didStart = capture.requestStart(
            device: captureIdentity, description: annotationKind.isEmpty ? nil : annotationKind
        ) {
            core.recordOnly(
                platformIdentifier: platformIdentifier,
                note: "user-initiated Bluetooth capture",
                annotations: annotations
            )
        }
        guard didStart else { return false }
        retireStartupRestoration()
        capture.apply(.lifecycle(core.rideSessionStateHandle.captureLifecycleSnapshot()))

        device.connectionState = .picker
        permitsStoredDeviceAutoPairing = false
        liveActivityIdentity = nil
        liveActivityGlyph = .electricUnicycle
        syncLiveActivity()
        return true
    }

    func appDidEnterBackground() {
        phoneDrive.cancel(.sceneInactive)
        websiteScreenshotRideFeed?.cancel()
        websiteScreenshotRideFeed = nil
        liveRide.setSceneActive(false)
        core.setPresentationActive(false)
        music.sceneDidEnterBackground()
        persistBatteryEstimatorStateIfNeeded(force: true)
        checkpointRideMapForBackground()
        guard let snapshot = currentLiveActivitySnapshot() else {
            guard isRecordOnlyCapture else { return }
            let capture = self.capture
            Task { _ = await capture.flush() }
            return
        }
        liveActivityRequestID += 1
        let requestID = liveActivityRequestID
        let atMs = core.now().rawValue
        let capture = self.capture
        Task { [weak self, liveActivityCoordinator] in
            await liveActivityCoordinator.appDidEnterBackground(
                requestID: requestID,
                atMs: atMs,
                snapshot: snapshot,
                captureFlush: { await capture.flush() }
            )
            self?.liveActivityError = await liveActivityCoordinator.lastError
        }
    }

    private func checkpointRideMapForBackground() {
        guard rideMapCheckpointTask == nil else { return }
        rideMapCheckpointGeneration &+= 1
        let generation = rideMapCheckpointGeneration
        rideMapCheckpointLease = RideBackgroundTask { [weak self] in
            self?.cancelRideMapCheckpoint(generation: generation)
        }
        let core = core
        rideMapCheckpointTask = Task { [weak self] in
            do {
                try await core.checkpointRideMap()
                guard self?.rideMapCheckpointGeneration == generation else { return }
                self?.rideMapCheckpointError = nil
            } catch let error as MobileRideMapError {
                guard self?.rideMapCheckpointGeneration == generation else { return }
                self?.rideMapCheckpointError = error
            } catch {
                guard self?.rideMapCheckpointGeneration == generation else { return }
                self?.rideMapCheckpointError = .storageError(error.localizedDescription)
            }
            guard let self, self.rideMapCheckpointGeneration == generation else { return }
            self.rideMapCheckpointTask = nil
            self.rideMapCheckpointLease?.end()
            self.rideMapCheckpointLease = nil
        }
    }

    private func cancelRideMapCheckpoint(generation: UInt64) {
        guard rideMapCheckpointGeneration == generation else { return }
        rideMapCheckpointGeneration &+= 1
        rideMapCheckpointTask?.cancel()
        rideMapCheckpointTask = nil
        rideMapCheckpointLease?.end()
        rideMapCheckpointLease = nil
    }

    func appDidBecomeActive() {
        phoneDrive.refresh()
        liveRide.setSceneActive(true)
        core.setPresentationActive(true)
        refreshPhoneAlarmAuthorization()
        if music.sceneDidBecomeActive() {
            beginMusicMonitoring()
        }
        guard let snapshot = currentLiveActivitySnapshot() else { return }
        liveActivityRequestID += 1
        let requestID = liveActivityRequestID
        Task { [weak self, liveActivityCoordinator] in
            await liveActivityCoordinator.appDidBecomeActive(
                requestID: requestID,
                snapshot: snapshot
            )
            self?.liveActivityError = await liveActivityCoordinator.lastError
        }
    }

    @discardableResult
    func disconnectTransport() async -> Bool {
        if isDemoActive {
            phoneDrive.cancel(.navigation)
            exitDemoSession()
            return true
        }
        phoneDrive.cancel(.navigation)
        let expectedRecordingToken = await core.rideMapStateHandle?.currentSnapshotAsync(atMs: core.now().rawValue)?
            .recordingToken
        let connectionGeneration = core.connectionSnapshot.generation
        do {
            try await core.prepareRideMapForDisconnect(
                expectedRecordingToken: expectedRecordingToken,
                connectionGeneration: connectionGeneration
            )
            rideMapCheckpointError = nil
            rideEfficiencyTracker.reset()
            resetHorizonOperatingState()
        } catch let error as MobileRideMapError {
            rideMapCheckpointError = error
            return false
        } catch {
            rideMapCheckpointError = .storageError(error.localizedDescription)
            return false
        }
        if phase == .live,
            let displayStateForGarage = latestPlatformDisplayState
                ?? (device.displayState.telemetry != nil ? device.displayState : nil)
        {
            maybePersistGarageSnapshot(from: displayStateForGarage)
        }
        await garageTask?.value
        await flushGarageSnapshotOnDisconnect()
        persistBatteryEstimatorStateIfNeeded(force: true)
        guard core.disconnectAndScan(expectedGeneration: connectionGeneration) else { return false }
        resetBatteryEstimatorState()
        latestPlatformDisplayState = nil
        exitDemoSession()
        resetHorizonOperatingState()
        resetCockpitTracking()
        applyPhoneAlarmActions(core.rideSessionStateHandle.deactivatePhoneAlarmDevice())
        phoneAlarmSettings = nil
        endLiveActivity(reason: .disconnected)
        capture.clearLabels()
        device.connectionState = .picker
        device.phase = .scanning
        #if os(iOS)
            watch?.publish(force: true)
        #endif
        liveActivityIdentity = nil
        liveActivityGlyph = .electricUnicycle
        permitsStoredDeviceAutoPairing = false
        clearSettings()
        return true
    }

    private func clearSettings() {
        device.settings = nil
    }

    func forgetSavedDevice() async {
        guard await disconnectTransport() else { return }
        device.forgetSavedDevice()
        refreshRideDisplayPreferencesForActiveDevice()
    }

    func endLiveActivity(reason: LiveActivityRideLifecycleEndReason = .sessionEnded) {
        retireStartupRestoration()
        liveActivityRequestID += 1
        let requestID = liveActivityRequestID
        Task { [weak self, liveActivityCoordinator] in
            await liveActivityCoordinator.end(requestID: requestID, reason: reason)
            self?.liveActivityError = await liveActivityCoordinator.lastError
        }
        lastLiveActivitySnapshot = nil
        lastLiveActivityUpdate = nil
    }

    func retryLiveActivity() {
        guard liveActivityError != nil else { return }
        liveActivityError = nil
        if case .markerReadFailed = rideSessionRestorationState {
            rideSessionRestorationState = .awaitingBluetooth
            beginStartupMarkerLoad()
            return
        }
        lastLiveActivitySnapshot = nil
        lastLiveActivityUpdate = nil
        syncLiveActivity()
    }

    func applyProtocolIdentityCandidate(_ candidate: DevicePickerDiscoveryCandidate?) {
        guard
            device.applyProtocolIdentityCandidate(
                candidate,
                allowsRidePresentation: !isRecordOnlyCapture
            )
        else { return }
        guard isRecordOnlyCapture != true else {
            liveActivityIdentity = nil
            liveActivityGlyph = .electricUnicycle
            syncLiveActivity()
            return
        }
        if let model = candidate?.support.electricUnicycleModel {
            liveActivityIdentity = .model(model)
            liveActivityGlyph = .electricUnicycle
        }
        guard let candidate, candidate.support.isSupported else {
            syncLiveActivity()
            return
        }
        if opensBoardRideShell(
            route: candidate.support.connectionRoute, protocolFamily: candidate.protocolFamily)
        {
            liveActivityIdentity = vescRideIdentity(using: candidate.displayName)
            liveActivityGlyph = LiveActivityRideGlyph(
                vehicleKind: device.deviceSessionSnapshot?.identity?.vehicleKind ?? .unknown)
        }
        refreshRideDisplayPreferencesForActiveDevice()
        syncLiveActivity()
    }

    private func handleScanStateChange(_ scanState: DevicePickerScanState) {
        device.scanState = scanState
        if let row = scanState.rows.first(where: { $0.id == capture.device?.platformIdentifier }) {
            capture.updateDevice(row)
        }
        attemptStoredDeviceAutoPairing()
    }

    private func attemptStoredDeviceAutoPairing() {
        guard phase == .starting || phase == .scanning else { return }
        switch rideSessionRestorationState {
        case .complete:
            break
        case .awaitingSnapshot(let platformIdentifier):
            guard device.savedPlatformIdentifier == platformIdentifier else { return }
        case .awaitingBluetooth, .recovering, .markerReadFailed:
            return
        }
        guard autoConnectEnabled else { return }
        guard permitsStoredDeviceAutoPairing else { return }
        guard let platformIdentifier = device.savedPlatformIdentifier else { return }
        guard let row = device.scanState?.rows.first(where: { $0.id == platformIdentifier }) else { return }
        guard row.canConnect else { return }
        _ = pair(platformIdentifier: platformIdentifier, isAutomatic: true)
    }

    private func handlePhaseChange(_ presentation: SessionConnectionPresentation) {
        let phase = presentation.phase
        device.deviceSessionSnapshot = core.rideSessionStateHandle.deviceSessionSnapshot()
        if phase == .starting || phase == .scanning {
            switch connectionState {
            case .identified, .connecting, .retrying, .connected:
                return
            case .picker, .failed:
                break
            }
        }
        guard !phase.supportsLiveActivity || connectionState.selection != nil || permitsStoredDeviceAutoPairing else {
            return
        }
        if case .live = phase {
            switch connectionState {
            case .connecting(_, phase: .subscribing), .identified:
                break
            case .connecting(_, phase: .discoveringServices) where presentation.isRecordOnly:
                break
            case .connecting(_, phase: .starting), .connecting(_, phase: .bluetoothPermissionDenied),
                .connecting(_, phase: .bluetoothUnavailable), .connecting(_, phase: .scanning),
                .connecting(_, phase: .connecting), .connecting(_, phase: .discoveringServices),
                .connecting(_, phase: .failed), .connecting(_, phase: .live), .picker, .retrying, .connected,
                .failed:
                return
            }
        }
        if case .failed = phase {
            guard connectionState.selection != nil else { return }
        }
        if case .failed = connectionState {
            switch phase {
            case .connecting, .discoveringServices, .subscribing, .live:
                return
            case .starting, .bluetoothPermissionDenied, .bluetoothUnavailable, .scanning, .failed:
                break
            }
        }
        self.device.phase = phase
        if phase != .live {
            clearSettings()
        }
        switch phase {
        case .connecting, .discoveringServices, .subscribing:
            exitDemoSession(restorePickerState: false)
            if let selection = connectionState.selection {
                device.connectionState = .connecting(selection, phase: phase)
            }
        case .live:
            if presentation.isRecordOnly {
                // Record-only is an explicit capture choice. A normal Use/auto-reconnect
                // attempt must never silently turn a known wheel into the capture screen when
                // protocol detection times out (for example while the wheel is powered off).
                if let selection = connectionState.selection {
                    device.connectionState = .failed(
                        selection,
                        .identificationFailed(.timedOut)
                    )
                    liveActivityIdentity = nil
                    core.disconnectAndScan()
                    syncLiveActivity()
                    break
                }
                device.connectionState = .picker
                liveActivityIdentity = nil
                syncLiveActivity()
                break
            }
            exitDemoSession(restorePickerState: false)
            if let selection = DevicePresentationModel.connectionSelection(
                from: device.protocolIdentityCandidate
            ) {
                device.connectionState = .connected(
                    ConnectionSelection(
                        platformIdentifier: selection.platformIdentifier,
                        title: connectionState.selection?.title ?? selection.title,
                        route: selection.route,
                        protocolFamily: selection.protocolFamily
                    ))
            } else if let selection = connectionState.selection {
                device.connectionState = .connected(selection)
            }
        case .failed(let failure):
            guard let selection = connectionState.selection else { return }
            device.connectionState = .failed(selection, failure)
            let rows = devicePickerScanState?.rows ?? []
            device.scanState = .failed(phase.displayText, rows: rows)
        case .bluetoothPermissionDenied, .bluetoothUnavailable:
            device.connectionState = .picker
        case .starting, .scanning:
            break
        }
        refreshRideDisplayPreferencesForActiveDevice()
        // Bluetooth publishes its cached scan before its scanning phase. Recheck
        // readiness here as well so that callback order cannot strand a saved device.
        attemptStoredDeviceAutoPairing()
    }

    private func handleReconnectScheduled(_ retry: SessionConnectionRetry) {
        guard let selection = connectionState.selection,
            selection.platformIdentifier == retry.platformIdentifier
        else { return }
        if case .failed = phase {
            device.phase = .discoveringServices
        }
        device.connectionState = .retrying(selection, retry: retry)
        syncLiveActivity()
    }

    private func handleBluetoothRestorationResolved(_ platformIdentifier: String?) {
        if case .markerReadFailed = rideSessionRestorationState {
            pendingBluetoothRestoration = PendingBluetoothRestoration(platformIdentifier: platformIdentifier)
            return
        }
        guard case .awaitingBluetooth = rideSessionRestorationState else { return }
        if restorationMarkerLoadTask != nil {
            pendingBluetoothRestoration = PendingBluetoothRestoration(platformIdentifier: platformIdentifier)
            return
        }
        let marker = restorationMarkerAtLaunch
        guard platformIdentifier != nil || marker != nil else {
            permitsStoredDeviceAutoPairing = true
            rideSessionRestorationState = .complete
            if let scanState = devicePickerScanState {
                handleScanStateChange(scanState)
            }
            // Connection callbacks may have completed while the marker read was pending.
            if phase != .starting {
                syncLiveActivity()
            }
            return
        }
        if let platformIdentifier {
            // A delayed marker read must not replace the connection already identified by the protocol.
            if connectionState.selection?.platformIdentifier != platformIdentifier {
                device.connectionState = .identified(
                    ConnectionSelection(
                        platformIdentifier: platformIdentifier,
                        title: device.persistedVehicleName(for: platformIdentifier)
                            ?? localizedAppText("setup.device"),
                        route: .electricUnicycle
                    ))
            }
            device.restoreVehicleName(for: platformIdentifier)
        }
        if platformIdentifier != nil, marker == nil {
            permitsStoredDeviceAutoPairing = false
            rideSessionRestorationState = .complete
            if phase != .starting {
                syncLiveActivity()
            }
            return
        }
        if let platformIdentifier, let marker {
            let markerMatches: Bool
            do {
                markerMatches = try core.rideSessionStateHandle
                    .rideSessionMarkerMatchesPlatformIdentifier(
                        marker: marker,
                        platformIdentifier: platformIdentifier
                    )
            } catch {
                liveActivityError = .requestFailed
                markerMatches = false
            }
            permitsStoredDeviceAutoPairing = false
            if !markerMatches {
                beginRideSessionRecovery(
                    restoredPlatformIdentifier: platformIdentifier,
                    snapshot: nil
                )
                return
            }
        }
        guard let platformIdentifier else {
            beginRideSessionRecovery(restoredPlatformIdentifier: nil, snapshot: nil)
            return
        }
        rideSessionRestorationState = .awaitingSnapshot(platformIdentifier: platformIdentifier)
        syncLiveActivity()
    }

    private func beginRideSessionRecovery(
        restoredPlatformIdentifier: String?,
        snapshot: LiveActivityRideSnapshot?
    ) {
        rideSessionRestorationState = .recovering
        liveActivityRequestID += 1
        let requestID = liveActivityRequestID
        let telemetryAtMs = snapshot == nil ? 0 : (latestPlatformDisplayState ?? displayState).lastUpdate?.rawValue ?? 0
        let presentationAtMs = core.now().rawValue
        let nativeEnqueuedAtMs = UInt64(ProcessInfo.processInfo.systemUptime * 1_000)
        let persistedMarker = restorationMarkerAtLaunch
        Task { [weak self, liveActivityCoordinator] in
            let recoveryResult = await liveActivityCoordinator.recoverPersistedRide(
                requestID: requestID,
                restoredPlatformIdentifier: restoredPlatformIdentifier,
                snapshot: snapshot,
                monotonicTimeMs: telemetryAtMs,
                presentationAtMs: presentationAtMs,
                nativeEnqueuedAtMs: nativeEnqueuedAtMs,
                persistedMarker: persistedMarker
            )
            let error = await liveActivityCoordinator.lastError
            guard let self, liveActivityRequestID == requestID,
                case .recovering = rideSessionRestorationState
            else { return }
            rideSessionRestorationState = .complete
            liveActivityError = error
            switch recoveryResult {
            case .adopted:
                if error == nil,
                    core.rideSessionStateHandle.rideSessionSnapshot().phase == .active
                {
                    lastLiveActivitySnapshot = snapshot
                    lastLiveActivityUpdate = snapshot == nil ? nil : core.now()
                }
            case .reconnecting:
                break
            case .ended, .noPersistedRide:
                if restoredPlatformIdentifier == nil,
                    let scanState = devicePickerScanState
                {
                    permitsStoredDeviceAutoPairing = true
                    handleScanStateChange(scanState)
                }
            }
            syncLiveActivity()
        }
    }

    private func waitForRideSessionRecoveryIfNeeded(
        snapshot: LiveActivityRideSnapshot?
    ) -> Bool {
        switch rideSessionRestorationState {
        case .complete:
            return false
        case .awaitingBluetooth, .recovering, .markerReadFailed:
            return true
        case .awaitingSnapshot(let platformIdentifier):
            if let snapshot {
                beginRideSessionRecovery(
                    restoredPlatformIdentifier: platformIdentifier,
                    snapshot: snapshot
                )
            }
            return true
        }
    }

    private static func makeSessionDriver(
        rideMapState: MobileRideMapState? = nil,
        database: RideDatabaseHandle? = nil
    ) -> any CutoutSessionDriving {
        #if DEBUG
            if let fixture = uiTestFixture {
                #if os(iOS) && targetEnvironment(simulator)
                    let suppressNativeLocation = CutoutWebsiteScreenshotFixture.screen != nil
                #else
                    let suppressNativeLocation = false
                #endif
                let core = CutoutSessionCore(
                    testScript: fixture.testScript,
                    suppressNativeLocation: suppressNativeLocation,
                    rideMapState: rideMapState,
                    database: fixture == .rideMapStorageUnavailable ? nil : database
                )
                if let profile = fixture.vescBoardProfile { core.configureVescBoard(profile: profile) }
                return core
            }
        #endif
        if let rideMapState {
            return CutoutSessionCore(rideMapState: rideMapState)
        }
        return CutoutSessionCore()
    }

    private static func makeLiveActivityManager() -> any LiveActivityRideLifecycleManaging {
        #if DEBUG && targetEnvironment(simulator)
            if let fixture = uiTestFixture {
                return fixture.makeLiveActivityManager()
            }
        #endif
        return LiveActivityRideActivityKitManager()
    }

    #if DEBUG
        static var isUITestLiveActivityCleanupLaunch: Bool {
            uiTestFixture == .bluetoothUnavailable
                && CommandLine.arguments.contains("--ui-test-cleanup-live-activities")
        }

        private static var uiTestFixture: CutoutUITestSessionFixture? {
            CutoutUITestSessionFixture.resolve(
                environmentValue: ProcessInfo.processInfo.environment["CUTOUT_UI_TEST_FIXTURE"],
                persistedValue: UserDefaults.standard.string(forKey: "CUTOUT_UI_TEST_FIXTURE"),
                arguments: ProcessInfo.processInfo.arguments
            )
        }
    #endif

    private func syncLiveActivity() {
        guard !isDemoActive else { return }
        let snapshot = currentLiveActivitySnapshot()
        guard waitForRideSessionRecoveryIfNeeded(snapshot: snapshot) == false else { return }
        if case .failed = phase, let snapshot {
            liveActivityRequestID += 1
            let requestID = liveActivityRequestID
            lastLiveActivitySnapshot = nil
            lastLiveActivityUpdate = nil
            Task { [weak self, liveActivityCoordinator] in
                await liveActivityCoordinator.reconnectExhausted(
                    requestID: requestID,
                    snapshot: snapshot
                )
                self?.liveActivityError = await liveActivityCoordinator.lastError
            }
            return
        }

        switch phase {
        case .bluetoothPermissionDenied, .bluetoothUnavailable:
            guard let snapshot else { break }
            liveActivityRequestID += 1
            let requestID = liveActivityRequestID
            lastLiveActivitySnapshot = nil
            lastLiveActivityUpdate = nil
            Task { [weak self, liveActivityCoordinator] in
                await liveActivityCoordinator.unrecoverableSessionFailure(
                    requestID: requestID,
                    snapshot: snapshot
                )
                self?.liveActivityError = await liveActivityCoordinator.lastError
            }
            return
        case .starting, .scanning, .connecting, .discoveringServices, .subscribing, .live, .failed:
            break
        }

        let rideLifecyclePhase = core.rideSessionStateHandle.rideSessionSnapshot().phase
        if phase.isReconnectingTransport,
            rideLifecyclePhase == .active || rideLifecyclePhase == .reconnecting,
            let previousSnapshot = lastLiveActivitySnapshot
        {
            guard rideLifecyclePhase == .active else { return }
            let staleSnapshot = previousSnapshot.presented(isStale: true)
            liveActivityRequestID += 1
            let requestID = liveActivityRequestID
            let atMs = core.now().rawValue
            lastLiveActivitySnapshot = staleSnapshot
            lastLiveActivityUpdate = core.now()
            Task { [weak self, liveActivityCoordinator] in
                await liveActivityCoordinator.transportDisconnected(
                    requestID: requestID,
                    atMs: atMs,
                    snapshot: staleSnapshot
                )
                self?.liveActivityError = await liveActivityCoordinator.lastError
            }
            return
        }

        let shouldBeActive = phase.supportsLiveActivity && liveActivityIdentity != nil && isRecordOnlyCapture == false
        let endReason: LiveActivityRideLifecycleEndReason =
            switch phase {
            case .scanning:
                .disconnected
            case .bluetoothPermissionDenied, .bluetoothUnavailable, .failed:
                .unavailable
            case .starting, .connecting, .discoveringServices, .subscribing, .live:
                .sessionEnded
            }
        guard shouldReconcileLiveActivity(snapshot: snapshot, shouldBeActive: shouldBeActive) else { return }
        liveActivityRequestID += 1
        let requestID = liveActivityRequestID
        let platformIdentifier = connectionState.selection?.platformIdentifier
        let monotonicTimeMs = (latestPlatformDisplayState ?? displayState).lastUpdate?.rawValue ?? 0
        let presentationAtMs = core.now().rawValue
        let nativeEnqueuedAtMs = UInt64(ProcessInfo.processInfo.systemUptime * 1_000)
        Task { [weak self, liveActivityCoordinator] in
            await liveActivityCoordinator.reconcile(
                requestID: requestID,
                platformIdentifier: platformIdentifier,
                monotonicTimeMs: monotonicTimeMs,
                presentationAtMs: presentationAtMs,
                nativeEnqueuedAtMs: nativeEnqueuedAtMs,
                snapshot: snapshot,
                shouldBeActive: shouldBeActive,
                endReason: endReason
            )
            let error = await liveActivityCoordinator.lastError
            guard let self else { return }
            #if DEBUG
                // Refresh existing Rust state after the platform await even when a newer
                // presentation request superseded this completion. Never invent an acknowledgement.
                self.uiTestLifecycleReadbackRevision &+= 1
            #endif
            guard self.liveActivityRequestID == requestID else { return }
            self.liveActivityError = error
            if error != nil {
                self.lastLiveActivitySnapshot = nil
                self.lastLiveActivityUpdate = nil
            }
        }
    }

    private var currentRecordingSnapshot: MobileRideMapSnapshotDto? {
        let displayed = latestPlatformDisplayState ?? displayState
        let recording: MobileRideMapSnapshotDto?
        if let commandSnapshot = liveRide.snapshot, let displayedSnapshot = displayed.logicalRide,
            commandSnapshot.revision > displayedSnapshot.revision
                || (commandSnapshot.revision == displayedSnapshot.revision
                    && (commandSnapshot.liveActivityStatistics?.durationMilliseconds ?? 0)
                        > (displayedSnapshot.liveActivityStatistics?.durationMilliseconds ?? 0))
        {
            recording = commandSnapshot
        } else {
            recording = displayed.logicalRide ?? liveRide.snapshot
        }
        return recording
    }

    #if os(iOS)
        @ObservationIgnored private var watch: WatchPublisher?

        func startWatch() {
            watch = WatchPublisher { [weak self] in self?.watchFrame() }
        }
    #endif

    func watchFrame() -> WatchSnapshot {
        let now = Date()
        let useMetric = rideDisplayPreferences.useMetricUnits
        var frame = WatchSnapshot(sent: now, expires: now.addingTimeInterval(30), state: .idle)
        let sessionIdentity = device.deviceSessionSnapshot?.identity
        frame.setRideMode(
            vehicleKind: currentCockpitVehicleKind,
            isRefloatPackage: sessionIdentity?.protocol == .vesc
                && (sessionIdentity?.vescApplication == .refloat
                    || sessionIdentity?.vescApplication == .float)
        )
        frame.authorized = phoneAlarmAuthorization.capability.canSchedule
        frame.alarmsEnabled = phoneAlarmSettings?.enabled == true
        frame.alarmLimitText = phoneAlarmSettings.map {
            RideUnits.permillePercentText(Int64($0.pwmDutyPercent) * 10) + "%"
        }
        if let ride = currentRecordingSnapshot, ride.state.isOpen, let selectedRideIdentifier,
            recordingMatchesConnectedVehicle(
                associatedVehicle: ride.associatedVehicle, connectedPlatformId: selectedRideIdentifier)
        {
            frame.setRide(ride, useMetricUnits: useMetric)
        }
        switch phase {
        case .live where !isRecordOnlyCapture:
            let displayed = isDemoActive ? displayState : (latestPlatformDisplayState ?? displayState)
            let sampleNow = isDemoActive ? (demoDriver?.now() ?? core.now()) : core.now()
            let isRefloat =
                sessionIdentity?.vescApplication == .refloat
                || sessionIdentity?.vescApplication == .float
            let vehicleKind = mobileResolveHorizonVehicleKind(
                vehicleKind: currentCockpitVehicleKind,
                isRefloatPackage: isRefloat,
                hasFootpad: displayed.telemetry?.footpad != nil
            )
            let operatingProjection: MobileHorizonOperatingProjectionDto?
            if let telemetry = displayed.telemetry {
                let rideScreen = EucRideScreenState(phase: phase, displayState: displayed)
                let stale =
                    isDemoTelemetryLost
                    || rideScreen.updateAge(
                        at: sampleNow,
                        staleAfter: RideTelemetryFreshnessPolicy.staleAfter
                    ).freshness == .stale
                let freshBattery = RideCockpitTelemetryFormatter.horizonBatteryReading(
                    telemetry: telemetry,
                    now: sampleNow
                )?.percent
                operatingProjection = resolveHorizonOperatingProjection(
                    vehicleKind: vehicleKind,
                    telemetry: telemetry,
                    batteryPercent: freshBattery,
                    footpad: telemetry.footpad,
                    isRefloatPackage: isRefloat,
                    isStale: stale,
                    connectionPhase: phase,
                    isDemoActive: isDemoActive,
                    freshReadingsAt: sampleNow
                )
            } else {
                operatingProjection = nil
            }
            frame.setTelemetry(
                displayed,
                now: sampleNow,
                board: sessionIdentity?.protocol == .vesc,
                vehicleKind: vehicleKind,
                useMetricUnits: useMetric,
                alarmThresholdPermille: rideDisplayPreferences.alarmHeadroomPermille,
                legacyAlarmLimitPercent: phoneAlarmSettings?.pwmDutyPercent,
                operatingProjection: operatingProjection,
                isRefloatPackage: isRefloat,
                isDemoTelemetryLost: isDemoTelemetryLost
            )
            let peaks = cockpitSessionPeaks
            frame.minimum = peaks.minHeadroomPermille.map { RideUnits.permillePercentText($0) + "%" }
            frame.peak = peaks.maxSpeedMmPerS.map {
                RideUnits.speedText(millimetersPerSecond: Int64($0), useMetricUnits: useMetric)
                    + " " + RideUnits.speedUnit(useMetricUnits: useMetric)
            }
        case .failed, .bluetoothUnavailable, .bluetoothPermissionDenied: frame.state = .disconnected
        case .connecting, .discoveringServices, .subscribing: frame.state = .connecting
        case .starting, .scanning, .live: break
        }
        return frame
    }

    private func currentLiveActivitySnapshot() -> LiveActivityRideSnapshot? {
        let displayed = latestPlatformDisplayState ?? displayState
        let statistics = currentRecordingSnapshot?.liveActivityStatistics
        return liveActivityIdentity.map {
            LiveActivityRideSnapshot(
                identity: $0,
                glyph: opensBoardRideShell(
                    route: selectedConnectionRoute, protocolFamily: device.selectedProtocolFamily)
                    ? LiveActivityRideGlyph(
                        vehicleKind: device.deviceSessionSnapshot?.identity?.vehicleKind ?? .unknown)
                    : liveActivityGlyph,
                deviceIdentity: device.deviceSessionSnapshot?.identity,
                rideState: EucRideScreenState(phase: phase, displayState: displayed),
                now: core.now(),
                rideDuration: statistics.map { MonotonicMilliseconds($0.durationMilliseconds) },
                rideDistance: statistics.map { Distance(value: $0.distanceMillimetres) },
                useMetricUnits: rideDisplayPreferences.useMetricUnits
            )
        }
    }

    private func vescRideIdentity(using title: String?) -> LiveActivityRideIdentity {
        .device(title ?? VescRideSnapshot.defaultTitle)
    }

    private func liveActivityIdentity(for selectedRow: DevicePickerRow?) -> LiveActivityRideIdentity? {
        if opensBoardRideShell(route: selectedRow?.connectionRoute, protocolFamily: selectedRow?.protocolFamily) {
            return vescRideIdentity(using: selectedRow?.title)
        }
        if opensBoardRideShell(
            route: device.protocolIdentityCandidate?.support.connectionRoute,
            protocolFamily: device.protocolIdentityCandidate?.protocolFamily
        ) {
            return vescRideIdentity(using: device.protocolIdentityCandidate?.displayName)
        }
        if let model = selectedRow?.electricUnicycleModel
            ?? device.protocolIdentityCandidate?.support.electricUnicycleModel
            ?? phase.connectingModel
        {
            return .model(model)
        }
        return nil
    }

    private func liveActivityGlyph(for selectedRow: DevicePickerRow?) -> LiveActivityRideGlyph {
        if opensBoardRideShell(route: selectedRow?.connectionRoute, protocolFamily: selectedRow?.protocolFamily)
            || opensBoardRideShell(
                route: device.protocolIdentityCandidate?.support.connectionRoute,
                protocolFamily: device.protocolIdentityCandidate?.protocolFamily
            )
        {
            return LiveActivityRideGlyph(vehicleKind: device.deviceSessionSnapshot?.identity?.vehicleKind ?? .unknown)
        }
        return .electricUnicycle
    }

    private func shouldReconcileLiveActivity(
        snapshot: LiveActivityRideSnapshot?,
        shouldBeActive: Bool
    ) -> Bool {
        let now = core.now()
        guard shouldBeActive else {
            lastLiveActivitySnapshot = nil
            lastLiveActivityUpdate = nil
            return true
        }
        guard let snapshot else { return false }
        if core.rideSessionStateHandle.rideSessionSnapshot().phase == .reconnecting {
            lastLiveActivitySnapshot = snapshot
            lastLiveActivityUpdate = now
            return true
        }
        let previousSnapshot = lastLiveActivitySnapshot
        guard
            previousSnapshot == nil
                || snapshot.connectionState != previousSnapshot?.connectionState
                || snapshot.showsCompactPwmBar != previousSnapshot?.showsCompactPwmBar
                || snapshot.headroomSeverity != previousSnapshot?.headroomSeverity
                || lastLiveActivityUpdate.map({
                    now.elapsed(since: $0).rawValue >= core.rideSessionStateHandle.rideSessionSnapshot().staleAfterMs
                        / 2
                }) != false
        else { return false }

        lastLiveActivitySnapshot = snapshot
        lastLiveActivityUpdate = now
        return true
    }

    func applyCaptureEvent(_ event: CaptureEvent) {
        if case .started = event {
            core.rideSessionStateHandle.clearCameraMediaProvenance()
            cameraMediaReferences.removeAll(keepingCapacity: true)
        }
        capture.apply(event)
    }

}

extension SessionConnectionPhase {
    fileprivate var supportsLiveActivity: Bool {
        switch self {
        case .connecting, .discoveringServices, .subscribing, .live:
            true
        case .starting, .bluetoothPermissionDenied, .bluetoothUnavailable, .scanning, .failed:
            false
        }
    }

    fileprivate var connectingModel: ElectricUnicycleModel? {
        guard case .connecting(let model) = self else { return nil }
        return model
    }

    fileprivate var isReconnectingTransport: Bool {
        switch self {
        case .connecting, .discoveringServices, .subscribing:
            true
        case .starting, .bluetoothPermissionDenied, .bluetoothUnavailable, .scanning, .live, .failed:
            false
        }
    }

    fileprivate var preemptsDemoSession: Bool {
        switch self {
        case .connecting, .discoveringServices, .subscribing, .live:
            true
        case .starting, .bluetoothPermissionDenied, .bluetoothUnavailable, .scanning, .failed:
            false
        }
    }
}

#if DEBUG
    /// Explicit developer maintenance command. Imports through the shared Rust database
    /// service; it never replaces the database or edits existing rides.
    enum RideCaptureRecovery {
        struct Report: Codable, Sendable {
            let rideID: String
            let artifactDigest: String
            let duplicate: Bool
            let pointCount: UInt64
            let distanceMillimetres: UInt64
            let createdAtMilliseconds: UInt64
            let queryAtMilliseconds: UInt64
            let previousRideIDs: [String]
            let recentRideIDs: [String]
        }

        static func runIfRequested(database: RideDatabaseHandle) async throws {
            let arguments = CommandLine.arguments
            guard let index = arguments.firstIndex(of: "--import-ride-capture") else { return }
            guard arguments.count > index + 3,
                let createdAt = UInt64(arguments[index + 2]), createdAt > 0,
                let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
            else { throw CocoaError(.fileReadInvalidFileName) }
            let fileName = arguments[index + 1]
            guard !fileName.isEmpty, fileName != ".", fileName != "..",
                URL(fileURLWithPath: fileName).lastPathComponent == fileName
            else { throw CocoaError(.fileReadInvalidFileName) }
            let source = documents.appendingPathComponent(fileName)
            let expectedDigest = arguments[index + 3]
            let resultURL = documents.appendingPathComponent("ride-recovery-result.json")
            try await Task.detached(priority: .userInitiated) {
                do {
                    let report = try run(
                        database: database, source: source, createdAtMilliseconds: createdAt,
                        expectedDigest: expectedDigest,
                        nowMilliseconds: UInt64(Date().timeIntervalSince1970 * 1_000)
                    )
                    try JSONEncoder().encode(report).write(to: resultURL, options: .atomic)
                } catch {
                    let failure = try JSONSerialization.data(withJSONObject: ["error": String(describing: error)])
                    try failure.write(to: resultURL, options: .atomic)
                    throw error
                }
            }.value
        }

        /// Synchronous storage work; call on a background executor.
        static func run(
            database: RideDatabaseHandle, source: URL, createdAtMilliseconds: UInt64,
            expectedDigest: String, nowMilliseconds: UInt64
        ) throws -> Report {
            let state = MobileRideMapState(database: database)
            let previous = try state.storedSummaries(limit: MobileRideMapLimits.rustOwned.historyPageLimit)
            let preview = try database.preflightPevcap(path: source.path, encoding: .jsonl)
            guard preview.artifactDigest == expectedDigest else { throw CocoaError(.fileReadCorruptFile) }
            guard preview.locationCount > 0 else { throw CocoaError(.fileReadCorruptFile) }
            let receipt = try database.confirmPevcapImport(
                preview: preview, createdAtMilliseconds: createdAtMilliseconds)
            guard let id = receipt.rideId, id.bytes.count == 16,
                let ride = try database.findRide(rideId: id)
            else { throw CocoaError(.fileReadCorruptFile) }
            let rideID = NSUUID(uuidBytes: [UInt8](id.bytes)).uuidString.lowercased()
            let window = MobileRideMapLimits.rustOwned.historyRecentWindowMilliseconds
            let recent = try state.storedHistoryPage(
                cursor: nil, limit: MobileRideMapLimits.rustOwned.historyPageLimit,
                filter: MobileRideHistoryFilterDto(
                    createdAfterMilliseconds: nowMilliseconds > window ? nowMilliseconds - window : 0,
                    vehicleIdentity: nil, searchText: nil, includeShortRides: true
                )
            )
            return Report(
                rideID: rideID, artifactDigest: receipt.artifactDigest, duplicate: receipt.duplicate,
                pointCount: ride.summary.pointCount, distanceMillimetres: ride.summary.distanceMillimetres,
                createdAtMilliseconds: ride.createdAtMilliseconds, queryAtMilliseconds: nowMilliseconds,
                previousRideIDs: previous.map(\.rideID), recentRideIDs: recent.summaries.map(\.rideID)
            )
        }
    }
#endif
