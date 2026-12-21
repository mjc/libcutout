import CutoutMobile
import CutoutMobileFFI
import Foundation
import Observation
import SwiftUI

typealias VescDrivetrainLoad =
    @MainActor @Sendable (ConnectionAttemptToken) async throws -> MobileVescDrivetrainDraft?
typealias VescDrivetrainSave =
    @MainActor @Sendable (ConnectionAttemptToken, MobileVescDrivetrainDraft) async throws -> MobileVescDrivetrainDraft

/// Text drafts for one captured connection; Rust owns every geometry decision.
@MainActor
@Observable
final class VescDrivetrainEditor: Identifiable {
    enum Field: String, CaseIterable, Hashable {
        case wheelDiameter = "wheel-diameter"
        case motorPolePairs = "motor-pole-pairs"
        case reduction

        var labelKey: String {
            switch self {
            case .wheelDiameter: "vesc.drivetrain.wheel_diameter"
            case .motorPolePairs: "vesc.drivetrain.motor_pole_pairs"
            case .reduction: "vesc.drivetrain.reduction"
            }
        }

        var errorKey: String {
            switch self {
            case .wheelDiameter: "vesc.drivetrain.error.wheel_diameter"
            case .motorPolePairs: "vesc.drivetrain.error.motor_pole_pairs"
            case .reduction: "vesc.drivetrain.error.reduction"
            }
        }
    }

    enum Failure: Equatable {
        case field(Field)
        case connection, unsupported, persistence, load

        var key: String {
            switch self {
            case .field(let field): field.errorKey
            case .connection: "vesc.drivetrain.error.connection"
            case .unsupported: "vesc.drivetrain.error.unsupported"
            case .persistence: "vesc.drivetrain.error.persistence"
            case .load: "vesc.drivetrain.error.load"
            }
        }
    }

    enum Stage: Equatable {
        case unloaded, loading, editing, saving
        case failed(Failure)
    }

    let id = UUID()
    let token: ConnectionAttemptToken
    var wheelDiameterMm = "" {
        didSet { if oldValue != wheelDiameterMm { markEdited(.wheelDiameter) } }
    }
    var motorPolePairs = "" {
        didSet { if oldValue != motorPolePairs { markEdited(.motorPolePairs) } }
    }
    var motorToWheelRatio = "" {
        didSet { if oldValue != motorToWheelRatio { markEdited(.reduction) } }
    }
    private(set) var stage = Stage.unloaded
    private(set) var hasLoaded = false
    @ObservationIgnored private let decimalSeparator: String
    @ObservationIgnored private let loadDraft: VescDrivetrainLoad
    @ObservationIgnored private let saveDraft: VescDrivetrainSave
    @ObservationIgnored private let currentConnectionToken: (@MainActor @Sendable () -> ConnectionAttemptToken?)?
    @ObservationIgnored private var editedFields = Set<Field>()
    @ObservationIgnored private var applyingDraft = false

    init(
        token: ConnectionAttemptToken, locale: Locale = .current,
        currentConnectionToken: (@MainActor @Sendable () -> ConnectionAttemptToken?)? = nil,
        load: @escaping VescDrivetrainLoad, save: @escaping VescDrivetrainSave
    ) {
        self.token = token
        self.decimalSeparator = locale.decimalSeparator ?? "."
        self.currentConnectionToken = currentConnectionToken
        self.loadDraft = load
        self.saveDraft = save
    }

    var isSaving: Bool { stage == .saving }
    var isBusy: Bool {
        switch stage {
        case .unloaded, .loading, .saving: true
        case .editing, .failed: false
        }
    }

    var failure: Failure? {
        guard case .failed(let failure) = stage else { return nil }
        return failure
    }

    var generalErrorKey: String? {
        guard let failure else { return nil }
        if case .field = failure { return nil }
        return failure.key
    }

