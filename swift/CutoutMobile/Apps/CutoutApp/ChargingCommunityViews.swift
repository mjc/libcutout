import CoreLocation
import CutoutMobile
import CutoutMobileFFI
import Foundation
import Observation
import SwiftUI

@MainActor
@Observable
final class ChargingContentReportModel {
    typealias Submit = @MainActor (MobileChargingContentReport) async throws -> MobileChargingReportReceiptDto

    enum State: Equatable {
        case editing
        case submitting
        case sent(String)
        case failed(String)
    }

    var details = ""
    private(set) var state: State = .editing
    private(set) var preparedReport: MobileChargingContentReport?
    private let remoteID: String
    private let submit: Submit

    init(remoteID: String, submit: @escaping Submit = submitToCommunity) {
        self.remoteID = remoteID
        self.submit = submit
    }

    static func submitToCommunity(_ report: MobileChargingContentReport) async throws -> MobileChargingReportReceiptDto
    {
        let credential = try await ChargingCommunitySync.shared.credentialForReport()
        return try await report.submit(token: credential.token)
    }

    func send() async {
        guard state != .submitting else { return }
        if case .sent = state { return }
        do {
            let report: MobileChargingContentReport
            if let preparedReport {
                report = preparedReport
            } else {
                report = try MobileChargingContentReport(spotId: remoteID, message: details)
                preparedReport = report
            }
            state = .submitting
            let receipt = try await submit(report)
            state = .sent(receipt.reportId)
        } catch let error as MobileChargingError {
            let key: String
            switch error {
            case .InvalidMetadata: key = "charging.report.invalid_details"
            case .Unauthorized: key = "charging.report.identity_required"
            case .Unavailable: key = "charging.report.unavailable"
            case .Throttled: key = "charging.report.throttled"
            case .InvalidPin, .AccessNoteBlank, .AccessNoteTooLong, .AccessNoteControlCharacter,
                .InvalidIdentifier, .InvalidLimit, .Conflict, .NotOwned, .NotFound, .OutboxFull,
                .StorageFailure, .Rejected, .Network:
                key = "charging.report.failed"
            }
            state = .failed(key)
        } catch {
            state = .failed("charging.report.failed")
        }
    }
}

struct ChargingContentReportView: View {
    @State private var model: ChargingContentReportModel
    @Environment(\.dismiss) private var dismiss

    init(remoteID: String) {
        _model = State(initialValue: ChargingContentReportModel(remoteID: remoteID))
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    HorizonScreenHeader(
                        style: .detail(onBack: { dismiss() }),
                        title: localizedAppText("charging.report.title")
                    ) {
                        Button(localizedAppText("ride.readings.done")) { dismiss() }
                            .disabled(model.state == .submitting)
                    }
                    HorizonSectionLabel(localizedAppText("charging.report.title"))
                    HorizonInfoBox(localizedAppText("charging.report.explanation"))
                    if case .sent(let reportID) = model.state {
                        Label(localizedAppText("charging.report.sent"), systemImage: "checkmark.circle.fill")
                            .foregroundStyle(RideHorizonTheme.mint)
                            .accessibilityIdentifier("charging.report.sent")
                        HorizonFlatRow(title: localizedAppText("charging.report.receipt"), subtitle: reportID)
                    } else {
                        TextField(localizedAppText("charging.report.details"), text: $model.details, axis: .vertical)
                            .lineLimit(3...6)
                            .disabled(model.preparedReport != nil)
                            .accessibilityIdentifier("charging.report.details")
                        if case .failed(let key) = model.state {
                            Text(localizedAppText(key)).foregroundStyle(.red)
                                .accessibilityIdentifier("charging.report.error")
                        }
                        HorizonPrimaryButton(
                            localizedAppText(model.preparedReport == nil ? "charging.report.send" : "charging.retry"),
                            isEnabled: model.state != .submitting
                        ) {
                            Task { await model.send() }
                        }
                        .accessibilityIdentifier("charging.report.send")
                        if model.state == .submitting { ProgressView() }
                    }
                }
                .padding(.horizontal, 20)
                .padding(.bottom, 28)
            }
            .horizonScreenCanvas()
            .foregroundStyle(RideHorizonTheme.ink)
            .tint(RideHorizonTheme.peach)
            #if os(iOS)
                .toolbar(.hidden, for: .navigationBar)
            #endif
        }
        .interactiveDismissDisabled(model.state == .submitting)
        .accessibilityIdentifier("charging.report.screen")
    }
}

