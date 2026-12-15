import CutoutMobile
import CutoutMobileFFI
import SwiftUI

struct CaptureSessionMetric: Identifiable {
    let id: String
    let label: String
    let metricValue: PevDashboardMetricValue
    var value: String { metricValue.displayText }
    var accessibilityValueText: String { metricValue.accessibilityText }
}

func captureSessionDetailRows(progress: CaptureProgress) -> [CaptureSessionMetric] {
    let writerHealth =
        switch progress.writerHealth {
        case .healthy:
            localizedAppText("capture.detail.writer.healthy")
        case .failed:
            localizedAppText("capture.detail.writer.failed")
        }
    let rows = [
        CaptureSessionMetric(
            id: "capture-elapsed",
            label: localizedAppText("capture.detail.elapsed"),
            metricValue: progress.elapsedMetricValue
        ),
        CaptureSessionMetric(
            id: "capture-packets",
            label: localizedAppText("capture.detail.packets"),
            metricValue: progress.notificationCountMetricValue
        ),
        CaptureSessionMetric(
            id: "capture-file-size",
            label: localizedAppText("capture.detail.file_size"),
            metricValue: progress.fileSizeMetricValue
        ),
        CaptureSessionMetric(
            id: "capture-queued-messages",
            label: localizedAppText("capture.detail.pending_writes"),
            metricValue: progress.queuedMessageCountMetricValue
        ),
        CaptureSessionMetric(
            id: "capture-writer-health",
            label: localizedAppText("capture.detail.writer"),
            metricValue: progress.writerHealth.metricValue(display: writerHealth)
        ),
    ]
    return rows
}

enum CaptureStatusTone {
    case nominal
    case critical
}

struct CaptureRecordingScreen: View {
    let deviceKind: String?
    let advertisedName: String?
    let captureStatusText: String?
    let captureStatusTone: CaptureStatusTone
    let captureProgress: CaptureProgress?
    let activeLabels: Set<CaptureQuickLabel>
    let annotationErrorText: String?
    let dismissAnnotationError: () -> Void
    let isFinishing: Bool
    let canFinish: Bool
    let canAnnotate: Bool
    let finishCapture: () -> Void
    let startCaptureLabel: (CaptureQuickLabel) -> Void
    let stopCaptureLabel: (CaptureQuickLabel) -> Void
    let researchDraft: CaptureResearchDraft
    let settingsObservations: [MobileCaptureSettingsObservationDto]
    let settingsError: String?
    let refreshSettingsObservations: () -> Void
    let recordSettingsObservation: (MobileCaptureSettingsDraftDto) async throws -> Void
    let readSettingsReadback:
        ([MobileCaptureResearchReadbackRequestDto]) async throws -> [MobileCaptureResearchReadbackDto]
    @State private var showingWorksheet = false

    var body: some View {
        List {
            Section {
                HorizonScreenHeader(
                    style: .detail(onBack: nil),
                    title: localizedAppText("captures.new"),
                    subtitle: deviceKind ?? localizedAppText("capture.session")
                )
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
            }
            Section {
                VStack(alignment: .leading, spacing: 8) {
                    if let advertisedName {
                        Text(advertisedName).font(.subheadline).foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                    HStack(alignment: .firstTextBaseline) {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(localizedAppText("captures.status.label"))
                                .font(.caption).foregroundStyle(RideHorizonTheme.mutedInk)
                            Text(captureStatusText ?? localizedAppText("captures.starting"))
                                .font(.title3.bold()).foregroundStyle(RideHorizonTheme.peach)
                                .accessibilityIdentifier("capture.status")
                        }
                        Spacer()
                        VStack(alignment: .trailing, spacing: 4) {
                            Text(localizedAppText("captures.time.label"))
                                .font(.caption).foregroundStyle(RideHorizonTheme.mutedInk)
                            Text(captureProgress?.elapsedMetricValue.displayText ?? "00:00")
                                .font(.title3.bold().monospacedDigit())
                                .accessibilityLabel(localizedAppText("capture.detail.elapsed"))
                                .accessibilityValue(captureProgress?.elapsedMetricValue.accessibilityText ?? "00:00")
                        }
                    }
                }
                .padding(.vertical, 4)
            }

            Section(localizedAppText("captures.observed_activity")) {
                CaptureLabelControls(
                    labels: CaptureQuickLabel.activity,
                    compact: true,
                    activeLabels: activeLabels,
                    startCaptureLabel: startCaptureLabel,
                    stopCaptureLabel: stopCaptureLabel
                ).disabled(!canAnnotate)
            }
            Section("Settings & actions") {
                Button("Record settings values") { showingWorksheet = true }
                    .disabled(!canAnnotate).accessibilityIdentifier("capture.settings.record")
                if let settingsError {
                    Text(settingsError).foregroundStyle(RideHorizonTheme.coral)
                        .accessibilityIdentifier("capture.settings.load-error")
                    Button(localizedAppText("capture.settings.retry_load"), action: refreshSettingsObservations)
                        .accessibilityIdentifier("capture.settings.retry-load")
                }
                if !settingsObservations.isEmpty {
                    NavigationLink {
                        CaptureSettingsObservationReview(
                            observations: settingsObservations, readback: readSettingsReadback)
                    } label: {
                        LabeledContent("Settings observations", value: settingsObservations.count.formatted())
                    }.accessibilityIdentifier("capture.settings.observations")
                }
                DisclosureGroup {
                    CaptureLabelControls(
                        labels: CaptureQuickLabel.actions,
                        activeLabels: activeLabels,
                        startCaptureLabel: startCaptureLabel,
                        stopCaptureLabel: stopCaptureLabel
                    ).disabled(!canAnnotate)
                } label: {
                    Text(localizedAppText("captures.more_actions")).accessibilityIdentifier("captures.labels")
                }
            }

            if let captureProgress {
                Section {
                    DisclosureGroup {
                        ForEach(captureSessionDetailRows(progress: captureProgress)) { metric in
                            HorizonFlatRow(title: metric.label) {
                                EmptyView()
                            } trailing: {
                                Text(metric.value).foregroundStyle(RideHorizonTheme.mutedInk)
                            }
                        }
                    } label: {
                        Text(localizedAppText("captures.technical"))
                            .accessibilityIdentifier("captures.technical")
                    }
                }
            }

        }
        .listStyle(.plain)
        .safeAreaInset(edge: .bottom) {
            VStack(spacing: 8) {
                if canFinish {
                    HorizonPrimaryButton(
                        localizedAppText(isFinishing ? "captures.saving" : "capture.stop"), isEnabled: !isFinishing,
                        action: finishCapture
                    )
                    .accessibilityIdentifier("capture.stop")
                } else {
                    Text(localizedAppText("captures.automatic_hint")).foregroundStyle(.secondary)
                }
                Text(localizedAppText("captures.leave_hint"))
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            .padding(18)
            .background(RideHorizonTheme.canvas)
        }
        .sheet(isPresented: $showingWorksheet) {
            NavigationStack {
                CaptureSettingsWorksheet(draft: researchDraft, save: recordSettingsObservation)
            }
        }
        .onAppear(perform: refreshSettingsObservations)
        .scrollContentBackground(.hidden)
        .background(RideHorizonTheme.canvas)
        .navigationTitle(localizedAppText("captures.active"))
        .tint(RideHorizonTheme.peach)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("capture.screen")
        .alert(
            localizedAppText("captures.label_not_recorded"),
            isPresented: Binding(
                get: { annotationErrorText != nil },
                set: { if !$0 { dismissAnnotationError() } }
            )
        ) {
            Button(localizedAppText("captures.label_error_dismiss"), role: .cancel, action: dismissAnnotationError)
        } message: {
            Text(annotationErrorText ?? "")
        }
    }
}

enum CaptureActionButtonTone: Equatable, Sendable {
    case start
    case stop
    case finish

