import CutoutMobileFFI
import Foundation
import OSLog

/// Failure to attach a durable physical-type choice to the intended device.
public enum DeviceVehicleSelectionError: Error, Equatable {
    /// The connection attempt or requested type was not admitted by Rust.
    case connectionUnavailable
    /// The existing Rust device database is unavailable.
    case persistenceUnavailable
    /// The wall clock cannot supply a valid persistence timestamp.
    case invalidTimestamp
}

/// Snapshot of the persisted device picker selection and its normalized display name.
public struct DevicePickerSelectionSnapshot: Equatable, Sendable {
    public let platformIdentifier: String?
    public let displayName: String?

    public init(platformIdentifier: String?, displayName: String?) {
        self.platformIdentifier = platformIdentifier
        self.displayName = displayName
    }
}

protocol DevicePickerSelectionDatabase {
    func userVehicleKind(platformIdentifier: String) throws -> MobileVehicleKindDto?
    func saveDeviceName(platformIdentifier: String, displayName: String, updatedAtMilliseconds: UInt64) throws
    func clearSelectedDevice() throws
    func rememberSelectedDevice(platformIdentifier: String, displayName: String?, updatedAtMilliseconds: UInt64) throws
    func selectedDevice() throws -> String?
    func deviceName(platformIdentifier: String) throws -> String?
    func migrateDeviceName(
        platformIdentifier: String, displayName: String, updatedAtMilliseconds: UInt64
    ) throws -> String?
}

extension RideDatabaseHandle: DevicePickerSelectionDatabase {}