struct ChargingCommunityStatusView: View {
    @Bindable var model: ChargingMapModel
    let onReview: () -> Void

    private var canRetry: Bool {
        #if DEBUG
            if CutoutUITestChargingFixture.isEnabled && !CutoutUITestChargingFixture.isServiceSyncRequested {
                return false
            }
        #endif
        return model.communitySyncStatus.canRetry
    }

    var body: some View {
        if messageKey != nil || model.communitySyncPendingCount > 0 || needsReview {
            VStack(spacing: 6) {
                if let messageKey {
                    HStack(spacing: 8) {
                        Text(localizedAppText(messageKey))
                        if canRetry {
                            Button(localizedAppText("charging.retry")) { model.retryCommunitySync() }
                                .frame(minHeight: 44)
                                .accessibilityIdentifier("charging.sync.retry")
                        }
                    }
                }
                if model.communitySyncPendingCount > 0 {
                    LabeledContent(
                        localizedAppText("charging.sync.pending_count"),
                        value: model.communitySyncPendingCount.formatted())
                }
                if needsReview {
                    Button(action: onReview) {
                        HStack(spacing: 10) {
                            Image(systemName: "waveform.path.ecg")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                                .accessibilityHidden(true)
                            Text(
                                model.blockedChargingOperations.isEmpty
                                    ? localizedAppText("charging.sync.review")
                                    : ChargingSpotPresentation.editsNeedReviewText(
                                        count: model.blockedChargingOperations.count
                                    )
                            )
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(RideHorizonTheme.ink)
                            Spacer(minLength: 8)
                            Image(systemName: "chevron.right")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                                .accessibilityHidden(true)
                        }
                        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("charging.sync.review")
                }
            }
            .font(.caption)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("charging.sync.status")
        }
    }

    private var messageKey: String? { model.communitySyncStatus.messageKey }

    private var needsReview: Bool {
        !model.blockedChargingOperations.isEmpty || model.blockedOperationsError != nil
            || model.communitySyncStatus.needsReview
    }
}

extension ChargingCommunitySyncStatus {
    var messageKey: String? {
        switch self {
        case .notStarted, .syncing, .synced, .deleted: nil
        case .pending: "charging.sync.pending"
        case .offline: "charging.sync.offline"
        case .authenticationRequired: "charging.sync.unauthorized"
        case .conflict: "charging.sync.conflict"
        case .rejected: "charging.sync.rejected"
        case .throttled: "charging.sync.throttled"
        case .storageUnavailable: "charging.status.storage_failed"
        case .registrationUncertain: "charging.sync.registration_interrupted"
        case .deletionPending: "charging.account.deletion_pending"
        }
    }

    var canRetry: Bool {
        switch self {
        case .syncing, .synced, .conflict, .rejected, .deletionPending, .deleted: false
        case .notStarted, .pending, .offline, .authenticationRequired, .throttled, .storageUnavailable,
            .registrationUncertain:
            true
        }
    }

    var needsReview: Bool { self == .conflict || self == .rejected }
}

struct ChargingSyncIssuesView: View {
    @Bindable var model: ChargingMapModel
    let onEdit: @MainActor (MobileChargingSyncConflictDto) async throws -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var resolvingID: String?
    @State private var pendingDiscard: MobileChargingSyncConflictDto?
    @State private var resolutionError: MobileChargingError?