    static func forState(isActive: Bool) -> Self {
        isActive ? .stop : .start
    }

    fileprivate var tint: Color {
        switch self {
        case .start: RideHorizonTheme.peach
        case .stop: RideHorizonTheme.amber
        case .finish: RideHorizonTheme.peach
        }
    }
}

struct CaptureLabelControls: View {
    var labels: [CaptureQuickLabel] = CaptureQuickLabel.allCases
    var compact = false
    let activeLabels: Set<CaptureQuickLabel>
    let startCaptureLabel: (CaptureQuickLabel) -> Void
    let stopCaptureLabel: (CaptureQuickLabel) -> Void

    private let columns = [
        GridItem(.flexible(), spacing: 10)
    ]

    var body: some View {
        LazyVGrid(columns: compact ? [GridItem(.adaptive(minimum: 140), spacing: 10)] : columns, spacing: 10) {
            ForEach(labels) { label in
                if compact {
                    Button {
                        if activeLabels.contains(label) { stopCaptureLabel(label) } else { startCaptureLabel(label) }
                    } label: {
                        Text(label.title).frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .tint(activeLabels.contains(label) ? RideHorizonTheme.peach : RideHorizonTheme.segmentedActive)
                    .accessibilityLabel(label.actionTitle(isActive: activeLabels.contains(label)))
                    .accessibilityValue(
                        localizedAppText(activeLabels.contains(label) ? "capture.label.active" : "capture.label.idle")
                    )
                    .accessibilityIdentifier("capture.label.\(label.id).action")
                } else {
                    CaptureLabelControlRow(
                        label: label,
                        isActive: activeLabels.contains(label),
                        start: { startCaptureLabel(label) },
                        stop: { stopCaptureLabel(label) }
                    )
                }
            }
        }
    }
}

private struct CaptureLabelControlRow: View {
    let label: CaptureQuickLabel
    let isActive: Bool
    let start: () -> Void
    let stop: () -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 10) {
                status
                Spacer(minLength: 8)
                actions
            }
            VStack(alignment: .leading, spacing: 10) {
                status
                actions
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, minHeight: 58, alignment: .leading)
        .background(RideHorizonTheme.inputFill, in: RoundedRectangle(cornerRadius: 10))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("capture.label.\(label.id)")
    }

    private var status: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label.title)
                .font(.headline)
                .foregroundStyle(.white)
            Text(stateText)
                .font(.caption)
                .foregroundStyle(.white)
                .accessibilityHidden(true)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label.title)
        .accessibilityValue(stateText)
    }

    private var stateText: String {
        localizedAppText(isActive ? "capture.label.active" : "capture.label.idle")
    }

    private var actions: some View {
        Button(role: isActive ? .destructive : nil) {
            if isActive {
                stop()
            } else {
                start()
            }
        } label: {
            Text(label.actionTitle(isActive: isActive))
                .font(.callout.weight(.bold))
                .foregroundStyle(CaptureActionButtonTone.forState(isActive: isActive).tint)
        }
        .buttonStyle(.plain)
        .frame(minHeight: 44)
        .contentShape(.rect)
        .accessibilityIdentifier("capture.label.\(label.id).action")
    }
}
