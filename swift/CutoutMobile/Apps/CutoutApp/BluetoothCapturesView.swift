import CutoutMobile
import CutoutMobileFFI
import Observation
import SwiftUI

enum BluetoothReportKind: String, CaseIterable, Identifiable {
    case appBug = "App bug"
    case deviceSupport = "Device support"
    var id: String { rawValue }
}

struct BluetoothReportFlowView: View {
    let model: CutoutAppModel
    @Environment(\.dismiss) private var dismiss
    @State private var library = CaptureLibraryModel()
    @State private var kind: BluetoothReportKind = .appBug
    @State private var happened = ""
    @State private var expected = ""
    @State private var selectedCapture: MobileLiveCaptureHistoryEntryDto?
    @State private var showingSaved = false
    @State private var showingRecorder = false
    @State private var showingDevicePicker = false
    @State private var showingReview = false
    @State private var reportError: String?

    var body: some View {
        List {
            Section {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }), title: "Report a bug", subtitle: "Private report to Cutout"
                )
                .listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
            }
            Section {
                HorizonSegmentedControl(
                    BluetoothReportKind.allCases.map { .init($0.rawValue, value: $0) }, selection: $kind
                )
                reportInput("What happened?", text: $happened, placeholder: "Describe what you saw.")
                if kind == .appBug {
                    reportInput(
                        "What did you expect? (optional)", text: $expected, placeholder: "What did you expect?",
                        compact: true)
                }
            }
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            Section {
                if let selectedCapture {
                    HorizonFlatRow(
                        title: selectedCapture.recording?.advertisedName ?? "Bluetooth capture",
                        subtitle: "Attached to report"
                    ) {
                        Image(systemName: "waveform.path").foregroundStyle(RideHorizonTheme.peach)
                    } trailing: {
                        Button("Remove") { self.selectedCapture = nil }.foregroundStyle(RideHorizonTheme.peach)
                    }
                } else {
                    Button {
                        showingDevicePicker = true
                    } label: {
                        HorizonFlatRow(title: "Record a Bluetooth capture", subtitle: "Works with unknown devices") {
                            Image(systemName: "waveform.path").foregroundStyle(RideHorizonTheme.peach)
                        } trailing: {
                            Image(systemName: "chevron.right").foregroundStyle(RideHorizonTheme.mutedInk)
                        }
                    }.buttonStyle(.plain)
                    Button {
                        showingSaved = true
                    } label: {
                        HorizonFlatRow(title: "Choose a saved capture") {
                            Image(systemName: "clock.arrow.circlepath").foregroundStyle(RideHorizonTheme.peach)
                        } trailing: {
                            Image(systemName: "chevron.right").foregroundStyle(RideHorizonTheme.mutedInk)
                        }
                    }.buttonStyle(.plain)
                }
                if let reportError { Text(reportError).foregroundStyle(RideHorizonTheme.coral) }
                HorizonPrimaryButton("Review report") {
                    guard
                        kind == .deviceSupport
                            ? selectedCapture != nil : !happened.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    else {
                        reportError =
                            kind == .deviceSupport
                            ? "Attach a Bluetooth capture to request device support."
                            : "Describe what happened before reviewing."
                        return
                    }
                    reportError = nil
                    showingReview = true
                }
            } header: {
                HorizonSectionLabel("Bluetooth capture · Optional")
            }
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
        }
        .listStyle(.plain).scrollContentBackground(.hidden).background(RideHorizonTheme.canvas)
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
        #endif
        .task { await library.refresh() }
        .sheet(isPresented: $showingSaved) {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    HorizonScreenHeader(
                        style: .detail(onBack: { showingSaved = false }),
                        title: "Saved captures",
                        subtitle: "Select one PEVCAP to review"
                    )
                    .padding(.horizontal, -20)
                    ForEach(library.captures, id: \.liveCaptureId) { capture in
                        Button {
                            selectedCapture = capture
                            showingSaved = false
                        } label: {
                            DatabaseCaptureRow(capture: capture)
                                .padding(.vertical, 10)
                                .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 20)
                .padding(.bottom, 28)
            }
            .horizonScreenCanvas()
            .foregroundStyle(RideHorizonTheme.ink)
            .tint(RideHorizonTheme.peach)
        }
        .sheet(isPresented: $showingDevicePicker) {
            NavigationStack {
                CaptureDeviceSelectionView(
                    sections: (model.device.scanState ?? DevicePickerScanState(status: .idle, rows: [])).sections,
                    researchDraft: model.capture.researchDraft,
                    embedsInNavigationStack: false,
                    start: { row, description in
                        guard model.recordOnly(platformIdentifier: row.id, deviceKind: description) else {
                            return false
                        }
                        showingDevicePicker = false
                        showingRecorder = true
                        return true
                    }
                )
            }
        }
        .navigationDestination(isPresented: $showingRecorder) {
            CaptureRouteView(capture: model.capture)
                .onChange(of: model.capture.completed.count) { _, _ in
                    if model.capture.completed.contains(where: { $0.id == model.capture.latestGeneration }) {
                        Task {
                            await library.refresh()
                            selectedCapture = library.captures.first
                        }
                    }
                }
        }
        .navigationDestination(isPresented: $showingReview) {
            BluetoothReportReviewView(kind: kind, happened: happened, expected: expected, capture: selectedCapture)
        }
    }

    private func reportInput(_ title: String, text: Binding<String>, placeholder: String, compact: Bool = false)
        -> some View
    {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(RideHorizonTheme.ink)
            TextField(placeholder, text: text, axis: .vertical)
                .lineLimit(compact ? 1...2 : 3...5)
                .padding(12).background(RideHorizonTheme.inputFill, in: RoundedRectangle(cornerRadius: 10))
                .overlay(RoundedRectangle(cornerRadius: 10).stroke(RideHorizonTheme.inputBorder, lineWidth: 1))
        }.listRowBackground(Color.clear)
    }
}

private struct BluetoothReportReviewView: View {
    let kind: BluetoothReportKind
    let happened: String
    let expected: String
    let capture: MobileLiveCaptureHistoryEntryDto?
    @Environment(\.dismiss) private var dismiss
    @State private var submissionStatus: MobileCaptureSubmissionStatusDto?

    var body: some View {
        List {
            Section {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }), title: "Review report",
                    subtitle: "\(kind.rawValue) · Private"
                )
                .listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
            }
            Section {
                if !happened.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    HorizonSectionLabel(kind == .deviceSupport ? "Device notes" : "What happened")
                    Text(happened).foregroundStyle(RideHorizonTheme.ink)
                }
                if kind == .appBug && !expected.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    Text("Expected: \(expected)").foregroundStyle(RideHorizonTheme.mutedInk)
                }
                HorizonFlatRow(title: "App and system") {
                    EmptyView()
                } trailing: {
                    Text("Cutout · iOS").foregroundStyle(RideHorizonTheme.peach)
                }
                HorizonFlatRow(title: "Bluetooth traffic") {
                    EmptyView()
                } trailing: {
                    Text(capture == nil ? "Not included" : "Included").foregroundStyle(RideHorizonTheme.peach)
                }
                HorizonFlatRow(title: "Location") {
                    EmptyView()
                } trailing: {
                    Text(capture == nil ? "Not recorded" : "Review capture").foregroundStyle(RideHorizonTheme.peach)
                }
                HorizonFlatRow(title: "Settings observations") {
                    EmptyView()
                } trailing: {
                    Text("Review capture").foregroundStyle(RideHorizonTheme.peach)
                }
                if let capture {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Bluetooth capture").font(.headline).foregroundStyle(RideHorizonTheme.peach)
                        Text(
                            "\(capture.recording?.advertisedName ?? capture.recording?.model?.value ?? "Bluetooth device") · \(capture.eventCount.formatted()) events · \(ByteCountFormatter.string(fromByteCount: Int64(clamping: capture.storedBytes), countStyle: .file))"
                        )
                        .font(.subheadline).foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                }
                Text(
                    "Cutout maintainers will see your report privately. Bluetooth captures can contain device identifiers."
                )
                .font(.footnote).foregroundStyle(RideHorizonTheme.mutedInk)
                if let capture {
                    CaptureSubmissionSection(
                        source: capture.submission.source, onStatusChange: { submissionStatus = $0 })
                } else {
                    HorizonInfoBox(
                        "Private report submission requires a recorded or saved Bluetooth capture. Return to Edit report to attach one."
                    )
                }
                Button("Edit report") { dismiss() }.foregroundStyle(RideHorizonTheme.peach).frame(maxWidth: .infinity)
            }
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
        }
        .listStyle(.plain).scrollContentBackground(.hidden).background(RideHorizonTheme.canvas)
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
        #endif
    }
}

