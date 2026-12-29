import CutoutMobile
import CutoutMobileFFI
import Foundation
import Observation

/// Presentation of a writer-owned artifact, not a second capture store.
/// Relaunch history must come from Rust storage; this is only the live callback projection.
struct CaptureArtifact: Identifiable, Equatable {
    enum Outcome: Equatable {
        case saved
        case storedWithoutExport
        case incomplete(droppedMessages: UInt64)
        case integrityUnknown
        case failed
    }

    let id: CaptureGeneration
    let fileURL: URL?
    let startedAt: Date
    let device: CaptureDeviceIdentity?
    let isUserInitiated: Bool
    let progress: CaptureProgress?
    let outcome: Outcome
    var submissionSource: MobileCaptureSubmissionSourceDto? = nil
}

struct CaptureDeviceIdentity: Equatable {
    let platformIdentifier: String
    let title: String
    let advertisedName: String?

    init(platformIdentifier: String, title: String, advertisedName: String? = nil) {
        self.platformIdentifier = platformIdentifier
        self.title = title
        self.advertisedName = advertisedName
    }

    init(row: DevicePickerRow) {
        platformIdentifier = row.id
        title = row.title
        advertisedName = row.advertisedName
    }
}

/// App-retained presentation. Only the session's typed writer events establish
/// recording and terminal outcomes; view navigation has no lifecycle effect.
@MainActor
@Observable
final class CaptureFeatureModel {
    @ObservationIgnored let sessionState: CutoutSessionStateHandle
    @ObservationIgnored private let flushOperation: @MainActor () async -> Bool
    @ObservationIgnored private let finishOperation: @MainActor () async -> Bool
    @ObservationIgnored private let changeCaptureLabel:
        (CaptureGeneration, MobileCaptureLabelActionDto) throws -> [MobileCaptureLabelDto]
    @ObservationIgnored private let saveSettingsObservation:
        (CaptureGeneration, MobileCaptureSettingsDraftDto) async throws -> MobileCaptureSettingsObservationDto
    @ObservationIgnored private let readSettingsReadback:
        (CaptureGeneration, [MobileCaptureResearchReadbackRequestDto]) async throws ->
            [MobileCaptureResearchReadbackDto]
    @ObservationIgnored private let readSettingsObservations:
        (CaptureGeneration) throws -> [MobileCaptureSettingsObservationDto]
    let researchDraft = CaptureResearchDraft()
    private(set) var settingsObservations: [MobileCaptureSettingsObservationDto] = []
    private(set) var settingsError: String?
    @ObservationIgnored private var inFlightFinish: (generation: CaptureGeneration, task: Task<Bool, Never>)?

    init(
        sessionState: CutoutSessionStateHandle,
        flush: @escaping @MainActor () async -> Bool = { false },
        finish: @escaping @MainActor () async -> Bool = { false },
        changeCaptureLabel:
            @escaping (CaptureGeneration, MobileCaptureLabelActionDto) throws ->
            [MobileCaptureLabelDto] = { _, _ in
                throw MobileCaptureAnnotationError.NotRecording
            },
        saveSettingsObservation:
            @escaping (CaptureGeneration, MobileCaptureSettingsDraftDto) async throws ->
            MobileCaptureSettingsObservationDto = { _, _ in throw MobileCaptureResearchError.NotRecording },
        readSettingsObservations: @escaping (CaptureGeneration) throws -> [MobileCaptureSettingsObservationDto] = { _ in
            []
        },
        readSettingsReadback:
            @escaping (CaptureGeneration, [MobileCaptureResearchReadbackRequestDto]) async throws ->
            [MobileCaptureResearchReadbackDto] = { _, _ in [] }
    ) {
        self.sessionState = sessionState
        flushOperation = flush
        finishOperation = finish
        self.changeCaptureLabel = changeCaptureLabel
        self.saveSettingsObservation = saveSettingsObservation
        self.readSettingsObservations = readSettingsObservations
        self.readSettingsReadback = readSettingsReadback
    }

