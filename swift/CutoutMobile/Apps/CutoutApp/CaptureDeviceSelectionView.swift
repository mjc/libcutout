import CutoutMobile
import SwiftUI

struct CaptureDeviceSelectionView: View {
    let sections: DevicePickerSections
    let researchDraft: CaptureResearchDraft?
    let embedsInNavigationStack: Bool
    let start: (DevicePickerRow, String) -> Bool
    @Environment(\.dismiss) private var dismiss

    init(
        sections: DevicePickerSections,
        researchDraft: CaptureResearchDraft? = nil,
        embedsInNavigationStack: Bool = true,
        start: @escaping (DevicePickerRow, String) -> Bool
    ) {
        self.sections = sections
        self.researchDraft = researchDraft
        self.embedsInNavigationStack = embedsInNavigationStack
        self.start = start
    }

    private var rows: [DevicePickerRow] {
        sections.supported + sections.probeRecommended + sections.unsupported
    }

    var body: some View {
        if embedsInNavigationStack {
            NavigationStack {
                selectionList
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) {
                            Button(localizedAppText("picker.capture_kind.cancel"), role: .cancel) { dismiss() }
                                .accessibilityIdentifier("captures.cancel")
                        }
                    }
            }
            .tint(RideHorizonTheme.peach)
            .accessibilityIdentifier("captures.device-selection")
        } else {
            selectionList
                .tint(RideHorizonTheme.peach)
                .accessibilityIdentifier("captures.device-selection")
        }
    }

    private var selectionList: some View {
        List {
            Section {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: localizedAppText("captures.new"),
                    subtitle: localizedAppText("captures.choose_device.subtitle")
                )
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
            }
            Section {
                ForEach(rows) { row in
                    NavigationLink {
                        CaptureStartView(
                            row: row,
                            researchDraft: researchDraft,
                            embedsInNavigationStack: embedsInNavigationStack,
                            start: start,
                            cancel: { dismiss() }
                        )
                    } label: {
                        CaptureDeviceSummary(row: row)
                    }
                    .accessibilityIdentifier("captures.select.\(row.id)")
                }
                if rows.isEmpty {
                    ContentUnavailableView(
                        localizedAppText("captures.no_devices"),
                        systemImage: "antenna.radiowaves.left.and.right",
                        description: Text(localizedAppText("captures.no_devices_hint"))
                    )
                }
            } header: {
                Text(localizedAppText("captures.choose_device.subtitle"))
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            } footer: {
                Text(localizedAppText("captures.choose_device.footer"))
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            }
            .listRowBackground(Color.clear)
            .listRowSeparatorTint(RideHorizonTheme.divider)
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(RideHorizonTheme.canvas)
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        .navigationTitle(localizedAppText("captures.choose_device"))
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar(embedsInNavigationStack ? .visible : .hidden, for: .navigationBar)
        #endif
    }
}

private struct CaptureStartView: View {
    let row: DevicePickerRow
    let researchDraft: CaptureResearchDraft?
    let embedsInNavigationStack: Bool
    let start: (DevicePickerRow, String) -> Bool
    let cancel: () -> Void
    @State private var description = ""
    @State private var startFailed = false

    private var draftSummary: String {
        guard let researchDraft else {
            return localizedAppText("captures.record_settings.add")
        }
        let enteredCount =
            researchDraft.values.values.filter {
                !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            }.count
            + researchDraft.states.values.filter { $0 == "off" || $0 == "true" || $0 == "false" || $0 == "unobserved" }
            .count
        if let catalog = researchDraft.catalog, enteredCount > 0 {
            return localizedAppText("captures.record_settings.staged_count", catalog.model, Int64(enteredCount))
        }
        if let catalog = researchDraft.catalog {
            return catalog.model
        }
        return localizedAppText("captures.record_settings.add")
    }

    private var privacyText: String {
        localizedAppText("captures.new.privacy_note") + " " + localizedAppText("captures.read_only")
    }