/// Navigation and presentation only. Recording survives the lifetime of every view here.
struct BluetoothCapturesView: View {
    @Environment(\.dismiss) private var dismiss
    let model: CutoutAppModel
    @State private var library = CaptureLibraryModel()
    @State private var isNewCapturePresented = false
    @State private var didStartCapture = false
    @State private var showsRecording = false
    @State private var showsBatchReview = false

    var body: some View {
        List {
            Section {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: localizedAppText("captures.title"),
                    subtitle: "Device diagnostics"
                )
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
            }
            if model.capture.activeGeneration != nil {
                Section {
                    NavigationLink {
                        CaptureRouteView(capture: model.capture)
                    } label: {
                        Label {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(localizedAppText("captures.active"))
                                    .font(.headline)
                                Text(model.capture.device?.title ?? localizedAppText("captures.automatic"))
                                    .foregroundStyle(.secondary)
                            }
                        } icon: {
                            Image(systemName: "record.circle")
                                .foregroundStyle(RideHorizonTheme.peach)
                        }
                    }
                    .accessibilityIdentifier("captures.active")
                }
                .listRowBackground(Color.clear)
                .listRowSeparatorTint(RideHorizonTheme.divider)
            }

            Section {
                HorizonPrimaryButton(localizedAppText("captures.new"), isEnabled: model.capture.lifecycle.canStart) {
                    isNewCapturePresented = true
                }
                .accessibilityIdentifier("captures.new")
            } header: {
                HorizonSectionLabel(localizedAppText("captures.subtitle"))
            }
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)

            Section {
                Button {
                    _ = model.captureSubmissionBatchReview {
                        Task {
                            await RustPersistenceStore.deduplicateManagedCaptureFiles()
                            await library.refresh()
                        }
                    }
                    showsBatchReview = true
                } label: {
                    Label(localizedAppText("capture.batch.review"), systemImage: "paperplane")
                        .foregroundStyle(RideHorizonTheme.peach)
                }
                .accessibilityIdentifier("captures.batch.review")
                ForEach(library.captures, id: \.liveCaptureId) { capture in
                    NavigationLink {
                        DatabaseCaptureDetailView(capture: capture) {
                            Task { await library.refresh() }
                        }
                    } label: {
                        DatabaseCaptureRow(capture: capture)
                    }
                    .accessibilityIdentifier("captures.database.\(capture.liveCaptureId)")
                }
                if library.captures.isEmpty && !library.isLoading {
                    Text(localizedAppText("captures.empty")).foregroundStyle(RideHorizonTheme.mutedInk)
                }
                if library.isLoading { ProgressView().tint(RideHorizonTheme.peach) }
                if library.hasMore {
                    Button("Load more recordings") { Task { await library.loadMore() } }
                        .foregroundStyle(RideHorizonTheme.peach)
                }
                if let error = library.error {
                    Text(error).foregroundStyle(RideHorizonTheme.coral)
                    Button("Retry") { Task { await library.refresh() } }
                        .foregroundStyle(RideHorizonTheme.peach)
                }
                HorizonInfoBox(localizedAppText("captures.home.privacy_note"))
            } header: {
                HorizonSectionLabel(localizedAppText("captures.saved_on_phone"))
            }
            .listRowBackground(Color.clear)
            .listRowSeparatorTint(RideHorizonTheme.divider)
            // Session failures and file-only recordings have no durable database row.
            let local = model.capture.completed.filter { artifact in
                switch artifact.outcome {
                case .failed, .saved: true
                case .storedWithoutExport, .incomplete, .integrityUnknown: false
                }
            }
            if !local.isEmpty {
                Section("This session") {
                    ForEach(local) { artifact in
                        NavigationLink {
                            CaptureArtifactDetailView(artifact: artifact)
                        } label: {
                            CaptureArtifactRow(artifact: artifact)
                        }
                    }
                }
                .listRowBackground(Color.clear)
                .listRowSeparatorTint(RideHorizonTheme.divider)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(RideHorizonTheme.canvas)
        .foregroundStyle(RideHorizonTheme.ink)
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
        #endif
        .tint(RideHorizonTheme.peach)
        .accessibilityIdentifier("captures.home")
        .task { await library.refresh() }
        .refreshable { await library.refresh() }
        .onChange(of: model.capture.completed.count) {
            Task { await library.refresh() }
        }
        .navigationDestination(isPresented: $isNewCapturePresented) {
            CaptureDeviceSelectionView(
                sections: (model.device.scanState ?? DevicePickerScanState(status: .idle, rows: [])).sections,
                researchDraft: model.capture.researchDraft,
                embedsInNavigationStack: false,
                start: start
            )
        }
        .onChange(of: isNewCapturePresented) { _, isPresented in
            if !isPresented {
                openStartedCapture()
            }
        }
        .sheet(isPresented: $showsBatchReview) {
            if let batchModel = model.captureSubmissionBatch {
                CaptureSubmissionBatchReviewView(model: batchModel)
            }
        }
        .navigationDestination(isPresented: $showsRecording) {
            CaptureRouteView(capture: model.capture)
        }
    }

    private func start(_ row: DevicePickerRow, description: String) -> Bool {
        guard model.recordOnly(platformIdentifier: row.id, deviceKind: description) else { return false }
        didStartCapture = true
        isNewCapturePresented = false
        return true
    }

    private func openStartedCapture() {
        if didStartCapture {
            didStartCapture = false
            Task { @MainActor in
                await Task.yield()
                showsRecording = true
            }
        }
    }

}

private struct CaptureSubmissionBatchReviewView: View {
    @Bindable var model: CaptureSubmissionBatchModel
    @Environment(\.dismiss) private var dismiss
    @State private var showsSendConfirmation = false