    var lifecycle: MobileCaptureLifecycleSnapshotDto {
        access(keyPath: \.lifecycle)
        return sessionState.captureLifecycleSnapshot()
    }

    private func invalidateLifecycle() {
        withMutation(keyPath: \.lifecycle) {}
    }

    private var recordingStatus: CaptureStatus?
    private var presentedGeneration: CaptureGeneration?
    private(set) var progress: CaptureProgress?
    private(set) var activeLabels = Set<CaptureQuickLabel>()
    private(set) var annotationError: MobileCaptureAnnotationError?
    private(set) var deviceKind: String?
    private(set) var device: CaptureDeviceIdentity?
    private(set) var fileName: String?
    private(set) var notificationCount = 0
    private(set) var label: String?
    private(set) var completed: [CaptureArtifact] = []

    private static func latestGeneration(in snapshot: MobileCaptureLifecycleSnapshotDto) -> CaptureGeneration? {
        snapshot.attempt.map { CaptureGeneration(rawValue: $0.generation.value) }
    }

    private func status(in snapshot: MobileCaptureLifecycleSnapshotDto) -> CaptureStatus? {
        let latest = Self.latestGeneration(in: snapshot)
        // A rejected startup belongs to the setup error, not to the previous artifact.
        if snapshot.attempt?.stage == .failed, latest != presentedGeneration,
            let recordingStatus
        {
            return recordingStatus
        }
        switch snapshot.attempt?.stage {
        case .failed, .saveFailed: return .failed
        case .saved: return fileName.map { .saved(fileName: $0) } ?? .stored
        case .starting, .recording, .saving, .finalizing, nil: return recordingStatus
        }
    }

    var latestGeneration: CaptureGeneration? { Self.latestGeneration(in: lifecycle) }
    var activeGeneration: CaptureGeneration? {
        lifecycle.activeGeneration.map { CaptureGeneration(rawValue: $0.value) }
    }
    var isFinishing: Bool { lifecycle.isFinishing }
    var isManualCapture: Bool {
        let snapshot = lifecycle
        return snapshot.attempt?.origin == .manual && snapshot.activeGeneration != nil
    }
    var isUserInitiated: Bool { lifecycle.attempt?.origin == .manual }
    var status: CaptureStatus? {
        access(keyPath: \.status)
        return status(in: sessionState.captureLifecycleSnapshot())
    }

    var recordingSummary: String {
        let snapshot = lifecycle
        if status(in: snapshot) == .failed { return localizedAppText("captures.save_failed") }
        if snapshot.isFinishing { return localizedAppText("captures.saving") }
        return localizedAppText(notificationCount > 0 ? "captures.receiving" : "captures.waiting")
    }

    var canAnnotate: Bool {
        let snapshot = lifecycle
        return snapshot.activeGeneration != nil && !snapshot.isFinishing
    }

    private struct StartContext {
        let device: CaptureDeviceIdentity?
        let description: String?
        var isUserInitiated = false
    }
    @ObservationIgnored private var pendingStart: StartContext?
    @ObservationIgnored private var acceptedStarts: [CaptureGeneration: StartContext] = [:]

    /// Stages presentation metadata only. The session's Rust owner admits the operation.
    func requestStart(device: CaptureDeviceIdentity?, description: String?, operation: () -> Bool) -> Bool {
        let previousGeneration = sessionState.captureLifecycleSnapshot().attempt?.generation.value
        pendingStart = StartContext(device: device, description: description)
        let accepted = operation()
        if accepted, var context = pendingStart,
            let attempt = sessionState.captureLifecycleSnapshot().attempt,
            attempt.generation.value != previousGeneration
        {
            context.isUserInitiated = attempt.origin == .manual
            acceptedStarts[CaptureGeneration(rawValue: attempt.generation.value)] = context
        }
        pendingStart = nil
        invalidateLifecycle()
        return accepted
    }

    @ObservationIgnored private var recordings: [CaptureGeneration: Recording] = [:]

    private struct Recording {
        let requestedFileURL: URL
        let startedAt: Date
        var device: CaptureDeviceIdentity?
        let isUserInitiated: Bool
        var progress: CaptureProgress?
    }