    var body: some View {
        NavigationStack {
            List {
                if (resolutionError ?? model.blockedOperationsError) != nil || model.blockedChargingOperations.isEmpty {
                    Section {
                        if let error = resolutionError ?? model.blockedOperationsError {
                            Text(localizedAppText(ChargingSpotPresentation.loadErrorKey(error)))
                                .foregroundStyle(RideHorizonTheme.coral)
                        }
                        if model.blockedChargingOperations.isEmpty {
                            Text(localizedAppText("charging.sync.no_issues"))
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                        }
                    }
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                }
                ForEach(model.blockedChargingOperations, id: \.operationId) { issue in
                    Section {
                        VStack(alignment: .leading, spacing: 10) {
                            Text(issue.input?.name ?? ChargingSpotPresentation.unknownName)
                                .font(.headline.weight(.bold))
                                .foregroundStyle(RideMapHorizonColors.warmApricotFill)

                            HorizonInfoBox(
                                localizedAppText(
                                    issue.reason == .invalid
                                        ? "charging.sync.rejected"
                                        : "charging.sync.conflict_explanation"
                                )
                            )

                            Text(localizedAppText(issue.action.messageKey))
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(RideHorizonTheme.mutedInk)

                            if issue.action.editsFields, let input = issue.input {
                                ChargingConflictComparisonView(
                                    yourEdit: input,
                                    communityInput: issue.remoteInput,
                                    communityStatus: issue.remoteStatus
                                )
                            } else if let status = issue.remoteStatus {
                                Text(localizedAppText(ChargingSpotPresentation.statusKey(status)))
                            }
                        }

                        if issue.reason == .invalid, issue.action.editsFields, issue.input != nil {
                            Button(localizedAppText("charging.editor.edit")) { edit(issue) }
                                .accessibilityIdentifier("charging.sync.edit-draft")
                        }
                        if issue.canRebase {
                            HorizonPrimaryButton(localizedAppText("charging.sync.keep_changes")) {
                                resolve(issue, with: .rebaseKeepingLocal)
                            }
                            .accessibilityIdentifier("charging.sync.keep-changes")
                        }
                        Button(
                            localizedAppText(
                                issue.remoteStatus == nil ? "charging.sync.discard" : "charging.sync.use_community"),
                            role: .destructive
                        ) {
                            pendingDiscard = issue
                        }
                        .accessibilityIdentifier("charging.sync.use-community")
                        if resolvingID == issue.operationId { ProgressView() }
                    }
                    .listRowInsets(EdgeInsets(top: 10, leading: 20, bottom: 10, trailing: 20))
                    .listRowSeparator(.hidden)
                    .listRowBackground(RideHorizonTheme.canvas)
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .background(RideHorizonTheme.canvas)
            .foregroundStyle(RideHorizonTheme.ink)
            .tint(RideHorizonTheme.peach)
            .safeAreaInset(edge: .top, spacing: 0) {
                HStack(spacing: 10) {
                    Button {
                        dismiss()
                    } label: {
                        Image(systemName: "chevron.left")
                            .font(.system(size: 17, weight: .semibold))
                            .frame(width: 44, height: 44)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(localizedAppText("ride_map.detail_back"))
                    Text("Sync issues")
                        .font(.headline.weight(.bold))
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button(localizedAppText("ride.readings.done")) { dismiss() }
                        .font(.subheadline.weight(.semibold))
                        .frame(minWidth: 44, minHeight: 44)
                }
                .padding(.horizontal, 12)
                .background(Color(red: 0x12 / 255, green: 0x10 / 255, blue: 0x19 / 255))
                .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
            }
            .textSelection(.enabled)
            .disabled(resolvingID != nil)
            #if os(iOS)
                .toolbar(.hidden, for: .navigationBar)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(localizedAppText("ride.readings.done")) { dismiss() }
                        .disabled(resolvingID != nil)
                }
            }
            .task { await model.loadBlockedOperations() }
        }
        .confirmationDialog(
            localizedAppText("charging.sync.discard_confirm"),
            isPresented: Binding(get: { pendingDiscard != nil }, set: { if !$0 { pendingDiscard = nil } })
        ) {
            if let issue = pendingDiscard {
                Button(localizedAppText("charging.sync.discard"), role: .destructive) {
                    pendingDiscard = nil
                    resolve(issue, with: .acceptServer)
                }
            }
        }
        .interactiveDismissDisabled(resolvingID != nil)
        .horizonScreenCanvas()
    }

    private func edit(_ issue: MobileChargingSyncConflictDto) {
        guard resolvingID == nil else { return }
        resolvingID = issue.operationId
        resolutionError = nil
        Task {
            defer { resolvingID = nil }
            do {
                try await onEdit(issue)
            } catch let error as MobileChargingError {
                resolutionError = error
            } catch {
                resolutionError = .StorageFailure
            }
        }
    }

    private func resolve(_ issue: MobileChargingSyncConflictDto, with resolution: MobileChargingResolutionDto) {
        guard resolvingID == nil else { return }
        resolvingID = issue.operationId
        resolutionError = nil
        Task {
            defer { resolvingID = nil }
            do {
                try await model.resolveChargingOperation(issue, resolution: resolution)
            } catch let error as MobileChargingError {
                resolutionError = error
            } catch {
                resolutionError = .StorageFailure
            }
        }
    }

}

struct ChargingConflictComparisonView: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let yourEdit: MobileChargingInputDto
    let communityInput: MobileChargingInputDto?
    let communityStatus: MobileChargingStatusDto?

