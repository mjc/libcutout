import CutoutMobile
import CutoutMobileFFI
import SwiftUI

enum ChargingSpotEditorField: Hashable {
    case latitude, longitude, accessNote, name, hours, amount, currency, outletCount
    case supplyVoltage(UUID)
    case supplyConnector(UUID)
}

struct ChargingSpotEditorView: View {
    @Bindable var model: ChargingSpotEditorModel
    let onCancel: () -> Void
    var onSuspend: (() -> Void)? = nil
    let onSaved: (MobileChargingWriteReceiptDto) -> Void

    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOverEnabled
    @FocusState private var focusedField: ChargingSpotEditorField?
    @State private var selectedDetent: PresentationDetent = .medium
    @State private var outletCountText: String
    @State private var hasInvalidOutletCountText = false

    init(
        model: ChargingSpotEditorModel,
        onCancel: @escaping () -> Void,
        onSuspend: (() -> Void)? = nil,
        onSaved: @escaping (MobileChargingWriteReceiptDto) -> Void
    ) {
        self.model = model
        self.onCancel = onCancel
        self.onSuspend = onSuspend
        self.onSaved = onSaved
        _outletCountText = State(initialValue: String(model.outletCount))
        _selectedDetent = State(initialValue: model.isEditing || model.areOptionalDetailsExpanded ? .large : .medium)
    }

    private var isSaving: Bool { model.stage == .saving }