    var draft: MobileVescDrivetrainDraft {
        MobileVescDrivetrainDraft(
            wheelDiameterMm: canonicalDecimalText(wheelDiameterMm), motorPolePairs: motorPolePairs,
            motorToWheelRatio: canonicalDecimalText(motorToWheelRatio)
        )
    }

    func load() async {
        guard !hasLoaded, stage != .loading, stage != .saving else { return }
        stage = .loading
        do {
            let loaded = try await loadDraft(token)
            try Task<Never, Never>.checkCancellation()
            if let loaded { apply(loaded) }
            hasLoaded = true
            stage = .editing
        } catch is CancellationError {
            stage = .unloaded
        } catch {
            stage = .failed(Self.failure(for: error, fallback: .load))
        }
    }

    @discardableResult
    func save(currentConnectionToken overrideToken: (@MainActor () -> ConnectionAttemptToken?)? = nil) async -> Bool {
        guard hasLoaded, !isBusy else { return false }
        let tokenCheck = overrideToken ?? currentConnectionToken
        if let tokenCheck, tokenCheck() != token {
            stage = .failed(.connection)
            return false
        }
        let submitted = draft
        stage = .saving
        do {
            let saved = try await saveDraft(token, submitted)
            apply(saved)
            stage = .editing
            return true
        } catch {
            stage = .failed(Self.failure(for: error, fallback: .persistence))
            return false
        }
    }

    func errorKey(for field: Field) -> String? {
        failure == .field(field) ? field.errorKey : nil
    }

    func applySuggestion(_ suggestion: MobileVescDrivetrainDraft?) {
        guard let suggestion else { return }
        applyingDraft = true
        defer { applyingDraft = false }
        if !editedFields.contains(.wheelDiameter), wheelDiameterMm.isEmpty,
            !suggestion.wheelDiameterMm.isEmpty
        {
            wheelDiameterMm = displayedDecimalText(suggestion.wheelDiameterMm)
        }
        if !editedFields.contains(.motorPolePairs), motorPolePairs.isEmpty,
            !suggestion.motorPolePairs.isEmpty
        {
            motorPolePairs = suggestion.motorPolePairs
        }
        if !editedFields.contains(.reduction), motorToWheelRatio.isEmpty,
            !suggestion.motorToWheelRatio.isEmpty
        {
            motorToWheelRatio = displayedDecimalText(suggestion.motorToWheelRatio)
        }
    }

    private func apply(_ draft: MobileVescDrivetrainDraft) {
        applyingDraft = true
        defer { applyingDraft = false }
        wheelDiameterMm = displayedDecimalText(draft.wheelDiameterMm)
        motorPolePairs = draft.motorPolePairs
        motorToWheelRatio = displayedDecimalText(draft.motorToWheelRatio)
    }

    private func markEdited(_ field: Field) {
        guard !applyingDraft else { return }
        editedFields.insert(field)
        clearFailure()
    }

    private func canonicalDecimalText(_ text: String) -> String {
        text.replacingOccurrences(of: decimalSeparator, with: ".")
    }

    private func displayedDecimalText(_ text: String) -> String {
        text.replacingOccurrences(of: ".", with: decimalSeparator)
    }

    private func clearFailure() {
        if hasLoaded, case .failed = stage { stage = .editing }
    }

    private static func failure(for error: Error, fallback: Failure) -> Failure {
        guard let error = error as? MobileVescDrivetrainError else { return fallback }
        switch error {
        case .InvalidWheelDiameter: return .field(.wheelDiameter)
        case .InvalidMotorPolePairs: return .field(.motorPolePairs)
        case .InvalidReduction: return .field(.reduction)
        case .ConnectionUnavailable: return .connection
        case .UnsupportedDevice, .InvalidControllerTarget: return .unsupported
        case .PersistenceUnavailable, .Persistence: return fallback == .load ? .load : .persistence
        }
    }
}

