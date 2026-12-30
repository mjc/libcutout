import CutoutMobileFFI
import Foundation
import OSLog

/// Queue-confined CoreBluetooth effects for one Rust-owned, protocol-verified attempt.
final class DeviceSessionTransport: @unchecked Sendable {
    private static let logger = Logger(subsystem: "io.cutout.mobile", category: "device-session-transport")

    private typealias PendingOperation = (
        operation: CoreBluetoothPlannedOperation,
        applicationQuery: MobileApplicationQueryWriteDto?,
        phoneDrive: MobilePhoneDriveWriteDto?,
        receipt: (CoreBluetoothWriteDisposition) -> Void
    )

    private enum WriteReceiptTarget {
        case setting(id: DeviceSettingID, operationID: UInt64)
        case configRead(operationID: UInt64)
        case phoneDrive(MobilePhoneDriveWriteDto)
    }

    private final class WriteReceipt {
        let target: WriteReceiptTarget
        var chunks: [CoreBluetoothWriteDisposition]

        init(target: WriteReceiptTarget, chunkCount: Int) {
            self.target = target
            chunks = Array(repeating: .queued, count: chunkCount)
        }

        var disposition: CoreBluetoothWriteDisposition {
            CoreBluetoothWriteDisposition(aggregateWriteDispositions(chunks: chunks.map(\.pevcapDisposition)))
        }
    }

    let token: ConnectionAttemptToken
    private let state: CutoutSessionStateHandle
    private let planner: CoreBluetoothTransportPlanner
    private weak var sink: CoreBluetoothOperationSink?
    private let queue: DispatchQueue
    private let clock: MonotonicClock
    private let chargeEstimator = MobileChargeEstimator()
    private let voltageSagStore = VoltageSagModelStore()
    private var timer: DispatchSourceTimer?
    private var scheduledWakeupAt: UInt64?
    private var waitingForSubscription: BluetoothUuid?
    private var pendingOperations: [PendingOperation] = []
    private var invalidated = false
    private(set) var liveRecordCount = 0
    private var publishedSettings: DeviceSettings?
    private var publishedDeviceSession: MobileDeviceSessionSnapshotDto?
    private var publishedPhoneDrive: MobilePhoneDriveSnapshotDto?
    private var lastSettingsReadAt: MonotonicMilliseconds?
    private var presentationActive = true
    var onSettingsChange: ((DeviceSettings) -> Void)?
    var onDeviceSessionSnapshotChange: ((MobileDeviceSessionSnapshotDto) -> Void)?
    var onPhoneDriveSnapshotChange: ((MobilePhoneDriveSnapshotDto) -> Void)?
    var onSubscriptionFailure: ((BluetoothUuid, Error?) -> Void)?

    init(
        state: CutoutSessionStateHandle,
        token: ConnectionAttemptToken,
        advertisement: CoreBluetoothAdvertisement,
        writeLimit: TransportWriteLimitBytes,
        operationSink: CoreBluetoothOperationSink,
        queue: DispatchQueue,
        clock: MonotonicClock
    ) {
        self.state = state
        self.token = token
        self.planner = CoreBluetoothTransportPlanner(writeLimit: writeLimit)
        self.sink = operationSink
        self.queue = queue
        self.clock = clock
        let settings = state.settings()
        if settings.connection.token == token, let profile = settings.defaultChargeProfile {
            chargeEstimator.configureProfile(profile: profile)
        }
        if let model = voltageSagStore.load(for: token.platformIdentifier) {
            _ = chargeEstimator.restoreVoltageSagModel(model: model)
        }
    }

    deinit { timer?.cancel() }

    func setPresentationActive(_ active: Bool) {
        guard !invalidated, presentationActive != active else { return }
        presentationActive = active
        if active { publishSettings(at: clock.now(), immediately: true) }
    }

    func configureChargeEstimate(profile: ChargeEstimateProfile) {
        applyChargeProfile(profile.dto)
    }

    func clearChargeEstimateProfile() {
        applyChargeProfile(nil)
    }