    var body: some View {
        NavigationStack {
            List {
                Section {
                    Text(localizedAppText("capture.batch.explanation"))
                        .font(.subheadline).foregroundStyle(.secondary)
                    if model.isReviewing { ProgressView(localizedAppText("capture.batch.reviewing")) }
                    if let error = model.error {
                        Label(error, systemImage: "exclamationmark.triangle")
                            .foregroundStyle(RideHorizonTheme.coral)
                        if !model.isSending {
                            Button(localizedAppText("capture.batch.retry_review")) { Task { await model.review() } }
                                .disabled(model.isReviewing)
                        }
                    }
                }
                .listRowBackground(Color.clear)
                .listRowSeparatorTint(RideHorizonTheme.divider)

                Section("Private Send review") {
                    LabeledContent(localizedAppText("capture.batch.eligible"), value: model.eligibleCount.formatted())
                    LabeledContent(localizedAppText("capture.batch.skipped"), value: model.skippedCount.formatted())
                    LabeledContent(localizedAppText("capture.batch.selected"), value: model.selectedCount.formatted())
                    if model.isSending || model.didFinishSend {
                        LabeledContent(
                            localizedAppText("capture.batch.sent"),
                            value: batchCount(\.sent, terminal: model.summary?.sent))
                        LabeledContent(
                            localizedAppText("capture.batch.local_removed"),
                            value: batchCount(\.cleaned, terminal: model.summary?.cleaned))
                        LabeledContent(
                            localizedAppText("capture.batch.failed"),
                            value: batchCount(\.failed, terminal: model.summary?.failed))
                        LabeledContent(
                            localizedAppText("capture.batch.skipped"),
                            value: batchCount(\.skipped, terminal: model.summary?.skipped))
                        LabeledContent(
                            localizedAppText("capture.batch.cancelled"),
                            value: batchCount(\.cancelled, terminal: model.summary?.cancelled))
                        if let summary = model.summary, !summary.pendingCleanupSourceArtifactIDs.isEmpty {
                            LabeledContent(
                                localizedAppText("capture.batch.pending_cleanup"),
                                value: summary.pendingCleanupSourceArtifactIDs.count.formatted())
                        }
                        if model.isSending, let progress = model.progress {
                            LabeledContent(
                                localizedAppText("capture.batch.position"),
                                value: "\(progress.current.formatted()) of \(progress.total.formatted())")
                        }
                    }
                }
                .listRowBackground(Color.clear)
                .listRowSeparatorTint(RideHorizonTheme.divider)

                Section(localizedAppText("capture.batch.recordings")) {
                    ForEach(model.candidates) { candidate in
                        VStack(alignment: .leading, spacing: 8) {
                            Toggle(
                                isOn: Binding(
                                    get: { model.selectedSourceArtifactIDs.contains(candidate.sourceArtifactID) },
                                    set: { model.setSelected($0, candidate: candidate) }
                                )
                            ) {
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(candidate.displayName ?? candidate.sourceKind)
                                        .font(.headline)
                                    Text(
                                        candidate.isEligible
                                            ? candidate.sourceKind : candidate.skipReason ?? "Unavailable"
                                    )
                                    .font(.subheadline)
                                    .foregroundStyle(
                                        candidate.isEligible || candidate.isChecking
                                            ? RideHorizonTheme.mutedInk : RideHorizonTheme.coral)
                                }
                            }
                            .disabled(!candidate.isEligible || model.isSending)
                            candidateDisclosure(candidate)
                            if let item = model.itemProgress[candidate.sourceArtifactID] {
                                Label(
                                    item.message,
                                    systemImage: item.isFailure ? "exclamationmark.triangle" : "checkmark.circle"
                                )
                                .font(.subheadline)
                                .foregroundStyle(item.isFailure ? RideHorizonTheme.coral : RideHorizonTheme.mint)
                            }
                        }
                        .padding(.vertical, 4)
                        .accessibilityIdentifier("captures.batch.candidate.\(candidate.sourceArtifactID)")
                    }
                }
                .listRowBackground(Color.clear)
                .listRowSeparatorTint(RideHorizonTheme.divider)

                if !model.failedSourceArtifactIDs.isEmpty {
                    Section(localizedAppText("capture.batch.failed_section")) {
                        Text(localizedAppText("capture.batch.retained"))
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                    .listRowBackground(Color.clear)
                    .listRowSeparatorTint(RideHorizonTheme.divider)
                }
                if model.didFinishSend, model.requiresFreshReview {
                    Section {
                        Button(localizedAppText("capture.batch.review_again")) { Task { await model.review() } }
                            .disabled(model.isReviewing || model.isSending)
                            .accessibilityIdentifier("captures.batch.reviewAgain")
                    }
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                }
                if model.didFinishSend, !model.requiresFreshReview, !model.failedSourceArtifactIDs.isEmpty {
                    Section {
                        Button(localizedAppText("capture.batch.retry_failed")) { Task { await model.reviewFailed() } }
                            .disabled(model.isSending)
                            .accessibilityIdentifier("captures.batch.reviewFailedAgain")
                    }
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .background(RideHorizonTheme.canvas)
            .foregroundStyle(RideHorizonTheme.ink)
            .tint(RideHorizonTheme.peach)
            .navigationTitle(localizedAppText("capture.batch.title"))
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(localizedAppText("capture.batch.close")) { dismiss() }
                }
            }
            .safeAreaInset(edge: .bottom) {
                VStack(spacing: 10) {
                    if model.isSending {
                        ProgressView(localizedAppText("capture.batch.sending"))
                            .accessibilityIdentifier("captures.batch.progress")
                        Button(localizedAppText("capture.batch.stop"), role: .cancel) {
                            model.requestStopAfterCurrent()
                        }
                        .disabled(model.didRequestStop)
                        .accessibilityIdentifier("captures.batch.stop")
                    } else if !model.didFinishSend {
                        Button(
                            localizedAppText(
                                model.sendCoversEligible
                                    ? "capture.batch.send" : "capture.batch.send_selected")
                        ) { showsSendConfirmation = true }
                        .buttonStyle(.plain)
                        .foregroundStyle(RideHorizonTheme.bannerInk)
                        .padding(.horizontal, 14)
                        .frame(minHeight: 54)
                        .frame(maxWidth: .infinity)
                        .background(RideHorizonTheme.peach, in: RoundedRectangle(cornerRadius: 14))
                        .disabled(!model.canSend)
                        .accessibilityIdentifier("captures.batch.confirm")
                    }
                }
                .padding()
                .background(RideHorizonTheme.canvas)
            }
            .confirmationDialog(
                model.sendConfirmsPendingScan
                    ? localizedAppText("capture.batch.confirm_all")
                    : localizedAppText("capture.batch.confirm", model.selectedCount),
                isPresented: $showsSendConfirmation,
                titleVisibility: .visible
            ) {
                Button(
                    localizedAppText(
                        model.sendCoversEligible
                            ? "capture.batch.send_local" : "capture.batch.send_selected_local"), role: .destructive
                ) {
                    model.beginSendSelected()
                }
                Button(localizedAppText("capture.batch.not_now"), role: .cancel) {}
            }
        }
    }

    private func batchCount(
        _ keyPath: KeyPath<CaptureSubmissionBatchProgress, UInt64>,
        terminal: UInt64?
    ) -> String {
        if !model.isSending, let terminal { return terminal.formatted() }
        return model.progress?[keyPath: keyPath].formatted() ?? terminal?.formatted() ?? "0"
    }