struct VescDrivetrainEditorView: View {
    @Bindable var editor: VescDrivetrainEditor
    var vehicleKind: VehicleKind? = nil
    var allowsVehicleKindEdit: Bool = false
    var currentConnectionToken: (@MainActor () -> ConnectionAttemptToken?)? = nil
    var onSelectVehicleKind: (@MainActor (VehicleKind, ConnectionAttemptToken) async throws -> Void)? = nil

    @Environment(\.dismiss) private var dismiss
    @FocusState private var focusedField: VescDrivetrainEditor.Field?
    @State private var isReviewing = false
    @State private var selectedVehicleKind: VehicleKind?

    private var effectiveVehicleKind: VehicleKind? {
        selectedVehicleKind ?? vehicleKind
    }

    private var drivetrainSubtitle: String {
        let localProfile = drivetrainLocalizedFallback("vesc.drivetrain.local_profile", fallback: "Local profile")
        if let effectiveVehicleKind, effectiveVehicleKind != .unknown {
            return "\(vescVehicleKindText(effectiveVehicleKind)) · \(localProfile)"
        }
        return localProfile
    }

    var body: some View {
        NavigationStack {
            Group {
                if isReviewing {
                    reviewForm
                } else {
                    editForm
                }
            }
            .task { await editor.load() }
            .onChange(of: editor.failure) { _, failure in
                if let failure, case .field(let field) = failure, !isReviewing {
                    focusedField = field
                }
            }
            .accessibilityIdentifier("vesc.drivetrain.editor")
        }
        .interactiveDismissDisabled(editor.isSaving)
    }