    private var editorHeader: some View {
        HStack(spacing: 10) {
            Button(action: onCancel) {
                Image(systemName: "chevron.left")
                    .font(.system(size: 17, weight: .semibold))
                    .frame(width: 44, height: 44)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(localizedAppText("charging.editor.cancel"))
            .accessibilityIdentifier("charging.editor.cancel")
            VStack(alignment: .leading, spacing: 2) {
                Text(
                    model.isEditing
                        ? localizedAppText("charging.editor.edit_title")
                        : localizedAppText("charging.editor.title")
                )
                .font(.headline.weight(.bold))
                Text(localizedAppText("charging.map.label"))
                    .font(.caption)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 12)
        .frame(minHeight: 52)
        .background(Color(red: 0x12 / 255, green: 0x10 / 255, blue: 0x19 / 255))
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
    }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                editorHeader
                ScrollView {
                    VStack(alignment: .leading, spacing: 20) {
                        requiredDetails
                        if model.hasInvalidOptionalDetails && !model.areOptionalDetailsExpanded {
                            Button {
                                model.areOptionalDetailsExpanded = true
                            } label: {
                                Label(
                                    localizedAppText("charging.editor.error.optional_details"),
                                    systemImage: "exclamationmark.circle.fill"
                                )
                                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                                .foregroundStyle(.red)
                            }
                            .accessibilityIdentifier("charging.editor.optional-details-error")
                        }
                        DisclosureGroup(isExpanded: $model.areOptionalDetailsExpanded) {
                            optionalDetails
                        } label: {
                            HorizonSectionLabel(localizedAppText("charging.editor.add_details"))
                                .accessibilityIdentifier("charging.editor.add-details")
                        }
                    }
                    .padding(.horizontal, 20)
                    .padding(.bottom, 28)
                }
                .horizonScreenCanvas()
                .foregroundStyle(RideHorizonTheme.ink)
                .textFieldStyle(HorizonTextFieldStyle())
                #if os(iOS)
                    .scrollDismissesKeyboard(.interactively)
                #endif
                #if os(iOS)
                    .toolbar(.hidden, for: .navigationBar)
                #endif
            }
        }
        .horizonScreenCanvas()
        .accessibilityIdentifier("charging.editor.screen")
        #if os(iOS)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                HorizonPrimaryButton(
                    localizedAppText("charging.editor.save"),
                    isEnabled: model.canSave && !hasInvalidOutletCountText && !isSaving
                ) {
                    if hasInvalidOutletCountText {
                        focusedField = .outletCount
                        return
                    }
                    Task {
                        if let receipt = await model.save() {
                            focusedField = nil
                            onSaved(receipt)
                        } else {
                            focusFirstValidationIssue()
                        }
                    }
                }
                .accessibilityIdentifier("charging.editor.save")
                .padding(.horizontal, 20)
                .padding(.top, 8)
                .padding(.bottom, 6)
                .background(Color(red: 0x12 / 255, green: 0x10 / 255, blue: 0x19 / 255))
            }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if focusedField != nil {
                    HStack {
                        Spacer(minLength: 0)
                        Button {
                            focusedField = nil
                        } label: {
                            Text(localizedAppText("charging.editor.keyboard.done"))
                            .frame(minWidth: 48, minHeight: 48)
                            .contentShape(Rectangle())
                        }
                        .foregroundStyle(RideHorizonTheme.peach)
                        .accessibilityIdentifier("charging.editor.keyboard.done")
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    .background(RideHorizonTheme.canvas)
                    .overlay(alignment: .top) { RideHorizonTheme.divider.frame(height: 1) }
                }
            }
        #endif
        .interactiveDismissDisabled(isSaving)
        .disabled(isSaving)
        #if os(iOS)
            .presentationDetents(
                dynamicTypeSize.isAccessibilitySize ? [.large] : [.medium, .large],
                selection: Binding(
                    get: { dynamicTypeSize.isAccessibilitySize ? .large : selectedDetent },
                    set: { selectedDetent = $0 }
                )
            )
            .presentationDragIndicator(.visible)
            .onChange(of: model.areOptionalDetailsExpanded) { _, expanded in
                if dynamicTypeSize.isAccessibilitySize {
                    selectedDetent = .large
                } else {
                    selectedDetent = expanded ? .large : .medium
                }
            }
            .onChange(of: dynamicTypeSize) { _, size in
                if size.isAccessibilitySize { selectedDetent = .large }
            }
        #endif
    }

    private var requiredDetails: some View {
        Section {
            editorField(label: localizedAppText("charging.editor.name")) {
                TextField("", text: $model.name)
                    .focused($focusedField, equals: .name)
                    .accessibilityLabel(localizedAppText("charging.editor.name"))
                    .accessibilityIdentifier("charging.editor.name")
            }
            fieldFeedback(.name, identifier: "charging.editor.name.error")

            editorField(label: localizedAppText("charging.details.connector")) {
                if model.supplies.isEmpty {
                    ChargingConnectorPicker(
                        choices: model.connectorChoices,
                        selection: model.plugWasEdited
                            ? model.selectedPlug : (model.selectedPlug ?? model.suggestedPlug),
                        onSelect: model.setSelectedPlug
                    )
                } else {
                    Text(
                        model.supplies.compactMap { $0.value() }.flatMap { $0.connectors }
                            .map(ChargingSpotPresentation.connectorName).joined(separator: ", ")
                    )
                    .foregroundStyle(RideHorizonTheme.ink)
                }
            }
            editorField(label: localizedAppText("charging.editor.outlet_count")) {
                TextField("", text: $outletCountText)
                    #if os(iOS)
                        .keyboardType(.numberPad)
                    #endif
                    .focused($focusedField, equals: .outletCount)
                    .multilineTextAlignment(.trailing)
                    .accessibilityLabel(localizedAppText("charging.editor.outlet_count"))
                    .accessibilityIdentifier("charging.editor.outlet-count")
                    .onChange(of: outletCountText) { _, newText in
                        let trimmed = newText.trimmingCharacters(in: .whitespacesAndNewlines)
                        guard let count = Int(trimmed), count >= 1, count <= Int(UInt16.max) else {
                            hasInvalidOutletCountText = true
                            return
                        }
                        hasInvalidOutletCountText = false
                        model.setOutletCount(count)
                    }
                    .onChange(of: model.outletCount) { _, newValue in
                        if Int(outletCountText.trimmingCharacters(in: .whitespacesAndNewlines)) != newValue {
                            outletCountText = String(newValue)
                            hasInvalidOutletCountText = false
                        }
                    }
            }
            if hasInvalidOutletCountText {
                Text(
                    localizedAppText(
                        ChargingEditorValidationPresentation.messageKey(
                            for: MobileChargingFieldIssueDto(field: .supply, reason: .invalid, supplyIndex: 0)
                        )
                    )
                )
                .font(.footnote)
                .foregroundStyle(.red)
                .accessibilityIdentifier("charging.editor.outlet-count.error")
            }

            VStack(alignment: .leading, spacing: 8) {
                Text(localizedAppText("charging.editor.access_note"))
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                HorizonInputBox {
                    TextField("", text: $model.accessNote, axis: .vertical)
                        .lineLimit(3...6)
                        .frame(minHeight: 72, alignment: .topLeading)
                        .focused($focusedField, equals: .accessNote)
                        .accessibilityLabel(localizedAppText("charging.editor.access_note"))
                        .accessibilityIdentifier("charging.editor.access-note")
                }
            }

            HorizonSectionLabel(localizedAppText("charging.editor.location.section"))
            coordinateFields
            HorizonSectionLabel(localizedAppText("charging.editor.details.section"))
            if dynamicTypeSize.isAccessibilitySize {
                VStack(spacing: 8) { kindChoices }
            } else {
                HStack(spacing: 8) { kindChoices }
            }
            if model.selectedKind == .food {
                foodType
            } else if model.selectedKind == .ev {
                Toggle(
                    localizedAppText("charging.cost.paid"),
                    isOn: Binding(
                        get: { model.cost == .paid },
                        set: { model.cost = $0 ? .paid : .free }
                    )
                )
                .accessibilityIdentifier("charging.editor.ev-paid")
            }

            if !model.accessNote.isEmpty {
                fieldFeedback(.accessNote, identifier: "charging.editor.access-note-error")
            }
            if let errorKey = model.errorKey {
                HorizonInfoBox(localizedAppText(errorKey))
                    .accessibilityIdentifier("charging.editor.error")
                if let onSuspend {
                    Button(localizedAppText("charging.editor.keep_draft_offline")) {
                        focusedField = nil
                        onSuspend()
                    }
                    .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                    .accessibilityIdentifier("charging.editor.keep-offline-draft")
                }
            }
            if model.hasRevisionConflict {
                revisionConflictDetails
            }
            if model.hasInvalidCoordinate {
                HorizonInfoBox(localizedAppText("charging.editor.error.coordinate"))
                    .accessibilityIdentifier("charging.editor.coordinate.error")
            }
        }
    }

    private func editorField<Content: View>(label: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).font(.subheadline.weight(.semibold)).foregroundStyle(RideHorizonTheme.ink)
            HorizonInputBox(content: content)
        }
    }

    @ViewBuilder private var revisionConflictDetails: some View {
        if let latest = model.latestRevisionCandidate, let input = latest.input {
            VStack(alignment: .leading, spacing: 10) {
                ChargingConflictComparisonView(
                    yourEdit: currentDraftInput,
                    communityInput: input,
                    communityStatus: latest.status
                )
                Text(localizedAppText("charging.editor.keep_draft_warning"))
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                Button(localizedAppText("charging.editor.keep_draft")) {
                    model.keepDraftUsingLatestRevision()
                }
                .disabled(!model.canKeepDraftUsingLatestRevision)
                .accessibilityIdentifier("charging.editor.keep-draft-latest")
            }
        } else {
            if let errorKey = model.latestReloadErrorKey {
                Text(localizedAppText(errorKey)).foregroundStyle(.red)
            }
            HStack {
                Button(localizedAppText("charging.editor.review_latest")) {
                    Task { await model.loadLatestForReconciliation() }
                }
                .disabled(model.isLoadingLatest)
                if model.isLoadingLatest { ProgressView() }
            }
            .accessibilityIdentifier("charging.editor.review-latest")
        }
    }

    private var currentDraftInput: MobileChargingInputDto {
        let trimmedName = model.name.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedHours = model.hours.trimmingCharacters(in: .whitespacesAndNewlines)
        let supplies = model.supplies.compactMap { $0.value() }
        return MobileChargingInputDto(
            coordinate: model.coordinate,
            accessNote: model.accessNote,
            cost: model.cost,
            name: trimmedName.isEmpty ? nil : trimmedName,
            venue: model.venue,
            hours: trimmedHours.isEmpty ? nil : trimmedHours,
            terms: model.cost == .paid ? model.terms : nil,
            price: nil,
            supplies: supplies.isEmpty
                ? [
                    MobileChargingSupplyDto(
                        voltageVolts: nil,
                        connectors: model.selectedPlug.map { [$0] } ?? [],
                        outletCount: UInt16(exactly: model.outletCount)
                    )
                ]
                : supplies
        )
    }

    private var kindChoices: some View {
        ForEach(ChargingSpotEditorModel.Kind.allCases, id: \.self) { kind in
            kindChoice(kind)
        }
    }

    private func kindChoice(_ kind: ChargingSpotEditorModel.Kind) -> some View {
        let selected = model.selectedKind == kind
        let icon =
            switch kind {
            case .charging: "bolt.fill"
            case .food: "fork.knife"
            case .ev: "bolt.car"
            }
        return Button {
            model.chooseKind(kind)
        } label: {
            VStack(spacing: 4) {
                Image(systemName: icon).accessibilityHidden(true)
                Text(localizedAppText("charging.editor.kind.\(kind.rawValue)"))
                    .multilineTextAlignment(.center)
            }
            .font(.subheadline)
            .frame(maxWidth: .infinity, minHeight: 64)
            .contentShape(Rectangle())
        }
        .buttonStyle(.bordered)
        .tint(selected ? .accentColor : .secondary)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityRemoveTraits(selected ? [] : .isSelected)
        .accessibilityIdentifier("charging.editor.kind.\(kind.rawValue)")
    }

    private var foodType: some View {
        Picker(localizedAppText("charging.editor.venue"), selection: $model.venue) {
            Text(localizedAppText("charging.editor.venue.choose")).tag(nil as MobileChargingVenueDto?)
            Text(localizedAppText("charging.venue.restaurant")).tag(
                MobileChargingVenueDto.restaurant as MobileChargingVenueDto?)
            Text(localizedAppText("charging.venue.cafe")).tag(MobileChargingVenueDto.cafe as MobileChargingVenueDto?)
            Text(localizedAppText("charging.venue.bar")).tag(MobileChargingVenueDto.bar as MobileChargingVenueDto?)
            Text(localizedAppText("charging.venue.other")).tag(MobileChargingVenueDto.other as MobileChargingVenueDto?)
        }
        .accessibilityIdentifier("charging.editor.venue")
    }

    private var coordinateFields: some View {
        Group {
            LabeledContent(localizedAppText("charging.editor.latitude")) {
                TextField("", text: $model.latitudeText)
                    #if os(iOS)
                        .keyboardType(.numbersAndPunctuation)
                    #endif
                    .focused($focusedField, equals: .latitude)
                    .multilineTextAlignment(.trailing)
                    .accessibilityLabel(localizedAppText("charging.editor.latitude"))
                    .accessibilityIdentifier("charging.editor.latitude")
            }
            LabeledContent(localizedAppText("charging.editor.longitude")) {
                TextField("", text: $model.longitudeText)
                    #if os(iOS)
                        .keyboardType(.numbersAndPunctuation)
                    #endif
                    .focused($focusedField, equals: .longitude)
                    .multilineTextAlignment(.trailing)
                    .accessibilityLabel(localizedAppText("charging.editor.longitude"))
                    .accessibilityIdentifier("charging.editor.longitude")
            }
        }
    }

    @ViewBuilder private var optionalDetails: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(localizedAppText("charging.editor.hours"))
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            TextField("", text: $model.hours, axis: .vertical)
                .lineLimit(1...4)
                .focused($focusedField, equals: .hours)
                .accessibilityLabel(localizedAppText("charging.editor.hours"))
                .accessibilityIdentifier("charging.editor.hours")
        }
        fieldFeedback(.hours, identifier: "charging.editor.hours.error")
        if model.cost == .paid {
            Picker(localizedAppText("charging.editor.terms"), selection: $model.terms) {
                Text(localizedAppText("charging.editor.terms.choose")).tag(nil as MobileChargingTermsDto?)
                Text(localizedAppText("charging.terms.direct_fee")).tag(
                    MobileChargingTermsDto.directFee as MobileChargingTermsDto?)
                Text(localizedAppText("charging.terms.purchase")).tag(
                    MobileChargingTermsDto.purchaseRequired as MobileChargingTermsDto?)
                Text(localizedAppText("charging.terms.both")).tag(
                    MobileChargingTermsDto.both as MobileChargingTermsDto?)
            }
            Picker(localizedAppText("charging.editor.price.basis"), selection: $model.priceBasis) {
                Text(localizedAppText("charging.editor.price.basis.choose")).tag(nil as MobileChargingPriceBasisDto?)
                Text(localizedAppText("charging.price.per_charge")).tag(
                    MobileChargingPriceBasisDto.perCharge as MobileChargingPriceBasisDto?)
                Text(localizedAppText("charging.price.per_hour")).tag(
                    MobileChargingPriceBasisDto.perHour as MobileChargingPriceBasisDto?)
                Text(localizedAppText("charging.price.per_kwh")).tag(
                    MobileChargingPriceBasisDto.perKwh as MobileChargingPriceBasisDto?)
                Text(localizedAppText("charging.price.purchase")).tag(
                    MobileChargingPriceBasisDto.purchase as MobileChargingPriceBasisDto?)
            }
            LabeledContent(localizedAppText("charging.editor.price.amount")) {
                TextField("", text: $model.priceAmount)
                    #if os(iOS)
                        .keyboardType(.decimalPad)
                    #endif
                    .focused($focusedField, equals: .amount)
                    .multilineTextAlignment(.trailing)
                    .accessibilityLabel(localizedAppText("charging.editor.price.amount"))
                    .accessibilityIdentifier("charging.editor.price.amount")
            }
            LabeledContent(localizedAppText("charging.editor.price.currency")) {
                TextField("", text: $model.priceCurrency)
                    #if os(iOS)
                        .textInputAutocapitalization(.characters)
                        .autocorrectionDisabled()
                    #endif
                    .focused($focusedField, equals: .currency)
                    .multilineTextAlignment(.trailing)
                    .accessibilityLabel(localizedAppText("charging.editor.price.currency"))
                    .accessibilityIdentifier("charging.editor.price.currency")
            }
            fieldFeedback(.payment, identifier: "charging.editor.price.error")
        }
        fieldFeedback(.supply, identifier: "charging.editor.supplies.error")
        if voiceOverEnabled { coordinateFields }
        ForEach(model.supplies) { draft in
            ChargingSupplyForm(
                draft: draft,
                connectorChoices: model.connectorChoices,
                focusedField: $focusedField,
                validationIssue: supplyIssue(for: draft.id)
            ) {
                model.removeSupply(id: draft.id)
            }
        }
    }

    @ViewBuilder private func fieldFeedback(
        _ field: MobileChargingValidationFieldDto, identifier: String
    ) -> some View {
        if let issue = model.validationIssues.first(where: { $0.field == field && $0.supplyIndex == nil }) {
            Text(localizedAppText(ChargingEditorValidationPresentation.messageKey(for: issue)))
                .font(.footnote)
                .foregroundStyle(.red)
                .accessibilityIdentifier(identifier)
        }
    }

    private func focusFirstValidationIssue() {
        if hasInvalidOutletCountText {
            focusedField = .outletCount
            return
        }
        if model.hasInvalidCoordinate {
            focusedField = .latitude
            return
        }
        guard let issue = model.validationIssues.first else {
            switch model.errorKey {
            case "charging.editor.error.access_note_blank",
                "charging.editor.error.access_note_too_long",
                "charging.editor.error.access_note_control_character":
                focusedField = .accessNote
            case "charging.editor.error.coordinate":
                focusedField = .latitude
            default:
                break
            }
            return
        }
        switch issue.field {
        case .accessNote:
            focusedField = .accessNote
        case .coordinate:
            focusedField = .latitude
        case .name:
            focusedField = .name
        case .hours:
            model.areOptionalDetailsExpanded = true
            focusedField = .hours
        case .payment:
            model.areOptionalDetailsExpanded = true
            focusedField = .amount
        case .supply:
            model.areOptionalDetailsExpanded = true
            if let supplyIndex = issue.supplyIndex, let index = Int(exactly: supplyIndex),
                model.supplies.indices.contains(index)
            {
                focusedField = .supplyVoltage(model.supplies[index].id)
            } else {
                focusedField = .outletCount
            }
        }
    }

    private func supplyIssue(for id: UUID) -> MobileChargingFieldIssueDto? {
        guard let index = model.supplies.firstIndex(where: { $0.id == id }),
            let supplyIndex = UInt32(exactly: index)
        else { return nil }
        return model.validationIssues.first { $0.field == .supply && $0.supplyIndex == supplyIndex }
    }
}