    func updateDevice(_ row: DevicePickerRow) {
        guard device?.platformIdentifier == row.id else { return }
        device = CaptureDeviceIdentity(row: row)
        if let generation = activeGeneration { recordings[generation]?.device = device }
    }

    private func resetRecordingPresentation() {
        recordingStatus = nil
        progress = nil
        annotationError = nil
        activeLabels.removeAll()
        settingsObservations.removeAll()
        researchDraft.reset()
        settingsError = nil
        fileName = nil
        notificationCount = 0
        label = nil
        deviceKind = nil
        device = nil
    }

    func refreshSettingsObservations() {
        guard let generation = activeGeneration else { return }
        do {
            settingsObservations = try readSettingsObservations(generation)
            settingsError = nil
        } catch { settingsError = localizedAppText("capture.settings.load_error") }
    }

    func settingsReadback(requests: [MobileCaptureResearchReadbackRequestDto]) async throws
        -> [MobileCaptureResearchReadbackDto]
    {
        guard let generation = activeGeneration else { throw MobileCaptureResearchError.NotRecording }
        let result = try await readSettingsReadback(generation, requests)
        guard activeGeneration == generation else { throw MobileCaptureResearchError.NotRecording }
        return result
    }

    func recordSettingsObservation(_ draft: MobileCaptureSettingsDraftDto) async throws {
        let snapshot = lifecycle
        guard let generation = snapshot.activeGeneration.map({ CaptureGeneration(rawValue: $0.value) }),
            !snapshot.isFinishing
        else {
            throw MobileCaptureResearchError.NotRecording
        }
        let saved = try await saveSettingsObservation(generation, draft)
        guard activeGeneration == generation else { return }
        settingsObservations.append(saved)
        settingsError = nil
    }

    func startLabel(_ next: CaptureQuickLabel) {
        guard !activeLabels.contains(next), changeLabel(.start(label: next.domainLabel)) else { return }
        label = next.title
        recordingStatus = .labelStarted(label: next.title, notificationCount: notificationCount, fileName: fileName)
    }

    func stopLabel(_ previous: CaptureQuickLabel) {
        guard activeLabels.contains(previous), changeLabel(.stop(label: previous.domainLabel)) else { return }
        label = previous.title
        recordingStatus = .labelStopped(label: previous.title, notificationCount: notificationCount, fileName: fileName)
    }

    private func changeLabel(_ action: MobileCaptureLabelActionDto) -> Bool {
        let snapshot = lifecycle
        guard let generation = snapshot.activeGeneration.map({ CaptureGeneration(rawValue: $0.value) }),
            !snapshot.isFinishing
        else {
            return false
        }
        do {
            let active = try changeCaptureLabel(generation, action)
            activeLabels = Set(CaptureQuickLabel.allCases.filter { active.contains($0.domainLabel) })
            annotationError = nil
            return true
        } catch {
            annotationError = error as? MobileCaptureAnnotationError ?? .WriterFailed
            return false
        }
    }

    var annotationErrorText: String? {
        switch annotationError {
        case .CapacityReached: localizedAppText("captures.labels_full")
        case .NotRecording: localizedAppText("captures.labels_not_recording")
        case .AdmissionLost, .WriterFailed: localizedAppText("captures.labels_failed")
        case nil: nil
        }
    }

    func dismissAnnotationError() {
        annotationError = nil
    }

    func clearLabels() {
        // The writer closes persisted intervals at finalization. This resets only the projection.
        activeLabels.removeAll()
        annotationError = nil
    }

    func flush() async -> Bool {
        let flushed = await flushOperation()
        invalidateLifecycle()
        return flushed
    }