    private var editForm: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }), title: localizedAppText("vesc.drivetrain.title"),
                    subtitle: drivetrainSubtitle)
                if allowsVehicleKindEdit, let onSelectVehicleKind {
                    Section {
                        NavigationLink {
                            VescInlineVehicleTypePicker(
                                currentKind: effectiveVehicleKind,
                                token: editor.token,
                                currentConnectionToken: currentConnectionToken
                            ) { kind, token in
                                try await onSelectVehicleKind(kind, token)
                                selectedVehicleKind = kind
                            }
                        } label: {
                            HStack {
                                Text(localizedAppText("device.type.edit"))
                                Spacer()
                                if let effectiveVehicleKind {
                                    Text(vescVehicleKindText(effectiveVehicleKind))
                                        .foregroundStyle(RideHorizonTheme.mutedInk)
                                }
                            }
                            .frame(minHeight: 44)
                        }
                        .accessibilityIdentifier("vesc.drivetrain.vehicle-type")
                    }
                }

                field(.wheelDiameter, text: $editor.wheelDiameterMm)
                field(.motorPolePairs, text: $editor.motorPolePairs)
                field(.reduction, text: $editor.motorToWheelRatio)
                HorizonInfoBox(
                    drivetrainLocalizedFallback(
                        "vesc.drivetrain.edit_explanation",
                        fallback: "These values affect speed and distance on this phone."
                    )
                )
                .accessibilityIdentifier("vesc.drivetrain.edit.explanation")
                if editor.stage == .loading {
                    ProgressView(localizedAppText("vesc.drivetrain.loading"))
                }
                if let key = editor.generalErrorKey {
                    Text(localizedAppText(key))
                        .foregroundStyle(.red)
                        .accessibilityIdentifier("vesc.drivetrain.error")
                    if !editor.hasLoaded {
                        Button(localizedAppText("vesc.drivetrain.retry_load")) {
                            Task { await editor.load() }
                        }
                        .accessibilityIdentifier("vesc.drivetrain.retry-load")
                    }
                }
                HorizonPrimaryButton(
                    drivetrainLocalizedFallback("vesc.drivetrain.review.cta", fallback: "Review changes"),
                    isEnabled: !editor.isBusy && editor.hasLoaded
                ) {
                    focusedField = nil
                    isReviewing = true
                }
                .keyboardShortcut(.defaultAction)
                .accessibilityIdentifier("vesc.drivetrain.review")
                HorizonSecondaryButton(drivetrainLocalizedFallback("vesc.drivetrain.cancel", fallback: "Cancel")) {
                    dismiss()
                }
                .disabled(editor.isSaving)
                .accessibilityIdentifier("vesc.drivetrain.cancel")
            }.padding(.horizontal, 20).padding(.bottom, 24)
        }
        .scrollContentBackground(.hidden)
        .background(RideHorizonTheme.canvas.ignoresSafeArea())
        .horizonScreenCanvas()
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            .scrollDismissesKeyboard(.interactively)
        #endif
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button {
                    dismiss()
                } label: {
                    Text(localizedAppText("vesc.drivetrain.done"))
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(editor.isSaving)
                .accessibilityIdentifier("vesc.drivetrain.done")
            }
        }
    }

    private var reviewForm: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                HorizonScreenHeader(
                    style: .detail(onBack: { returnToEditingPreservingValidation() }),
                    title: drivetrainLocalizedFallback("vesc.drivetrain.review.title", fallback: "Review changes"),
                    subtitle: localizedAppText("vesc.drivetrain.title"))
                VStack(spacing: 0) {
                    reviewRow(
                        label: localizedAppText(VescDrivetrainEditor.Field.wheelDiameter.labelKey),
                        value: displayedReviewValue(editor.wheelDiameterMm),
                        identifier: "vesc.drivetrain.review.wheel-diameter"
                    )
                    reviewRow(
                        label: localizedAppText(VescDrivetrainEditor.Field.motorPolePairs.labelKey),
                        value: displayedReviewValue(editor.motorPolePairs),
                        identifier: "vesc.drivetrain.review.motor-pole-pairs"
                    )
                    reviewRow(
                        label: localizedAppText(VescDrivetrainEditor.Field.reduction.labelKey),
                        value: displayedReviewValue(editor.motorToWheelRatio),
                        identifier: "vesc.drivetrain.review.reduction"
                    )
                }
                HorizonInfoBox(
                    drivetrainLocalizedFallback(
                        "vesc.drivetrain.review.explanation",
                        fallback:
                            "This local profile changes how the phone calculates speed and distance without changing the controller."
                    )
                )
                .accessibilityIdentifier("vesc.drivetrain.review.explanation")

                if let failure = editor.failure {
                    Section {
                        Text(localizedAppText(failure.key))
                            .foregroundStyle(.red)
                            .accessibilityIdentifier("vesc.drivetrain.error")
                    }
                }

                VStack(spacing: 12) {
                    HorizonPrimaryButton(
                        localizedAppText(editor.isSaving ? "vesc.drivetrain.saving" : "vesc.drivetrain.save"),
                        isEnabled: !editor.isBusy && editor.hasLoaded
                    ) {
                        Task {
                            if await editor.save(currentConnectionToken: currentConnectionToken) {
                                dismiss()
                            }
                        }
                    }
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier("vesc.drivetrain.save")

                    HorizonSecondaryButton(
                        drivetrainLocalizedFallback("vesc.drivetrain.review.edit", fallback: "Edit values")
                    ) {
                        returnToEditingPreservingValidation()
                    }
                    .disabled(editor.isSaving)
                    .accessibilityIdentifier("vesc.drivetrain.edit-values")
                }
            }.padding(.horizontal, 20).padding(.bottom, 24)
        }
        .scrollContentBackground(.hidden)
        .background(RideHorizonTheme.canvas.ignoresSafeArea())
        .horizonScreenCanvas()
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
        #endif
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button {
                    returnToEditingPreservingValidation()
                } label: {
                    Text(drivetrainLocalizedFallback("vesc.drivetrain.review.edit", fallback: "Edit values"))
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(editor.isSaving)
            }
        }
    }

    private func returnToEditingPreservingValidation() {
        isReviewing = false
        if case .field(let field) = editor.failure {
            focusedField = field
        }
    }

    private func reviewRow(label: String, value: String, identifier: String) -> some View {
        HStack {
            Text(label)
            Spacer(minLength: 12)
            Text(value)
                .font(.body.weight(.semibold))
                .foregroundStyle(RideHorizonTheme.peach)
                .monospacedDigit()
        }
        .padding(.vertical, 13)
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(identifier)
    }

    private func displayedReviewValue(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? "—" : trimmed
    }

    private func field(_ field: VescDrivetrainEditor.Field, text: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(localizedAppText(field.labelKey))
            HorizonInputBox {
                TextField(localizedAppText(field.labelKey), text: text)
                    .labelsHidden()
                    .focused($focusedField, equals: field)
                    .frame(minHeight: 48)
                    .disabled(editor.isBusy || !editor.hasLoaded)
                    .autocorrectionDisabled()
                    #if os(iOS)
                        .textInputAutocapitalization(.never)
                        .keyboardType(field == .motorPolePairs ? .numberPad : .numbersAndPunctuation)
                    #endif
                    .accessibilityLabel(localizedAppText(field.labelKey))
                    .accessibilityHint(editor.errorKey(for: field).map { localizedAppText($0) } ?? "")
                    .accessibilityIdentifier("vesc.drivetrain.\(field.rawValue)")
            }
            if let key = editor.errorKey(for: field) {
                Text(localizedAppText(key))
                    .font(.footnote)
                    .foregroundStyle(.red)
                    .accessibilityIdentifier("vesc.drivetrain.\(field.rawValue).error")
            }
        }
    }
}