    @ViewBuilder
    private func candidateDisclosure(_ candidate: CaptureSubmissionBatchCandidate) -> some View {
        LabeledContent(localizedAppText("capture.batch.origin_label"), value: candidate.origin)
        LabeledContent(localizedAppText("capture.batch.integrity_label"), value: candidate.integrity)
        LabeledContent(
            localizedAppText("capture.batch.source_label"),
            value: localizedAppText(
                "capture.batch.source", candidate.sourceBytes.formatted(),
                candidate.sourceSHA256 ?? localizedAppText("capture.batch.unavailable")))
        LabeledContent(
            localizedAppText("capture.batch.transfer_label"),
            value: candidate.transferBytes.flatMap { bytes in
                candidate.transferSHA256.map { localizedAppText("capture.batch.transfer", bytes.formatted(), $0) }
            } ?? localizedAppText("capture.batch.unavailable"))
        if !candidate.categories.isEmpty {
            Text(localizedAppText("capture.batch.includes", candidate.categories.joined(separator: ", ")))
                .font(.subheadline).foregroundStyle(.secondary)
        }
        LabeledContent(
            localizedAppText("capture.batch.evidence_label"),
            value: localizedAppText(
                "capture.batch.evidence", candidate.noteBytes.formatted(), candidate.screenshotCount))
        if let receipt = candidate.receipt {
            Label(localizedAppText("capture.batch.sent_receipt", receipt), systemImage: "checkmark.circle.fill")
                .foregroundStyle(RideHorizonTheme.mint)
        }
    }
}

struct CaptureSubmissionBatchCandidate: Identifiable, Equatable, Sendable {
    var id: String { sourceArtifactID }
    let sourceArtifactID: String
    let sourceKind: String
    let displayName: String?
    let isEligible: Bool
    let isChecking: Bool
    let skipReason: String?
    let origin: String
    let integrity: String
    let sourceBytes: UInt64
    let sourceSHA256: String?
    let transferBytes: UInt64?
    let transferSHA256: String?
    let categories: [String]
    let noteBytes: UInt64
    let screenshotCount: UInt64
    let receipt: String?
}

struct CaptureSubmissionBatchProgress: Equatable, Sendable {
    let sourceArtifactID: String
    let phase: MobileCaptureSubmissionBatchItemPhaseDto
    let message: String
    let total: UInt64
    let sent: UInt64
    let cleaned: UInt64
    let failed: UInt64
    let skipped: UInt64
    let cancelled: UInt64
    let current: UInt64
}

struct CaptureSubmissionBatchSummary: Equatable, Sendable {
    let sent: UInt64
    let cleaned: UInt64
    let failed: UInt64
    let skipped: UInt64
    let cancelled: UInt64
    let failedSourceArtifactIDs: [String]
    let pendingCleanupSourceArtifactIDs: [String]
}

struct CaptureSubmissionBatchAdapter {
    typealias ProgressUpdate = @MainActor @Sendable (CaptureSubmissionBatchProgress) -> Void
    typealias CandidateUpdate = @MainActor @Sendable (CaptureSubmissionBatchCandidate) -> Void
    var review: @MainActor (@escaping CandidateUpdate) async throws -> [CaptureSubmissionBatchCandidate]
    var sendSelected: @MainActor ([String], @escaping ProgressUpdate) async throws -> CaptureSubmissionBatchSummary
    var requestCancel: @MainActor () -> Void
    var commitSendAll: @MainActor (@escaping ProgressUpdate) async throws -> Bool
    var takeCommittedSummary: @MainActor () -> CaptureSubmissionBatchSummary?

    init(
        review: @escaping @MainActor (@escaping CandidateUpdate) async throws -> [CaptureSubmissionBatchCandidate],
        sendSelected:
            @escaping @MainActor ([String], @escaping ProgressUpdate) async throws -> CaptureSubmissionBatchSummary,
        requestCancel: @escaping @MainActor () -> Void,
        commitSendAll: @escaping @MainActor (@escaping ProgressUpdate) async throws -> Bool = { _ in false },
        takeCommittedSummary: @escaping @MainActor () -> CaptureSubmissionBatchSummary? = { nil }
    ) {
        self.review = review
        self.sendSelected = sendSelected
        self.requestCancel = requestCancel
        self.commitSendAll = commitSendAll
        self.takeCommittedSummary = takeCommittedSummary
    }

    static var live: CaptureSubmissionBatchAdapter {
        let state = CaptureSubmissionBatchFFIState()
        return CaptureSubmissionBatchAdapter(
            review: { onCandidate in try await state.review(onCandidate: onCandidate) },
            sendSelected: { ids, update in try await state.sendSelected(ids, update: update) },
            requestCancel: { state.requestCancel() },
            commitSendAll: { update in try await state.commitSendAll(update: update) },
            takeCommittedSummary: { state.takeCommittedSummary() }
        )
    }
}

@MainActor
private final class CaptureSubmissionBatchFFIState {
    private var client: CaptureSubmissionClientHandle?
    private var plan: CaptureSubmissionBatchPlanHandle?

    func review(onCandidate: @escaping CaptureSubmissionBatchAdapter.CandidateUpdate) async throws
        -> [CaptureSubmissionBatchCandidate]
    {
        let database = try await RustPersistenceStore.open()
        let client = try CaptureSubmissionClientHandle(database: database)
        let fileManager = FileManager.default
        guard let documents = fileManager.urls(for: .documentDirectory, in: .userDomainMask).first else {
            throw CocoaError(.fileNoSuchFile)
        }
        let roots = [
            documents.path,
            fileManager.temporaryDirectory.appendingPathComponent("CaptureExports", isDirectory: true).path,
        ]
        self.client = client
        let listener = CaptureSubmissionBatchReviewListenerAdapter(update: onCandidate)
        return try await withTaskCancellationHandler {
            let plan = try await client.reviewAll(managedCaptureDirectories: roots, listener: listener)
            self.plan = plan
            return projectedCaptureSubmissionBatchCandidates(plan.candidates())
        } onCancel: {
            client.cancelReview()
        }
    }

    func sendSelected(
        _ ids: [String],
        update: @escaping CaptureSubmissionBatchAdapter.ProgressUpdate
    ) async throws -> CaptureSubmissionBatchSummary {
        guard let client, let plan else { throw CocoaError(.fileReadNoSuchFile) }
        let credential = try await ChargingCommunitySync.shared.credentialForCaptureSubmission()
        let summary = try await client.sendSelected(
            plan: plan,
            selectedSourceArtifactIds: ids,
            accountId: credential.identityID,
            token: credential.token,
            listener: CaptureSubmissionBatchProgressListenerAdapter(update: update)
        )
        return CaptureSubmissionBatchSummary(
            sent: summary.sent, cleaned: summary.cleaned, failed: summary.failed,
            skipped: summary.skipped, cancelled: summary.cancelled,
            failedSourceArtifactIDs: summary.failedSourceArtifactIds,
            pendingCleanupSourceArtifactIDs: summary.pendingCleanupSourceArtifactIds
        )
    }

    func requestCancel() {
        client?.cancelReview()
        plan?.requestCancel()
    }

    func commitSendAll(update: @escaping CaptureSubmissionBatchAdapter.ProgressUpdate) async throws -> Bool {
        guard let client else { return false }
        let credential = try await ChargingCommunitySync.shared.credentialForCaptureSubmission()
        let listener = CaptureSubmissionBatchProgressListenerAdapter(update: update)
        return client.commitSendAll(
            accountId: credential.identityID, token: credential.token, listener: listener)
    }

    func takeCommittedSummary() -> CaptureSubmissionBatchSummary? {
        guard let summary = client?.takeCommittedSendSummary() else { return nil }
        return CaptureSubmissionBatchSummary(
            sent: summary.sent, cleaned: summary.cleaned, failed: summary.failed,
            skipped: summary.skipped, cancelled: summary.cancelled,
            failedSourceArtifactIDs: summary.failedSourceArtifactIds,
            pendingCleanupSourceArtifactIDs: summary.pendingCleanupSourceArtifactIds
        )
    }
}

