import CutoutMobile
import CutoutMobileFFI
import Foundation
import SwiftUI

struct ChargingSpotDetailView: View {
    let spot: MobileChargingSpotDto
    let maximumHeight: CGFloat
    var userLocation: MobileMapCoordinateDto? = nil
    var isDeleting = false
    var errorKey: String? = nil
    let onEdit: (MobileChargingSpotDto) -> Void
    let onDelete: (MobileChargingSpotDto) -> Void
    @State private var confirmsDeletion = false
    @State private var showsContentReport = false
    @State private var headerHeight: CGFloat = 0
    @State private var contentHeight: CGFloat = 0
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.rideCockpitPaletteTokens) private var paletteTokens
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    private var palette: RideCockpitPaletteTokens {
        paletteTokens
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    private var input: MobileChargingInputDto? { spot.input }
    private var canEdit: Bool { spot.owned && (spot.status == .queued || spot.status == .published) }
    private var canReport: Bool { spot.remoteId != nil && spot.status == .published }

    var body: some View {
        VStack(spacing: 0) {
            header
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    metricsSummaryRow

                    directionsSection

                    keyValueRows
                    actionArea
                    if let input { suppliedDetails(input) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 20)
                .padding(.bottom, 16)
                .onGeometryChange(for: CGFloat.self) {
                    $0.size.height
                } action: {
                    contentHeight = $0
                }
            }
        }
        .horizonScreenCanvas()
        #if os(iOS)
            .presentationDetents(
                dynamicTypeSize.isAccessibilitySize
                    ? [.large]
                    : [
                        .height(
                            min(
                                headerHeight > 0 && contentHeight > 0 ? headerHeight + contentHeight : 320,
                                maximumHeight)),
                        .large,
                    ]
            )
            .presentationDragIndicator(.visible)
        #endif
        .confirmationDialog(localizedAppText("charging.editor.delete.confirm"), isPresented: $confirmsDeletion) {
            Button(localizedAppText("charging.editor.delete"), role: .destructive) { onDelete(spot) }
        }
        .interactiveDismissDisabled(isDeleting)
        .sheet(isPresented: $showsContentReport) {
            if let remoteID = spot.remoteId { ChargingContentReportView(remoteID: remoteID) }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("charging.spot.details-screen")
    }

    private var header: some View {
        HStack(spacing: 10) {
            Button {
                dismiss()
            } label: {
                Image(systemName: "chevron.left")
                    .font(.system(size: 17, weight: .semibold))
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(RideHorizonTheme.ink)
            .accessibilityLabel(localizedAppText("ride_map.detail_back"))

            VStack(alignment: .leading, spacing: 2) {
                Text(input?.name ?? ChargingSpotPresentation.unknownName)
                    .font(.headline.weight(.bold))
                    .lineLimit(1)
                Text(subtitleText).font(.caption).foregroundStyle(RideHorizonTheme.mutedInk).lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            Menu {
                if canEdit {
                    Button(localizedAppText("charging.editor.delete"), role: .destructive) {
                        confirmsDeletion = true
                    }
                }
                Button(localizedAppText("ride.readings.done"), action: dismiss.callAsFunction)
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 17, weight: .semibold))
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .accessibilityLabel(localizedAppText("captures.more_actions"))
            .disabled(isDeleting)
        }
        .padding(.horizontal, 12)
        .frame(minHeight: 56)
        .background(Color(red: 0x12 / 255, green: 0x10 / 255, blue: 0x19 / 255))
        .accessibilityIdentifier("charging.spot.details-header")
        .onGeometryChange(for: CGFloat.self) {
            $0.size.height
        } action: {
            headerHeight = $0
        }
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
    }

    private var subtitleText: String {
        let sourceText =
            spot.remoteId != nil
            ? localizedAppText("charging.spot.community_spot")
            : localizedAppText(
                ChargingSpotPresentation.statusKey(spot.status, pendingOperations: spot.pendingOperations)
            )
        if let distance = ChargingSpotPresentation.distanceText(from: userLocation, to: input?.coordinate) {
            return "\(distance) · \(sourceText)"
        }
        return sourceText
    }

    private var totalOutletsText: (text: String, isKnown: Bool) {
        guard let supplies = input?.supplies else {
            return (localizedAppText("charging.value.unknown"), false)
        }
        let counts = supplies.compactMap(\.outletCount)
        guard !counts.isEmpty else {
            return (localizedAppText("charging.value.unknown"), false)
        }
        let total = counts.reduce(0) { $0 + Int($1) }
        return ("\(total)", true)
    }

    private var supplySummaryText: (text: String, isKnown: Bool) {
        guard let supplies = input?.supplies else {
            return (localizedAppText("charging.value.unknown"), false)
        }
        let voltages = Array(Set(supplies.compactMap(\.voltageVolts))).sorted()
        guard !voltages.isEmpty else {
            return (localizedAppText("charging.value.unknown"), false)
        }
        return (voltages.map { "\($0) V" }.joined(separator: ", "), true)
    }

    private var accessSummaryText: (text: String, isKnown: Bool) {
        guard let input else {
            return (localizedAppText("charging.value.unknown"), false)
        }
        return (
            localizedAppText(input.cost == .free ? "charging.cost.free" : "charging.cost.paid"),
            true
        )
    }

    private var connectorSummaryText: (text: String, isKnown: Bool) {
        guard let supplies = input?.supplies else {
            return (localizedAppText("charging.value.unknown"), false)
        }
        var seen = [String]()
        for connector in supplies.flatMap(\.connectors) {
            if case .unknown = connector { continue }
            let name = ChargingSpotPresentation.connectorName(connector)
            if !seen.contains(name) {
                seen.append(name)
            }
        }
        guard !seen.isEmpty else {
            return (localizedAppText("charging.value.unknown"), false)
        }
        return (seen.joined(separator: ", "), true)
    }

    private var lastReportText: (text: String, isKnown: Bool) {
        guard let verifiedAtMs = spot.verifiedAtMs, verifiedAtMs > 0 else {
            return (localizedAppText("charging.details.last_report_unknown"), false)
        }
        let formatted = Date(timeIntervalSince1970: Double(verifiedAtMs) / 1_000)
            .formatted(.dateTime.month(.abbreviated).day())
        return (formatted, true)
    }

    @ViewBuilder
    private var metricsSummaryRow: some View {
        Group {
            if dynamicTypeSize.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 12) { summaryMetrics }
            } else {
                HStack(alignment: .top, spacing: 12) { summaryMetrics }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("charging.details.metrics")
        .padding(.bottom, 12)
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
    }

    @ViewBuilder
    private var summaryMetrics: some View {
        let outlets = totalOutletsText
        let supply = supplySummaryText
        let access = accessSummaryText

        summaryMetric(
            label: localizedAppText("charging.details.outlets"),
            value: outlets.text,
            color: outlets.isKnown ? RideMapHorizonColors.warmApricotFill : palette.mutedInk
        )
        summaryMetric(
            label: localizedAppText("charging.details.supply"),
            value: supply.text,
            color: supply.isKnown ? palette.ink : palette.mutedInk
        )
        summaryMetric(
            label: localizedAppText("charging.details.access"),
            value: access.text,
            color: access.isKnown ? palette.ink : palette.mutedInk
        )
    }

    private func summaryMetric(label: String, value: String, color: Color) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label)
                .font(.caption.weight(.medium))
                .foregroundStyle(palette.ink)
            Text(value)
                .font(.title3.weight(.bold).monospacedDigit())
                .foregroundStyle(color)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(value)
    }

    private var directionsSection: some View {
        let note = input?.accessNote.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let hasDirections = !note.isEmpty
        let cardShape = RoundedRectangle(cornerRadius: 16, style: .continuous)

        return VStack(alignment: .leading, spacing: 8) {
            Text(localizedAppText("charging.details.directions"))
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(RideMapHorizonColors.warmApricotFill)
            Text(hasDirections ? note : localizedAppText("charging.details.directions_unknown"))
                .font(.body)
                .lineSpacing(3)
                .foregroundStyle(hasDirections ? palette.ink : palette.mutedInk)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(14)
                .background(RideHorizonTheme.infoCardFill, in: cardShape)
                .accessibilityLabel(localizedAppText("charging.editor.access_note"))
                .accessibilityValue(hasDirections ? note : localizedAppText("charging.details.directions_unknown"))
                .accessibilityIdentifier("charging.details.access")
        }
    }

    private var keyValueRows: some View {
        let connector = connectorSummaryText
        let lastReport = lastReportText

        return VStack(spacing: 0) {
            keyValueRow(
                label: localizedAppText("charging.details.connector"),
                value: connector.text,
                valueColor: connector.isKnown ? RideMapHorizonColors.warmApricotFill : palette.mutedInk
            )
            keyValueRow(
                label: localizedAppText("charging.details.last_report"),
                value: lastReport.text,
                valueColor: lastReport.isKnown ? RideMapHorizonColors.warmApricotFill : palette.mutedInk
            )
        }
    }

    private func keyValueRow(label: String, value: String, valueColor: Color) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text(label)
                .font(.subheadline)
                .foregroundStyle(palette.ink)
            Spacer(minLength: 8)
            Text(value)
                .font(.subheadline.weight(.semibold).monospacedDigit())
                .foregroundStyle(valueColor)
                .multilineTextAlignment(.trailing)
        }
        .padding(.vertical, 13)
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(value)
    }

    private var spotTitle: some View {
        Text(input?.name ?? ChargingSpotPresentation.unknownName)
            .font(.system(.title, design: .rounded, weight: .bold))
            .foregroundStyle(palette.ink)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityAddTraits(.isHeader)
    }

    private func suppliedDetails(_ input: MobileChargingInputDto) -> some View {
        VStack(alignment: .leading, spacing: 16) {
            ForEach(input.supplies.indices, id: \.self) { index in
                let supply = input.supplies[index]
                HStack(spacing: 14) {
                    if let connector = firstKnownConnector(in: supply) {
                        ChargingConnectorIcon(connector: connector, size: 40)
                            .foregroundStyle(palette.accent)
                            .frame(width: 56, height: 56)
                            .background(palette.card, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                            .overlay {
                                RoundedRectangle(cornerRadius: 14, style: .continuous)
                                    .strokeBorder(palette.border, lineWidth: max(1.5, palette.borderWidth))
                            }
                    }
                    Text(ChargingSpotPresentation.supplyText(supply))
                        .font(.headline)
                        .monospacedDigit()
                        .foregroundStyle(palette.ink)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            if let venue = input.venue, venue != .other {
                Label(ChargingSpotPresentation.venueName(venue), systemImage: "mappin.and.ellipse")
                    .font(.subheadline)
                    .foregroundStyle(palette.mutedInk)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let hours = input.hours, !hours.isEmpty {
                Label(hours, systemImage: "clock")
                    .font(.subheadline)
                    .monospacedDigit()
                    .foregroundStyle(palette.mutedInk)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityLabel(localizedAppText("charging.details.hours"))
                    .accessibilityValue(hours)
            }
            detail("charging.details.terms", input.terms.map(ChargingSpotPresentation.termsName))
            detail("charging.details.price", input.price.map(ChargingSpotPresentation.priceText))
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func firstKnownConnector(in supply: MobileChargingSupplyDto) -> MobileChargingConnectorDto? {
        supply.connectors.first { connector in
            if case .unknown = connector { return false }
            return true
        }
    }

    @ViewBuilder private var actionArea: some View {
        if canEdit || canReport {
            VStack(alignment: .leading, spacing: 12) {
                if canEdit { editButton }
                if canReport {
                    Button {
                        showsContentReport = true
                    } label: {
                        HStack(spacing: 10) {
                            Image(systemName: "bell")
                                .font(.subheadline.weight(.semibold))
                            Text(localizedAppText("charging.details.report_problem"))
                                .font(.subheadline.weight(.medium))
                            Spacer(minLength: 8)
                            Image(systemName: "chevron.right")
                                .font(.caption.weight(.semibold))
                        }
                        .frame(maxWidth: .infinity, minHeight: 48)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(RideHorizonTheme.peach)
                    .accessibilityIdentifier("charging.details.report")
                }
                if let errorKey {
                    Text(localizedAppText(errorKey))
                        .foregroundStyle(palette.alert)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if isDeleting { ProgressView() }
            }
            .disabled(isDeleting)
        }
    }

    private var editButton: some View {
        let shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        return Button {
            onEdit(spot)
        } label: {
            Text(localizedAppText("charging.editor.edit"))
                .font(.headline.weight(.bold))
                .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                .frame(maxWidth: .infinity, minHeight: 56)
                .padding(.horizontal, 14)
                .background(RideMapHorizonColors.warmApricotFill, in: shape)
                .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("charging.details.edit")
    }

    private var deleteButton: some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        return Button(role: .destructive) {
            confirmsDeletion = true
        } label: {
            Image(systemName: "trash.fill")
                .font(.system(size: 18, weight: .bold))
                .foregroundStyle(palette.alert)
                .frame(minWidth: 56, minHeight: 56)
                .background(palette.elevatedCard, in: shape)
                .overlay {
                    shape.strokeBorder(palette.warningBorder, lineWidth: max(1.5, palette.borderWidth))
                }
                .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(localizedAppText("charging.editor.delete"))
        .accessibilityIdentifier("charging.details.delete")
    }

    @ViewBuilder private func detail(_ key: String, _ value: String?) -> some View {
        if let value, !value.isEmpty {
            VStack(alignment: .leading, spacing: 5) {
                Text(localizedAppText(key))
                    .font(.caption)
                    .foregroundStyle(palette.mutedInk)
                Text(value)
                    .font(.subheadline)
                    .foregroundStyle(palette.ink)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

extension ChargingSpotPresentation {
    static let connectorOptions: [(key: String, value: MobileChargingConnectorDto)] = [
        ("charging.connector.nema_5_15", .nema515), ("charging.connector.type_a", .typeA),
        ("charging.connector.type_c", .typeC), ("charging.connector.type_d", .typeD),
        ("charging.connector.type_e", .typeE), ("charging.connector.type_f", .typeF),
        ("charging.connector.type_g", .typeG), ("charging.connector.type_h", .typeH),
        ("charging.connector.type_i", .typeI), ("charging.connector.type_j", .typeJ),
        ("charging.connector.type_k", .typeK), ("charging.connector.type_l", .typeL),
        ("charging.connector.type_m", .typeM), ("charging.connector.type_n", .typeN),
        ("charging.connector.type_o", .typeO),
        ("charging.connector.nema_5_20", .nema520), ("charging.connector.nema_14_50", .nema1450),
        ("charging.connector.j1772", .j1772), ("charging.connector.type2", .type2),
        ("charging.connector.ccs1", .ccs1), ("charging.connector.ccs2", .ccs2),
        ("charging.connector.chademo", .chademo), ("charging.connector.nacs", .nacs),
        ("charging.connector.nema_14_30", .nema1430), ("charging.connector.nema_10_30", .nema1030),
        ("charging.connector.nema_6_50", .nema650), ("charging.connector.nema_10_50", .nema1050),
        ("charging.connector.unknown", .unknown),
    ]

    static func loadErrorKey(_ error: MobileChargingError) -> String {
        switch error {
        case .Unavailable: "charging.status.unavailable"
        case .StorageFailure: "charging.status.storage_failed"
        case .Unauthorized: "charging.sync.unauthorized"
        case .Network: "charging.sync.offline"
        case .Rejected: "charging.sync.rejected"
        case .Throttled: "charging.sync.throttled"
        case .Conflict, .NotOwned, .NotFound: "charging.status.refused"
        case .OutboxFull: "charging.status.outbox_full"
        case .InvalidPin, .AccessNoteBlank, .AccessNoteTooLong, .AccessNoteControlCharacter,
            .InvalidMetadata, .InvalidIdentifier, .InvalidLimit, .Rejected, .Network:
            "charging.status.failed"
        }
    }

    static func voteErrorKey(_ error: MobileChargingError) -> String {
        switch error {
        case .Unavailable: "charging.vote.unavailable"
        case .StorageFailure: "charging.vote.storage_failed"
        case .Conflict, .NotOwned, .NotFound: "charging.vote.refused"
        case .OutboxFull: "charging.vote.outbox_full"
        case .InvalidPin, .AccessNoteBlank, .AccessNoteTooLong, .AccessNoteControlCharacter,
            .InvalidMetadata, .InvalidIdentifier, .InvalidLimit, .Unauthorized, .Rejected, .Throttled, .Network:
            "charging.vote.failed"
        }
    }

    static func connectorName(_ connector: MobileChargingConnectorDto) -> String {
        if case .other(let label) = connector { return label }
        return localizedAppText(
            connectorOptions.first(where: { $0.value == connector })?.key ?? "charging.connector.unknown")
    }

    static func connectorIdentifier(_ connector: MobileChargingConnectorDto) -> String {
        switch connector {
        case .typeA: "type-a"
        case .typeC: "type-c"
        case .typeD: "type-d"
        case .typeE: "type-e"
        case .typeF: "type-f"
        case .typeG: "type-g"
        case .typeH: "type-h"
        case .typeI: "type-i"
        case .typeJ: "type-j"
        case .typeK: "type-k"
        case .typeL: "type-l"
        case .typeM: "type-m"
        case .typeN: "type-n"
        case .typeO: "type-o"
        case .nema515: "nema-5-15"
        case .nema520: "nema-5-20"
        case .nema1430: "nema-14-30"
        case .nema1450: "nema-14-50"
        case .nema1030: "nema-10-30"
        case .nema650: "nema-6-50"
        case .nema1050: "nema-10-50"
        case .j1772: "j1772"
        case .type2: "type-2"
        case .ccs1: "ccs-1"
        case .ccs2: "ccs-2"
        case .chademo: "chademo"
        case .nacs: "nacs"
        case .unknown: "unknown"
        case .other: "other"
        }
    }

    static func connectorAssetIdentifier(_ connector: MobileChargingConnectorDto) -> String {
        if case .other = connector { return "unknown" }
        return connectorIdentifier(connector)
    }

    static func supplyText(_ supply: MobileChargingSupplyDto) -> String {
        let voltage = supply.voltageVolts.map { "\($0) V" } ?? localizedAppText("charging.spot.power.unknown")
        let connectors = supply.connectors.map(connectorName).joined(separator: ", ")
        let power = connectors.isEmpty ? voltage : "\(voltage) · \(connectors)"
        guard let count = supply.outletCount else { return power }
        let countText = localizedAppText("charging.spot.outlets", count)
        return "\(countText) · \(power)"
    }

    static func venueName(_ venue: MobileChargingVenueDto) -> String {
        let key: String
        switch venue {
        case .restaurant: key = "charging.venue.restaurant"
        case .cafe: key = "charging.venue.cafe"
        case .bar: key = "charging.venue.bar"
        case .evChargingStation: key = "charging.venue.ev"
        case .other: key = "charging.venue.other"
        }
        return localizedAppText(key)
    }

    static func termsName(_ terms: MobileChargingTermsDto) -> String {
        switch terms {
        case .directFee: localizedAppText("charging.terms.direct_fee")
        case .purchaseRequired: localizedAppText("charging.terms.purchase")
        case .both: localizedAppText("charging.terms.both")
        }
    }

    static func priceText(_ price: MobileChargingPriceDto) -> String {
        let exponent = Int16(price.minorUnitExponent)
        let amount = NSDecimalNumber(mantissa: price.amountMinor, exponent: -exponent, isNegative: false)
        let formatter = NumberFormatter()
        formatter.numberStyle = .currency
        formatter.currencyCode = price.currency
        formatter.minimumFractionDigits = Int(price.minorUnitExponent)
        formatter.maximumFractionDigits = Int(price.minorUnitExponent)
        let amountText = formatter.string(from: amount) ?? "\(amount) \(price.currency)"
        let basis: String
        switch price.basis {
        case .perCharge: basis = localizedAppText("charging.price.per_charge")
        case .perHour: basis = localizedAppText("charging.price.per_hour")
        case .perKwh: basis = localizedAppText("charging.price.per_kwh")
        case .purchase: basis = localizedAppText("charging.price.purchase")
        }
        return "\(amountText) · \(basis)"
    }
}