    func finish() async -> Bool {
        let snapshot = lifecycle
        guard let active = snapshot.activeGeneration else { return false }
        let generation = CaptureGeneration(rawValue: active.value)
        if let inFlightFinish, inFlightFinish.generation == generation {
            return await inFlightFinish.task.value
        }
        guard snapshot.finishAvailability != .unavailable else { return false }

        let task = Task { @MainActor in await finishOperation() }
        inFlightFinish = (generation: generation, task: task)
        let succeeded = await task.value
        let latest = sessionState.captureLifecycleSnapshot()
        invalidateLifecycle()

        guard inFlightFinish?.generation == generation else { return false }
        inFlightFinish = nil
        return succeeded && latest.attempt?.generation.value == generation.rawValue
    }

    func apply(_ event: CaptureEvent) {
        switch event {
        case .lifecycle:
            // Progress changes writer counters without changing the recording summary.
            invalidateLifecycle()
            if sessionState.captureLifecycleSnapshot().attempt?.stage != .recording {
                withMutation(keyPath: \.status) {}
            }
        case .started(let generation, let fileURL):
            let snapshot = lifecycle
            let context = acceptedStarts.removeValue(forKey: generation)
            let isCurrent = generation == snapshot.activeGeneration.map({ CaptureGeneration(rawValue: $0.value) })
            guard isCurrent || context != nil else { return }
            let resolvedContext = isCurrent ? (context ?? pendingStart) : context
            let startedAsManual =
                isCurrent ? (snapshot.attempt?.origin == .manual) : (resolvedContext?.isUserInitiated ?? false)
            recordings[generation] = Recording(
                requestedFileURL: fileURL, startedAt: .now, device: resolvedContext?.device,
                isUserInitiated: startedAsManual
            )
            guard isCurrent else { return }
            resetRecordingPresentation()
            presentedGeneration = generation
            device = resolvedContext?.device
            deviceKind = resolvedContext?.description
            pendingStart = nil
            fileName = fileURL.lastPathComponent
            notificationCount = 0
            progress = nil
            label = nil
            clearLabels()
            recordingStatus = .recordingLocally(fileName: fileURL.lastPathComponent)
        case .notificationRecorded(let generation):
            guard generation == activeGeneration else { return }
            notificationCount += 1
            updateRecordingStatus()
        case .progress(let generation, let progress):
            guard generation == activeGeneration else { return }
            self.progress = progress
            recordings[generation]?.progress = progress
            recordings[generation]?.device = device
            notificationCount = Int(clamping: progress.notificationCount)
            updateRecordingStatus()
        case .finished(let generation, let fileURL, let artifactId):
            complete(
                generation, outcome: .saved, fileURL: fileURL,
                submissionSource: artifactId.map { .recordedArtifact(id: $0) }
            )
        case .databaseFinished(let generation, let outcome):
            guard case .databaseFinished(let liveCaptureId, let integrity, let jsonlExport, _) = outcome else { return }
            let artifact: MobileSavedCaptureArtifactDto?
            switch jsonlExport {
            case .available(let saved): artifact = saved
            case .notAttempted, .failed: artifact = nil
            }
            let captureOutcome: CaptureArtifact.Outcome
            switch integrity {
            case .complete:
                captureOutcome = artifact == nil ? .storedWithoutExport : .saved
            case .incomplete(let droppedMessages):
                captureOutcome = .incomplete(droppedMessages: droppedMessages)
            case .unknown:
                captureOutcome = .integrityUnknown
            }
            complete(
                generation,
                outcome: captureOutcome,
                fileURL: artifact.map { URL(fileURLWithPath: $0.path) },
                submissionSource: .liveCapture(id: liveCaptureId)
            )
        case .failed(let generation):
            complete(generation, outcome: .failed, fileURL: nil, preserveRequestedFile: true)
        }
    }

    private func updateRecordingStatus() {
        let next = CaptureStatus.recording(label: label, notificationCount: notificationCount, fileName: fileName)
        if recordingStatus != next { recordingStatus = next }
    }

