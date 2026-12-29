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

    init(dto: MobileCaptureDeviceIdentityDto) {
        platformIdentifier = dto.platformIdentifier
        title = dto.title
        advertisedName = dto.advertisedName
    }

    var dto: MobileCaptureDeviceIdentityDto {
        MobileCaptureDeviceIdentityDto(
            platformIdentifier: platformIdentifier,
            title: title,
            advertisedName: advertisedName
        )
    }
}

/// App-retained presentation. Rust owns capture lifecycle, live metadata, active label
/// projection, and completed-artifact ordering; Swift holds only framework handles and
/// transient screen-only state.
@MainActor
@Observable
final class CaptureFeatureModel {
    @ObservationIgnored let sessionState: CutoutSessionStateHandle
    @ObservationIgnored private let owner: MobileCaptureFeatureOwner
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
        owner = MobileCaptureFeatureOwner(sessionState: sessionState)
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

    private var projection: MobileCaptureFeatureSnapshotDto {
        access(keyPath: \.projection)
        return owner.snapshot()
    }

    private func invalidateLifecycle() {
        withMutation(keyPath: \.lifecycle) {}
    }

    private func invalidateProjection() {
        withMutation(keyPath: \.projection) {}
    }

    private static func latestGeneration(in snapshot: MobileCaptureLifecycleSnapshotDto) -> CaptureGeneration? {
        snapshot.attempt.map { CaptureGeneration(rawValue: $0.generation.value) }
    }

    private static func labelTitle(for dto: MobileCaptureLabelDto) -> String {
        CaptureQuickLabel.allCases.first { $0.domainLabel == dto }?.title ?? captureLabelSlug(label: dto)
    }

    private static func captureStatus(from dto: MobileCaptureRecordingStatusDto) -> CaptureStatus {
        switch dto {
        case .recordingLocally(let fileName):
            .recordingLocally(fileName: fileName)
        case .recording(let label, let notificationCount, let fileName):
            .recording(
                label: label.map(labelTitle(for:)),
                notificationCount: Int(clamping: notificationCount),
                fileName: fileName
            )
        case .labelStarted(let label, let notificationCount, let fileName):
            .labelStarted(
                label: labelTitle(for: label),
                notificationCount: Int(clamping: notificationCount),
                fileName: fileName
            )
        case .labelStopped(let label, let notificationCount, let fileName):
            .labelStopped(
                label: labelTitle(for: label),
                notificationCount: Int(clamping: notificationCount),
                fileName: fileName
            )
        case .saved(let fileName):
            .saved(fileName: fileName)
        case .stored:
            .stored
        case .failed:
            .failed
        }
    }

    private static func captureProgress(from dto: MobileCaptureProgressDto) -> CaptureProgress {
        CaptureProgress(
            elapsedMilliseconds: dto.elapsedMilliseconds,
            notificationCount: dto.notificationCount,
            fileSizeBytes: dto.fileSizeBytes,
            queuedMessageCount: dto.queuedMessageCount,
            writerError: dto.writerError,
            writerFailed: dto.writerFailed,
            droppedMessageCount: dto.droppedMessageCount
        )
    }

    private static func progressDTO(from progress: CaptureProgress) -> MobileCaptureProgressDto {
        MobileCaptureProgressDto(
            elapsedMilliseconds: progress.elapsedMilliseconds,
            notificationCount: progress.notificationCount,
            fileSizeBytes: progress.fileSizeBytes,
            queuedMessageCount: progress.queuedMessageCount,
            writerError: progress.writerError,
            writerFailed: progress.writerFailed,
            droppedMessageCount: progress.droppedMessageCount
        )
    }

    private static func captureArtifact(from dto: MobileCaptureCompletedArtifactDto) -> CaptureArtifact {
        let outcome: CaptureArtifact.Outcome =
            switch dto.outcome {
            case .saved: .saved
            case .storedWithoutExport: .storedWithoutExport
            case .incomplete(let droppedMessages): .incomplete(droppedMessages: droppedMessages)
            case .integrityUnknown: .integrityUnknown
            case .failed: .failed
            }
        return CaptureArtifact(
            id: CaptureGeneration(rawValue: dto.generation.value),
            fileURL: dto.filePath.map { URL(fileURLWithPath: $0) },
            startedAt: Date(timeIntervalSince1970: Double(dto.startedAtUnixMs) / 1_000),
            device: dto.device.map(CaptureDeviceIdentity.init(dto:)),
            isUserInitiated: dto.isUserInitiated,
            progress: dto.progress.map(captureProgress(from:)),
            outcome: outcome,
            submissionSource: dto.submissionSource
        )
    }

