import CutoutMobileFFI
import Foundation
import OSLog

public typealias LightingAccessoryRestoreCandidate = MobileRgbLightingRestoreCandidate

/// Platform storage adapter for the Rust-owned RGB lighting accessory store.
///
/// Rust owns record decoding, legacy envelope and restore-key migration, vehicle selection,
/// fingerprint compatibility, and corrupt-store recovery. This class only reads `UserDefaults`
/// and executes Rust storage receipts.
public final class LightingAccessoryPersistence {
    private enum Key {
        static let store = "lighting.accessories.store"
        static let record = "lighting.accessory.record"
        static let capabilitiesFingerprint = "lighting.accessory.capabilitiesFingerprint"
        static let legacyEnabled = "lighting.restore.enabled"
        static let legacyPlatformIdentifier = "lighting.restore.platformIdentifier"
        static let legacyPowerOn = "lighting.restore.powerOn"
        static let legacyRed = "lighting.restore.red"
        static let legacyGreen = "lighting.restore.green"
        static let legacyBlue = "lighting.restore.blue"
        static let legacyBrightness = "lighting.restore.brightness"

        static let legacy: [String] = [
            legacyEnabled,
            legacyPlatformIdentifier,
            legacyPowerOn,
            legacyRed,
            legacyGreen,
            legacyBlue,
            legacyBrightness,
        ]
    }

    private static let logger = Logger(subsystem: "io.cutout.mobile", category: "lighting-persistence")

    private let defaults: UserDefaults
    private let store: MobileRgbLightingAccessoryStore
    private var lastWriteError: String?