    private func complete(
        _ generation: CaptureGeneration,
        outcome: CaptureArtifact.Outcome,
        fileURL: URL?,
        submissionSource: MobileCaptureSubmissionSourceDto? = nil,
        preserveRequestedFile: Bool = false
    ) {
        acceptedStarts.removeValue(forKey: generation)
        if let recording = recordings.removeValue(forKey: generation) {
            completed.insert(
                CaptureArtifact(
                    id: generation,
                    fileURL: fileURL ?? (preserveRequestedFile ? recording.requestedFileURL : nil),
                    startedAt: recording.startedAt,
                    device: recording.device, isUserInitiated: recording.isUserInitiated,
                    progress: recording.progress, outcome: outcome, submissionSource: submissionSource
                ), at: 0)
        }
        guard generation == presentedGeneration, generation == latestGeneration else { return }
        if outcome == .failed {
            recordingStatus = .failed
        } else {
            fileName = fileURL?.lastPathComponent
            recordingStatus = fileURL.map { .saved(fileName: $0.lastPathComponent) } ?? .stored
        }
        // Finish admission stays closed until an accepted new recording starts.
        clearLabels()
    }
}

/// Presentation and off-main calls only; Rust owns history, completeness and export contents.
@MainActor
@Observable
final class CaptureLibraryModel {
    typealias Query = @Sendable (MobileLiveCaptureHistoryCursorDto?) async throws -> MobileLiveCaptureHistoryPageDto
    @ObservationIgnored private let query: Query

    init(
        query: @escaping Query = { cursor in
            let database = try await RustPersistenceStore.open()
            return try await Task.detached(priority: .userInitiated) {
                try database.captureLibraryPage(cursor: cursor)
            }.value
        }
    ) {
        self.query = query
    }

    func presentationState(for capture: MobileLiveCaptureHistoryEntryDto) -> MobileCaptureHistoryPresentationStateDto {
        captureHistoryPresentationState(interrupted: capture.interrupted, integrity: capture.integrity)
    }

    @ObservationIgnored private let owner = MobileLiveCaptureHistoryClient()
    private var history: MobileLiveCaptureHistoryUpdateDto?

    var captures: [MobileLiveCaptureHistoryEntryDto] { history?.captures ?? [] }
    var error: String? { history?.historyError }
    var hasMore: Bool { history?.nextCursor != nil }
    var isLoading: Bool {
        access(keyPath: \.isLoading)
        return owner.isLoading()
    }

    func refresh() async { await load(reset: true) }

    func loadMore() async { await load(reset: false) }

    private func load(reset: Bool) async {
        var decision = withMutation(keyPath: \.isLoading) {
            owner.beginPage(reset: reset)
        }
        while let request = decision.request {
            let result: Result<MobileLiveCaptureHistoryPageDto, Error>
            do {
                result = .success(try await query(decision.cursor))
            } catch {
                result = .failure(error)
            }
            decision = withMutation(keyPath: \.isLoading) {
                let update: MobileLiveCaptureHistoryUpdateDto?
                switch result {
                case .success(let page):
                    update = owner.completeSuccess(request: request, cursor: decision.cursor, page: page)
                case .failure(let failure):
                    update = owner.completeFailure(
                        request: request, cursor: decision.cursor, message: failure.localizedDescription)
                }
                if let update { history = update }
                return owner.takePendingRefresh()
            }
        }
    }
}

@MainActor
@Observable
final class CaptureExportModel {
    typealias SourceExport = @MainActor (URL) async throws -> URL
    typealias CaptureExport = @MainActor (String) async throws -> URL
    typealias RecordedCaptureExport = @MainActor (String, URL?) async throws -> URL
    typealias StaleExportCleanup = @MainActor () async -> Void

    private(set) var fileURL: URL?
    private(set) var isExporting = false
    private(set) var error: String?
    private let sourceExport: SourceExport
    private let captureExport: CaptureExport
    private let recordedCaptureExport: RecordedCaptureExport
    private let staleExportCleanup: StaleExportCleanup
    private var exportGeneration: UInt64 = 0

    init(
        sourceExport: SourceExport? = nil,
        captureExport: CaptureExport? = nil,
        recordedCaptureExport: RecordedCaptureExport? = nil,
        staleExportCleanup: StaleExportCleanup? = nil
    ) {
        self.sourceExport = sourceExport ?? Self.exportSourceFile
        self.captureExport = captureExport ?? Self.exportDatabaseCapture
        self.recordedCaptureExport = recordedCaptureExport ?? Self.exportDatabaseRecordedCapture
        self.staleExportCleanup =
            staleExportCleanup ?? {
                await RustPersistenceStore.deduplicateManagedCaptureFiles()
            }
    }