    private func applyChargeProfile(_ profile: MobileChargeProfileDto?) {
        guard chargeEstimator.applySavedChargeProfile(profile: profile) else { return }
        do {
            try voltageSagStore.remove(for: token.platformIdentifier)
        } catch {
            Self.logger.error("Failed to remove voltage sag model: \(error.localizedDescription, privacy: .public)")
        }
    }

    func handleLinkUp(at: MonotonicMilliseconds) throws -> CoreBluetoothSessionStep {
        let step = try ingest(.linkUp, at: at, writeLimit: planner.writeLimit)
        liveRecordCount += 1
        return step
    }

    func handleNotification(
        bytes: Data, channel: BluetoothUuid, service: Data = Data(), at: MonotonicMilliseconds
    ) throws -> CoreBluetoothSessionStep {
        liveRecordCount += 1
        return try ingest(.notification, at: at, channel: channel.bytes, service: service, bytes: bytes)
    }

    func submitSetting(_ id: DeviceSettingID, value: DeviceSettingValue, at: MonotonicMilliseconds) throws
        -> CoreBluetoothSessionStep
    {
        guard !invalidated, waitingForSubscription == nil else {
            throw DeviceSettingSubmissionError.ConnectionUnavailable
        }
        defer {
            publishSettings(at: clock.now(), immediately: true)
            rescheduleTimer()
        }
        let step = try state.submitSetting(token: token, id: id, value: value, monotonicMs: at.rawValue)
        return try process(step, at: at)
    }

    func submitAction(_ id: DeviceActionID, at: MonotonicMilliseconds) throws -> CoreBluetoothSessionStep {
        guard !invalidated, waitingForSubscription == nil else {
            throw DeviceActionSubmissionError.ConnectionUnavailable
        }
        defer {
            publishSettings(at: clock.now(), immediately: true)
            rescheduleTimer()
        }
        return try process(state.submitAction(token: token, id: id, monotonicMs: at.rawValue), at: at)
    }

    func setValidationAuthorization(_ authorized: Bool, at: MonotonicMilliseconds) throws {
        let accepted =
            authorized
            ? state.authorizeDeviceControls(token: token)
            : state.revokeDeviceControls(token: token)
        guard accepted else {
            throw DeviceSettingSubmissionError.ConnectionUnavailable
        }
        publishSettings(at: at, immediately: true)
        rescheduleTimer()
    }

    func handleTick(at: MonotonicMilliseconds) throws -> CoreBluetoothSessionStep {
        try ingest(.tick, at: at)
    }

    func activatePhoneDrive(expectedInputGeneration: UInt64) throws -> MobilePhoneDriveSnapshotDto {
        guard !invalidated else { throw DeviceSettingSubmissionError.ConnectionUnavailable }
        let snapshot = try state.activatePhoneDrive(
            token: token,
            expectedInputGeneration: expectedInputGeneration,
            monotonicMs: clock.now().rawValue
        )
        publishPhoneDriveSnapshot()
        rescheduleTimer()
        return snapshot
    }

    func observePhoneDriveContacts(
        generation: UInt64, contacts: MobilePhoneDriveContactsDto, observedAtMs: UInt64
    ) -> MobilePhoneDriveSnapshotDto {
        guard !invalidated, state.connectionAttemptIsCurrent(token: token) else {
            return state.phoneDriveSnapshot()
        }
        if let step = state.observePhoneDriveContactsAt(
            token: token, generation: generation, contacts: contacts,
            observedAtMs: observedAtMs, monotonicMs: clock.now().rawValue
        ) {
            do {
                _ = try process(step, at: clock.now())
            } catch {
                Self.logger.error(
                    "Failed to process phone drive contacts step: \(error.localizedDescription, privacy: .public)")
            }
        }
        publishPhoneDriveSnapshot()
        rescheduleTimer()
        return state.phoneDriveSnapshot()
    }