/// Persists the selected device identifier and per-device display names.
///
/// Uses the Rust database when available and falls back to `UserDefaults` for injected
/// preference-only stores. Immutable handles; `UserDefaults` supports concurrent access and Rust
/// owns database serialization.
public struct DevicePickerSelectionStore: @unchecked Sendable {
    private static let logger = Logger(subsystem: "io.cutout.mobile", category: "device-selection")
    private static let key = "io.cutout.devicePicker.selectedPlatformIdentifier"
    private static let deviceNameKeyPrefix = "io.cutout.devicePicker.deviceName."
    private static let autoConnectEnabledKey = "io.cutout.devicePicker.autoConnectEnabled"
    private let defaults: UserDefaults
    private let database: (any DevicePickerSelectionDatabase)?
    private let injectedUserVehicleKindLoader: (@Sendable (String) throws -> MobileVehicleKindDto?)?

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.database = defaults === UserDefaults.standard ? RustPersistenceStore.shared : nil
        self.injectedUserVehicleKindLoader = nil
    }

    init(database: any DevicePickerSelectionDatabase, defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.database = database
        self.injectedUserVehicleKindLoader = nil
    }

    init(defaults: UserDefaults, userVehicleKindLoader: @escaping @Sendable (String) throws -> MobileVehicleKindDto?) {
        self.defaults = defaults
        self.database = nil
        self.injectedUserVehicleKindLoader = userVehicleKindLoader
    }

    public var requiresDatabaseLoad: Bool { database != nil }

    /// Whether the app should automatically connect to the saved vehicle when discovered.
    /// Defaults to `true` until explicitly disabled.
    public var autoConnectEnabled: Bool {
        guard defaults.object(forKey: Self.autoConnectEnabledKey) != nil else {
            return true
        }
        return defaults.bool(forKey: Self.autoConnectEnabledKey)
    }

    /// Persists whether the app should automatically connect to the saved vehicle when discovered.
    public func setAutoConnectEnabled(_ enabled: Bool) {
        defaults.set(enabled, forKey: Self.autoConnectEnabledKey)
    }

    /// Injected preference-only stores can seed presentation without a database round trip.
    public var immediateSelection: DevicePickerSelectionSnapshot {
        guard database == nil else {
            return DevicePickerSelectionSnapshot(platformIdentifier: nil, displayName: nil)
        }
        let identifier = platformIdentifier
        return DevicePickerSelectionSnapshot(
            platformIdentifier: identifier, displayName: identifier.flatMap { displayName(for: $0) })
    }

    public func load() async -> DevicePickerSelectionSnapshot {
        await Task.detached(priority: .utility) { [self] in
            let identifier = platformIdentifier
            return DevicePickerSelectionSnapshot(
                platformIdentifier: identifier, displayName: identifier.flatMap { displayName(for: $0) })
        }.value
    }

    public func loadDisplayName(for identifier: String) async -> String? {
        await Task.detached(priority: .utility) { [self] in displayName(for: identifier) }.value
    }

    public func immediateDisplayName(for identifier: String) -> String? {
        guard database == nil else { return nil }
        return displayName(for: identifier)
    }

    /// Loads the user's type for one device through the existing Rust database owner.
    func userVehicleKind(for identifier: String) throws -> MobileVehicleKindDto? {
        if let injectedUserVehicleKindLoader { return try injectedUserVehicleKindLoader(identifier) }
        guard let database else { throw DeviceVehicleSelectionError.persistenceUnavailable }
        return try database.userVehicleKind(platformIdentifier: identifier)
    }

    /// Performs the existing Rust database read away from Main and the BLE effect owner.
    public func loadUserVehicleKind(for identifier: String) async throws -> MobileVehicleKindDto? {
        try await Task.detached(priority: .utility) { [self] in
            try userVehicleKind(for: identifier)
        }.value
    }

    /// Protocol naming must not change the user's saved device selection.
    public func saveDisplayName(_ name: String, for identifier: String) {
        let key = Self.deviceNameKeyPrefix + identifier
        if let database {
            guard let updatedAtMilliseconds = currentTimestampMilliseconds(context: "save device display name") else {
                return
            }
            do {
                try database.saveDeviceName(
                    platformIdentifier: identifier, displayName: name,
                    updatedAtMilliseconds: updatedAtMilliseconds)
                defaults.removeObject(forKey: key)
            } catch {
                Self.logger.error(
                    "Failed to save device display name for \(identifier, privacy: .private): \(String(describing: error), privacy: .public)"
                )
            }
            return
        }
        saveLegacyDisplayName(name, for: identifier, context: "normalize device display name")
    }

    public func saveDisplayNameAsync(
        _ name: String, for identifier: String, didFinish: @escaping @Sendable () -> Void = {}
    ) async {
        await Task.detached(priority: .utility) { [self] in
            defer { didFinish() }
            guard !Task.isCancelled else { return }
            saveDisplayName(name, for: identifier)
        }.value
    }

    public var platformIdentifier: String? {
        if let database {
            if let legacy = defaults.string(forKey: Self.key) {
                if legacy.isEmpty {
                    do {
                        try database.clearSelectedDevice()
                        defaults.removeObject(forKey: Self.key)
                    } catch {
                        Self.logger.error(
                            "Failed to clear legacy selected device: \(String(describing: error), privacy: .public)"
                        )
                    }
                    return nil
                }
                let normalizedIdentifier = legacy.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !normalizedIdentifier.isEmpty else {
                    defaults.removeObject(forKey: Self.key)
                    return nil
                }
                guard let updatedAtMilliseconds = currentTimestampMilliseconds(context: "migrate selected device")
                else {
                    return nil
                }
                let legacyName = defaults.string(
                    forKey: Self.deviceNameKeyPrefix + normalizedIdentifier
                )
                do {
                    try database.rememberSelectedDevice(
                        platformIdentifier: normalizedIdentifier,
                        displayName: legacyName,
                        updatedAtMilliseconds: updatedAtMilliseconds
                    )
                    defaults.removeObject(forKey: Self.key)
                    defaults.removeObject(
                        forKey: Self.deviceNameKeyPrefix + normalizedIdentifier
                    )
                    return normalizedIdentifier
                } catch {
                    Self.logger.error(
                        "Failed to migrate selected device \(normalizedIdentifier, privacy: .private): \(String(describing: error), privacy: .public)"
                    )
                    return nil
                }
            }
            do {
                return try database.selectedDevice()
            } catch {
                Self.logger.error(
                    "Failed to load selected device from database: \(String(describing: error), privacy: .public)"
                )
                return nil
            }
        }
        return defaults.string(forKey: Self.key)
    }

    public func displayName(for platformIdentifier: String) -> String? {
        let trimmed = platformIdentifier.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let legacyKey = Self.deviceNameKeyPrefix + trimmed
        if let database {
            do {
                if let persisted = try database.deviceName(platformIdentifier: trimmed) {
                    defaults.removeObject(forKey: legacyKey)
                    return persisted
                }
            } catch {
                Self.logger.error(
                    "Failed to load device display name for \(trimmed, privacy: .private): \(String(describing: error), privacy: .public)"
                )
                return nil
            }
            if let legacy = defaults.string(forKey: legacyKey) {
                guard let updatedAtMilliseconds = currentTimestampMilliseconds(context: "migrate device display name")
                else {
                    return nil
                }
                do {
                    let migrated = try database.migrateDeviceName(
                        platformIdentifier: trimmed,
                        displayName: legacy,
                        updatedAtMilliseconds: updatedAtMilliseconds
                    )
                    defaults.removeObject(forKey: legacyKey)
                    return migrated
                } catch {
                    Self.logger.error(
                        "Failed to migrate device display name for \(trimmed, privacy: .private): \(String(describing: error), privacy: .public)"
                    )
                    return nil
                }
            }
            return nil
        }
        if let legacy = defaults.string(forKey: legacyKey) {
            do {
                let normalized = try normalizeDeviceDisplayName(
                    platformIdentifier: trimmed,
                    displayName: legacy
                )
                if let normalized {
                    return normalized
                }
                defaults.removeObject(forKey: legacyKey)
            } catch {
                Self.logger.error(
                    "Failed to normalize legacy display name for \(trimmed, privacy: .private): \(String(describing: error), privacy: .public)"
                )
                return nil
            }
        }
        return nil
    }

    /// Saves the selected device identifier and optional display name.
    public func save(platformIdentifier: String, displayName: String? = nil) {
        let trimmed = platformIdentifier.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }

        if let database {
            guard let updatedAtMilliseconds = currentTimestampMilliseconds(context: "remember selected device") else {
                return
            }
            do {
                try database.rememberSelectedDevice(
                    platformIdentifier: trimmed,
                    displayName: displayName,
                    updatedAtMilliseconds: updatedAtMilliseconds
                )
                defaults.removeObject(forKey: Self.key)
                defaults.removeObject(forKey: Self.deviceNameKeyPrefix + trimmed)
            } catch {
                Self.logger.error(
                    "Failed to remember selected device \(trimmed, privacy: .private): \(String(describing: error), privacy: .public)"
                )
            }
            return
        }
        defaults.set(trimmed, forKey: Self.key)
        if let displayName {
            saveLegacyDisplayName(displayName, for: trimmed, context: "normalize display name when saving")
        }
    }

    /// Clears the persisted selected device identifier.
    public func clear() throws {
        if let database {
            do {
                try database.clearSelectedDevice()
                defaults.removeObject(forKey: Self.key)
            } catch {
                Self.logger.error(
                    "Failed to clear selected device from database: \(String(describing: error), privacy: .public)"
                )
                throw error
            }
            return
        }
        defaults.removeObject(forKey: Self.key)
    }

    private func saveLegacyDisplayName(_ name: String, for identifier: String, context: String) {
        let key = Self.deviceNameKeyPrefix + identifier
        do {
            if let normalized = try normalizeDeviceDisplayName(platformIdentifier: identifier, displayName: name) {
                defaults.set(normalized, forKey: key)
            } else {
                defaults.removeObject(forKey: key)
            }
        } catch {
            Self.logger.error(
                "Failed to \(context, privacy: .public) for \(identifier, privacy: .private): \(String(describing: error), privacy: .public)"
            )
            defaults.removeObject(forKey: key)
        }
    }

    private func currentTimestampMilliseconds(context: String) -> UInt64? {
        guard let timestamp = unixMilliseconds(for: Date()) else {
            Self.logger.error(
                "Wall clock cannot supply a valid persistence timestamp to \(context, privacy: .public)"
            )
            return nil
        }
        return timestamp
    }

}