private struct VescInlineVehicleTypePicker: View {
    let currentKind: VehicleKind?
    let token: ConnectionAttemptToken
    let currentConnectionToken: (@MainActor () -> ConnectionAttemptToken?)?
    let onSelect: @MainActor (VehicleKind, ConnectionAttemptToken) async throws -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var isSaving = false
    @State private var errorKey: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HorizonSectionLabel(localizedAppText("device.type.choose"))

                VStack(spacing: 0) {
                    ForEach(userSelectableVehicleKinds(), id: \.self) { kind in
                        Button {
                            select(kind)
                        } label: {
                            HorizonFlatRow(title: vescVehicleKindText(kind)) {
                                EmptyView()
                            } trailing: {
                                if currentKind == kind {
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
                        .disabled(isSaving)
                        .accessibilityAddTraits(currentKind == kind ? .isSelected : [])
                        .accessibilityIdentifier("vesc.drivetrain.vehicle-type.\(kind)")
                    }
                }

                HorizonInfoBox(localizedAppText("device.type.choose.explanation"))

                if isSaving {
                    HStack {
                        Spacer()
                        ProgressView()
                            .tint(RideHorizonTheme.peach)
                        Spacer()
                    }
                }
                if let errorKey {
                    Text(localizedAppText(errorKey))
                        .font(.footnote)
                        .foregroundStyle(RideHorizonTheme.coral)
                        .accessibilityIdentifier("vesc.drivetrain.vehicle-type.error")
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
        }
        .navigationTitle(localizedAppText("device.type.edit"))
        .scrollContentBackground(.hidden)
        .background(RideHorizonTheme.canvas.ignoresSafeArea())
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        .horizonScreenCanvas()
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
        #endif
    }

    private func select(_ kind: VehicleKind) {
        if let currentConnectionToken, currentConnectionToken() != token {
            errorKey = "vesc.drivetrain.error.connection"
            return
        }
        isSaving = true
        errorKey = nil
        Task {
            defer { isSaving = false }
            do {
                try await onSelect(kind, token)
                dismiss()
            } catch {
                errorKey = "device.type.save_failed"
            }
        }
    }
}

private func drivetrainLocalizedFallback(_ key: String, fallback: String, _ arguments: CVarArg...) -> String {
    let resolved = localizedAppText(key, arguments: arguments, bundle: appLocalizationBundle, locale: .current)
    if resolved == key {
        return String(format: fallback, locale: .current, arguments: arguments)
    }
    return resolved
}
