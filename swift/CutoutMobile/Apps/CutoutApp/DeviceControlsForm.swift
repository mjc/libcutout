import CutoutMobile
import CutoutMobileFFI
import Foundation
import SwiftUI

/// One native renderer for the shared semantic catalog. Drafts belong to each
/// attempt-scoped row; reported and requested values remain Rust snapshots.
struct DeviceControlsForm<AdditionalContent: View>: View {
    let snapshot: DeviceSettings
    let vehicleName: String?
    let vehicleKind: MobileVehicleKindDto?
    let showsHeaderTitle: Bool
    let reviewBeforeSubmit: Bool
    let submitSetting: (ConnectionAttemptToken, DeviceSettingID, DeviceSettingValue) throws -> Void
    let submitAction: (ConnectionAttemptToken, DeviceActionID) throws -> Void

    @ViewBuilder let additionalContent: () -> AdditionalContent

    @State private var searchQuery = ""
    @State private var scrollPosition = ScrollPosition(idType: String.self)
    @State private var pendingReview: PendingSettingReview?
    @FocusState private var searchFocused: Bool

    init(
        snapshot: DeviceSettings,
        vehicleName: String? = nil,
        vehicleKind: MobileVehicleKindDto? = nil,
        showsHeaderTitle: Bool = true,
        reviewBeforeSubmit: Bool = false,
        submitSetting: @escaping (ConnectionAttemptToken, DeviceSettingID, DeviceSettingValue) throws -> Void,
        submitAction: @escaping (ConnectionAttemptToken, DeviceActionID) throws -> Void,
        @ViewBuilder additionalContent: @escaping () -> AdditionalContent
    ) {
        self.snapshot = snapshot
        self.vehicleName = vehicleName
        self.vehicleKind = vehicleKind
        self.showsHeaderTitle = showsHeaderTitle
        self.reviewBeforeSubmit = reviewBeforeSubmit
        self.submitSetting = submitSetting
        self.submitAction = submitAction
        self.additionalContent = additionalContent
    }

    private var canInteract: Bool {
        snapshot.connection.readiness == .verified
            && snapshot.connection.transport == .connected
    }

    private var hasOrdinarySettings: Bool {
        DeviceControlPresentation.hasOrdinarySettings(snapshot.settingDescriptors)
    }

    private var visibleActions: [DeviceActionDescriptor] {
        DeviceControlPresentation.actions(snapshot.actionDescriptors, matching: searchQuery)
    }

    private var filteredGroupEntries: [(group: DeviceSettingGroup, descriptors: [DeviceSettingDescriptor])] {
        DeviceControlPresentation.groups.compactMap { group in
            let descriptors = DeviceControlPresentation.settings(
                snapshot.settingDescriptors,
                in: group,
                matching: searchQuery
            )
            return descriptors.isEmpty ? nil : (group, descriptors)
        }
    }

