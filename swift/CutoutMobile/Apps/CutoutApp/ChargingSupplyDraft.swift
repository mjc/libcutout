import CutoutMobileFFI
import Foundation
import Observation

@MainActor
@Observable
final class ChargingOtherConnectorDraft: Identifiable {
    let id = UUID()
    var label: String { didSet { changed() } }
    var onChange: (@MainActor () -> Void)?

    init(label: String) { self.label = label }
    private func changed() { onChange?() }
}

@MainActor
@Observable
final class ChargingSupplyDraft: Identifiable {
    let id = UUID()
    var voltageText: String { didSet { syncManualEdit() } }
    private var outletCount: UInt16?
    private(set) var connectors: [MobileChargingConnectorDto]
    private(set) var otherConnectors: [ChargingOtherConnectorDraft]
    private var powerDraft: MobileChargingPowerDraft
    private var isApplyingSnapshot = false
    var onChange: (@MainActor () -> Void)?

    /// Starts an empty manual row. Incomplete text remains local until it forms a valid supply.
    init() {
        self.voltageText = ""
        self.outletCount = nil
        self.connectors = []
        self.otherConnectors = []
        self.powerDraft = mobileChargingPowerDraft(countryCode: nil, evStation: false).edit(supply: nil)
    }

    /// Starts a country or venue suggestion. Rust owns its provenance and confirmation state.
    init(countryCode: String?, evStation: Bool) {
        self.voltageText = ""
        self.outletCount = nil
        self.connectors = []
        self.otherConnectors = []
        self.powerDraft = mobileChargingPowerDraft(countryCode: countryCode, evStation: evStation)
        loadSelection(powerDraft.snapshot().selection)
    }

    /// Restores an observed supply as confirmed manual power, preserving its connector order.
    init(supply: MobileChargingSupplyDto, countryCode: String?, evStation: Bool) {
        self.voltageText = ""
        self.outletCount = supply.outletCount
        self.connectors = []
        self.otherConnectors = []
        self.powerDraft = mobileChargingPowerDraft(countryCode: countryCode, evStation: evStation)
            .edit(supply: supply)
        let snapshot = powerDraft.snapshot()
        loadSelection(snapshot.includedSupply == nil ? supply : snapshot.selection)
    }

    var snapshot: MobileChargingPowerDraftSnapshot { powerDraft.snapshot() }
    var compactOutletCount: Int { Int(outletCount ?? 1) }
    var isConfirmed: Bool { snapshot.includedSupply != nil }
    var hasIncompleteEdit: Bool { !isEmpty && snapshot.origin == .manual && !isConfirmed }
    var requiresConfirmation: Bool {
        snapshot.origin == .suggested && !isConfirmed && !hasIncompleteEdit && !hasInvalidVoltage && !isEmpty
    }

    var isEmpty: Bool {
        voltageText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && outletCount == nil
            && connectors.isEmpty
            && otherConnectors.allSatisfy { $0.label.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    }

    var connectorSummary: [MobileChargingConnectorDto] {
        if isEmpty { return [] }
        if !hasIncompleteEdit { return snapshot.selection.connectors }
        if connectors.contains(.unknown) { return [.unknown] }
        var selected = connectors
        for connector in otherConnectors {
            let label = connector.label.trimmingCharacters(in: .whitespacesAndNewlines)
            if !label.isEmpty, !selected.contains(.other(label: label)) { selected.append(.other(label: label)) }
        }
        return selected
    }

    var hasInvalidVoltage: Bool {
        let value = voltageText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !value.isEmpty else { return false }
        guard let volts = UInt16(value) else { return true }
        return !mobileChargingPowerVoltageIsValid(voltageVolts: volts)
    }

    func setCountryCode(_ countryCode: String?) {
        self.powerDraft = powerDraft.withCountry(countryCode: countryCode)
        if !hasIncompleteEdit && !isEmpty { loadSelection(self.powerDraft.snapshot().selection) }
        onChange?()
    }

    func setVenue(isEV: Bool) {
        self.powerDraft = powerDraft.withKind(evStation: isEV)
        if !hasIncompleteEdit && !isEmpty { loadSelection(self.powerDraft.snapshot().selection) }
        onChange?()
    }

    func confirm() {
        guard !isEmpty, !hasInvalidVoltage, !hasIncompleteEdit else { return }
        self.powerDraft = powerDraft.confirm()
        onChange?()
    }

    func setCompactOutletCount(_ count: UInt16) {
        outletCount = count
        syncManualEdit()
    }

    private func loadSelection(_ supply: MobileChargingSupplyDto) {
        isApplyingSnapshot = true
        defer { isApplyingSnapshot = false }
        voltageText = supply.voltageVolts.map(String.init) ?? ""
        outletCount = supply.outletCount
        connectors = supply.connectors.filter { if case .other = $0 { false } else { true } }
        otherConnectors = supply.connectors.compactMap {
            if case .other(let label) = $0 { ChargingOtherConnectorDraft(label: label) } else { nil }
        }
        for connector in otherConnectors { connector.onChange = { [weak self] in self?.syncManualEdit() } }
    }

    private func currentSupply() -> MobileChargingSupplyDto? {
        let trimmedVoltage = voltageText.trimmingCharacters(in: .whitespacesAndNewlines)
        let voltage = trimmedVoltage.isEmpty ? nil : UInt16(trimmedVoltage)
        guard trimmedVoltage.isEmpty || voltage != nil,
            voltage.map({ mobileChargingPowerVoltageIsValid(voltageVolts: $0) }) ?? true
        else { return nil }
        if connectors.contains(.unknown) {
            return MobileChargingSupplyDto(voltageVolts: voltage, connectors: [.unknown], outletCount: outletCount)
        }
        var selected = connectors
        for connector in otherConnectors {
            let label = connector.label.trimmingCharacters(in: .whitespacesAndNewlines)
            if !label.isEmpty, !selected.contains(.other(label: label)) { selected.append(.other(label: label)) }
        }
        guard voltage != nil || !selected.isEmpty || outletCount != nil else { return nil }
        return MobileChargingSupplyDto(voltageVolts: voltage, connectors: selected, outletCount: outletCount)
    }

    private func syncManualEdit() {
        guard !isApplyingSnapshot else { return }
        defer { onChange?() }
        powerDraft = powerDraft.edit(supply: currentSupply())
    }

    func set(_ connector: MobileChargingConnectorDto, selected: Bool) {
        if connector == .unknown {
            connectors = selected ? [.unknown] : []
            syncManualEdit()
            return
        }
        connectors.removeAll { $0 == .unknown }
        connectors.removeAll { $0 == connector }
        if selected { connectors.append(connector) }
        syncManualEdit()
    }

    func addOtherConnector() {
        connectors.removeAll { $0 == .unknown }
        let draft = ChargingOtherConnectorDraft(label: "")
        draft.onChange = { [weak self] in self?.syncManualEdit() }
        otherConnectors.append(draft)
        syncManualEdit()
    }

    func removeOtherConnector(id: UUID) {
        otherConnectors.removeAll { $0.id == id }
        syncManualEdit()
    }

    func value() -> MobileChargingSupplyDto? {
        guard !isEmpty, !hasInvalidVoltage, !hasIncompleteEdit else { return nil }
        return powerDraft.snapshot().includedSupply
    }

}
