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

    private enum EntryMode: String, CaseIterable, Identifiable, Hashable {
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
        VStack(alignment: .leading, spacing: 14) {
            HorizonSectionLabel(localizedAppText("battery.setup.variants"))

            HorizonSegmentedControl(
                availableModes.map { .init(localizedAppText($0.titleKey), value: $0) },
                selection: $mode
            )
            .accessibilityLabel(localizedAppText("battery.setup.entry_method"))

            switch mode {
            case .variant:
                variantPicker
            case .wattHours:
                batteryTextField(
                    labelKey: "battery.setup.watt_hours",
                    text: $wattHours,
                    identifier: "battery.setup.wh"
                )
            case .ampHours:
                batteryTextField(
                    labelKey: "battery.setup.amp_hours",
                    text: $ampHours,
                    identifier: "battery.setup.ah"
                )
                batteryTextField(
                    labelKey: "battery.setup.nominal_voltage",
                    text: $nominalVolts,
                    identifier: "battery.setup.nominal-volts"
                )
                HorizonInfoBox(localizedAppText("battery.setup.nominal_voltage.help"))
            }

            Text(localizedAppText("battery.setup.custom_hint"))
                .font(.footnote)
                .foregroundStyle(RideHorizonTheme.mutedInk)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func batteryTextField(labelKey: String, text: Binding<String>, identifier: String) -> some View {
        let label = localizedAppText(labelKey)
        return VStack(alignment: .leading, spacing: 6) {
            Text(label)
                .font(.subheadline.weight(.medium))
                .foregroundStyle(RideHorizonTheme.mutedInk)
            HorizonInputBox {
                TextField(label, text: text)
                    .labelsHidden()
                    .foregroundStyle(RideHorizonTheme.ink)
                    .frame(minHeight: 48)
                    #if os(iOS)
                        .keyboardType(.decimalPad)
                    #endif
                    .accessibilityLabel(label)
                    .accessibilityIdentifier(identifier)
            }
        }
    }

    @ViewBuilder
    private var variantPicker: some View {
        if let candidates = setup?.candidates, !candidates.isEmpty {
            VStack(alignment: .leading, spacing: 4) {
                if selectedVariantID == nil {
                    Text(localizedAppText("battery.setup.choose_variant"))
                        .font(.footnote)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                }
                VStack(spacing: 0) {
                    ForEach(candidates, id: \.id) { (candidate: MobileBatteryVariantDto) in
                        let isSelected = selectedVariantID == candidate.id
                        Button {
                            selectedVariantID = candidate.id
                        } label: {
                            HorizonFlatRow(title: candidate.label, subtitle: "\(candidate.wattHours) Wh") {
                                EmptyView()
                            } trailing: {
                                if isSelected {
                                    Image(systemName: "checkmark")
                                        .font(.body.weight(.semibold))
                                        .foregroundStyle(RideHorizonTheme.peach)
                                        .accessibilityHidden(true)
                                }
                            }
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(variantTitle(candidate))
                        .accessibilityAddTraits(isSelected ? .isSelected : [])
                    }
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(localizedAppText("battery.setup.variant"))
        } else {
            HorizonInfoBox(localizedAppText("battery.setup.no_variants"))
        }
    }

    private func variantTitle(_ candidate: MobileBatteryVariantDto) -> String {
        "\(candidate.label) · \(candidate.wattHours) Wh"
    }

    private var conflictCallout: some View {
        Text(localizedAppText("battery.setup.conflict.explanation"))
            .font(.subheadline)
            .foregroundStyle(RideHorizonTheme.amber)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(14)
            .background(RideHorizonTheme.infoCardFill, in: RoundedRectangle(cornerRadius: 14))
            .overlay(
                RoundedRectangle(cornerRadius: 14)
                    .stroke(RideHorizonTheme.amber.opacity(0.4), lineWidth: 1)
            )
    }

    private var resetRowButton: some View {
        Button(role: .destructive) {
            Task { await reset() }
        } label: {
            HorizonFlatRow(title: localizedAppText("battery.setup.reset")) {
                Image(systemName: "arrow.uturn.backward")
                    .foregroundStyle(RideHorizonTheme.coral)
                    .accessibilityHidden(true)
            } trailing: {
                EmptyView()
            }
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(isSaving)
        .accessibilityIdentifier("battery.setup.reset")
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    VStack(alignment: .leading, spacing: 6) {
                        HorizonSectionLabel(localizedAppText("battery.setup.current"))
                        VStack(spacing: 0) {
                            valueRow("battery.setup.capacity", value: capacityText(setup?.capacityWh))
                            valueRow("battery.setup.source", value: sourceText(setup?.source))
                            if let series = setup?.seriesCells {
                                valueRow("battery.setup.series", value: "\(series)S")
                            }
                            if let confirmed = setup?.confirmedSeriesCells {
                                valueRow("battery.setup.confirmed_series", value: "\(confirmed)S")
                            }
                        }
                        if setup?.needsReview == true && isEditing {
                            conflictCallout
                                .padding(.top, 8)
                        }
                    }

                    if setup?.canEdit == true && isEditing {
                        entryForm

                        VStack(spacing: 12) {
                            HorizonPrimaryButton(
                                localizedAppText(
                                    setup?.needsReview == true
                                        ? "battery.setup.conflict.confirm_action"
                                        : "battery.setup.save"
                                ),
                                isEnabled: !isSaving && hasEntry
                            ) {
                                Task { await save() }
                            }
                            .overlay {
                                if isSaving {
                                    ProgressView()
                                        .tint(RideHorizonTheme.bannerInk)
                                }
                            }
                            .accessibilityIdentifier("battery.setup.save")

                            HorizonSecondaryButton(localizedAppText("common.cancel"), isEnabled: !isSaving) {
                                isEditing = false
                                errorText = nil
                                _ = model.loadBatterySetup(token: token)
                                setup = model.batterySetup
                            }

                            if setup?.savedWh != nil {
                                resetRowButton
                            }
                        }
                    } else if setup?.canEdit == false {
                        HorizonInfoBox(localizedAppText("battery.setup.stop_to_edit"))
                    } else if setup == nil {
                        HStack {
                            Spacer()
                            ProgressView()
                                .tint(RideHorizonTheme.peach)
                            Spacer()
                        }
                        .padding(.vertical, 12)
                    } else {
                        VStack(spacing: 12) {
                            if setup?.capacityWh != nil {
                                HorizonPrimaryButton(localizedAppText("battery.setup.edit")) {
                                    beginEditing(replacing: false)
                                }
                                .accessibilityIdentifier("battery.setup.edit")

                                HorizonSecondaryButton(localizedAppText("battery.setup.replace")) {
                                    beginEditing(replacing: true)
                                }
                                .accessibilityIdentifier("battery.setup.replace")

                                if setup?.savedWh != nil {
                                    resetRowButton
                                }
                            } else {
                                HorizonPrimaryButton(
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
                        VStack(alignment: .leading, spacing: 12) {
                            conflictCallout
                            HorizonPrimaryButton(localizedAppText("battery.setup.review")) {
                                beginEditing(replacing: false)
                            }
                        }
                    }

                    if let errorText {
                        Text(errorText)
                            .font(.footnote)
                            .foregroundStyle(RideHorizonTheme.coral)
                            .fixedSize(horizontal: false, vertical: true)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .accessibilityIdentifier("battery.setup.error")
                    }
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 16)
            }
            .scrollContentBackground(.hidden)
            .background(RideHorizonTheme.canvas.ignoresSafeArea())
            .foregroundStyle(RideHorizonTheme.ink)
            .tint(RideHorizonTheme.peach)
            .horizonScreenCanvas()
            .navigationTitle(localizedAppText("battery.setup.title"))
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
                .scrollDismissesKeyboard(.interactively)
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
        HorizonFlatRow(title: localizedAppText(key)) {
            EmptyView()
        } trailing: {
            Text(value)
                .font(.body.weight(.semibold))
                .foregroundStyle(RideHorizonTheme.peach)
                .monospacedDigit()
        }
        .accessibilityElement(children: .combine)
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
