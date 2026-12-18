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
    @State private var isReplacing = false
    @State private var draftChemistry: MobileBatteryEstimatorChemistryDto?
    @State private var isUpdatingEstimator = false
    @State private var isHowItWorksExpanded = false

    private enum ChemistryOption: String, CaseIterable, Identifiable {
        case unknown, liIon, liPo, liFePO4, leadAcid

        var id: String { rawValue }

        var titleKey: String {
            switch self {
            case .unknown: "battery.estimator.chemistry.unknown"
            case .liIon: "battery.estimator.chemistry.li_ion"
            case .liPo: "battery.estimator.chemistry.li_po"
            case .liFePO4: "battery.estimator.chemistry.lifepo4"
            case .leadAcid: "battery.estimator.chemistry.lead_acid"
            }
        }

        var dtoValue: MobileBatteryEstimatorChemistryDto? {
            switch self {
            case .unknown: nil
            case .liIon: .liIon
            case .liPo: .liPo
            case .liFePO4: .liFePo4
            case .leadAcid: .leadAcid
            }
        }

        static func from(_ dto: MobileBatteryEstimatorChemistryDto?) -> Self {
            guard let dto else { return .unknown }
            switch dto {
            case .unknown: return .unknown
            case .liIon: return .liIon
            case .liPo: return .liPo
            case .liFePo4: return .liFePO4
            case .leadAcid: return .leadAcid
            }
        }
    }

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

    private func amberCallout(_ text: String) -> some View {
        Text(text)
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

    private var conflictCallout: some View {
        amberCallout(localizedAppText("battery.setup.conflict.explanation"))
    }

    private var chemistryPickerRow: some View {
        let selection = Binding<ChemistryOption>(
            get: {
                let source =
                    isReplacing
                    ? draftChemistry
                    : (model.batteryEstimatorPreferences?.chemistryOverride
                        ?? model.batteryEstimatorProjection?.eligibility.resolvedChemistry)
                return .from(source)
            },
            set: { newValue in
                if isReplacing {
                    draftChemistry = newValue.dtoValue
                } else {
                    Task { @MainActor in
                        isUpdatingEstimator = true
                        defer { isUpdatingEstimator = false }
                        _ = await model.setBatteryEstimatorChemistry(newValue.dtoValue)
                    }
                }
            }
        )
        return HorizonFlatRow(title: localizedAppText("battery.estimator.chemistry.label")) {
            EmptyView()
        } trailing: {
            Picker(localizedAppText("battery.estimator.chemistry.label"), selection: selection) {
                ForEach(ChemistryOption.allCases) { option in
                    Text(localizedAppText(option.titleKey)).tag(option)
                }
            }
            .labelsHidden()
            .pickerStyle(.menu)
            .tint(RideHorizonTheme.peach)
            .disabled(isSaving || isUpdatingEstimator)
            .accessibilityLabel(localizedAppText("battery.estimator.chemistry.label"))
            .accessibilityIdentifier("battery.estimator.chemistry")
        }
    }

    @ViewBuilder
    private func estimatorSection(_ projection: MobileBatteryEstimatorProjectionDto) -> some View {
        let isEnabled = model.batteryEstimatorPreferences?.enabled ?? projection.enabled
        let toggleBinding = Binding<Bool>(
            get: { model.batteryEstimatorPreferences?.enabled ?? projection.enabled },
            set: { newValue in
                Task { @MainActor in
                    isUpdatingEstimator = true
                    defer { isUpdatingEstimator = false }
                    _ = await model.setBatteryEstimatorEnabled(newValue)
                }
            }
        )
        VStack(alignment: .leading, spacing: 10) {
            Toggle(isOn: toggleBinding) {
                Text(localizedAppText("battery.estimator.title"))
                    .font(.body.weight(.medium))
                    .foregroundStyle(RideHorizonTheme.ink)
            }
            .tint(RideHorizonTheme.peach)
            .disabled(isUpdatingEstimator || isSaving)
            .accessibilityIdentifier("battery.estimator.toggle")
            .padding(.vertical, 4)

            if let estimatorError = model.batteryEstimatorError {
                Text(estimatorError)
                    .font(.footnote)
                    .foregroundStyle(RideHorizonTheme.coral)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("battery.estimator.error")
            }

            if !isEnabled {
                Text(localizedAppText("battery.estimator.off_hint"))
                    .font(.footnote)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .fixedSize(horizontal: false, vertical: true)
            } else if projection.needsPackReview {
                amberCallout(localizedAppText("battery.estimator.paused.confirm_pack"))
            } else if projection.esrStatus == .paused {
                amberCallout(localizedAppText("battery.estimator.paused.stale"))
            } else {
                estimatorSummaryCard(projection)

                if projection.coulombStatus == .needsChemistry && projection.ocvStatus == .needsChemistry {
                    VStack(alignment: .leading, spacing: 10) {
                        estimatorPhaseRow(labelKey: "battery.estimator.phase.esr", status: projection.esrStatus)
                        let hintKey =
                            setup?.capacityWh != nil
                            ? "battery.estimator.hint.choose_chemistry"
                            : "battery.estimator.hint.choose_chemistry_and_wh"
                        Text(localizedAppText(hintKey))
                            .font(.footnote)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                } else {
                    VStack(spacing: 0) {
                        estimatorPhaseRow(labelKey: "battery.estimator.phase.esr", status: projection.esrStatus)
                        estimatorPhaseRow(labelKey: "battery.estimator.phase.coulomb", status: projection.coulombStatus)
                        estimatorPhaseRow(labelKey: "battery.estimator.phase.ocv", status: projection.ocvStatus)
                    }
                }

                VStack(alignment: .leading, spacing: 0) {
                    Button {
                        isHowItWorksExpanded.toggle()
                    } label: {
                        HStack(spacing: 8) {
                            Text(localizedAppText("battery.estimator.how_it_works"))
                                .font(.body.weight(.medium))
                                .foregroundStyle(RideHorizonTheme.ink)
                            Spacer(minLength: 8)
                            Image(systemName: isHowItWorksExpanded ? "chevron.down" : "chevron.right")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                                .accessibilityHidden(true)
                        }
                        .frame(minHeight: 44)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityValue(isHowItWorksExpanded ? "Expanded" : "Collapsed")

                    if isHowItWorksExpanded {
                        VStack(alignment: .leading, spacing: 8) {
                            Text(localizedAppText("battery.estimator.how_it_works.esr_coulomb"))
                                .font(.footnote)
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                                .fixedSize(horizontal: false, vertical: true)

                            VStack(spacing: 0) {
                                estimatorDetailRow(
                                    "battery.estimator.detail.measured_voltage",
                                    value: voltageText(projection.observedVoltageMv)
                                )
                                estimatorDetailRow(
                                    "battery.estimator.detail.corrected_voltage",
                                    value: voltageText(projection.compensatedVoltageMv)
                                )
                                estimatorDetailRow(
                                    "battery.estimator.detail.reported_charge",
                                    value: percentText(projection.reportedSocPercent)
                                )
                                estimatorDetailRow(
                                    "battery.estimator.detail.sag_adjusted_charge",
                                    value: percentText(projection.esrVoltageSocPercent)
                                )
                                estimatorDetailRow(
                                    "battery.estimator.detail.counted_charge",
                                    value: percentText(projection.coulombSocPercent)
                                )
                                estimatorDetailRow(
                                    "battery.estimator.detail.remaining_energy",
                                    value: energyWhText(projection.coulombWhRemainingMilliwattHours)
                                )
                            }

                            Text(localizedAppText("battery.estimator.how_it_works.ocv"))
                                .font(.footnote)
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                                .fixedSize(horizontal: false, vertical: true)
                                .padding(.top, 4)

                            if projection.eligibility.supportsOcvLearning {
                                let coverage =
                                    "\(RideUnits.permillePercentText(projection.ocvCoveragePermille))\(RideUnits.percentUnit)"
                                let ocvValue =
                                    projection.ocvCurveActive
                                    ? "\(localizedAppText("battery.estimator.status.active")) · \(coverage)"
                                    : coverage
                                estimatorDetailRow("battery.estimator.detail.estimated_ocv", value: ocvValue)
                            }
                        }
                        .padding(.top, 8)
                        .padding(.bottom, 12)
                    }

                    RideHorizonTheme.divider
                        .frame(height: 1)
                        .accessibilityHidden(true)
                }
            }
        }
    }

    @ViewBuilder
    private func estimatorSummaryCard(_ projection: MobileBatteryEstimatorProjectionDto) -> some View {
        let reportedSoc = projection.reportedSocPercent
        let estimatedSoc = projection.selectedSocPercent
        if reportedSoc != nil || estimatedSoc != nil {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(localizedAppText("battery.estimator.summary.reported"))
                        .font(.caption)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                    Text(percentText(reportedSoc))
                        .font(.title2.bold().monospacedDigit())
                        .foregroundStyle(RideHorizonTheme.peach)
                }
                Spacer()
                VStack(alignment: .trailing, spacing: 2) {
                    Text(localizedAppText("battery.estimator.summary.estimated"))
                        .font(.caption)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                    Text(percentText(estimatedSoc))
                        .font(.title2.bold().monospacedDigit())
                        .foregroundStyle(RideHorizonTheme.mint)
                }
            }
            .padding(14)
            .background(
                LinearGradient(
                    colors: [
                        Color(red: 0x30 / 255.0, green: 0x23 / 255.0, blue: 0x33 / 255.0),
                        Color(red: 0x1B / 255.0, green: 0x1A / 255.0, blue: 0x2A / 255.0),
                    ],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                ),
                in: RoundedRectangle(cornerRadius: 16)
            )
            .accessibilityElement(children: .combine)
        }
    }

    private func estimatorPhaseRow(
        labelKey: String,
        status: MobileBatteryEstimatorSubsystemStatusDto
    ) -> some View {
        let isReady = Self.isReadyStatus(status)
        return HorizonFlatRow(title: localizedAppText(labelKey)) {
            EmptyView()
        } trailing: {
            HStack(spacing: 6) {
                if isReady {
                    Circle()
                        .fill(RideHorizonTheme.mint)
                        .frame(width: 6, height: 6)
                        .accessibilityHidden(true)
                }
                Text(localizedAppText(Self.statusTitleKey(status)))
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(isReady ? RideHorizonTheme.mint : RideHorizonTheme.mutedInk)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private func estimatorDetailRow(_ key: String, value: String) -> some View {
        HorizonFlatRow(title: localizedAppText(key)) {
            EmptyView()
        } trailing: {
            Text(value)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(RideHorizonTheme.ink)
                .monospacedDigit()
        }
        .accessibilityElement(children: .combine)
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
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: localizedAppText("battery.estimator.screen_title"),
                    subtitle: model.selectedRideTitle ?? ""
                ) {
                    if !isEditing {
                        Button {
                            dismiss()
                        } label: {
                            Text(pevLocalizedText("music.done"))
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(RideHorizonTheme.peach)
                                .padding(.horizontal, 14)
                                .frame(minHeight: 36)
                                .background(RideHorizonTheme.inputFill.opacity(0.85), in: Capsule())
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("battery.setup.done")
                    }
                }
                .padding(.horizontal, -20)

                if setup?.canEdit == false {
                    VStack(alignment: .leading, spacing: 6) {
                        HorizonSectionLabel(localizedAppText("battery.setup.current"))
                        valueRow("battery.setup.capacity", value: capacityText(setup?.capacityWh))
                    }
                    HorizonInfoBox(localizedAppText("battery.estimator.moving_hint"))
                } else {
                    if !isEditing,
                        let projection = model.batteryEstimatorProjection,
                        projection.eligibility.showInSettings
                    {
                        estimatorSection(projection)
                    }

                    VStack(alignment: .leading, spacing: 6) {
                        HorizonSectionLabel(localizedAppText("battery.estimator.details_header"))
                        VStack(spacing: 0) {
                            chemistryPickerRow
                            if let series = setup?.seriesCells, series > 0, !isReplacing {
                                valueRow("battery.estimator.series_cells", value: "\(series)S")
                            }
                            if setup?.capacityWh != nil && !isReplacing {
                                if let confirmed = setup?.confirmedSeriesCells {
                                    valueRow("battery.setup.confirmed_series", value: "\(confirmed)S")
                                }
                                if setup?.needsReview != true {
                                    HorizonFlatRow(
                                        title: localizedAppText("battery.setup.capacity_short"),
                                        subtitle: sourceText(setup?.source)
                                    ) {
                                        EmptyView()
                                    } trailing: {
                                        Text(capacityText(setup?.capacityWh))
                                            .font(.body.weight(.semibold))
                                            .foregroundStyle(RideHorizonTheme.peach)
                                            .monospacedDigit()
                                    }
                                    .accessibilityElement(children: .combine)
                                }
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
                                isReplacing = false
                                draftChemistry = nil
                                errorText = nil
                                _ = model.loadBatterySetup(token: token)
                                setup = model.batterySetup
                                model.refreshBatteryEstimator()
                            }

                            if setup?.savedWh != nil {
                                resetRowButton
                            }
                        }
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
                                        setup?.capacityWh == nil
                                            ? "battery.setup.set_capacity" : "battery.setup.edit"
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
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 28)
        }
        .scrollContentBackground(.hidden)
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        .horizonScreenCanvas()
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
            .scrollDismissesKeyboard(.interactively)
        #endif
        .task { await load() }
        .onChange(of: model.device.deviceSessionSnapshot?.connection.token) { _, currentToken in
            if currentToken != token { dismiss() }
        }
        .onChange(of: model.batterySetup?.capacityWh) { _, _ in refreshReadbackIfIdle() }
        .onChange(of: model.batterySetup?.seriesCells) { _, _ in refreshReadbackIfIdle() }
        .onChange(of: model.batterySetup?.needsReview) { _, _ in refreshReadbackIfIdle() }
        .onChange(of: model.batterySetup?.canEdit) { _, _ in refreshReadbackIfIdle() }
        .onChange(of: model.batterySetup?.packRevision) { _, _ in refreshReadbackIfIdle() }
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
        isReplacing = replacing
        if replacing {
            draftChemistry = nil
            selectedVariantID = nil
            wattHours = ""
            ampHours = ""
            nominalVolts = ""
            mode = setup?.candidates.isEmpty == false ? .variant : .wattHours
        } else {
            draftChemistry = nil
            wattHours = (setup?.savedWh ?? setup?.capacityWh).map(String.init) ?? ""
            mode =
                setup?.savedWh != nil && setup?.selectedVariantId != nil && setup?.candidates.isEmpty == false
                ? .variant : .wattHours
        }
    }

    private func refreshReadbackIfIdle() {
        guard model.device.deviceSessionSnapshot?.connection.token == token else { return }
        setup = model.batterySetup
        model.refreshBatteryEstimator()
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

    private func voltageText(_ millivolts: UInt32?) -> String {
        guard let millivolts else { return "—" }
        return "\(RideUnits.voltageText(millivolts: millivolts, fractionDigits: 1)) \(RideUnits.voltageUnit)"
    }

    private func percentText(_ percent: UInt8?) -> String {
        guard let percent else { return "—" }
        return "\(RideUnits.percentText(percent))\(RideUnits.percentUnit)"
    }

    private func energyWhText(_ milliwattHours: UInt64?) -> String {
        guard let milliwattHours else { return "—" }
        let (microwattHours, overflow) = milliwattHours.multipliedReportingOverflow(by: 1_000)
        guard !overflow else { return "—" }
        let display = RideUnits.energyWhDisplay(microwattHours: microwattHours)
        return "\(RideUnits.formattedTelemetryValue(display)) Wh"
    }

    private static func statusTitleKey(_ status: MobileBatteryEstimatorSubsystemStatusDto) -> String {
        switch status {
        case .active: "battery.estimator.status.active"
        case .collectingData: "battery.estimator.status.collecting"
        case .learning: "battery.estimator.status.learning"
        case .inactive, .unsupported: "battery.estimator.status.inactive"
        case .paused: "battery.estimator.status.paused"
        case .needsCellCount: "battery.estimator.status.needs_cells"
        case .needsCapacity: "battery.estimator.status.needs_capacity"
        case .needsChemistry: "battery.estimator.status.needs_chemistry"
        case .needsPackProfile: "battery.estimator.status.needs_profile"
        }
    }

    private static func isReadyStatus(_ status: MobileBatteryEstimatorSubsystemStatusDto) -> Bool {
        switch status {
        case .active, .learning:
            true
        case .inactive, .unsupported, .paused, .collectingData, .needsCellCount, .needsCapacity,
            .needsChemistry, .needsPackProfile:
            false
        }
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
        model.refreshBatteryEstimator()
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
        let wasReplacing = isReplacing
        let replacementChemistry = draftChemistry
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
            isReplacing = false
            draftChemistry = nil
            if wasReplacing {
                _ = await model.setBatteryEstimatorChemistry(replacementChemistry)
            } else {
                model.refreshBatteryEstimator()
            }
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
            isReplacing = false
            draftChemistry = nil
            mode = resetSetup.candidates.isEmpty ? .wattHours : .variant
            selectedVariantID = nil
            wattHours = ""
            ampHours = ""
            nominalVolts = ""
            model.refreshBatteryEstimator()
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