    var progress: CaptureProgress? { projection.progress.map(Self.captureProgress(from:)) }
    var activeLabels: Set<CaptureQuickLabel> {
        let labels = projection.activeLabels
        return Set(CaptureQuickLabel.allCases.filter { labels.contains($0.domainLabel) })
    }
    var annotationError: MobileCaptureAnnotationError? { projection.annotationError }
    var deviceKind: String? { projection.deviceKind }
    var device: CaptureDeviceIdentity? { projection.device.map(CaptureDeviceIdentity.init(dto:)) }
    var fileName: String? { projection.fileName }
    var notificationCount: Int { Int(clamping: projection.notificationCount) }
    var label: String? { projection.label.map(Self.labelTitle(for:)) }
    var completed: [CaptureArtifact] { projection.completed.map(Self.captureArtifact(from:)) }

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
        return owner.snapshot().status.map(Self.captureStatus(from:))
    }

    var recordingSummary: String {
        switch projection.recordingSummary {
        case .saveFailed: localizedAppText("captures.save_failed")
        case .saving: localizedAppText("captures.saving")
        case .receiving: localizedAppText("captures.receiving")
        case .waiting: localizedAppText("captures.waiting")
        }
    }

    var canAnnotate: Bool { projection.canAnnotate }

    /// Stages presentation metadata only. The session's Rust owner admits the operation.
    func requestStart(device: CaptureDeviceIdentity?, description: String?, operation: () -> Bool) -> Bool {
        let previousGeneration = owner.stagePendingStart(device: device?.dto, description: description)
        let accepted = operation()
        owner.finishPendingStart(accepted: accepted, previousGeneration: previousGeneration)
        invalidateLifecycle()
        invalidateProjection()
        return accepted
    }

    func updateDevice(_ row: DevicePickerRow) {
        if owner.updateDevice(device: CaptureDeviceIdentity(row: row).dto) {
            invalidateProjection()
        }
    }

    private func resetResearchDraftState() {
        settingsObservations.removeAll()
        researchDraft.reset()
        settingsError = nil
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
        changeLabel(.start(label: next.domainLabel))
    }

    func stopLabel(_ previous: CaptureQuickLabel) {
        changeLabel(.stop(label: previous.domainLabel))
    }

    private func changeLabel(_ action: MobileCaptureLabelActionDto) {
        guard let generation = owner.admitLabelAction(action: action) else { return }
        do {
            let active = try changeCaptureLabel(CaptureGeneration(rawValue: generation.value), action)
            _ = owner.recordLabelChangeSucceeded(
                generation: generation,
                action: action,
                activeLabels: active
            )
        } catch {
            let annotationError = error as? MobileCaptureAnnotationError ?? .WriterFailed
            _ = owner.recordLabelChangeFailed(generation: generation, error: annotationError)
        }
        invalidateProjection()
        withMutation(keyPath: \.status) {}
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
        owner.dismissAnnotationError()
        invalidateProjection()
    }

    func clearLabels() {
        // The writer closes persisted intervals at finalization. This resets only the projection.
        owner.clearLabels()
        invalidateProjection()
    }

    func flush() async -> Bool {
        let flushed = await flushOperation()
        invalidateLifecycle()
        invalidateProjection()
        withMutation(keyPath: \.status) {}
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
        invalidateProjection()
        withMutation(keyPath: \.status) {}

        guard inFlightFinish?.generation == generation else { return false }
        inFlightFinish = nil
        return succeeded && latest.attempt?.generation.value == generation.rawValue
    }

    func apply(_ event: CaptureEvent) {
        switch event {
        case .lifecycle:
            // Progress changes writer counters without changing the recording summary.
            invalidateLifecycle()
            invalidateProjection()
            if sessionState.captureLifecycleSnapshot().attempt?.stage != .recording {
                withMutation(keyPath: \.status) {}
            }
        case .started(let generation, let fileURL):
            let becameCurrent = owner.applyStarted(generation: generation.dto, filePath: fileURL.path)
            if becameCurrent {
                resetResearchDraftState()
            }
            invalidateProjection()
            withMutation(keyPath: \.status) {}
        case .notificationRecorded(let generation):
            if owner.applyNotificationRecorded(generation: generation.dto) {
                invalidateProjection()
                withMutation(keyPath: \.status) {}
            }
        case .progress(let generation, let progress):
            let previousStatus = owner.snapshot().status
            if owner.applyProgress(generation: generation.dto, progress: Self.progressDTO(from: progress)) {
                invalidateProjection()
                if owner.snapshot().status != previousStatus {
                    withMutation(keyPath: \.status) {}
                }
            }
        case .finished(let generation, let fileURL, let artifactId):
            if owner.applyFinished(generation: generation.dto, filePath: fileURL.path, artifactId: artifactId) {
                invalidateProjection()
                withMutation(keyPath: \.status) {}
            }
        case .databaseFinished(let generation, let outcome):
            if owner.applyDatabaseFinished(generation: generation.dto, outcome: outcome) {
                invalidateProjection()
                withMutation(keyPath: \.status) {}
            }
        case .failed(let generation):
            if owner.applyFailed(generation: generation.dto) {
                invalidateProjection()
                withMutation(keyPath: \.status) {}
            }
        }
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