    private var vehicleContextSubtitle: String? {
        DeviceControlPresentation.vehicleContextSubtitle(name: vehicleName, kind: vehicleKind)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                if showsHeaderTitle || vehicleContextSubtitle != nil {
                    VStack(alignment: .leading, spacing: 4) {
                        if showsHeaderTitle {
                            Text(localizedAppText("controls.tune.title"))
                                .font(.largeTitle.bold())
                                .accessibilityHeading(.h1)
                        }
                        if let vehicleContextSubtitle {
                            Text(vehicleContextSubtitle)
                                .font(.subheadline)
                                .foregroundStyle(PevColors.muted)
                                .accessibilityIdentifier("settings.vehicle.subtitle")
                        }
                    }
                    .id("header")
                }

                if hasOrdinarySettings {
                    searchBar
                        .id("search")
                }

                VStack(alignment: .leading, spacing: 20) {
                    if !hasOrdinarySettings
                        && !snapshot.actionDescriptors.contains(where: { $0.access == .available })
                    {
                        emptyControllerCard
                            .id("empty-controller")
                    } else if hasOrdinarySettings
                        && !searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        && filteredGroupEntries.isEmpty
                        && visibleActions.isEmpty
                    {
                        noSearchMatchCard
                            .id("no-match")
                    } else {
                        ForEach(filteredGroupEntries, id: \.group) { entry in
                            controlsCard(title: DeviceControlPresentation.groupTitle(entry.group)) {
                                settingRows(entry.descriptors)
                            }
                            .id("group.\(entry.group)")
                        }
                    }

                    additionalContent()
                        .id("additional-content")

                    if !visibleActions.isEmpty {
                        controlsCard(title: localizedAppText("controls.actions")) {
                            actionRows(visibleActions)
                        }
                        .id("actions")
                    }
                }
                .id(snapshot.connection.generation)
            }
            .scrollTargetLayout()
            .padding(24)
        }
        .scrollPosition($scrollPosition)
        .background(PevColors.pageBackground)
        .foregroundStyle(PevColors.primaryText)
        .tint(PevColors.yellow)
        .sheet(item: $pendingReview) { review in
            DeviceSettingReviewSheet(
                review: review,
                vehicleContextSubtitle: vehicleContextSubtitle,
                canConfirm: canInteract && snapshot.connection.token == review.token,
                onConfirm: {
                    guard canInteract, let token = snapshot.connection.token, token == review.token else {
                        throw DeviceSettingSubmissionError.ConnectionUnavailable
                    }
                    try submitSetting(token, review.descriptor.id, review.value)
                    review.onComplete(.success(()))
                    pendingReview = nil
                },
                onEdit: {
                    pendingReview = nil
                },
                onDiscard: {
                    review.onDiscard()
                    pendingReview = nil
                }
            )
        }
    }

    private var searchBar: some View {
        HStack(spacing: 10) {
            Image(systemName: "magnifyingglass")
                .foregroundStyle(PevColors.muted)
                .accessibilityHidden(true)
            TextField(
                controlsLocalizedFallback("controls.search.placeholder", fallback: "Search settings"),
                text: $searchQuery
            )
            .focused($searchFocused)
            .autocorrectionDisabled()
            #if os(iOS)
                .textInputAutocapitalization(.never)
                .submitLabel(.search)
            #endif
            .onSubmit { searchFocused = false }
            .accessibilityIdentifier("settings.search")
            if !searchQuery.isEmpty {
                Button {
                    searchQuery = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(PevColors.muted)
                        .frame(minWidth: 32, minHeight: 32)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(controlsLocalizedFallback("controls.search.clear", fallback: "Clear search"))
                .accessibilityIdentifier("settings.search.inline-clear")
            }
        }
        .padding(.horizontal, 14)
        .frame(minHeight: 44)
        .background(PevDashboardCardBackground(cornerRadius: 14))
    }

    private var emptyControllerCard: some View {
        Text(
            controlsLocalizedFallback(
                "controls.empty.explanation",
                fallback: "No controller settings available. You can still change phone alarms and the Ride display."
            )
        )
        .font(.subheadline)
        .foregroundStyle(PevColors.muted)
        .fixedSize(horizontal: false, vertical: true)
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(PevDashboardCardBackground(cornerRadius: 18))
        .accessibilityIdentifier("settings.empty")
    }

    private var noSearchMatchCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(controlsLocalizedFallback("controls.search.no_match.title", fallback: "No matching settings"))
                .font(.headline)
            Text(
                controlsLocalizedFallback(
                    "controls.search.no_match.body",
                    fallback: "No settings or groups matched \"%@\".",
                    searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
                )
            )
            .font(.subheadline)
            .foregroundStyle(PevColors.muted)
            .fixedSize(horizontal: false, vertical: true)
            Button {
                searchQuery = ""
                searchFocused = false
            } label: {
                Text(controlsLocalizedFallback("controls.search.clear", fallback: "Clear search"))
                    .font(.body.weight(.semibold))
                    .foregroundStyle(.black)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .background(PevColors.yellow, in: RoundedRectangle(cornerRadius: 12))
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("settings.search.clear")
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(PevDashboardCardBackground(cornerRadius: 22))
        .accessibilityIdentifier("settings.search.empty")
    }

    private func controlsCard(title: String, @ViewBuilder content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title).font(.headline).accessibilityAddTraits(.isHeader)
            VStack(alignment: .leading, spacing: 0, content: content)
                .padding(.horizontal, 16)
                .background(PevDashboardCardBackground(cornerRadius: 22))
        }
    }

    private func settingRows(_ descriptors: [DeviceSettingDescriptor]) -> some View {
        ForEach(descriptors, id: \.id) { descriptor in
            VStack(spacing: 0) {
                if descriptor.id != descriptors.first?.id { Divider() }
                DeviceSettingRow(
                    descriptor: descriptor,
                    state: snapshot.setting(for: descriptor.id),
                    isEnabled: canInteract,
                    reviewHandler: reviewBeforeSubmit
                        ? { value, currentValue, onComplete, onDiscard in
                            guard let token = snapshot.connection.token else {
                                throw DeviceSettingSubmissionError.ConnectionUnavailable
                            }
                            pendingReview = PendingSettingReview(
                                descriptor: descriptor,
                                groupTitle: DeviceControlPresentation.groupTitle(descriptor.group),
                                token: token,
                                value: value,
                                currentValue: currentValue,
                                onComplete: onComplete,
                                onDiscard: onDiscard
                            )
                        }
                        : nil
                ) { value in
                    guard let token = snapshot.connection.token else {
                        throw DeviceSettingSubmissionError.ConnectionUnavailable
                    }
                    try submitSetting(token, descriptor.id, value)
                }
                .padding(.vertical, 12)
            }
        }
    }

    private func actionRows(_ descriptors: [DeviceActionDescriptor]) -> some View {
        ForEach(descriptors, id: \.id) { descriptor in
            VStack(spacing: 0) {
                if descriptor.id != descriptors.first?.id { Divider() }
                DeviceActionRow(
                    descriptor: descriptor,
                    state: snapshot.actions.first { $0.id == descriptor.id },
                    isEnabled: canInteract
                ) {
                    guard let token = snapshot.connection.token else {
                        throw DeviceActionSubmissionError.ConnectionUnavailable
                    }
                    try submitAction(token, descriptor.id)
                }
                .padding(.vertical, 12)
            }
        }
    }
}

private struct PendingSettingReview: Identifiable {
    let id = UUID()
    let descriptor: DeviceSettingDescriptor
    let groupTitle: String
    let token: ConnectionAttemptToken
    let value: DeviceSettingValue
    let currentValue: DeviceSettingValue?
    let onComplete: (Result<Void, Error>) -> Void
    let onDiscard: () -> Void
}