    private struct ComparisonField: Identifiable {
        let id: String
        let label: String
        let yourValue: String
        let communityValue: String
    }

    private var fields: [ComparisonField] {
        var result = [ComparisonField]()
        let yourName = ChargingSpotPresentation.conflictName(yourEdit.name)
        let communityName =
            communityInput.map { ChargingSpotPresentation.conflictName($0.name) }
            ?? communityStatus.map { localizedAppText(ChargingSpotPresentation.statusKey($0)) }
            ?? localizedAppText("charging.value.unknown")
        result.append(
            ComparisonField(
                id: "name",
                label: localizedAppText("charging.sync.name"),
                yourValue: yourName,
                communityValue: communityName
            )
        )

        let yourOutlets =
            ChargingSpotPresentation.outletsSummaryText(for: yourEdit.supplies)
            ?? localizedAppText("charging.value.unknown")
        let communityOutlets =
            communityInput.flatMap { ChargingSpotPresentation.outletsSummaryText(for: $0.supplies) }
            ?? localizedAppText("charging.value.unknown")
        result.append(
            ComparisonField(
                id: "outlets",
                label: localizedAppText("charging.details.outlets"),
                yourValue: yourOutlets,
                communityValue: communityOutlets
            )
        )

        let yourAccess = localizedAppText(yourEdit.cost == .free ? "charging.cost.free" : "charging.cost.paid")
        let communityAccess =
            communityInput.map {
                localizedAppText($0.cost == .free ? "charging.cost.free" : "charging.cost.paid")
            } ?? localizedAppText("charging.value.unknown")
        result.append(
            ComparisonField(
                id: "access",
                label: localizedAppText("charging.details.access"),
                yourValue: yourAccess,
                communityValue: communityAccess
            )
        )

        let communityNote = communityInput?.accessNote ?? localizedAppText("charging.value.unknown")
        result.append(
            ComparisonField(
                id: "directions",
                label: localizedAppText("charging.details.directions"),
                yourValue: yourEdit.accessNote,
                communityValue: communityNote
            )
        )
        return result
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if dynamicTypeSize.isAccessibilitySize {
                ForEach(fields) { field in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(field.label)
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                        LabeledContent(localizedAppText("charging.sync.your_edit"), value: field.yourValue)
                            .font(.subheadline.weight(.semibold))
                        LabeledContent(localizedAppText("charging.sync.community"), value: field.communityValue)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                    .padding(.vertical, 4)
                }
            } else {
                HStack(spacing: 12) {
                    Text(localizedAppText("charging.sync.your_edit"))
                        .font(.caption.weight(.bold))
                        .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Text(localizedAppText("charging.sync.community"))
                        .font(.caption.weight(.bold))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.top, 4)

                ForEach(fields) { field in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(field.label)
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.secondary)
                        HStack(alignment: .top, spacing: 12) {
                            Text(field.yourValue)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            Text(field.communityValue)
                                .font(.subheadline)
                                .foregroundStyle(.primary)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    .padding(.vertical, 4)
                    Divider()
                }
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("charging.sync.comparison")
    }
}

struct ChargingInputSummary: View {
    let input: MobileChargingInputDto
    let title: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let title { Text(localizedAppText(title)).font(.headline) }
            LabeledContent(
                localizedAppText("charging.sync.name"),
                value: ChargingSpotPresentation.conflictName(input.name)
            )
            LabeledContent(localizedAppText("charging.editor.access_note"), value: input.accessNote)
            LabeledContent(
                localizedAppText("charging.editor.cost"),
                value: localizedAppText(input.cost == .free ? "charging.cost.free" : "charging.cost.paid")
            )
            LabeledContent(
                localizedAppText("charging.editor.latitude"),
                value: String(input.coordinate.latitudeDegrees)
            )
            LabeledContent(
                localizedAppText("charging.editor.longitude"),
                value: String(input.coordinate.longitudeDegrees)
            )
            LabeledContent(
                localizedAppText("charging.editor.venue"),
                value: input.venue.map(ChargingSpotPresentation.venueName)
                    ?? localizedAppText("charging.venue.unknown")
            )
            LabeledContent(
                localizedAppText("charging.editor.hours"),
                value: input.hours ?? localizedAppText("charging.editor.latest.none")
            )
            LabeledContent(
                localizedAppText("charging.editor.terms"),
                value: input.terms.map(ChargingSpotPresentation.termsName)
                    ?? localizedAppText("charging.editor.latest.none")
            )
            LabeledContent(
                localizedAppText("charging.editor.price.amount"),
                value: input.price.map(ChargingSpotPresentation.priceText)
                    ?? localizedAppText("charging.editor.latest.none")
            )
            LabeledContent(
                localizedAppText("charging.details.supplies"),
                value: input.supplies.isEmpty
                    ? localizedAppText("charging.editor.latest.none")
                    : input.supplies.map(ChargingSpotPresentation.supplyText).joined(separator: "; ")
            )
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}

extension ChargingSpotPresentation {
    enum SavedSelectionVisibility: Equatable {
        case none
        case page
        case separateAnnotation
        case feedback
    }