    var body: some View {
        List {
            Section {
                HorizonScreenHeader(
                    style: .detail(onBack: cancel),
                    title: localizedAppText("captures.new"),
                    subtitle: row.title
                )
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
            }
            Section {
                CaptureDeviceSummary(row: row)
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(localizedAppText("captures.status.label"))
                            .font(.caption)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                        Text(localizedAppText("captures.status.ready"))
                            .font(.headline)
                            .foregroundStyle(RideHorizonTheme.peach)
                            .accessibilityIdentifier("captures.new.status")
                    }
                    Spacer()
                    VStack(alignment: .trailing, spacing: 2) {
                        Text(localizedAppText("captures.time.label"))
                            .font(.caption)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                        Text("00:00")
                            .font(.headline.monospacedDigit())
                            .accessibilityIdentifier("captures.new.time")
                    }
                }
                .padding(.vertical, 4)
            }
            .listRowBackground(Color.clear)
            .listRowSeparatorTint(RideHorizonTheme.divider)

            if let researchDraft {
                Section {
                    NavigationLink {
                        CaptureSettingsWorksheet(
                            draft: researchDraft,
                            save: nil,
                            showsCancelToolbar: false
                        )
                    } label: {
                        Label {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(localizedAppText("capture.settings.worksheet.title"))
                                    .font(.headline)
                                Text(draftSummary)
                                    .font(.subheadline)
                                    .foregroundStyle(RideHorizonTheme.mutedInk)
                            }
                        } icon: {
                            Image(systemName: "pencil")
                                .foregroundStyle(RideHorizonTheme.peach)
                        }
                    }
                    .accessibilityIdentifier("captures.new.record-settings")
                }
                .listRowBackground(Color.clear)
                .listRowSeparatorTint(RideHorizonTheme.divider)
            }

            Section {
                TextField(localizedAppText("captures.description"), text: $description, axis: .vertical)
                    .textFieldStyle(HorizonTextFieldStyle())
                    .lineLimit(2...5)
                    .accessibilityIdentifier("captures.description")
            } footer: {
                Text(localizedAppText("captures.description_hint"))
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            }
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)

            Section {
                HorizonInfoBox(privacyText)
                HorizonPrimaryButton(localizedAppText("captures.start"), isEnabled: true) {
                    startFailed = !start(row, description)
                }
                .accessibilityIdentifier("captures.start")
                if startFailed {
                    Label(localizedAppText("captures.start_failed"), systemImage: "exclamationmark.triangle")
                        .foregroundStyle(RideHorizonTheme.coral)
                        .accessibilityIdentifier("captures.start-error")
                }
            }
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(RideHorizonTheme.canvas)
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        .navigationTitle(localizedAppText("captures.new"))
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar(embedsInNavigationStack ? .visible : .hidden, for: .navigationBar)
        #endif
        .accessibilityIdentifier("captures.setup")
        .toolbar {
            if embedsInNavigationStack {
                ToolbarItem(placement: .cancellationAction) {
                    Button(localizedAppText("picker.capture_kind.cancel"), role: .cancel, action: cancel)
                        .accessibilityIdentifier("captures.cancel")
                }
            }
        }
    }
}

private struct CaptureDeviceSummary: View {
    let row: DevicePickerRow

    private var primaryTitle: String {
        let trimmed = row.title.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? localizedAppText("captures.untitled") : trimmed
    }

    private var secondaryLabel: String? {
        let fallback = localizedAppText("captures.untitled")
        let candidates = [row.secondaryIdentity, row.subtitle]
        for candidate in candidates {
            guard let candidate else { continue }
            let trimmed = candidate.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty,
                trimmed.caseInsensitiveCompare(primaryTitle) != .orderedSame,
                trimmed.caseInsensitiveCompare(fallback) != .orderedSame
            else { continue }
            return trimmed
        }
        return nil
    }

    private var shortIdentifier: String? {
        let suffix = String(row.id.suffix(8)).uppercased()
        guard !suffix.isEmpty,
            suffix.caseInsensitiveCompare(primaryTitle) != .orderedSame,
            secondaryLabel.map({ $0.caseInsensitiveCompare(suffix) != .orderedSame }) ?? true
        else { return nil }
        return suffix
    }

    var body: some View {
        HStack(spacing: 12) {
            DeviceGlyph(row: row)
                .frame(width: 44, height: 44)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text(primaryTitle).font(.headline)
                if let secondaryLabel {
                    Text(secondaryLabel).font(.subheadline).foregroundStyle(.secondary)
                }
                if let shortIdentifier {
                    Text(shortIdentifier)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                }
            }
        }
        .padding(.vertical, 6)
        .accessibilityElement(children: .combine)
    }
}