private struct DeviceSettingReviewSheet: View {
    let review: PendingSettingReview
    let vehicleContextSubtitle: String?
    let canConfirm: Bool
    let onConfirm: () throws -> Void
    let onEdit: () -> Void
    let onDiscard: () -> Void

    @State private var submissionError: String?

    private var subtitleText: String {
        if let vehicleContextSubtitle {
            return "\(vehicleContextSubtitle) · \(review.groupTitle)"
        }
        return review.groupTitle
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(controlsLocalizedFallback("controls.review.title", fallback: "Review change"))
                            .font(.largeTitle.bold())
                            .accessibilityHeading(.h1)
                        Text(subtitleText)
                            .font(.subheadline)
                            .foregroundStyle(PevColors.muted)
                    }

                    VStack(spacing: 0) {
                        HStack {
                            Text(localizedAppText(review.descriptor.labelKey))
                                .font(.body.weight(.semibold))
                            Spacer(minLength: 12)
                            Text(DeviceControlPresentation.value(review.value, control: review.descriptor.control))
                                .font(.body.weight(.semibold))
                                .foregroundStyle(PevColors.yellow)
                                .monospacedDigit()
                        }
                        .padding(.vertical, 14)

                        if let currentValue = review.currentValue {
                            Divider()
                            HStack {
                                Text(controlsLocalizedFallback("controls.review.current", fallback: "Current value"))
                                    .font(.subheadline)
                                    .foregroundStyle(PevColors.muted)
                                Spacer(minLength: 12)
                                Text(DeviceControlPresentation.value(currentValue, control: review.descriptor.control))
                                    .font(.subheadline)
                                    .foregroundStyle(PevColors.muted)
                                    .monospacedDigit()
                            }
                            .padding(.vertical, 12)
                        }
                    }
                    .padding(.horizontal, 16)
                    .background(PevDashboardCardBackground(cornerRadius: 18))

                    if let effect = DeviceControlPresentation.applyEffectLabel(review.descriptor.applyEffect) {
                        Text(effect)
                            .font(.footnote)
                            .foregroundStyle(PevColors.muted)
                    }

                    Text(
                        controlsLocalizedFallback(
                            "controls.review.preview_notice",
                            fallback: "Preview only. No command has been sent."
                        )
                    )
                    .font(.subheadline)
                    .foregroundStyle(PevColors.muted)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(16)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(PevDashboardCardBackground(cornerRadius: 16))
                    .accessibilityIdentifier("settings.review.notice")

                    if let submissionError {
                        Text(submissionError)
                            .font(.footnote)
                            .foregroundStyle(PevColors.red)
                            .accessibilityIdentifier("settings.review.error")
                    }

                    VStack(spacing: 12) {
                        Button {
                            do {
                                submissionError = nil
                                try onConfirm()
                            } catch {
                                submissionError = DeviceControlPresentation.error(error)
                                review.onComplete(.failure(error))
                            }
                        } label: {
                            Text(controlsLocalizedFallback("controls.review.confirm", fallback: "Send change"))
                                .font(.body.weight(.semibold))
                                .foregroundStyle(.black)
                                .frame(maxWidth: .infinity, minHeight: 48)
                                .background(PevColors.yellow, in: RoundedRectangle(cornerRadius: 12))
                        }
                        .buttonStyle(.plain)
                        .disabled(!canConfirm)
                        .opacity(canConfirm ? 1 : 0.5)
                        .accessibilityIdentifier("settings.review.confirm")

                        Button(action: onEdit) {
                            Text(controlsLocalizedFallback("controls.review.edit", fallback: "Edit value"))
                                .font(.body.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 48)
                                .background(PevDashboardCardBackground(cornerRadius: 12))
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("settings.review.edit")

                        Button(role: .destructive, action: onDiscard) {
                            Text(controlsLocalizedFallback("controls.review.discard", fallback: "Discard draft"))
                                .font(.body.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(PevColors.red)
                        .accessibilityIdentifier("settings.review.discard")
                    }
                }
                .padding(24)
            }
            .background(PevColors.pageBackground)
            .foregroundStyle(PevColors.primaryText)
        }
    }
}

private func controlsLocalizedFallback(_ key: String, fallback: String, _ arguments: CVarArg...) -> String {
    let resolved = localizedAppText(key, arguments: arguments, bundle: appLocalizationBundle, locale: .current)
    if resolved == key {
        return String(format: fallback, locale: .current, arguments: arguments)
    }
    return resolved
}

private struct DeviceSettingRow: View {
    let descriptor: DeviceSettingDescriptor
    let state: DeviceSettingSnapshot?
    let isEnabled: Bool
    var reviewHandler:
        (
            (DeviceSettingValue, DeviceSettingValue?, @escaping (Result<Void, Error>) -> Void, @escaping () -> Void)
                throws -> Void
        )? = nil
    let submit: (DeviceSettingValue) throws -> Void
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @State private var editing = DeviceSettingDraft()

    private var draft: DeviceSettingValue? {
        DeviceControlPresentation.visibleDraft(editing.value, access: descriptor.access)
    }