func projectedCaptureSubmissionBatchCandidates(
    _ candidates: [MobileCaptureSubmissionBatchCandidateDto]
) -> [CaptureSubmissionBatchCandidate] {
    candidates.map(CaptureSubmissionBatchFFIState.project)
}

extension CaptureSubmissionBatchFFIState {
    nonisolated fileprivate static func project(_ candidate: MobileCaptureSubmissionBatchCandidateDto)
        -> CaptureSubmissionBatchCandidate
    {
        let categories = categoryLabels(candidate.categories)
        let admission = captureBatchAdmission(
            eligibility: candidate.eligibility, skipReason: candidate.skipReason)
        return CaptureSubmissionBatchCandidate(
            sourceArtifactID: candidate.sourceArtifactId,
            sourceKind: sourceKindLabel(candidate.sourceKind),
            displayName: candidate.displayName.isEmpty ? nil : candidate.displayName,
            isEligible: admission.eligible,
            isChecking: admission.checking,
            skipReason: admission.skipReason.map(eligibilityLabel),
            origin: captureSubmissionOriginLabel(candidate.origin),
            integrity: captureSubmissionIntegrityLabel(candidate.integrity),
            sourceBytes: candidate.sourceBytes,
            sourceSHA256: candidate.sourceSha256,
            transferBytes: candidate.transferBytes,
            transferSHA256: candidate.transferSha256,
            categories: categories,
            noteBytes: UInt64(candidate.evidence?.noteBytes ?? 0),
            screenshotCount: UInt64(candidate.evidence?.screenshots ?? 0),
            receipt: candidate.status?.receipt?.operationId
        )
    }

    nonisolated private static func categoryLabels(_ categories: MobileCaptureSubmissionCategoriesDto?) -> [String] {
        guard let categories else { return [] }
        return includedCaptureCategories(categories: categories).map { category in
            switch category {
            case .deviceIdentifiers: localizedAppText("capture.batch.category_identifiers")
            case .location: localizedAppText("capture.batch.category_location")
            case .notes: localizedAppText("capture.batch.category_notes")
            case .annotations: localizedAppText("capture.batch.category_annotations")
            case .settingsObservations: localizedAppText("capture.batch.category_settings")
            }
        }
    }

    nonisolated private static func sourceKindLabel(_ kind: MobileCaptureSubmissionBatchSourceKindDto) -> String {
        switch kind {
        case .liveCapture: localizedAppText("capture.batch.kind_live")
        case .recordedArtifact: localizedAppText("capture.batch.kind_imported")
        case .managedFile: localizedAppText("capture.batch.kind_file")
        }
    }

    nonisolated fileprivate static func eligibilityLabel(_ eligibility: MobileCaptureSubmissionBatchEligibilityDto)
        -> String
    {
        switch eligibility {
        case .eligible: localizedAppText("capture.batch.eligible")
        case .alreadySubmitted: localizedAppText("capture.batch.reason_already_sent")
        case .active: localizedAppText("capture.batch.reason_active")
        case .empty: localizedAppText("capture.batch.reason_empty")
        case .tooLarge: localizedAppText("capture.batch.reason_too_large")
        case .corrupt: localizedAppText("capture.batch.reason_corrupt")
        case .unavailable: localizedAppText("capture.batch.reason_unavailable")
        case .checking: localizedAppText("capture.batch.reason_checking")
        }
    }

}

private final class CaptureSubmissionBatchReviewListenerAdapter: MobileCaptureSubmissionBatchReviewListener,
    Sendable
{
    private let update: CaptureSubmissionBatchAdapter.CandidateUpdate

    init(update: @escaping CaptureSubmissionBatchAdapter.CandidateUpdate) { self.update = update }

    func onCandidate(candidate: MobileCaptureSubmissionBatchCandidateDto) {
        let projected = CaptureSubmissionBatchFFIState.project(candidate)
        let update = self.update
        Task { @MainActor in update(projected) }
    }
}

private final class CaptureSubmissionBatchProgressListenerAdapter: MobileCaptureSubmissionBatchProgressListener,
    Sendable
{
    private let update: CaptureSubmissionBatchAdapter.ProgressUpdate

    init(update: @escaping CaptureSubmissionBatchAdapter.ProgressUpdate) { self.update = update }

    func onProgress(progress: MobileCaptureSubmissionBatchProgressDto) {
        let event = Self.project(progress)
        Task { @MainActor [update] in update(event) }
    }

    nonisolated private static func project(_ progress: MobileCaptureSubmissionBatchProgressDto)
        -> CaptureSubmissionBatchProgress
    {
        let message: String
        switch progress.phase {
        case .current:
            if progress.status?.failure == .throttled {
                message = captureSubmissionFailureMessage(failure: .throttled)
            } else if let sent = progress.bytesSent, let total = progress.totalBytes {
                message = localizedAppText("capture.batch.phase_bytes", sent.formatted(), total.formatted())
            } else {
                message = localizedAppText("capture.batch.phase_current")
            }
        case .sent:
            message = localizedAppText("capture.batch.phase_receipt")
        case .cleaned:
            message = localizedAppText("capture.batch.phase_cleaned")
        case .failed:
            let retained = localizedAppText("capture.batch.phase_failed")
            if let failure = progress.status?.failure {
                message = "\(captureSubmissionFailureMessage(failure: failure)) \(retained)"
            } else {
                message =
                    progress.reason.map {
                        localizedAppText(
                            "capture.batch.phase_failed_reason",
                            CaptureSubmissionBatchFFIState.eligibilityLabel($0),
                            retained)
                    } ?? retained
            }
        case .skipped:
            message =
                progress.reason.map(CaptureSubmissionBatchFFIState.eligibilityLabel)
                ?? localizedAppText("capture.batch.skipped")
        case .cancelled:
            message = localizedAppText("capture.batch.phase_cancelled")
        }
        return CaptureSubmissionBatchProgress(
            sourceArtifactID: progress.sourceArtifactId,
            phase: progress.phase,
            message: message,
            total: progress.total,
            sent: progress.sent,
            cleaned: progress.cleaned,
            failed: progress.failed,
            skipped: progress.skipped,
            cancelled: progress.cancelled,
            current: progress.current
        )
    }
}

@MainActor
@Observable
final class CaptureSubmissionBatchModel: Identifiable {
    let id = UUID()
    private(set) var candidates: [CaptureSubmissionBatchCandidate] = []
    private(set) var selectedSourceArtifactIDs: Set<String> = []
    private(set) var isReviewing = false
    private(set) var isWaitingToSend = false
    private(set) var isSending = false
    private(set) var didFinishSend = false
    private(set) var didRequestStop = false
    private(set) var requiresFreshReview = false
    private(set) var error: String?
    private(set) var progress: CaptureSubmissionBatchProgress?
    private(set) var itemProgress: [String: ItemProgress] = [:]
    private(set) var summary: CaptureSubmissionBatchSummary?
    private(set) var failedSourceArtifactIDs: [String] = []
    private var reviewWaiters: [CheckedContinuation<Void, Never>] = []
    private var reviewTask: Task<Void, Never>?
    @ObservationIgnored private let session = MobileCaptureBatchSession()
    @ObservationIgnored private let adapter: CaptureSubmissionBatchAdapter
    @ObservationIgnored private var onTerminalUpdate: @MainActor () -> Void

    struct ItemProgress: Equatable, Sendable {
        let message: String
        let isFailure: Bool
    }