    static func savedSelectionVisibility(
        selectedID: String?, pageIDs: [String], hasValidInput: Bool,
        hasVisibleStatus: Bool, filtersAreEmpty: Bool
    ) -> SavedSelectionVisibility {
        guard let selectedID, hasValidInput, hasVisibleStatus else { return .none }
        if pageIDs.contains(selectedID) { return .page }
        return filtersAreEmpty ? .separateAnnotation : .feedback
    }

    static func voltageOptions(in supplies: [MobileChargingSupplyDto]) -> Set<UInt16> {
        Set(supplies.compactMap(\.voltageVolts))
    }

    static func conflictName(_ name: String?) -> String {
        guard let name, !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return unknownName
        }
        return name
    }

    static func statusKey(_ status: MobileChargingStatusDto, pendingOperations: UInt32? = nil) -> String {
        if status == .queued && pendingOperations == 0 { return "charging.spot.status.local_only" }
        return switch status {
        case .queued: "charging.spot.status.pending"
        case .published: "charging.status.published"
        case .hidden: "charging.status.hidden"
        case .withdrawn: "charging.status.withdrawn"
        case .removed: "charging.status.removed"
        }
    }

    static func editsNeedReviewText(count: Int) -> String {
        if count == 1 {
            return localizedAppText("charging.sync.edits_need_review_one")
        }
        return localizedAppText("charging.sync.edits_need_review_other", count)
    }

    static func outletsSummaryText(for supplies: [MobileChargingSupplyDto]) -> String? {
        let counts = supplies.compactMap(\.outletCount)
        guard !counts.isEmpty else { return nil }
        let total = counts.reduce(0) { $0 + Int($1) }
        return localizedAppText("charging.spot.outlets", total)
    }

    static func distanceText(
        from origin: MobileMapCoordinateDto?,
        to destination: MobileMapCoordinateDto?
    ) -> String? {
        guard let origin, let destination else { return nil }
        let originLoc = CLLocation(latitude: origin.latitudeDegrees, longitude: origin.longitudeDegrees)
        let destLoc = CLLocation(
            latitude: destination.latitudeDegrees, longitude: destination.longitudeDegrees
        )
        let meters = originLoc.distance(from: destLoc)
        guard meters.isFinite, meters >= 0 else { return nil }
        let millimetres = Int64((meters * 1_000).rounded())
        let unit = RideUnits.distanceUnit(forSpeedUnit: RideUnits.speedUnit)
        let value = RideUnits.distanceText(millimetres: millimetres, unit: unit)
        return "\(value) \(unit)"
    }
}

extension MobileChargingPendingActionDto {
    var editsFields: Bool {
        switch self {
        case .create, .edit: true
        case .withdraw, .verify, .vote: false
        }
    }

    var messageKey: String {
        switch self {
        case .create: "charging.editor.title"
        case .edit: "charging.editor.edit_title"
        case .withdraw: "charging.editor.delete"
        case .verify: "charging.sync.verify"
        case .vote(selection: .up): "charging.vote.up"
        case .vote(selection: .down): "charging.vote.down"
        case .vote(selection: nil): "charging.sync.clear_vote"
        }
    }
}