    func cancelPhoneDrive(_ reason: MobilePhoneDriveCancelReasonDto) -> MobilePhoneDriveSnapshotDto {
        _ = state.cancelPhoneDriveAt(reason: reason, monotonicMs: clock.now().rawValue)
        advancePhoneDrive(at: clock.now())
        publishPhoneDriveSnapshot()
        rescheduleTimer()
        return state.phoneDriveSnapshot()
    }

    private func advancePhoneDrive(at now: MonotonicMilliseconds) {
        let canSubmit = waitingForSubscription == nil && sink?.canSubmitWithoutResponse() == true
        if let step = state.tickPhoneDrive(token: token, monotonicMs: now.rawValue, canSubmit: canSubmit) {
            do {
                _ = try process(step, at: now)
            } catch {
                Self.logger.error(
                    "Failed to process phone drive tick step: \(error.localizedDescription, privacy: .public)")
            }
        }
        publishPhoneDriveSnapshot()
    }

    func invalidate() {
        guard !invalidated else { return }
        if state.connectionAttemptIsCurrent(token: token) {
            _ = state.cancelPhoneDriveAt(reason: .connectionChanged, monotonicMs: clock.now().rawValue)
            publishPhoneDriveSnapshot()
        }
        timer?.cancel()
        timer = nil
        scheduledWakeupAt = nil
        rejectPendingOperations()
        waitingForSubscription = nil
        if state.connectionAttemptIsCurrent(token: token) {
            sink?.clearPendingWithoutResponseWrites()
            persistVoltageSag(force: true)
        }
        invalidated = true
        // Cancellation receipts may have advanced Rust deadlines while settling writes.
        cancelTimer()
        chargeEstimator.reset()
    }

    func handleNotificationStateUpdate(channel: BluetoothUuid, isNotifying: Bool, error: Error?) {
        guard !invalidated, state.verifiedConnectionAttemptIsCurrent(token: token), waitingForSubscription == channel
        else { return }
        waitingForSubscription = nil
        guard error == nil, isNotifying else {
            rejectPendingOperations()
            onSubscriptionFailure?(channel, error)
            return
        }
        let operations = pendingOperations
        pendingOperations.removeAll()
        execute(operations)
        rescheduleTimer()
    }

    func handlePeripheralIsReadyToSendWithoutResponse() {
        guard !invalidated, state.verifiedConnectionAttemptIsCurrent(token: token) else { return }
        advancePhoneDrive(at: clock.now())
        sink?.peripheralIsReadyToSendWithoutResponse()
        rescheduleTimer()
    }

    private func ingest(
        _ kind: MobileSessionInputKindDto,
        at: MonotonicMilliseconds,
        writeLimit: TransportWriteLimitBytes? = nil,
        channel: Data = Data(),
        service: Data = Data(),
        bytes: Data = Data()
    ) throws -> CoreBluetoothSessionStep {
        guard !invalidated else { throw DeviceSettingSubmissionError.ConnectionUnavailable }
        guard
            let step = state.ingestDeviceSession(
                token: token,
                input: MobileSessionInputDto(
                    kind: kind, monotonicMs: at.dto, maxWriteLen: writeLimit?.dto,
                    channel: channel, bytes: bytes, service: service
                ))
        else {
            throw DeviceSettingSubmissionError.ConnectionUnavailable
        }
        defer { rescheduleTimer() }
        let immediate = kind != .tick && kind != .notification
        return try process(step, at: at, publishImmediately: immediate)
    }