    init(
        adapter: CaptureSubmissionBatchAdapter,
        onTerminalUpdate: @escaping @MainActor () -> Void = {}
    ) {
        self.adapter = adapter
        self.onTerminalUpdate = onTerminalUpdate
    }

    var eligibleCount: Int { Int(session.eligibleCount()) }
    var skippedCount: Int { Int(session.skippedCount()) }
    var selectedCount: Int { Int(session.selectedCount()) }
    var sendCoversEligible: Bool { session.prompt().coversEligible }
    var sendConfirmsPendingScan: Bool { session.prompt().confirmsPendingScan }
    var canSend: Bool { session.canSend() }
    func replaceTerminalUpdate(_ update: @escaping @MainActor () -> Void) {
        onTerminalUpdate = update
    }

    /// Starts the check once. Closing the sheet does not cancel this task.
    func ensureReviewStarted() {
        guard reviewTask == nil else { return }
        reviewTask = Task { await review() }
    }

    func review() async {
        await review(failedOnly: false)
    }

    func reviewFailed() async {
        await review(failedOnly: true)
    }

    func cancelReview() {
        adapter.requestCancel()
    }

    private func review(failedOnly: Bool) async {
        guard session.beginReview(failedOnly: failedOnly) else { return }
        error = nil
        candidates = []
        progress = nil
        itemProgress = [:]
        summary = nil
        publish()
        defer {
            publish()
            let waiters = reviewWaiters
            reviewWaiters.removeAll()
            for waiter in waiters {
                waiter.resume()
            }
        }
        do {
            let reviewed = try await adapter.review { [weak self] candidate in
                self?.upsertReviewed(candidate)
            }
            candidates = reviewed
            session.finishReview(
                rows: reviewed.map { candidate in
                    MobileCaptureBatchRowDto(
                        sourceArtifactId: candidate.sourceArtifactID,
                        eligible: candidate.isEligible,
                        checking: candidate.isChecking)
                },
                cancelled: Task.isCancelled)
        } catch is CancellationError {
            session.noteReviewInterrupted()
        } catch {
            session.failReview()
            self.error = localizedAppText("capture.batch.review_error")
        }
    }

    private func upsertReviewed(_ candidate: CaptureSubmissionBatchCandidate) {
        guard
            session.observe(
                id: candidate.sourceArtifactID,
                eligible: candidate.isEligible,
                checking: candidate.isChecking)
        else {
            publish()
            return
        }
        if let index = candidates.firstIndex(where: { $0.sourceArtifactID == candidate.sourceArtifactID }) {
            candidates[index] = candidate
        } else {
            candidates.append(candidate)
        }
        publish()
    }

    func setSelected(_ selected: Bool, candidate: CaptureSubmissionBatchCandidate) {
        guard session.setSelected(id: candidate.sourceArtifactID, selected: selected) else { return }
        publish()
    }

    func sendSelected() async {
        await drive(session.requestSend())
    }

    /// The sheet can close while this runs. The model keeps the send.
    func beginSendSelected() {
        Task { await self.sendSelected() }
    }

    private func applySendProgress(_ event: CaptureSubmissionBatchProgress, attempt: UInt64) {
        guard
            session.noteItemPhase(id: event.sourceArtifactID, phase: event.phase, attempt: attempt)
        else { return }
        progress = event
        itemProgress[event.sourceArtifactID] = ItemProgress(
            message: event.message,
            isFailure: event.phase == .failed)
        publish()
    }

    func requestStopAfterCurrent() {
        guard session.requestStop() else { return }
        adapter.requestCancel()
        publish()
    }

    private func waitForReviewToEnd() async {
        if !session.isReviewing() { return }
        await withCheckedContinuation { continuation in
            reviewWaiters.append(continuation)
        }
    }

    private func drive(_ initial: MobileCaptureBatchEffect) async {
        var effect = initial
        while true {
            switch effect {
            case .idle:
                publish()
                return
            case .waitForReview:
                if session.isReviewing() { await waitForReviewToEnd() }
                effect = session.reviewSettled()
            case .cancelReview:
                adapter.requestCancel()
                if session.isReviewing() { await waitForReviewToEnd() }
                effect = session.reviewSettled()
            case .commitAll(let attempt):
                error = nil
                progress = nil
                itemProgress = [:]
                publish()
                do {
                    let accepted = try await adapter.commitSendAll { [weak self] event in
                        self?.applySendProgress(event, attempt: attempt)
                    }
                    if accepted {
                        _ = session.noteCommitAccepted(attempt: attempt)
                        if session.isReviewing() { await waitForReviewToEnd() }
                        if let result = adapter.takeCommittedSummary(),
                            session.noteSummary(
                                failedSourceArtifactIds: result.failedSourceArtifactIDs,
                                cancelled: result.cancelled,
                                attempt: attempt)
                        {
                            summary = result
                            publish()
                            onTerminalUpdate()
                            return
                        }
                        effect = session.commitSummaryMissing(attempt: attempt)
                    } else {
                        effect = session.noteCommitRejected(attempt: attempt)
                    }
                } catch {
                    guard session.noteOperationFailure(attempt: attempt) else { return }
                    self.error = error.localizedDescription
                    publish()
                    onTerminalUpdate()
                    return
                }
            case .send(let sourceArtifactIds, let attempt):
                error = nil
                progress = nil
                itemProgress = [:]
                publish()
                do {
                    let result = try await adapter.sendSelected(sourceArtifactIds) { [weak self] event in
                        self?.applySendProgress(event, attempt: attempt)
                    }
                    guard
                        session.noteSummary(
                            failedSourceArtifactIds: result.failedSourceArtifactIDs,
                            cancelled: result.cancelled,
                            attempt: attempt)
                    else { return }
                    summary = result
                    publish()
                    onTerminalUpdate()
                    return
                } catch {
                    guard session.noteSendFailure(ids: sourceArtifactIds, attempt: attempt) else { return }
                    self.error = error.localizedDescription
                    publish()
                    onTerminalUpdate()
                    return
                }
            }
        }
    }

    private func publish() {
        selectedSourceArtifactIDs = Set(session.selectedIds())
        isReviewing = session.isReviewing()
        isWaitingToSend = session.isWaiting()
        isSending = session.isSending()
        didFinishSend = session.didFinish()
        didRequestStop = session.didRequestStop()
        requiresFreshReview = session.requiresFreshReview()
        failedSourceArtifactIDs = session.failedIds()
    }
}

private func captureResolvedDeviceLabels(
    primary: String?,
    secondary: String?,
    fallbackIdentifier: String? = nil
) -> (title: String, subtitle: String?) {
    let fallback = localizedAppText("captures.untitled")
    let clean: (String?) -> String? = { value in
        guard let value else { return nil }
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }
    let cleanPrimary = clean(primary)
    let cleanSecondary = clean(secondary)
    let cleanFallbackID = clean(fallbackIdentifier)

    let title = cleanPrimary ?? cleanSecondary ?? cleanFallbackID ?? fallback
    let subtitleCandidate: String?
    if let cleanSecondary,
        cleanSecondary.caseInsensitiveCompare(title) != .orderedSame,
        cleanSecondary.caseInsensitiveCompare(fallback) != .orderedSame
    {
        subtitleCandidate = cleanSecondary
    } else if cleanPrimary == nil,
        let cleanFallbackID,
        cleanFallbackID.caseInsensitiveCompare(title) != .orderedSame,
        cleanFallbackID.caseInsensitiveCompare(fallback) != .orderedSame
    {
        subtitleCandidate = cleanFallbackID
    } else {
        subtitleCandidate = nil
    }
    return (title: title, subtitle: subtitleCandidate)
}