    public var lastPersistenceError: String? {
        lastWriteError ?? store.loadErrorMessage()
    }

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        let opened = openRgbLightingAccessoryStore(
            snapshot: MobileRgbLightingStorageSnapshot(
                storeBytes: defaults.data(forKey: Key.store),
                legacyRecordBytes: defaults.data(forKey: Key.record),
                legacyRestore: Self.readLegacyRestore(from: defaults),
                identifierPolicy: .uuidOnly
            )
        )
        store = opened.store
        execute(opened.receipt)
    }

    /// The Rust collection chooses the accessory installed on the selected vehicle.
    public func selectVehicle(_ identifier: String?) {
        let receipt = store.switchVehicle(vehicleIdentifier: identifier)
        lastWriteError = nil
        execute(receipt)
    }

    public var platformIdentifier: String? {
        store.activeRecord()?.platformIdentifier()
    }

    public var alias: String? {
        store.activeRecord()?.alias()
    }

    public var vehicleIdentifier: String? {
        store.activeRecord()?.vehicleIdentifier()
    }

    /// Rust checks opt-in, saved intent, accessory identity, and profile compatibility.
    public func restoreCandidate() -> LightingAccessoryRestoreCandidate? {
        store.selectedRestoreCandidate()
    }

    public var requestedState: MobileMelkLightingRestoreStateDto? {
        store.activeRecord()?.requestedState()
    }

    public var confirmedState: MobileMelkLightingRestoreStateDto? {
        store.activeRecord()?.confirmedState()
    }

    public var confirmation: MobileRgbLightingConfirmationStateDto {
        store.activeRecord()?.confirmation() ?? .unknown
    }

    public var lastScheduleConfirmation: MobileRgbLightingConfirmationStateDto? {
        store.activeRecord()?.lastScheduleConfirmation()
    }

    public var restoreEnabled: Bool {
        store.activeRecord()?.restoreEnabled() ?? false
    }

    /// The profile identity and capability set that were present when this accessory was paired.
    /// A missing fingerprint intentionally makes restore ineligible rather than guessing that an
    /// old record is still safe after a profile change.
    public var isCompatibleWithCurrentProfile: Bool {
        store.isSelectedCompatibleWithCurrentProfile()
    }

    public static var currentProfileVersion: UInt16 {
        mobileMelkLightingProfileVersion()
    }

    public var presets: [MobileRgbLightingPresetDto] {
        store.activeRecord()?.presets() ?? []
    }

    /// Creates a fresh record for a different connected identity or backfills missing evidence.
    /// - Returns: `true` only when a new record was created.
    @discardableResult
    public func ensureRecord(platformIdentifier: String) -> Bool {
        let receipt = store.ensureRecord(
            platformIdentifier: platformIdentifier,
            identifierPolicy: .uuidOnly
        )
        if let errorMessage = receipt.errorMessage {
            Self.logger.error(
                "Failed to pair lighting accessory \(platformIdentifier, privacy: .private): \(errorMessage, privacy: .public)"
            )
            lastWriteError = errorMessage
        } else if receipt.storage.storeBytesToWrite != nil {
            lastWriteError = nil
        }
        execute(receipt.storage)
        return receipt.created
    }

    public func setConnection(_ state: MobileRgbLightingConnectionStateDto) {
        guard let record = store.activeRecord() else { return }
        record.setConnection(state: state)
        persist()
    }

    public func setRestoreEnabled(_ enabled: Bool) {
        guard let record = store.activeRecord() else { return }
        record.setRestoreEnabled(enabled: enabled)
        persist()
    }

    public func setAlias(_ alias: String?) throws {
        guard let record = store.activeRecord() else { return }
        try record.setAlias(alias: alias)
        persist()
    }

    public func setVehicleIdentifier(_ identifier: String?) throws {
        guard let record = store.activeRecord() else { return }
        try record.setVehicleIdentifier(identifier: identifier)
        persist()
    }

    /// Forgets the selected accessory and removes all restore-capable state.
    public func forget() {
        let receipt = store.forgetSelected()
        if receipt.storeBytesToWrite != nil {
            lastWriteError = nil
        }
        execute(receipt)
    }

    public func updateRequestedState(_ state: MobileMelkLightingRestoreStateDto) throws {
        guard let record = store.activeRecord() else { return }
        try record.setRequestedState(state: state)
        record.setConfirmation(state: .unknown)
        persist()
    }

    public func confirm(_ state: MobileMelkLightingRestoreStateDto) throws {
        guard let record = store.activeRecord() else { return }
        try record.setRequestedState(state: state)
        try record.setConfirmedState(state: state)
        record.setConfirmation(state: .confirmed)
        persist()
    }

    /// Merges one confirmed partial command into the complete restore baseline.
    ///
    /// Returns `false` when this accessory has no complete baseline or the field does not match
    /// its stored playback mode. The requested state remains untouched until every changed field
    /// has been independently confirmed.
    @discardableResult
    public func confirmPartialState(
        _ state: MobileMelkLightingRestoreStateDto,
        field: MobileRgbLightingPartialStateDto
    ) throws -> Bool {
        guard let record = store.activeRecord() else { return false }
        let merged = try record.confirmPartialState(state: state, field: field)
        if merged { persist() }
        return merged
    }

    public func markUnconfirmed() {
        guard let record = store.activeRecord() else { return }
        record.setConfirmation(state: .unconfirmed)
        persist()
    }

    public func markScheduleConfirmed() {
        guard let record = store.activeRecord() else { return }
        record.setLastScheduleConfirmation(state: .confirmed)
        persist()
    }

    public func markScheduleUnconfirmed() {
        guard let record = store.activeRecord() else { return }
        record.setLastScheduleConfirmation(state: .unconfirmed)
        persist()
    }

    public func addPreset(
        name: String,
        requested: MobileMelkLightingRestoreStateDto
    ) throws {
        guard let record = store.activeRecord() else { return }
        try record.addPreset(name: name, requested: requested)
        persist()
    }

    /// Removes a named app scene and persists the updated record.
    @discardableResult
    public func removePreset(named name: String) -> Bool {
        guard let record = store.activeRecord(), record.removePreset(name: name) else {
            return false
        }
        persist()
        return true
    }

    /// Replaces a named app scene and persists the updated record.
    @discardableResult
    public func replacePreset(
        named name: String,
        requested: MobileMelkLightingRestoreStateDto
    ) throws -> Bool {
        guard let record = store.activeRecord() else { return false }
        let replaced = try record.replacePreset(name: name, requested: requested)
        if replaced { persist() }
        return replaced
    }

    private static func readLegacyRestore(
        from defaults: UserDefaults
    ) -> MobileRgbLightingLegacyRestoreKeys {
        func boolValue(_ key: String) -> Bool? {
            defaults.object(forKey: key) == nil ? nil : defaults.bool(forKey: key)
        }
        func intValue(_ key: String) -> Int64? {
            defaults.object(forKey: key) == nil ? nil : Int64(defaults.integer(forKey: key))
        }
        return MobileRgbLightingLegacyRestoreKeys(
            enabled: boolValue(Key.legacyEnabled),
            platformIdentifier: defaults.string(forKey: Key.legacyPlatformIdentifier),
            powerOn: boolValue(Key.legacyPowerOn),
            red: intValue(Key.legacyRed),
            green: intValue(Key.legacyGreen),
            blue: intValue(Key.legacyBlue),
            brightness: intValue(Key.legacyBrightness)
        )
    }

    private func execute(_ receipt: MobileRgbLightingStorageReceipt) {
        if let bytes = receipt.storeBytesToWrite {
            defaults.set(bytes, forKey: Key.store)
        }
        if receipt.removeLegacyRecordKeys {
            defaults.removeObject(forKey: Key.record)
            defaults.removeObject(forKey: Key.capabilitiesFingerprint)
        }
        if receipt.removeLegacyRestoreKeys {
            Key.legacy.forEach(defaults.removeObject(forKey:))
        }
    }

    @discardableResult
    private func persist() -> Bool {
        do {
            execute(
                MobileRgbLightingStorageReceipt(
                    storeBytesToWrite: try store.encode(),
                    removeLegacyRecordKeys: true,
                    removeLegacyRestoreKeys: false
                )
            )
            lastWriteError = nil
            return true
        } catch {
            Self.logger.error(
                "Failed to persist lighting accessory store: \(String(describing: error), privacy: .public)"
            )
            lastWriteError = String(describing: error)
            return false
        }
    }
}