    private func process(
        _ step: MobileDeviceSessionStepDto,
        at: MonotonicMilliseconds,
        publishImmediately: Bool = true
    ) throws -> CoreBluetoothSessionStep {
        guard step.session.connection.token == token,
            state.verifiedConnectionAttemptIsCurrent(token: token)
        else {
            throw DeviceSettingSubmissionError.ConnectionUnavailable
        }
        publishDeviceSessionSnapshot(step.session)
        // Phone drive only exists on a standard VESC eskate; elsewhere the snapshot cannot change.
        let supportsPhoneDrive =
            step.session.identity.map {
                $0.protocol == .vesc && $0.vehicleKind == .eskate
            } ?? true
        if supportsPhoneDrive || publishedPhoneDrive == nil {
            publishPhoneDriveSnapshot()
        }
        _ = chargeEstimator.update(
            input: MobileChargeEstimateInputDto(
                at: at.dto, snapshot: step.telemetry,
                freshness: MobileDurationDto(milliseconds: chargeEstimateFreshnessMilliseconds())
            ))
        persistVoltageSag()
        publishSettings(at: at, immediately: publishImmediately)
        if let error = step.result.error { throw CutoutSessionError(error) }
        let actions = step.result.outputs.map(SessionAction.init)
        let operations = actions.flatMap(planner.plan(action:))
        let settings =
            actions.contains(where: { $0.kind == .write && $0.operationID != nil })
            ? state.settings() : nil
        // One receipt per protocol stage; Rust aggregates stages of a delayed sequence.
        // Resolve by operation identity on every step, including notification/tick outputs.
        var pending: [PendingOperation] = []
        for action in actions {
            let planned = planner.plan(action: action)
            let receipt: WriteReceipt?
            if let drive = action.phoneDrive {
                receipt = WriteReceipt(target: .phoneDrive(drive), chunkCount: planned.count)
            } else if action.kind == .write, let operationID = action.operationID,
                let setting = settings?.settings.first(where: { $0.requestId == operationID })
            {
                receipt = WriteReceipt(
                    target: .setting(id: setting.id, operationID: operationID),
                    chunkCount: planned.count)
            } else if action.kind == .write, let operationID = action.operationID,
                state.settingReadTransportIsCurrent(
                    token: token, operationId: operationID, monotonicMs: clock.now().rawValue)
            {
                receipt = WriteReceipt(
                    target: .configRead(operationID: operationID), chunkCount: planned.count)
            } else {
                receipt = nil
            }
            if let receipt, planned.isEmpty { recordWriteTransport(receipt) }
            if let query = action.applicationQuery, planned.isEmpty {
                recordApplicationQueryTransport(query, index: 0, count: 0, disposition: .rejected)
            }
            for (index, operation) in planned.enumerated() {
                pending.append(
                    (
                        operation,
                        action.applicationQuery,
                        action.phoneDrive,
                        { [weak self] disposition in
                            guard let self else { return }
                            // Keep the native effect receipt even if its authorization has retired.
                            self.liveRecordCount += 1
                            guard !self.invalidated,
                                self.state.verifiedConnectionAttemptIsCurrent(token: self.token)
                            else { return }
                            if let query = action.applicationQuery {
                                self.recordApplicationQueryTransport(
                                    query, index: index, count: planned.count, disposition: disposition)
                            }
                            if let receipt, receipt.chunks[index] == .queued {
                                receipt.chunks[index] = disposition
                                self.recordWriteTransport(receipt)
                            }
                        }
                    ))
            }
        }
        execute(pending)
        return CoreBluetoothSessionStep(
            operations: operations,
            snapshot: TelemetrySnapshot(
                step.telemetry, chargeEstimate: ChargeEstimateState(chargeEstimator.currentState())),
            semanticTelemetry: step.telemetry,
            captureNotificationEvidence: step.captureNotificationEvidence,
            speedObservation: step.telemetry.speed.flatMap { speed in
                step.telemetry.speedObservedAtMs.map { observedAt in
                    MobileRideMapSpeedObservationDto(
                        millimetresPerSecond: speed.value.value,
                        observedAtMs: observedAt.milliseconds
                    )
                }
            },
            actions: actions,
            connectionAttempt: step.session.connection.token
        )
    }