private struct CaptureArtifactRow: View {
    let artifact: CaptureArtifact

    private var labels: (title: String, subtitle: String?) {
        captureResolvedDeviceLabels(
            primary: artifact.device?.title,
            secondary: artifact.device?.advertisedName,
            fallbackIdentifier: artifact.device?.platformIdentifier
        )
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(labels.title)
                .font(.headline)
            if let subtitle = labels.subtitle {
                Text(subtitle).font(.subheadline).foregroundStyle(.secondary)
            }
            Text(artifact.startedAt, format: .dateTime.month(.abbreviated).day().hour().minute())
                .font(.subheadline).foregroundStyle(.secondary)
            switch artifact.outcome {
            case .saved: EmptyView()
            case .storedWithoutExport:
                Label(localizedAppText("captures.stored_without_export"), systemImage: "internaldrive")
                    .foregroundStyle(.secondary)
            case .incomplete:
                Label(localizedAppText("captures.incomplete"), systemImage: "exclamationmark.triangle")
                    .foregroundStyle(RideHorizonTheme.coral)
            case .integrityUnknown:
                Label(localizedAppText("captures.integrity_unknown"), systemImage: "questionmark.folder")
                    .foregroundStyle(.secondary)
            case .failed:
                Label(localizedAppText("captures.incomplete"), systemImage: "exclamationmark.triangle")
                    .foregroundStyle(RideHorizonTheme.coral)
            }
        }
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
    }
}

struct CaptureArtifactDetailView: View {
    let artifact: CaptureArtifact
    @Environment(\.dismiss) private var dismiss
    @State private var export = CaptureExportModel()
    @State private var localPayloadState: MobileCaptureSubmissionLocalPayloadStateDto?
    @State private var submissionStatus: MobileCaptureSubmissionStatusDto?

    private var fileExists: Bool {
        artifact.fileURL.map { FileManager.default.fileExists(atPath: $0.path) } ?? false
    }

    private var localPayloadAvailable: Bool {
        localPayloadState != .removalPending && localPayloadState != .removed
    }

    private var recordedArtifactID: String? {
        guard case .recordedArtifact(id: let id) = artifact.submissionSource else { return nil }
        return id
    }

    private var hasExportSource: Bool {
        recordedArtifactID != nil || fileExists
    }

    private var localStateText: String {
        switch localPayloadState {
        case .removed: localizedAppText("capture.history.local_deleted")
        case .removalPending: localizedAppText("capture.batch.pending_cleanup")
        case .retained, .none: localizedAppText("captures.detail.saved_locally")
        }
    }

    private var locationStatusText: String {
        guard let categories = submissionStatus?.categories else {
            return localizedAppText("captures.detail.checked_on_review")
        }
        return localizedAppText(
            categories.location ? "captures.detail.included" : "captures.detail.not_included"
        )
    }

    var body: some View {
        List {
            Section {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: localizedAppText("captures.detail.title"),
                    subtitle: captureResolvedDeviceLabels(
                        primary: artifact.device?.title,
                        secondary: artifact.device?.advertisedName,
                        fallbackIdentifier: artifact.device?.platformIdentifier
                    ).title
                )
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
            }
            Section {
                CaptureArtifactRow(artifact: artifact)
                if let progress = artifact.progress {
                    LabeledContent(
                        localizedAppText("capture.detail.elapsed"),
                        value: progress.elapsedMetricValue.displayText
                    )
                    LabeledContent(
                        localizedAppText("capture.detail.file_size"),
                        value: progress.fileSizeMetricValue.displayText
                    )
                }
                LabeledContent(localizedAppText("captures.detail.format")) {
                    Text("PEVCAP 1.5").foregroundStyle(RideHorizonTheme.peach)
                }
                LabeledContent(localizedAppText("captures.detail.bluetooth_traffic")) {
                    Text(localizedAppText("captures.detail.included")).foregroundStyle(RideHorizonTheme.peach)
                }
                LabeledContent(localizedAppText("captures.detail.location")) {
                    Text(locationStatusText).foregroundStyle(RideHorizonTheme.peach)
                }
                LabeledContent(localizedAppText("captures.detail.local_state"), value: localStateText)
                LabeledContent(
                    localizedAppText("captures.source"),
                    value: localizedAppText(
                        artifact.isUserInitiated ? "captures.manual" : "captures.automatic"
                    ))
            }
            .listRowBackground(Color.clear)
            .listRowSeparatorTint(RideHorizonTheme.divider)
            Section {
                if !localPayloadAvailable {
                    Text(
                        localPayloadState == .removed
                            ? "Local capture payload was removed after receipt confirmation."
                            : "Local capture payload removal is in progress.")
                } else if let fileURL = export.fileURL {
                    ShareLink(item: fileURL) {
                        Label(localizedAppText("captures.share"), systemImage: "square.and.arrow.up")
                    }
                    .accessibilityIdentifier("captures.share.link")
                } else if export.isExporting {
                    ProgressView(localizedAppText("captures.preparing"))
                } else {
                    if let error = export.error {
                        Text(error).foregroundStyle(RideHorizonTheme.coral)
                    }
                    Button(localizedAppText("captures.share")) {
                        Task { await prepareExport() }
                    }
                    .disabled(export.isExporting || !hasExportSource)
                    .accessibilityIdentifier("captures.share")
                }
            } footer: {
                Text(localizedAppText("captures.privacy")).foregroundStyle(RideHorizonTheme.mutedInk)
            }
            .listRowBackground(Color.clear)
            .listRowSeparatorTint(RideHorizonTheme.divider)
            Section {
                DisclosureGroup(localizedAppText("captures.technical")) {
                    if let fileURL = artifact.fileURL {
                        Text(fileURL.lastPathComponent)
                            .font(.footnote.monospaced())
                            .textSelection(.enabled)
                    }
                    if let identifier = artifact.device?.platformIdentifier {
                        Text(identifier).font(.footnote.monospaced()).textSelection(.enabled)
                    }
                    if let progress = artifact.progress {
                        ForEach(captureSessionDetailRows(progress: progress)) { metric in
                            HorizonFlatRow(title: metric.label) {
                                EmptyView()
                            } trailing: {
                                Text(metric.value).foregroundStyle(RideHorizonTheme.mutedInk)
                            }
                        }
                    }
                }
            }
            .listRowBackground(Color.clear)
            .listRowSeparatorTint(RideHorizonTheme.divider)
            if let source = artifact.submissionSource {
                CaptureSavedSettingsSection(source: source)
                CaptureSubmissionSection(
                    source: source,
                    onLocalPayloadStateChange: { state in
                        localPayloadState = state
                        if state == .removalPending || state == .removed {
                            export.invalidate()
                        }
                    },
                    onStatusChange: { status in
                        submissionStatus = status
                    }
                )
                .id(artifact.id)
            }
            if localPayloadAvailable {
                Section {
                    Button(localizedAppText("captures.detail.keep_local")) {
                        dismiss()
                    }
                    .frame(maxWidth: .infinity)
                    .foregroundStyle(RideHorizonTheme.peach)
                    .accessibilityIdentifier("captures.detail.keep-local")
                }
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(RideHorizonTheme.canvas)
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
        #endif
        .accessibilityIdentifier("captures.detail")
    }

    private func prepareExport() async {
        if let recordedArtifactID {
            await export.export(recordedArtifactID: recordedArtifactID, fallbackSource: artifact.fileURL)
        } else if fileExists, let source = artifact.fileURL {
            await export.export(source: source)
        }
    }
}

private struct DatabaseCaptureRow: View {
    let capture: MobileLiveCaptureHistoryEntryDto
    private var startedAt: Date { Date(timeIntervalSince1970: Double(capture.startedAtMilliseconds) / 1_000) }
    private var labels: (title: String, subtitle: String?) {
        captureResolvedDeviceLabels(
            primary: capture.recording?.model?.value,
            secondary: capture.recording?.advertisedName,
            fallbackIdentifier: capture.platformIdentifier
        )
    }

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "waveform.path").foregroundStyle(RideHorizonTheme.peach).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 5) {
                Text(labels.title).font(.headline)
                if let subtitle = labels.subtitle {
                    Text(subtitle).font(.subheadline).foregroundStyle(.secondary)
                }
                Text(startedAt, format: .dateTime.month(.abbreviated).day().hour().minute())
                    .font(.subheadline).foregroundStyle(.secondary)
                if capture.interrupted {
                    Label("Recording interrupted", systemImage: "exclamationmark.triangle").foregroundStyle(
                        RideHorizonTheme.coral)
                } else {
                    switch capture.integrity {
                    case .complete: EmptyView()
                    case .incomplete:
                        Label(localizedAppText("captures.incomplete"), systemImage: "exclamationmark.triangle")
                            .foregroundStyle(RideHorizonTheme.coral)
                    case .unknown:
                        Label(localizedAppText("captures.integrity_unknown"), systemImage: "questionmark.folder")
                            .foregroundStyle(.secondary)
                    }
                }
                if let badge = captureHistorySendBadge(status: capture.submission.status) {
                    Label(
                        badge == .localDeleted
                            ? localizedAppText("capture.history.local_deleted")
                            : localizedAppText("capture.history.sent"), systemImage: "checkmark.circle.fill"
                    )
                    .foregroundStyle(RideHorizonTheme.mint).accessibilityIdentifier(
                        "captures.history.\(capture.liveCaptureId).sent")
                }
            }
            Spacer(minLength: 8)
            Image(systemName: "chevron.right").font(.caption).foregroundStyle(RideHorizonTheme.mutedInk)
        }.padding(.vertical, 4).accessibilityElement(children: .combine)
    }
}

