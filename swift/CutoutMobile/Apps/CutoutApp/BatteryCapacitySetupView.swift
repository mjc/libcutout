import CutoutMobile
import CutoutMobileFFI
import SwiftUI

struct BatteryCapacitySetupView: View {
    let model: CutoutAppModel
    let token: ConnectionAttemptToken

    @Environment(\.dismiss) private var dismiss
    @State private var setup: MobileBatterySetupDto?
    @State private var mode: EntryMode = .variant
    @State private var selectedVariantID: String?
    @State private var wattHours = ""
    @State private var ampHours = ""
    @State private var nominalVolts = ""
    @State private var errorText: String?
    @State private var isSaving = false
    @State private var isEditing = false

    private enum EntryMode: String, CaseIterable, Identifiable {
        case variant, wattHours, ampHours
        var id: String { rawValue }
        var titleKey: String {
            switch self {
            case .variant: "battery.setup.mode.variant"
            case .wattHours: "battery.setup.mode.wh"
            case .ampHours: "battery.setup.mode.ah_voltage"
            }
        }
    }

    @ViewBuilder
    private var entryForm: some View {
        Section(localizedAppText("battery.setup.variants")) {
            Picker(localizedAppText("battery.setup.entry_method"), selection: $mode) {
                ForEach(availableModes) { item in
                    Text(localizedAppText(item.titleKey)).tag(item)
                }
            }
            .pickerStyle(.segmented)

            switch mode {
            case .variant:
                variantPicker
            case .wattHours:
                TextField(localizedAppText("battery.setup.watt_hours"), text: $wattHours)
                    #if os(iOS)
                        .keyboardType(.decimalPad)
                    #endif
                    .accessibilityIdentifier("battery.setup.wh")
            case .ampHours:
                TextField(localizedAppText("battery.setup.amp_hours"), text: $ampHours)
                    #if os(iOS)
                        .keyboardType(.decimalPad)
                    #endif
                    .accessibilityIdentifier("battery.setup.ah")
                TextField(localizedAppText("battery.setup.nominal_voltage"), text: $nominalVolts)
                    #if os(iOS)
                        .keyboardType(.decimalPad)
                    #endif
                    .accessibilityIdentifier("battery.setup.nominal-volts")
                Text(localizedAppText("battery.setup.nominal_voltage.help"))
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            Text(localizedAppText("battery.setup.custom_hint"))
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder
    private var variantPicker: some View {
        if let candidates = setup?.candidates, !candidates.isEmpty {
            Picker(localizedAppText("battery.setup.variant"), selection: $selectedVariantID) {
                Text(localizedAppText("battery.setup.choose_variant"))
                    .tag(String?.none)
                ForEach(candidates, id: \.id) { (candidate: MobileBatteryVariantDto) in
                    Text(verbatim: variantTitle(candidate))
                        .tag(String?(candidate.id))
                }
            }
        } else {
            Text(localizedAppText("battery.setup.no_variants"))
                .foregroundStyle(.secondary)
        }
    }

    private func variantTitle(_ candidate: MobileBatteryVariantDto) -> String {
        "\(candidate.label) · \(candidate.wattHours) Wh"
    }

    var body: some View {
        NavigationStack {
            Form {
                Section(localizedAppText("battery.setup.current")) {
                    valueRow("battery.setup.capacity", value: capacityText(setup?.capacityWh))
                    valueRow("battery.setup.source", value: sourceText(setup?.source))
                    if let series = setup?.seriesCells {
                        valueRow("battery.setup.series", value: "\(series)S")
                    }
                    if let confirmed = setup?.confirmedSeriesCells {
                        valueRow("battery.setup.confirmed_series", value: "\(confirmed)S")
                    }
                    if setup?.needsReview == true && isEditing {
                        Text(localizedAppText("battery.setup.conflict.explanation"))
                            .font(.footnote)
                            .foregroundStyle(.orange)
                    }
                }

                if setup?.canEdit == true && isEditing {
                    entryForm
                    Section {
                        Button(localizedAppText("common.cancel")) {
                            isEditing = false
                            errorText = nil
                            _ = model.loadBatterySetup(token: token)
                            setup = model.batterySetup
                        }
                        .disabled(isSaving)
                        Button {
                            Task { await save() }
                        } label: {
                            if isSaving {
                                ProgressView()
                            } else {
                                Text(
                                    localizedAppText(
                                        setup?.needsReview == true
                                            ? "battery.setup.conflict.confirm_action"
                                            : "battery.setup.save"
                                    ))
                            }
                        }
                        .disabled(isSaving || !hasEntry)
                        .accessibilityIdentifier("battery.setup.save")

                        if setup?.savedWh != nil {
                            Button(role: .destructive) {
                                Task { await reset() }
                            } label: {
                                Text(localizedAppText("battery.setup.reset"))
                            }
                            .disabled(isSaving)
                            .accessibilityIdentifier("battery.setup.reset")
                        }
                    }
                } else if setup?.canEdit == false {
                    Section {
                        Text(localizedAppText("battery.setup.stop_to_edit"))
                            .foregroundStyle(.secondary)
                    }
                } else if setup == nil {
                    Section { ProgressView() }
                } else {
                    Section {
                        if setup?.capacityWh != nil {
                            Button(localizedAppText("battery.setup.edit")) { beginEditing(replacing: false) }
                                .accessibilityIdentifier("battery.setup.edit")
                            Button(localizedAppText("battery.setup.replace")) { beginEditing(replacing: true) }
                                .accessibilityIdentifier("battery.setup.replace")
                            if setup?.savedWh != nil {
                                Button(role: .destructive) {
                                    Task { await reset() }
                                } label: {
                                    Text(localizedAppText("battery.setup.reset"))
                                }
                                .disabled(isSaving)
                                .accessibilityIdentifier("battery.setup.reset")
                            }
                        } else {
                            Button(
                                localizedAppText(
                                    setup?.capacityWh == nil ? "battery.setup.set_capacity" : "battery.setup.edit"
                                )
                            ) {
                                beginEditing(replacing: setup?.capacityWh == nil)
                            }
                            .accessibilityIdentifier("battery.setup.edit")
                        }
                    }
                }

                if setup?.needsReview == true && !isEditing {
                    Section {
                        Text(localizedAppText("battery.setup.conflict.explanation"))
                            .foregroundStyle(.orange)
                        Button(localizedAppText("battery.setup.review")) {
                            beginEditing(replacing: false)
                        }
                    }
                }

                if let errorText {
                    Section {
                        Text(errorText)
                            .foregroundStyle(.red)
                            .accessibilityIdentifier("battery.setup.error")
                    }
                }
            }
            .navigationTitle(localizedAppText("battery.setup.title"))
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(localizedAppText("common.cancel")) { dismiss() }
                }
            }
            .task { await load() }
            .onChange(of: model.device.deviceSessionSnapshot?.connection.token) { _, currentToken in
                if currentToken != token { dismiss() }
            }
            .onChange(of: model.batterySetup?.capacityWh) { _, _ in refreshReadbackIfIdle() }
            .onChange(of: model.batterySetup?.seriesCells) { _, _ in refreshReadbackIfIdle() }
            .onChange(of: model.batterySetup?.needsReview) { _, _ in refreshReadbackIfIdle() }
            .onChange(of: model.batterySetup?.canEdit) { _, _ in refreshReadbackIfIdle() }
        }
    }

    private var hasEntry: Bool {
        switch mode {
        case .variant: selectedVariantID != nil
        case .wattHours: !wattHours.trimmingCharacters(in: .whitespaces).isEmpty
        case .ampHours:
            !ampHours.trimmingCharacters(in: .whitespaces).isEmpty
                && !nominalVolts.trimmingCharacters(in: .whitespaces).isEmpty
        }
    }

    private var availableModes: [EntryMode] {
        setup?.candidates.isEmpty == false ? EntryMode.allCases : [.wattHours, .ampHours]
    }

    private func beginEditing(replacing: Bool) {
        isEditing = true
        if replacing {
            selectedVariantID = nil
            wattHours = ""
            ampHours = ""
            nominalVolts = ""
            mode = setup?.candidates.isEmpty == false ? .variant : .wattHours
        } else {
            wattHours = (setup?.savedWh ?? setup?.capacityWh).map(String.init) ?? ""
            mode =
                setup?.savedWh != nil && setup?.selectedVariantId != nil && setup?.candidates.isEmpty == false
                ? .variant : .wattHours
        }
    }

    private func refreshReadbackIfIdle() {
        guard model.device.deviceSessionSnapshot?.connection.token == token else { return }
        setup = model.batterySetup
    }

    private func valueRow(_ key: String, value: String) -> some View {
        LabeledContent(localizedAppText(key), value: value)
    }

    private func capacityText(_ value: UInt32?) -> String {
        guard let value else { return localizedAppText("battery.setup.unavailable") }
        return "\(value) Wh"
    }

    private func sourceText(_ source: MobileBatteryCapacitySourceDto?) -> String {
        switch source {
        case .stock: localizedAppText("battery.setup.source.stock")
        case .controller: localizedAppText("battery.setup.source.controller")
        case .rider: localizedAppText("battery.setup.source.rider")
        case .variant: localizedAppText("battery.setup.source.variant")
        case .unknown, nil: localizedAppText("battery.setup.source.unknown")
        }
    }

    @MainActor private func load() async {
        guard model.device.deviceSessionSnapshot?.connection.token == token else { return }
        setup = model.loadBatterySetup(token: token)
        if let setup {
            selectedVariantID = setup.selectedVariantId
            isEditing = setup.capacityWh == nil || setup.needsReview
            mode =
                !setup.candidates.isEmpty && (setup.savedWh == nil || setup.selectedVariantId != nil)
                ? .variant : .wattHours
            wattHours = (setup.savedWh ?? setup.capacityWh).map(String.init) ?? ""
        }
    }

    @MainActor private func save() async {
        guard let setup, model.device.deviceSessionSnapshot?.connection.token == token else {
            errorText = localizedAppText("battery.setup.error.stale")
            return
        }
        isSaving = true
        errorText = nil
        defer { isSaving = false }
        do {
            let result = try await model.saveBatterySetup(
                token: token,
                draft: MobileBatteryDraftDto(
                    expectedRevision: setup.revision,
                    wattHours: mode == .wattHours ? wattHours : "",
                    ampHours: mode == .ampHours ? ampHours : "",
                    nominalVolts: mode == .ampHours ? nominalVolts : "",
                    variantId: mode == .variant ? selectedVariantID : nil,
                    confirmConflict: setup.needsReview
                )
            )
            self.setup = result
            isEditing = false
            if result.needsReview {
                errorText = localizedAppText("battery.setup.conflict.explanation")
            }
        } catch let error as MobileBatterySetupError {
            errorText = localizedAppText(Self.errorKey(error))
            self.setup = model.loadBatterySetup(token: token) ?? setup
        } catch {
            errorText = localizedAppText("battery.setup.error.storage")
        }
    }

    @MainActor private func reset() async {
        guard let setup, model.device.deviceSessionSnapshot?.connection.token == token else { return }
        isSaving = true
        errorText = nil
        defer { isSaving = false }
        do {
            let resetSetup = try await model.resetBatterySetup(token: token, expectedRevision: setup.revision)
            self.setup = resetSetup
            isEditing = resetSetup.capacityWh == nil || resetSetup.needsReview
            mode = resetSetup.candidates.isEmpty ? .wattHours : .variant
            selectedVariantID = nil
            wattHours = ""
            ampHours = ""
            nominalVolts = ""
        } catch let error as MobileBatterySetupError {
            errorText = localizedAppText(Self.errorKey(error))
            self.setup = model.loadBatterySetup(token: token) ?? setup
        } catch {
            errorText = localizedAppText("battery.setup.error.storage")
        }
    }

    private static func errorKey(_ error: MobileBatterySetupError) -> String {
        switch error {
        case .InvalidInput: "battery.setup.error.invalid"
        case .Conflict: "battery.setup.error.conflict"
        case .Stale: "battery.setup.error.stale"
        case .Moving: "battery.setup.error.moving"
        case .Storage: "battery.setup.error.storage"
        }
    }
}