    private func execute(_ operations: [PendingOperation]) {
        for (operation, applicationQuery, phoneDrive, onReceipt) in operations {
            guard !invalidated, state.verifiedConnectionAttemptIsCurrent(token: token) else { return }
            if waitingForSubscription != nil {
                pendingOperations.append((operation, applicationQuery, phoneDrive, onReceipt))
                if isWrite(operation) { onReceipt(.queued) }
                continue
            }
            // An already-enabled characteristic can acknowledge synchronously.
            // Install the wait before asking the native sink to subscribe.
            if case .subscribe(let channel) = operation { waitingForSubscription = channel }
            let priority: CoreBluetoothWritePriority =
                phoneDrive.map { $0.kind == .release ? .release : .drive } ?? .ordinary
            let isCurrent: () -> Bool = { [weak self] in
                guard let self, !self.invalidated,
                    self.state.verifiedConnectionAttemptIsCurrent(token: self.token)
                else { return false }
                if let phoneDrive {
                    let now = self.clock.now().rawValue
                    return now < phoneDrive.submitBeforeMs
                        && self.state.phoneDriveTransportIsCurrent(
                            token: self.token, write: phoneDrive, monotonicMs: now
                        )
                }
                if let applicationQuery {
                    let now = self.clock.now().rawValue
                    return now < applicationQuery.submitBeforeMs
                        && self.state.applicationQueryTransportIsCurrent(
                            token: self.token, queryId: applicationQuery.queryId, monotonicMs: now)
                }
                guard let operationID = self.operationID(of: operation) else { return true }
                return self.state.settingTransportIsCurrent(
                    token: self.token, operationId: operationID, monotonicMs: self.clock.now().rawValue
                )
            }
            switch operation {
            case .subscribe(let channel):
                sink?.subscribe(channel: channel)
            case .writeWithoutResponse(let channel, let bytes),
                .writeWithoutResponseWithOperationID(let channel, let bytes, _):
                guard let sink else {
                    onReceipt(.rejected)
                    break
                }
                _ = sink.writeWithoutResponse(
                    channel: channel, bytes: bytes, priority: priority, isCurrent: isCurrent, onReceipt: onReceipt)
            case .writeWithResponse(let channel, let bytes),
                .writeWithResponseWithOperationID(let channel, let bytes, _):
                guard let sink else {
                    onReceipt(.rejected)
                    break
                }
                _ = sink.writeWithResponse(
                    channel: channel, bytes: bytes, priority: priority, isCurrent: isCurrent, onReceipt: onReceipt)
            case .disconnect:
                sink?.disconnect()
            }
            liveRecordCount += 1
        }
    }

    private func rejectPendingOperations() {
        let cancelled = pendingOperations
        pendingOperations.removeAll()
        for (operation, _, _, onReceipt) in cancelled {
            if isWrite(operation) { onReceipt(.cancelled) }
        }
    }

    private func isWrite(_ operation: CoreBluetoothPlannedOperation) -> Bool {
        switch operation {
        case .writeWithoutResponse, .writeWithoutResponseWithOperationID,
            .writeWithResponse, .writeWithResponseWithOperationID:
            return true
        case .subscribe, .disconnect:
            return false
        }
    }

    private func operationID(of operation: CoreBluetoothPlannedOperation) -> UInt64? {
        switch operation {
        case .writeWithoutResponseWithOperationID(_, _, let operationID),
            .writeWithResponseWithOperationID(_, _, let operationID):
            return operationID
        case .subscribe, .writeWithoutResponse, .writeWithResponse, .disconnect:
            return nil
        }
    }

    private func publishPhoneDriveSnapshot() {
        let snapshot = state.phoneDriveSnapshot()
        guard snapshot != publishedPhoneDrive else { return }
        publishedPhoneDrive = snapshot
        onPhoneDriveSnapshotChange?(snapshot)
    }

    private func publishDeviceSessionSnapshot(_ published: MobileDeviceSessionSnapshotDto? = nil) {
        let snapshot = published ?? state.deviceSessionSnapshot()
        guard snapshot.connection.token == token, snapshot != publishedDeviceSession else { return }
        publishedDeviceSession = snapshot
        onDeviceSessionSnapshotChange?(snapshot)
    }