private struct DatabaseCaptureDetailView: View {
    let capture: MobileLiveCaptureHistoryEntryDto
    let onSubmissionUpdated: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var export = CaptureExportModel()
    @State private var localPayloadState: MobileCaptureSubmissionLocalPayloadStateDto?
    @State private var submissionStatus: MobileCaptureSubmissionStatusDto?

    private var localPayloadAvailable: Bool {
        localPayloadState != .removalPending && localPayloadState != .removed
    }

    private var formattedDuration: String? {
        guard let finished = capture.finishedAtMilliseconds,
            finished >= capture.startedAtMilliseconds
        else { return nil }
        return CaptureResearchPresentation.time(finished - capture.startedAtMilliseconds)
    }

    private var localStateText: String {
        switch localPayloadState {
        case .removed: localizedAppText("capture.history.local_deleted")
        case .removalPending: localizedAppText("capture.batch.pending_cleanup")
        case .retained, .none: localizedAppText("captures.detail.saved_locally")
        }
    }

    private var locationStatusText: String {
        guard let categories = submissionStatus?.categories ?? capture.submission.status?.categories else {
            return localizedAppText("captures.detail.checked_on_review")
        }
        return localizedAppText(
            categories.location ? "captures.detail.included" : "captures.detail.not_included"
        )
    }

    var body: some View {
        List {
            Section {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: localizedAppText("captures.detail.title"),
                    subtitle: captureResolvedDeviceLabels(
                        primary: capture.recording?.model?.value,
                        secondary: capture.recording?.advertisedName,
                        fallbackIdentifier: capture.platformIdentifier
                    ).title
                )
                .listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
                HStack {
                    VStack(alignment: .leading, spacing: 5) {
                        Text("Duration").font(.caption).foregroundStyle(RideHorizonTheme.mutedInk)
                        Text(formattedDuration ?? "—").font(.title3.bold().monospacedDigit()).foregroundStyle(
                            RideHorizonTheme.peach)
                    }
                    Spacer()
                    VStack(alignment: .trailing, spacing: 5) {
                        Text("Size").font(.caption).foregroundStyle(RideHorizonTheme.mutedInk)
                        Text(
                            ByteCountFormatter.string(
                                fromByteCount: Int64(clamping: capture.storedBytes), countStyle: .file)
                        ).font(.title3.bold()).foregroundStyle(RideHorizonTheme.ink)
                    }
                }.listRowBackground(Color.clear)
            }
            Section {
                LabeledContent("Events", value: capture.eventCount.formatted())
                if let model = capture.recording?.model { LabeledContent("Model", value: model.value) }
                LabeledContent(localizedAppText("captures.detail.format")) {
                    Text("PEVCAP 1.5").foregroundStyle(RideHorizonTheme.peach)
                }
                LabeledContent(localizedAppText("captures.detail.bluetooth_traffic")) {
                    Text(localizedAppText("captures.detail.included")).foregroundStyle(RideHorizonTheme.peach)
                }
                LabeledContent(localizedAppText("captures.detail.location")) {
                    Text(locationStatusText).foregroundStyle(RideHorizonTheme.peach)
                }
                LabeledContent(localizedAppText("captures.detail.local_state"), value: localStateText)
            }
            .listRowBackground(Color.clear)
            .listRowSeparatorTint(RideHorizonTheme.divider)
            Section {
                if !localPayloadAvailable {
                    Text(
                        localPayloadState == .removed
                            ? "Local capture payload was removed after receipt confirmation."
                            : "Local capture payload removal is in progress.")
                } else if let fileURL = export.fileURL {
                    ShareLink(item: fileURL) { Label("Share recording", systemImage: "square.and.arrow.up") }
                } else {
                    Button {
                        Task { await export.export(id: capture.liveCaptureId) }
                    } label: {
                        if export.isExporting {
                            ProgressView(localizedAppText("captures.preparing"))
                        } else {
                            Label("Export recording", systemImage: "square.and.arrow.up")
                        }
                    }.disabled(export.isExporting || !localPayloadAvailable)
                }
                if let error = export.error { Text(error).foregroundStyle(RideHorizonTheme.coral) }
            } footer: {
                Text("Export creates a shareable file from locally retained capture data.")
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            }
            .listRowBackground(Color.clear)
            .listRowSeparatorTint(RideHorizonTheme.divider)
            CaptureSavedSettingsSection(source: capture.submission.source)
            CaptureSubmissionSection(
                source: capture.submission.source,
                onLocalPayloadStateChange: { state in
                    localPayloadState = state
                    if state == .removalPending || state == .removed {
                        export.invalidate()
                    }
                },
                onStatusChange: { status in
                    submissionStatus = status
                    if status?.receipt != nil { onSubmissionUpdated() }
                }
            )
            .id(capture.liveCaptureId)
            if localPayloadAvailable {
                Section {
                    Button(localizedAppText("captures.detail.keep_local")) {
                        dismiss()
                    }
                    .frame(maxWidth: .infinity)
                    .foregroundStyle(RideHorizonTheme.peach)
                    .accessibilityIdentifier("captures.detail.keep-local")
                }
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
            }
        }
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
        #endif
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(RideHorizonTheme.canvas)
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
    }
}