    func export(source: URL) async {
        guard !isExporting, fileURL == nil else { return }
        isExporting = true
        let generation = exportGeneration
        error = nil
        defer { isExporting = false }
        do {
            let exported = try await sourceExport(source)
            guard generation == exportGeneration else {
                await staleExportCleanup()
                return
            }
            fileURL = exported
        } catch {
            guard generation == exportGeneration else { return }
            self.error = error.localizedDescription
        }
    }

    func export(id: String) async {
        guard !isExporting, fileURL == nil else { return }
        isExporting = true
        let generation = exportGeneration
        error = nil
        defer { isExporting = false }
        do {
            let exported = try await captureExport(id)
            guard generation == exportGeneration else {
                await staleExportCleanup()
                return
            }
            fileURL = exported
        } catch {
            guard generation == exportGeneration else { return }
            self.error = error.localizedDescription
        }
    }

    func export(recordedArtifactID: String, fallbackSource: URL?) async {
        guard !isExporting, fileURL == nil else { return }
        isExporting = true
        let generation = exportGeneration
        error = nil
        defer { isExporting = false }
        do {
            let exported = try await recordedCaptureExport(recordedArtifactID, fallbackSource)
            guard generation == exportGeneration else {
                await staleExportCleanup()
                return
            }
            fileURL = exported
        } catch MobileRideDatabaseError.CapturePayloadUnavailable {
            guard generation == exportGeneration else { return }
            self.error = localizedAppText("captures.file_unavailable")
        } catch {
            guard generation == exportGeneration else { return }
            self.error = error.localizedDescription
        }
    }

    func invalidate() {
        exportGeneration &+= 1
        fileURL = nil
        error = nil
    }

    private static func exportSourceFile(_ source: URL) async throws -> URL {
        let result = try await Task.detached(priority: .userInitiated) {
            let directory = FileManager.default.temporaryDirectory.appendingPathComponent(
                "CaptureExports", isDirectory: true)
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            let ext = source.pathExtension == "pevcap" ? "pevcap" : "jsonl"
            let destination = directory.appendingPathComponent("capture-\(UUID().uuidString).\(ext)")
            try FileManager.default.copyItem(at: source, to: destination)
            return destination
        }.value
        return result
    }

    private static func exportDatabaseCapture(_ id: String) async throws -> URL {
        let database = try await RustPersistenceStore.open()
        let result = try await Task.detached(priority: .userInitiated) {
            let directory = FileManager.default.temporaryDirectory.appendingPathComponent(
                "CaptureExports", isDirectory: true)
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            let path = directory.appendingPathComponent("capture-\(UUID().uuidString).jsonl").path
            return try database.exportLiveCapture(liveCaptureId: id, path: path)
        }.value
        return URL(fileURLWithPath: result.path)
    }

    private static func exportDatabaseRecordedCapture(_ id: String, fallbackSource: URL?) async throws -> URL {
        let database = try await RustPersistenceStore.open()
        return try await Task.detached(priority: .userInitiated) {
            let directory = FileManager.default.temporaryDirectory.appendingPathComponent(
                "CaptureExports", isDirectory: true)
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            let destination = directory.appendingPathComponent("capture-\(UUID().uuidString).jsonl")
            do {
                let result = try database.exportRecordedCapture(artifactId: id, path: destination.path)
                return URL(fileURLWithPath: result.path)
            } catch MobileRideDatabaseError.PevcapCaptureNotFound {
                guard let fallbackSource,
                    FileManager.default.fileExists(atPath: fallbackSource.path)
                else {
                    throw MobileRideDatabaseError.PevcapCaptureNotFound
                }
                try FileManager.default.copyItem(at: fallbackSource, to: destination)
                return destination
            }
        }.value
    }
}