    private func recordApplicationQueryTransport(
        _ query: MobileApplicationQueryWriteDto, index: Int, count: Int,
        disposition: CoreBluetoothWriteDisposition
    ) {
        guard let fragmentIndex = UInt16(exactly: index), let fragmentCount = UInt16(exactly: count) else { return }
        _ = state.markApplicationQueryTransport(
            token: token, queryId: query.queryId, fragmentIndex: fragmentIndex, fragmentCount: fragmentCount,
            status: disposition.applicationQueryTransportStatus, monotonicMs: clock.now().rawValue
        )
        publishDeviceSessionSnapshot()
        rescheduleTimer()
    }

    private func recordWriteTransport(
        _ receipt: WriteReceipt
    ) {
        let status = receipt.disposition.settingTransportStatus
        let accepted: Bool
        switch receipt.target {
        case .setting(let id, let operationID):
            accepted = state.markSettingTransport(
                token: token, id: id, requestId: operationID,
                status: status, monotonicMs: clock.now().rawValue)
        case .phoneDrive(let write):
            accepted = state.markPhoneDriveTransport(
                token: token, write: write, status: receipt.disposition.phoneDriveTransportStatus,
                monotonicMs: clock.now().rawValue
            )
        case .configRead(let operationID):
            accepted = state.markSettingReadTransport(
                token: token, operationId: operationID,
                status: status, monotonicMs: clock.now().rawValue)
        }
        guard accepted else { return }
        publishPhoneDriveSnapshot()
        publishSettings(at: clock.now(), immediately: true)
        rescheduleTimer()
    }

    private func cancelTimer() {
        timer?.cancel()
        timer = nil
        scheduledWakeupAt = nil
    }

    private func rescheduleTimer() {
        guard !invalidated else { return }
        let canPoll = waitingForSubscription == nil && sink?.canSubmitWithoutResponse() == true
        guard let wakeupAt = state.deviceSessionNextWakeupAt(token: token, canPoll: canPoll) else {
            cancelTimer()
            return
        }
        guard scheduledWakeupAt != wakeupAt else { return }
        cancelTimer()
        let now = clock.now().rawValue
        let delay = wakeupAt > now ? wakeupAt - now : 0
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now() + .milliseconds(Int(clamping: delay)))
        timer.setEventHandler { [weak self] in
            guard let self, self.scheduledWakeupAt == wakeupAt else { return }
            self.handleTimer()
        }
        self.timer = timer
        scheduledWakeupAt = wakeupAt
        timer.resume()
    }

    func handleTimer() {
        cancelTimer()
        guard !invalidated else { return }
        guard state.verifiedConnectionAttemptIsCurrent(token: token) else {
            invalidate()
            return
        }
        defer { rescheduleTimer() }
        // Confirmation and queue authorization deadlines advance even under backpressure.
        let now = clock.now()
        advancePhoneDrive(at: now)
        _ = state.tickSettingTransport(token: token, monotonicMs: now.rawValue)
        _ = state.tickApplicationQueryTransport(token: token, monotonicMs: now.rawValue)
        publishDeviceSessionSnapshot()
        publishSettings(at: now, immediately: false)
        guard waitingForSubscription == nil, sink?.canSubmitWithoutResponse() == true else { return }
        do {
            _ = try handleTick(at: now)
        } catch {
            Self.logger.error(
                "Failed to handle device session timer tick: \(error.localizedDescription, privacy: .public)")
        }
    }

    private func publishSettings(at: MonotonicMilliseconds, immediately: Bool) {
        guard presentationActive else { return }
        guard immediately || lastSettingsReadAt.map({ at.elapsed(since: $0).rawValue >= 1_000 }) != false else {
            return
        }
        lastSettingsReadAt = at
        let value = state.settings()
        guard value.connection.token == token, value != publishedSettings else { return }
        publishedSettings = value
        onSettingsChange?(value)
    }

    private func persistVoltageSag(force: Bool = false) {
        guard let model = chargeEstimator.voltageSagModelForPersistence(force: force),
            voltageSagStore.save(model, for: token.platformIdentifier)
        else { return }
        _ = chargeEstimator.markVoltageSagModelPersisted(observations: model.observations)
    }
}