    private var displayedValue: String {
        DeviceControlPresentation.value(draft ?? state?.current, control: descriptor.control)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if descriptor.access == .readOnly {
                titleAndValue
            } else {
                switch descriptor.control {
                case .boolean:
                    ViewThatFits(in: .horizontal) {
                        if !dynamicTypeSize.isAccessibilitySize {
                            HStack(spacing: 12) {
                                titleAndValue.fixedSize(horizontal: true, vertical: false)
                                Spacer(minLength: 0)
                                booleanButtons
                            }
                        }
                        VStack(alignment: .leading, spacing: 8) {
                            titleAndValue
                            booleanButtons
                        }
                    }
                case .choices:
                    ViewThatFits(in: .horizontal) {
                        HStack {
                            title.fixedSize(horizontal: true, vertical: false)
                            Spacer(minLength: 8)
                            choicePicker
                        }
                        VStack(alignment: .leading) {
                            title
                            choicePicker
                        }
                    }
                    applyButton
                case .number(let minimum, let maximum, let step, let editorStep, _, _, let canDisable):
                    titleAndValue
                    let layout =
                        dynamicTypeSize.isAccessibilitySize
                        ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
                        : AnyLayout(HStackLayout(spacing: 12))
                    layout {
                        if minimum < maximum, step > 0, editorStep > 0 {
                            Slider(
                                value: Binding(
                                    get: {
                                        if case .number(let value) = draft ?? state?.current {
                                            return Double(min(max(value, minimum), maximum))
                                        }
                                        return Double(minimum)
                                    },
                                    set: { value in
                                        edit(.number(value: Int32(value.rounded())))
                                    }), in: Double(minimum)...Double(maximum), step: Double(editorStep)
                            )
                            .accessibilityLabel(localizedAppText(descriptor.labelKey))
                            .accessibilityValue(displayedValue)
                            .accessibilityIdentifier("settings.slider.\(descriptor.id)")
                            .disabled(!hasNumericBaseValue)
                        }
                        numericStepper
                    }
                    HStack(spacing: 12) {
                        if canDisable {
                            Button {
                                edit(.disabled)
                            } label: {
                                Text(localizedAppText("settings.choice.off")).frame(minWidth: 44, minHeight: 44)
                            }
                            .buttonStyle(.borderless)
                            .accessibilityLabel(
                                localizedAppText(
                                    "controls.disable.accessibility", localizedAppText(descriptor.labelKey))
                            )
                            .accessibilityIdentifier("settings.disable.\(descriptor.id)")
                        }
                        applyButton
                    }
                case .readOnly:
                    titleAndValue
                }
            }
            if let helpKey = descriptor.helpKey {
                Text(localizedAppText(helpKey)).font(.footnote).foregroundStyle(PevColors.muted)
            }
            if let semanticsKey = descriptor.valueSemanticsKey {
                Text(localizedAppText(semanticsKey)).font(.footnote).foregroundStyle(PevColors.muted)
            }
            if let effect = DeviceControlPresentation.applyEffectLabel(descriptor.applyEffect) {
                Text(effect).font(.footnote).foregroundStyle(PevColors.muted)
            }
            if let feedback = DeviceControlPresentation.feedback(
                state,
                submissionError: editing.submissionError,
                draft: draft
            ) {
                Text(feedback.text).font(.footnote)
                    .foregroundStyle(feedback.isError ? PevColors.red : PevColors.muted)
                    .accessibilityIdentifier("settings.\(feedback.isError ? "error" : "status").\(descriptor.id)")
            }
        }
        .disabled(!isEnabled)
        .onChange(of: state) { editing.reconcile(state) }
    }

    private var title: some View {
        Text(localizedAppText(descriptor.labelKey))
            .font(.body.weight(.semibold))
            .accessibilityIdentifier("settings.control.\(descriptor.id)")
    }

    private var titleAndValue: some View {
        HStack(alignment: .firstTextBaseline) {
            title
            Spacer(minLength: 8)
            valueSummary
        }
    }

    private var valueSummary: some View {
        VStack(alignment: .trailing, spacing: 2) {
            if let draft {
                labeledValue(
                    editing.label(state),
                    draft,
                    identifier: "settings.draft.\(descriptor.id)"
                )
            }
            if let current = state?.current {
                labeledValue(
                    DeviceControlPresentation.sourceLabel(state?.currentSource),
                    current,
                    identifier: "settings.current.\(descriptor.id)"
                )
            }
        }
        .accessibilityElement(children: .contain)
    }

    private func labeledValue(
        _ label: String,
        _ value: DeviceSettingValue?,
        identifier: String
    ) -> some View {
        HStack(spacing: 4) {
            Text(label)
                .font(.caption)
                .foregroundStyle(PevColors.muted)
            Text(DeviceControlPresentation.value(value, control: descriptor.control))
                .monospacedDigit()
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(identifier)
    }

    private var booleanButtons: some View {
        HStack(spacing: 8) {
            booleanButton(false)
            booleanButton(true)
        }
    }

    private var choicePicker: some View {
        Menu {
            ForEach(DeviceControlPresentation.options(descriptor.control), id: \.self) { value in
                Button(DeviceControlPresentation.value(value, control: descriptor.control)) { edit(value) }
                    .accessibilityIdentifier("settings.choice.\(descriptor.id).\(value)")
            }
        } label: {
            HStack(spacing: 6) {
                Text(displayedValue)
                Image(systemName: "chevron.up.chevron.down").accessibilityHidden(true)
            }
            .frame(minWidth: 44, minHeight: 44)
        }
        .accessibilityLabel(localizedAppText(descriptor.labelKey))
        .accessibilityValue(displayedValue)
        .accessibilityIdentifier("settings.picker.\(descriptor.id)")
    }

    private var numericStepper: some View {
        Stepper {
            Text(localizedAppText(descriptor.labelKey))
        } onIncrement: {
            edit(
                DeviceControlPresentation.steppedValue(
                    draft: draft, current: state?.current, control: descriptor.control, increasing: true))
        } onDecrement: {
            edit(
                DeviceControlPresentation.steppedValue(
                    draft: draft, current: state?.current, control: descriptor.control, increasing: false))
        }
        .labelsHidden()
        .fixedSize(horizontal: true, vertical: false)
        .frame(minHeight: 44)
        .accessibilityLabel(localizedAppText(descriptor.labelKey))
        .accessibilityValue(displayedValue)
        .accessibilityIdentifier("settings.stepper.\(descriptor.id)")
        .disabled(!hasNumericBaseValue)
    }

    private var hasNumericBaseValue: Bool {
        editing.value != nil || state?.current != nil
    }

    private func booleanButton(_ value: Bool) -> some View {
        let selected =
            DeviceControlPresentation.booleanSelection(state, submissionError: editing.submissionError) == value
        return Button {
            send(.boolean(value: value))
        } label: {
            Text(DeviceControlPresentation.value(.boolean(value: value), control: .boolean))
                .font(.body.weight(.semibold))
                .padding(.horizontal, 8)
                .frame(minWidth: 44, minHeight: 44)
                .background(selected ? PevColors.yellow.opacity(0.2) : .clear, in: .rect(cornerRadius: 10))
        }
        .buttonStyle(.borderless)
        .accessibilityLabel(
            localizedAppText(
                "controls.boolean.action", localizedAppText(descriptor.labelKey),
                DeviceControlPresentation.value(.boolean(value: value), control: .boolean))
        )
        .accessibilityAddTraits(selected ? [.isSelected] : [])
        .accessibilityValue(
            selected
                ? localizedAppText(
                    state?.current == .boolean(value: value)
                        ? "controls.accessibility.reported" : "controls.accessibility.requested") : ""
        )
        .accessibilityIdentifier("settings.\(value ? "on" : "off").\(descriptor.id)")
    }

    @ViewBuilder private var applyButton: some View {
        if editing.canApply(state) {
            Button {
                guard let draft else { return }
                send(draft)
            } label: {
                Text(
                    reviewHandler == nil
                        ? localizedAppText("controls.apply")
                        : controlsLocalizedFallback("controls.review.cta", fallback: "Review change")
                )
                .frame(minWidth: 44, minHeight: 44)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(
                localizedAppText("controls.apply.accessibility", localizedAppText(descriptor.labelKey))
            )
            .accessibilityValue(displayedValue)
            .accessibilityIdentifier("settings.apply.\(descriptor.id)")
        }
    }

    private func send(_ value: DeviceSettingValue) {
        if let reviewHandler {
            do {
                try reviewHandler(
                    value,
                    state?.current,
                    { result in
                        switch result {
                        case .success:
                            editing.recordSuccess(for: value)
                            editing.reconcile(state)
                        case .failure(let error):
                            editing.recordFailure(error, for: value)
                        }
                    },
                    {
                        editing.edit(nil)
                    }
                )
            } catch {
                editing.recordFailure(error, for: value)
            }
            return
        }
        editing.send(value, submit: submit)
        editing.reconcile(state)
    }

    private func edit(_ value: DeviceSettingValue?) {
        editing.edit(value)
    }
}

/// Local editing feedback only; the snapshot owns command and transport outcomes.
struct DeviceSettingDraft {
    private(set) var value: DeviceSettingValue?
    private(set) var submittedValue: DeviceSettingValue?
    private(set) var submissionError: String?
    private var failedValue: DeviceSettingValue?

    mutating func edit(_ value: DeviceSettingValue?) {
        self.value = value
        submittedValue = nil
        submissionError = nil
        failedValue = nil
    }

    mutating func send(_ value: DeviceSettingValue, submit: (DeviceSettingValue) throws -> Void) {
        do {
            try submit(value)
            recordSuccess(for: value)
        } catch {
            recordFailure(error, for: value)
        }
    }

    mutating func recordSuccess(for value: DeviceSettingValue) {
        submittedValue = value
        submissionError = nil
        failedValue = nil
    }

    mutating func recordFailure(_ error: Error, for value: DeviceSettingValue) {
        submittedValue = nil
        submissionError = DeviceControlPresentation.error(error)
        failedValue = value
    }

    mutating func reconcile(_ state: DeviceSettingSnapshot?) {
        guard let current = state?.current else { return }
        if value == current {
            edit(nil)
        } else if failedValue == current {
            submissionError = nil
            failedValue = nil
        }
    }

    func label(_ state: DeviceSettingSnapshot?) -> String {
        let accepted =
            value != nil && value == submittedValue && value == state?.requested
            && state?.status != .idle && state?.status != .refused && state?.transport != .rejected
        return localizedAppText(accepted ? "settings.value.requested" : "settings.value.draft")
    }

    func canApply(_ state: DeviceSettingSnapshot?) -> Bool {
        DeviceControlPresentation.hasChanges(draft: value, current: state?.current)
            && (value != submittedValue || state?.status == .failed || state?.status == .refused
                || state?.status == .timedOut || state?.transport == .rejected)
    }
}

private struct DeviceActionRow: View {
    let descriptor: DeviceActionDescriptor
    let state: DeviceActionSnapshot?
    let isEnabled: Bool
    let submit: () throws -> Void
    @State private var confirmsDestructiveAction = false
    @State private var submissionError: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button {
                if descriptor.role == .destructive {
                    confirmsDestructiveAction = true
                } else {
                    send()
                }
            } label: {
                Text(DeviceControlPresentation.actionTitle(descriptor: descriptor, state: state))
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .disabled(
                !isEnabled
                    || !DeviceControlPresentation.actionAvailable(descriptor: descriptor, state: state)
            )
            .accessibilityLabel(
                DeviceControlPresentation.actionAccessibilityLabel(descriptor: descriptor, state: state)
            )
            .accessibilityIdentifier("settings.action.\(descriptor.id)")
            if let submissionError {
                Text(submissionError).foregroundStyle(.red)
            } else if let refusal = state?.refusal {
                Text(DeviceControlPresentation.refusal(refusal)).foregroundStyle(PevColors.red)
            } else if let state, let text = DeviceControlPresentation.actionStatus(state.status) {
                Text(text).foregroundStyle(.secondary)
            }
        }
        .confirmationDialog(localizedAppText(descriptor.labelKey), isPresented: $confirmsDestructiveAction) {
            Button(localizedAppText(descriptor.labelKey), role: .destructive, action: send)
        } message: {
            Text(localizedAppText(descriptor.helpKey))
        }
    }

    private func send() {
        do {
            try submit()
            submissionError = nil
        } catch {
            submissionError = DeviceControlPresentation.error(error)
        }
    }
}

