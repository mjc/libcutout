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
            LazyVStack(alignment: .leading, spacing: 20) {
                if showsHeaderTitle {
                    VStack(alignment: .leading, spacing: 0) {
                        HorizonScreenHeader(
                            style: .detail(onBack: nil), title: localizedAppText("controls.tune.title"),
                            subtitle: vehicleContextSubtitle ?? "")
                        if let vehicleContextSubtitle {
                            Text(vehicleContextSubtitle).accessibilityIdentifier("settings.vehicle.subtitle").hidden()
                        }
                    }.id("header")
                }

                if hasOrdinarySettings {
                    searchBar
                        .id("search")
                }

                if !hasOrdinarySettings
                    && !snapshot.actionDescriptors.contains(where: { $0.access != .unverified })
                {
                    emptyControllerCard
                        .id("\(snapshot.connection.generation).empty-controller")
                } else if hasOrdinarySettings
                    && !searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    && filteredGroupEntries.isEmpty
                    && visibleActions.isEmpty
                {
                    noSearchMatchCard
                        .id("\(snapshot.connection.generation).no-match")
                } else {
                    ForEach(filteredGroupEntries, id: \.group) { entry in
                        controlsCard(title: DeviceControlPresentation.groupTitle(entry.group)) {
                            settingRows(entry.descriptors)
                        }
                        .id("\(snapshot.connection.generation).group.\(entry.group)")
                    }
                }

                additionalContent()
                    .id("additional-content")

                if !visibleActions.isEmpty {
                    controlsCard(title: localizedAppText("controls.actions")) {
                        actionRows(visibleActions)
                    }
                    .id("\(snapshot.connection.generation).actions")
                }
            }
            .padding(24)
        }
        #if os(iOS)
            .scrollDismissesKeyboard(.interactively)
        #endif
        .background(RideHorizonTheme.canvas.ignoresSafeArea())
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        .horizonScreenCanvas()
        .onChange(of: snapshot.connection.token) { _, newToken in
            if let review = pendingReview, newToken != review.token {
                pendingReview = nil
            }
        }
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
        HorizonInputBox {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass").foregroundStyle(RideHorizonTheme.mutedInk)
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
                        Image(systemName: "xmark.circle.fill").foregroundStyle(RideHorizonTheme.mutedInk)
                            .frame(minWidth: 32, minHeight: 32).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(controlsLocalizedFallback("controls.search.clear", fallback: "Clear search"))
                    .accessibilityIdentifier("settings.search.inline-clear")
                }
            }
        }
    }

    private var emptyControllerCard: some View {
        HorizonInfoBox(
            controlsLocalizedFallback(
                "controls.empty.explanation",
                fallback: "No controller settings available. You can still change phone alarms and the Ride display."
            )
        )
        .accessibilityIdentifier("settings.empty")
    }

    private var noSearchMatchCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(controlsLocalizedFallback("controls.search.no_match.title", fallback: "No matching settings"))
                .font(.headline)
            HorizonInfoBox(
                controlsLocalizedFallback(
                    "controls.search.no_match.body",
                    fallback: "No settings or groups matched \"%@\".",
                    searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
                )
            )
            HorizonPrimaryButton(controlsLocalizedFallback("controls.search.clear", fallback: "Clear search")) {
                searchQuery = ""
                searchFocused = false
            }
            .accessibilityIdentifier("settings.search.clear")
        }
        .accessibilityIdentifier("settings.search.empty")
    }

    private func controlsCard(title: String, @ViewBuilder content: () -> some View) -> some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            HorizonSectionLabel(title).padding(.vertical, 10)
            content()
        }
    }

    private func settingRows(_ descriptors: [DeviceSettingDescriptor]) -> some View {
        ForEach(descriptors, id: \.id) { descriptor in
            VStack(spacing: 0) {
                if descriptor.id != descriptors.first?.id { Divider().overlay(RideHorizonTheme.divider) }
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
            .id("\(snapshot.connection.generation).setting.\(descriptor.id)")
        }
    }

    private func actionRows(_ descriptors: [DeviceActionDescriptor]) -> some View {
        ForEach(descriptors, id: \.id) { descriptor in
            VStack(spacing: 0) {
                if descriptor.id != descriptors.first?.id { Divider().overlay(RideHorizonTheme.divider) }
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
            .id("\(snapshot.connection.generation).action.\(descriptor.id)")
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
                    HorizonScreenHeader(
                        style: .detail(onBack: onEdit),
                        title: controlsLocalizedFallback("controls.review.title", fallback: "Review change"),
                        subtitle: subtitleText)

                    VStack(spacing: 0) {
                        HStack {
                            Text(localizedAppText(review.descriptor.labelKey))
                                .font(.body.weight(.semibold))
                            Spacer(minLength: 12)
                            Text(DeviceControlPresentation.value(review.value, control: review.descriptor.control))
                                .font(.body.weight(.semibold))
                                .foregroundStyle(RideHorizonTheme.peach)
                                .monospacedDigit()
                        }
                        .padding(.vertical, 14)

                        if let currentValue = review.currentValue {
                            Divider().overlay(RideHorizonTheme.divider)
                            HStack {
                                Text(controlsLocalizedFallback("controls.review.current", fallback: "Current value"))
                                    .font(.subheadline)
                                    .foregroundStyle(RideHorizonTheme.mutedInk)
                                Spacer(minLength: 12)
                                Text(DeviceControlPresentation.value(currentValue, control: review.descriptor.control))
                                    .font(.subheadline)
                                    .foregroundStyle(RideHorizonTheme.mutedInk)
                                    .monospacedDigit()
                            }
                            .padding(.vertical, 12)
                        }
                    }
                    .padding(.horizontal, 0)
                    .background(RideHorizonTheme.canvas)

                    if let effect = DeviceControlPresentation.applyEffectLabel(review.descriptor.applyEffect) {
                        Text(effect)
                            .font(.footnote)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                    }

                    HorizonInfoBox(
                        controlsLocalizedFallback(
                            "controls.review.preview_notice",
                            fallback: "Preview only. No command has been sent."
                        )
                    )
                    .accessibilityIdentifier("settings.review.notice")

                    if !canConfirm && submissionError == nil {
                        Text(localizedAppText("controls.error.connection"))
                            .font(.footnote)
                            .foregroundStyle(RideHorizonTheme.coral)
                            .accessibilityIdentifier("settings.review.error")
                    }
                    if let submissionError {
                        Text(submissionError)
                            .font(.footnote)
                            .foregroundStyle(RideHorizonTheme.coral)
                            .accessibilityIdentifier("settings.review.error")
                    }

                    VStack(spacing: 12) {
                        HorizonPrimaryButton(
                            controlsLocalizedFallback("controls.review.confirm", fallback: "Send change"),
                            isEnabled: canConfirm
                        ) {
                            do {
                                submissionError = nil
                                try onConfirm()
                            } catch {
                                submissionError = DeviceControlPresentation.error(error)
                                review.onComplete(.failure(error))
                            }
                        }
                        .accessibilityIdentifier("settings.review.confirm")

                        HorizonSecondaryButton(
                            controlsLocalizedFallback("controls.review.edit", fallback: "Edit value"), action: onEdit
                        )
                        .accessibilityIdentifier("settings.review.edit")

                        Button(role: .destructive, action: onDiscard) {
                            Text(controlsLocalizedFallback("controls.review.discard", fallback: "Discard draft"))
                                .font(.body.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(RideHorizonTheme.coral)
                        .accessibilityIdentifier("settings.review.discard")
                    }
                }
                .padding(24)
            }
            .foregroundStyle(RideHorizonTheme.ink)
            .horizonScreenCanvas()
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
                    if dynamicTypeSize.isAccessibilitySize {
                        VStack(alignment: .leading, spacing: 8) {
                            titleAndValue
                            booleanButtons
                        }
                    } else {
                        HStack(spacing: 12) {
                            titleAndValue
                            Spacer(minLength: 0)
                            booleanButtons
                        }
                    }
                case .choices:
                    if dynamicTypeSize.isAccessibilitySize {
                        VStack(alignment: .leading, spacing: 8) {
                            title
                            choicePicker
                        }
                    } else {
                        HStack(spacing: 12) {
                            title
                            Spacer(minLength: 8)
                            choicePicker
                                .fixedSize(horizontal: true, vertical: false)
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
                            let sliderMax = mobileSettingSliderMaximum(
                                minimum: minimum,
                                maximum: maximum,
                                editorStep: UInt32(editorStep)
                            )
                            Slider(
                                value: Binding(
                                    get: {
                                        if case .number(let value) = draft ?? state?.current {
                                            return Double(
                                                mobileSettingSliderProgress(
                                                    minimum: minimum,
                                                    maximum: maximum,
                                                    editorStep: UInt32(editorStep),
                                                    value: value
                                                )
                                            )
                                        }
                                        return 0
                                    },
                                    set: { progress in
                                        let clamped =
                                            progress.isFinite
                                            ? UInt16(min(max(progress.rounded(), 0), Double(sliderMax)))
                                            : 0
                                        edit(
                                            .number(
                                                value: mobileSettingSliderValue(
                                                    minimum: minimum,
                                                    maximum: maximum,
                                                    editorStep: UInt32(editorStep),
                                                    progress: clamped
                                                )
                                            )
                                        )
                                    }), in: 0...Double(sliderMax), step: 1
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
                Text(localizedAppText(helpKey)).font(.footnote).foregroundStyle(RideHorizonTheme.mutedInk)
            }
            if let semanticsKey = descriptor.valueSemanticsKey {
                Text(localizedAppText(semanticsKey)).font(.footnote).foregroundStyle(RideHorizonTheme.mutedInk)
            }
            if let effect = DeviceControlPresentation.applyEffectLabel(descriptor.applyEffect) {
                Text(effect).font(.footnote).foregroundStyle(RideHorizonTheme.mutedInk)
            }
            if let feedback = DeviceControlPresentation.feedback(
                state,
                submissionError: editing.submissionError,
                draft: draft
            ) {
                Text(feedback.text).font(.footnote)
                    .foregroundStyle(feedback.isError ? RideHorizonTheme.coral : RideHorizonTheme.mutedInk)
                    .accessibilityIdentifier("settings.\(feedback.isError ? "error" : "status").\(descriptor.id)")
            }
        }
        .disabled(!isEnabled)
        .onChange(of: state) { editing.reconcile(state) }
    }

    private var title: some View {
        HStack(spacing: 10) {
            Image(systemName: settingSymbol)
                .font(.body.weight(.semibold))
                .foregroundStyle(RideHorizonTheme.peach)
                .frame(width: 24)
                .accessibilityHidden(true)
            Text(localizedAppText(descriptor.labelKey))
                .font(.body.weight(.semibold))
                .accessibilityIdentifier("settings.control.\(descriptor.id)")
        }
    }

    private var settingSymbol: String {
        let key = descriptor.labelKey.lowercased()
        if key.contains("light") { return "lightbulb" }
        if key.contains("pedal") { return "slider.horizontal.3" }
        if key.contains("limit") || key.contains("alarm") { return "bell" }
        if key.contains("battery") || key.contains("voltage") { return "battery.100percent" }
        if key.contains("motor") || key.contains("drive") { return "gearshape" }
        return "slider.horizontal.3"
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
            } else if draft == nil {
                Text("—")
                    .font(.subheadline.monospacedDigit())
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .accessibilityLabel(localizedAppText("settings.value.wheel"))
                    .accessibilityValue("—")
                    .accessibilityIdentifier("settings.unread.\(descriptor.id)")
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
                .foregroundStyle(RideHorizonTheme.mutedInk)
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
                .padding(.horizontal, 14)
                .frame(minHeight: 40)
                .background(
                    selected ? RideHorizonTheme.segmentedActive : RideHorizonTheme.secondaryButtonFill, in: Capsule()
                )
                .foregroundStyle(RideHorizonTheme.ink)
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
        let showApply = editing.canApply(state)
        let showDiscard = draft != nil
        if showApply || showDiscard {
            HStack(spacing: 10) {
                if showApply {
                    Button {
                        guard let draft else { return }
                        send(draft)
                    } label: {
                        Text(
                            reviewHandler == nil
                                ? localizedAppText("controls.apply")
                                : controlsLocalizedFallback("controls.review.cta", fallback: "Review change")
                        )
                        .font(.subheadline.weight(.bold))
                        .foregroundStyle(RideHorizonTheme.bannerInk)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .background(RideHorizonTheme.peach, in: RoundedRectangle(cornerRadius: 12))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(
                        localizedAppText("controls.apply.accessibility", localizedAppText(descriptor.labelKey))
                    )
                    .accessibilityValue(displayedValue)
                    .accessibilityIdentifier("settings.apply.\(descriptor.id)")
                }
                if showDiscard {
                    Button {
                        editing.edit(nil)
                    } label: {
                        Text(controlsLocalizedFallback("controls.discard", fallback: "Discard"))
                            .font(.subheadline.weight(.bold))
                            .foregroundStyle(RideHorizonTheme.ink)
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .background(
                                RideHorizonTheme.secondaryButtonFill,
                                in: RoundedRectangle(cornerRadius: 12)
                            )
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(controlsLocalizedFallback("controls.discard", fallback: "Discard"))
                    .accessibilityValue(displayedValue)
                    .accessibilityIdentifier("settings.discard.\(descriptor.id)")
                }
            }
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
                Text(submissionError).foregroundStyle(RideHorizonTheme.coral)
            } else if let refusal = state?.refusal {
                Text(DeviceControlPresentation.refusal(refusal)).foregroundStyle(RideHorizonTheme.coral)
            } else if let state, let text = DeviceControlPresentation.actionStatus(state.status) {
                Text(text).foregroundStyle(RideHorizonTheme.mutedInk)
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
            case .electricUnicycle?: vescVehicleKindText(.electricUnicycle)
            case .onewheel?: vescVehicleKindText(.onewheel)
            case .scooter?: vescVehicleKindText(.scooter)
            case .eskate?: vescVehicleKindText(.eskate)
            case .ebike?: vescVehicleKindText(.ebike)
            case .emoto?: vescVehicleKindText(.emoto)
            case .unknown?, nil: nil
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
        let currentNumber: Int32?
        switch draft ?? current {
        case .number(let number):
            currentNumber = number
        case .disabled:
            currentNumber = nil
        case .boolean, .choice, nil:
            return nil
        }
        return .number(
            value: mobileSettingStepNumber(
                minimum: minimum,
                maximum: maximum,
                step: UInt32(step),
                editorStep: UInt32(editorStep),
                current: currentNumber,
                increasing: increasing
            )
        )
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
            if case .kilometresPerHour = unit {
                let speed = SpeedReadout(
                    millimetersPerSecond: mobileSettingKphToMmPerS(value: value, precision: precision))
                return "\(speed.displayValue) \(speed.displayUnit)"
            }
            let fixed = mobileSettingFormatFixed(value: value, precision: precision)
            let text =
                Decimal(string: fixed, locale: Locale(identifier: "en_US_POSIX"))?
                .formatted(.number.precision(.fractionLength(Int(precision)))) ?? fixed
            switch unit {
            case .pwmDutyPercent, .percent: return "\(text)%"
            case .kilometresPerHour: return text
            case .degrees: return "\(text)°"
            case .level, .scalar, .raw: return text
            case .seconds: return "\(text) s"
            case .minutes: return "\(text) min"
            case .volts: return "\(text) V"
            case .amperes: return "\(text) A"
            case .hertz: return "\(text) Hz"
            case .degreesPerSecond: return "\(text)°/s"
            case .celsius: return "\(text)°C"
            case .watts: return "\(text) W"
            case .milliseconds: return "\(text) ms"
            case .revolutionsPerMinute: return "\(text) rpm"
            case .millimetres: return "\(text) mm"
            case .ampHours: return "\(text) Ah"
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
        case let settingError as DeviceSettingSubmissionError:
            switch settingError {
            case .ConnectionUnavailable: localizedAppText("controls.error.connection")
            case .Unverified: localizedAppText("controls.error.unverified")
            case .ReadOnly: localizedAppText("controls.error.read_only")
            case .InvalidValue: localizedAppText("controls.error.value")
            case .Busy: localizedAppText("controls.refusal.busy")
            case .ConfigurationReadRequiresReconnect:
                localizedAppText("settings.error.configuration_read_requires_reconnect")
            case .Unavailable: localizedAppText("controls.error.unavailable")
            }
        case let actionError as DeviceActionSubmissionError:
            switch actionError {
            case .ConnectionUnavailable: localizedAppText("controls.error.connection")
            case .Unverified: localizedAppText("controls.error.unverified")
            case .Busy: localizedAppText("controls.refusal.busy")
            case .RestartRequired: localizedAppText("controls.error.restart")
            case .Unavailable: localizedAppText("controls.error.unavailable")
            case .InvalidStep: localizedAppText("controls.error.step")
            }
        default: localizedAppText("controls.error.send")
        }
    }
}