enum DeviceControlPresentation {
    static let groups: [DeviceSettingGroup] = [
        .interface, .haptics, .limits, .riding, .modes, .hardware, .remote, .battery, .lighting,
    ]

    static func groupTitle(_ group: DeviceSettingGroup) -> String {
        switch group {
        case .interface: localizedAppText("controls.group.interface")
        case .limits: localizedAppText("controls.group.limits")
        case .riding: localizedAppText("controls.group.riding")
        case .modes: localizedAppText("controls.group.modes")
        case .diagnostics: localizedAppText("controls.group.diagnostics")
        case .haptics: localizedAppText("controls.group.haptics")
        case .lighting: localizedAppText("controls.group.lighting")
        case .hardware: localizedAppText("controls.group.hardware")
        case .remote: localizedAppText("controls.group.remote")
        case .battery: localizedAppText("controls.group.battery")
        }
    }

    static func applyEffectLabel(_ effect: DeviceSettingApplyEffect) -> String? {
        switch effect {
        case .immediate: localizedAppText("settings.effect.immediate")
        case .restartRequired: localizedAppText("settings.effect.restart_required")
        case .unspecified: nil
        }
    }

    static func settings(_ descriptors: [DeviceSettingDescriptor], in group: DeviceSettingGroup)
        -> [DeviceSettingDescriptor]
    {
        guard group != .diagnostics else { return [] }
        return descriptors.filter { $0.group == group && $0.access != .unverified }
            .sorted { $0.order < $1.order }
    }

    static func settings(
        _ descriptors: [DeviceSettingDescriptor],
        in group: DeviceSettingGroup,
        matching query: String
    ) -> [DeviceSettingDescriptor] {
        let groupSettings = settings(descriptors, in: group)
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return groupSettings }
        if groupTitle(group).localizedCaseInsensitiveContains(trimmed) {
            return groupSettings
        }
        return groupSettings.filter { descriptor in
            localizedAppText(descriptor.labelKey).localizedCaseInsensitiveContains(trimmed)
        }
    }

    static func actions(_ descriptors: [DeviceActionDescriptor], matching query: String) -> [DeviceActionDescriptor] {
        let visible = descriptors.filter { $0.access != .unverified }
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return visible }
        if localizedAppText("controls.actions").localizedCaseInsensitiveContains(trimmed) {
            return visible
        }
        return visible.filter { descriptor in
            localizedAppText(descriptor.labelKey).localizedCaseInsensitiveContains(trimmed)
        }
    }

    static func vehicleContextSubtitle(name: String?, kind: MobileVehicleKindDto?) -> String? {
        let trimmedName = name?.trimmingCharacters(in: .whitespacesAndNewlines)
        let nonEmptyName = (trimmedName?.isEmpty == false) ? trimmedName : nil
        let kindText: String? =
            switch kind {
            case .some(let kind) where kind != .unknown:
                vescVehicleKindText(kind)
            default:
                nil
            }
        switch (nonEmptyName, kindText) {
        case (let name?, let kind?) where name != kind:
            return "\(name) · \(kind)"
        case (let name?, _):
            return name
        case (nil, let kind?):
            return kind
        case (nil, nil):
            return nil
        }
    }

    static func hasOrdinarySettings(_ descriptors: [DeviceSettingDescriptor]) -> Bool {
        descriptors.contains { $0.group != .diagnostics && $0.access != .unverified }
    }

    static func visibleDraft(_ candidate: DeviceSettingValue?, access: DeviceSettingAccess) -> DeviceSettingValue? {
        access == .writable ? candidate : nil
    }

    static func hasChanges(draft: DeviceSettingValue?, current: DeviceSettingValue?) -> Bool {
        draft != nil && draft != current
    }

    static func acceptsRequestedSelection(_ status: DeviceSettingStatus?) -> Bool {
        status == .waitingForConfirmation || status == .sentWithoutConfirmation
    }

    static func booleanSelection(_ state: DeviceSettingSnapshot?, submissionError: String? = nil) -> Bool? {
        if submissionError == nil, state?.transport != .rejected,
            acceptsRequestedSelection(state?.status), case .boolean(let value) = state?.requested
        {
            return value
        }
        if case .boolean(let value) = state?.current { return value }
        return nil
    }

    /// Adjust a local draft on the descriptor's fixed-point lattice. Readback
    /// can seed an edit, but never becomes a draft before a user interaction.
    static func steppedValue(
        draft: DeviceSettingValue?, current: DeviceSettingValue?, control: DeviceSettingControl, increasing: Bool
    ) -> DeviceSettingValue? {
        guard case .number(let minimum, let maximum, let step, let editorStep, _, _, _) = control,
            minimum <= maximum, step > 0, editorStep > 0
        else { return nil }
        // Unknown wheel state is not a default. Do not manufacture the
        // minimum as a first draft from a +/− tap. Explicit Off is a known
        // value, so it can step back onto the numeric lattice.
        let source = draft ?? current
        let value: Int32
        switch source {
        case .number(let number):
            value = number
        case .disabled:
            return .number(value: minimum)
        case .boolean, .choice, nil:
            return nil
        }
        let lower = Int64(minimum)
        let wireStep = Int64(step)
        let editorIncrement = Int64(editorStep)
        let lastIndex = (Int64(maximum) - lower) / wireStep
        let offset = Int64(value) - lower
        let isWireRepresentable = offset >= 0 && offset % wireStep == 0
        let index: Int64
        if isWireRepresentable {
            let target = offset + (increasing ? editorIncrement : -editorIncrement)
            if increasing {
                index = target <= 0 ? 0 : (target + wireStep - 1) / wireStep
            } else {
                index = target < 0 ? 0 : target / wireStep
            }
        } else if increasing {
            index = offset < 0 ? 0 : (offset + wireStep - 1) / wireStep
        } else {
            index = offset <= 0 ? 0 : (offset - 1) / wireStep
        }
        return .number(value: Int32(lower + min(max(index, 0), lastIndex) * wireStep))
    }

    static func options(_ control: DeviceSettingControl) -> [DeviceSettingValue] {
        switch control {
        case .boolean:
            [.boolean(value: false), .boolean(value: true)]
        case .number:
            []
        case .choices(let choices):
            choices.filter(\.writable).map { .choice(id: $0.id) }
        case .readOnly:
            []
        }
    }

    static func value(_ value: DeviceSettingValue?, control: DeviceSettingControl) -> String {
        guard let value else { return "—" }
        switch value {
        case .disabled:
            return localizedAppText("settings.choice.off")
        case .boolean(let value):
            return localizedAppText(value ? "controls.on" : "settings.choice.off")
        case .choice(let id):
            guard case .choices(let choices) = control,
                let choice = choices.first(where: { $0.id == id })
            else {
                return "—"
            }
            return localizedAppText(choice.labelKey)
        case .number(let value):
            guard case .number(_, _, _, _, let precision, let unit, _) = control else { return String(value) }
            let amount = Double(value) / pow(10, Double(precision))
            let text = amount.formatted(.number.precision(.fractionLength(Int(precision))))
            switch unit {
            case .pwmDutyPercent, .percent: return "\(text)%"
            case .kilometresPerHour:
                let speed = SpeedReadout(millimetersPerSecond: Int32((amount / 3.6 * 1_000).rounded()))
                return "\(speed.displayValue) \(speed.displayUnit)"
            case .degrees: return "\(text)°"
            case .level: return text
            case .seconds: return "\(text) s"
            case .minutes: return "\(text) min"
            case .volts: return "\(text) V"
            case .amperes: return "\(text) A"
            case .hertz: return "\(text) Hz"
            case .degreesPerSecond: return "\(text)°/s"
            case .celsius: return "\(text)°C"
            case .scalar: return text
            case .watts: return "\(text) W"
            case .milliseconds: return "\(text) ms"
            case .revolutionsPerMinute: return "\(text) rpm"
            case .millimetres: return "\(text) mm"
            case .ampHours: return "\(text) Ah"
            case .raw: return text
            }
        }
    }

    static func sourceLabel(_ source: DeviceSettingValueSource?) -> String {
        switch source {
        case .liveReadback: localizedAppText("settings.value.wheel")
        case .captureReplay: localizedAppText("settings.value.replay")
        case .userRequest: localizedAppText("settings.value.requested")
        case .unknown, nil: localizedAppText("settings.value.wheel")
        }
    }

    static func status(_ status: DeviceSettingStatus, transport: MobileSettingTransportStatusDto? = nil) -> String? {
        // Confirmation settles the row. Earlier host evidence must not linger.
        if status == .confirmed { return nil }
        if status == .refused { return localizedAppText("settings.state.refused") }
        if transport == .rejected { return localizedAppText("settings.transport.rejected") }
        if transport == .cancelled { return localizedAppText("settings.transport.cancelled") }
        if status == .failed { return localizedAppText("settings.state.failed") }
        switch transport {
        case .accepted: return localizedAppText("settings.transport.accepted")
        case .queued: return localizedAppText("settings.transport.queued")
        case .submitted, .rejected, .cancelled, nil: break
        }
        return switch status {
        case .idle, .confirmed: nil
        case .sentWithoutConfirmation: nil
        case .waitingForConfirmation: localizedAppText("settings.state.pending")
        case .refused: localizedAppText("settings.state.refused")
        case .timedOut: nil
        case .failed: localizedAppText("settings.state.failed")
        }
    }

    struct Feedback: Equatable {
        let text: String
        let isError: Bool
    }

    static func feedback(
        _ state: DeviceSettingSnapshot?,
        submissionError: String? = nil,
        draft: DeviceSettingValue? = nil
    ) -> Feedback? {
        if let submissionError { return Feedback(text: submissionError, isError: true) }
        guard let state else { return nil }
        if let draft, draft != state.requested { return nil }
        if state.status != .confirmed, let reason = state.refusal {
            return Feedback(text: refusal(reason), isError: true)
        }
        guard let text = status(state.status, transport: state.transport) else { return nil }
        let isError =
            state.status == .refused || state.status == .failed
            || state.transport == .rejected || state.transport == .cancelled
            || (state.status == .timedOut && state.transport != .accepted && state.transport != .queued)
        return Feedback(text: text, isError: isError)
    }

    static func actionAvailable(descriptor: DeviceActionDescriptor, state: DeviceActionSnapshot?) -> Bool {
        guard descriptor.access == .available, case .available = state?.nextStep else { return false }
        return true
    }

    static func actionTitle(descriptor: DeviceActionDescriptor, state: DeviceActionSnapshot?) -> String {
        switch state?.nextStep {
        case .available(.prepareGyroCalibration): localizedAppText("controls.prepare")
        case .available(.startGyroCalibration): localizedAppText("controls.start")
        case .available(.invoke): localizedAppText(descriptor.labelKey)
        case .busy: localizedAppText("controls.waiting")
        case .restartRequired: localizedAppText("controls.restart")
        case nil: localizedAppText(descriptor.labelKey)
        }
    }

    static func actionAccessibilityLabel(descriptor: DeviceActionDescriptor, state: DeviceActionSnapshot?) -> String {
        let name = localizedAppText(descriptor.labelKey)
        let command = actionTitle(descriptor: descriptor, state: state)
        return command == name ? name : localizedAppText("controls.action.accessibility", name, command)
    }

    static func actionStatus(_ status: DeviceActionStatus) -> String? {
        switch status {
        case .idle: nil
        case .sentWithoutConfirmation: nil
        case .waitingForProgress: localizedAppText("controls.waiting")
        case .readyForNextStep: localizedAppText("controls.ready")
        case .refused: localizedAppText("settings.state.refused")
        case .failed: localizedAppText("settings.state.failed")
        }
    }

    static func refusal(_ refusal: CutoutMobileFFI.MobileControlRefusalReasonDto) -> String {
        switch refusal {
        case .missingArm: localizedAppText("controls.refusal.stationary")
        case .expiredArm: localizedAppText("controls.refusal.expired")
        case .busy: localizedAppText("controls.refusal.busy")
        case .wrongModel: localizedAppText("controls.refusal.model")
        case .unsupportedCommand: localizedAppText("controls.refusal.unsupported")
        case .currentLimitExceeded: localizedAppText("controls.refusal.limit")
        case .wrongSafetyClass: localizedAppText("controls.refusal.state")
        }
    }

    static func error(_ error: Error) -> String {
        switch error {
        case CutoutSessionError.commandRefused(let reason):
            switch reason {
            case .missingArm: refusal(.missingArm)
            case .expiredArm: refusal(.expiredArm)
            case .busy: refusal(.busy)
            case .wrongModel: refusal(.wrongModel)
            case .unsupportedCommand: refusal(.unsupportedCommand)
            case .currentLimitExceeded: refusal(.currentLimitExceeded)
            case .wrongSafetyClass: refusal(.wrongSafetyClass)
            case nil: localizedAppText("settings.state.refused")
            }
        case DeviceSettingSubmissionError.ConnectionUnavailable, DeviceActionSubmissionError.ConnectionUnavailable:
            localizedAppText("controls.error.connection")
        case DeviceSettingSubmissionError.Unverified, DeviceActionSubmissionError.Unverified:
            localizedAppText("controls.error.unverified")
        case DeviceSettingSubmissionError.ReadOnly: localizedAppText("controls.error.read_only")
        case DeviceSettingSubmissionError.InvalidValue: localizedAppText("controls.error.value")
        case DeviceSettingSubmissionError.Busy, DeviceActionSubmissionError.Busy:
            localizedAppText("controls.refusal.busy")
        case DeviceSettingSubmissionError.ConfigurationReadRequiresReconnect:
            localizedAppText("settings.error.configuration_read_requires_reconnect")
        case DeviceActionSubmissionError.RestartRequired: localizedAppText("controls.error.restart")
        case DeviceSettingSubmissionError.Unavailable, DeviceActionSubmissionError.Unavailable:
            localizedAppText("controls.error.unavailable")
        case DeviceActionSubmissionError.InvalidStep: localizedAppText("controls.error.step")
        default: localizedAppText("controls.error.send")
        }
    }
}
