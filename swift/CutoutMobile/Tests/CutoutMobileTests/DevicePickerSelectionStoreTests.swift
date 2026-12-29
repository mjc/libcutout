import CutoutMobileFFI
import Foundation
import XCTest

@testable import CutoutMobile

final class DevicePickerSelectionStoreTests: XCTestCase {
    func testVehicleKindUsesExistingDatabaseAndDoesNotChangeNamesOrSelection() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let suiteName = "DevicePickerSelectionStoreTests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let first = "controller-a-\(UUID().uuidString)"
        let second = "controller-b-\(UUID().uuidString)"
        let selected = try database.selectedDevice()
        let store = DevicePickerSelectionStore(database: database, defaults: defaults)
        XCTAssertNil(try store.userVehicleKind(for: first))

        try database.saveUserVehicleKind(platformIdentifier: first, kind: .eskate, updatedAtMilliseconds: 1)
        try database.saveUserVehicleKind(platformIdentifier: second, kind: .scooter, updatedAtMilliseconds: 2)
        let restored = DevicePickerSelectionStore(database: database, defaults: defaults)
        XCTAssertEqual(try restored.userVehicleKind(for: first), .eskate)
        XCTAssertEqual(try restored.userVehicleKind(for: second), .scooter)
        XCTAssertEqual(try database.selectedDevice(), selected)
        XCTAssertNil(try database.deviceName(platformIdentifier: first))
        XCTAssertThrowsError(
            try database.saveUserVehicleKind(platformIdentifier: first, kind: .unknown, updatedAtMilliseconds: 3))
        XCTAssertEqual(try restored.userVehicleKind(for: first), .eskate)
        XCTAssertTrue((defaults.persistentDomain(forName: suiteName) ?? [:]).isEmpty)
    }

    func testVehicleKindDoesNotInventPreferenceOnlyPersistence() {
        let suiteName = "DevicePickerSelectionStoreTests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = DevicePickerSelectionStore(defaults: defaults)
        XCTAssertThrowsError(try store.userVehicleKind(for: "controller")) {
            XCTAssertEqual($0 as? DeviceVehicleSelectionError, .persistenceUnavailable)
        }
    }

    func testSelectedDeviceStorePersistsAndClearsPlatformIdentifier() {
        let suiteName = "DevicePickerSelectionStoreTests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let store = DevicePickerSelectionStore(defaults: defaults)

        XCTAssertNil(store.platformIdentifier)

        store.save(platformIdentifier: "ios-local-aero", displayName: "NF2557")
        XCTAssertEqual(store.platformIdentifier, "ios-local-aero")
        XCTAssertEqual(store.displayName(for: "ios-local-aero"), "NF2557")

        store.save(platformIdentifier: "ios-local-falcon", displayName: "NF2557")
        XCTAssertEqual(store.platformIdentifier, "ios-local-falcon")
        XCTAssertEqual(store.displayName(for: "ios-local-falcon"), "NF2557")

        store.save(platformIdentifier: "   ")
        XCTAssertEqual(store.platformIdentifier, "ios-local-falcon")

        XCTAssertNoThrow(try store.clear())
        XCTAssertNil(store.platformIdentifier)
        XCTAssertEqual(store.displayName(for: "ios-local-aero"), "NF2557")
    }

    func testPlatformIdentifierIsNotSavedAsDeviceName() {
        let suiteName = "DevicePickerSelectionStoreTests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let store = DevicePickerSelectionStore(defaults: defaults)
        store.save(platformIdentifier: "ios-local-aero", displayName: "ios-local-aero")

        XCTAssertNil(store.displayName(for: "ios-local-aero"))
    }

    func testLegacyDeviceNameIsRemovedAfterDatabaseMigration() throws {
        let suiteName = "DevicePickerSelectionStoreTests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let platformIdentifier = "ios-local-aero-\(UUID().uuidString)"
        let key = "io.cutout.devicePicker.deviceName.\(platformIdentifier)"
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        defaults.set("NF2557", forKey: key)
        let store = DevicePickerSelectionStore(database: database, defaults: defaults)

        XCTAssertEqual(store.displayName(for: platformIdentifier), "NF2557")
        XCTAssertNil(defaults.string(forKey: key))
        XCTAssertEqual(store.displayName(for: platformIdentifier), "NF2557")
    }

    func testInvalidLegacyDeviceNameIsRemovedDuringLookup() {
        let suiteName = "DevicePickerSelectionStoreTests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let platformIdentifier = "ios-local-aero-\(UUID().uuidString)"
        let key = "io.cutout.devicePicker.deviceName.\(platformIdentifier)"
        defaults.set("  \(platformIdentifier)  ", forKey: key)

        let store = DevicePickerSelectionStore(defaults: defaults)

        XCTAssertNil(store.displayName(for: platformIdentifier))
        XCTAssertNil(defaults.string(forKey: key))
    }

    func testLegacySelectedDeviceAndNameMigrateIntoIsolatedDatabase() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let previousSelected = try database.selectedDevice()
        defer {
            if let previousSelected {
                let previousName = try? database.deviceName(platformIdentifier: previousSelected)
                try? database.rememberSelectedDevice(
                    platformIdentifier: previousSelected,
                    displayName: previousName,
                    updatedAtMilliseconds: 1
                )
            } else {
                try? database.clearSelectedDevice()
            }
        }

        let suiteName = "DevicePickerSelectionStoreTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let identifier = "ios-local-aero-\(UUID().uuidString)"
        let selectionKey = "io.cutout.devicePicker.selectedPlatformIdentifier"
        let nameKey = "io.cutout.devicePicker.deviceName.\(identifier)"
        defaults.set("  \(identifier)  ", forKey: selectionKey)
        defaults.set("NF2557", forKey: nameKey)

        // A prior selection takes precedence. Its lookup must leave the other board's name alone.
        let saved = "saved-\(UUID().uuidString)"
        try database.rememberSelectedDevice(platformIdentifier: saved, displayName: nil, updatedAtMilliseconds: 1)
        let existing = DevicePickerSelectionStore(database: database, defaults: defaults)
        XCTAssertEqual(existing.platformIdentifier, saved)
        XCTAssertNil(try database.deviceName(platformIdentifier: saved))
        XCTAssertEqual(defaults.string(forKey: nameKey), "NF2557")
        XCTAssertNil(defaults.string(forKey: selectionKey))

        // Exercise first import against an explicitly empty selection.
        try database.clearSelectedDevice()
        defaults.set("  \(identifier)  ", forKey: selectionKey)
        let store = DevicePickerSelectionStore(database: database, defaults: defaults)
        XCTAssertEqual(store.platformIdentifier, identifier)
        XCTAssertEqual(store.displayName(for: identifier), "NF2557")
        XCTAssertNil(defaults.string(forKey: selectionKey))
        XCTAssertNil(defaults.string(forKey: nameKey))
        XCTAssertEqual(try database.selectedDevice(), identifier)
        XCTAssertEqual(try database.deviceName(platformIdentifier: identifier), "NF2557")
    }

    func testDatabaseFailureDuringClearThrowsAndLoadFailsClosed() throws {
        let database = StubSelectionDatabase()
        let suiteName = "DevicePickerSelectionStoreTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let store = DevicePickerSelectionStore(database: database, defaults: defaults)
        store.save(platformIdentifier: "ios-local-aero", displayName: "NF2557")
        XCTAssertEqual(store.platformIdentifier, "ios-local-aero")
        XCTAssertEqual(store.displayName(for: "ios-local-aero"), "NF2557")

        database.isClosed = true

        XCTAssertThrowsError(try store.clear())
        XCTAssertNil(store.platformIdentifier)
        XCTAssertNil(store.displayName(for: "ios-local-aero"))
    }

    func testAutoConnectEnabledDefaultsTrueAndPersistsChanges() throws {
        let suiteName = "DevicePickerSelectionStoreTests.autoConnect.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let store = DevicePickerSelectionStore(defaults: defaults)
        XCTAssertTrue(store.autoConnectEnabled)

        store.setAutoConnectEnabled(false)
        let reloadedDisabled = DevicePickerSelectionStore(defaults: defaults)
        XCTAssertFalse(reloadedDisabled.autoConnectEnabled)

        reloadedDisabled.setAutoConnectEnabled(true)
        let reloadedEnabled = DevicePickerSelectionStore(defaults: defaults)
        XCTAssertTrue(reloadedEnabled.autoConnectEnabled)
    }

    func testDatabaseAutoConnectDefaultsTruePersistsAcrossReopenAndMigratesLegacyOnce() async throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let databaseStore = DevicePickerSelectionStore(database: database)
        defer { databaseStore.setAutoConnectEnabled(true) }

        let suiteName = "DevicePickerSelectionStoreTests.autoConnectDB.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let legacyKey = "io.cutout.devicePicker.autoConnectEnabled"

        databaseStore.setAutoConnectEnabled(true)
        let initialStore = DevicePickerSelectionStore(database: database, defaults: defaults)
        XCTAssertTrue(mobileDefaultAutoConnectEnabled())
        let loadedDefault = await initialStore.loadAutoConnectEnabled()
        XCTAssertTrue(loadedDefault)

        // Existing Rust data wins over a legacy preference and clears that key.
        databaseStore.setAutoConnectEnabled(false)
        XCTAssertFalse(initialStore.autoConnectEnabled)
        XCTAssertFalse(try database.autoConnectEnabled())
        defaults.set(true, forKey: legacyKey)
        let storeWithLegacyValue = DevicePickerSelectionStore(database: database, defaults: defaults)
        XCTAssertFalse(storeWithLegacyValue.autoConnectEnabled)
        XCTAssertNil(defaults.object(forKey: legacyKey))

        databaseStore.setAutoConnectEnabled(true)
        let freshStore = DevicePickerSelectionStore(database: database, defaults: defaults)
        XCTAssertTrue(freshStore.autoConnectEnabled)
        XCTAssertTrue(try database.autoConnectEnabled())
    }

    func testDatabaseAutoConnectFailureReturnsRustDefaultAndPreservesLegacyKey() throws {
        let database = StubSelectionDatabase()
        database.isClosed = true
        let suiteName = "DevicePickerSelectionStoreTests.autoConnectFail.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let legacyKey = "io.cutout.devicePicker.autoConnectEnabled"
        defaults.set(false, forKey: legacyKey)

        let store = DevicePickerSelectionStore(database: database, defaults: defaults)
        XCTAssertEqual(store.autoConnectEnabled, mobileDefaultAutoConnectEnabled())
        XCTAssertEqual(defaults.object(forKey: legacyKey) as? Bool, false)

        XCTAssertFalse(store.setAutoConnectEnabled(true))
        XCTAssertEqual(defaults.object(forKey: legacyKey) as? Bool, false)
    }

    func testDatabaseAutoConnectWriteReportsSuccessAndFailure() throws {
        let database = StubSelectionDatabase()
        let suiteName = "DevicePickerSelectionStoreTests.autoConnectWriteResult.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = DevicePickerSelectionStore(database: database, defaults: defaults)

        XCTAssertTrue(store.setAutoConnectEnabled(false))
        XCTAssertFalse(store.autoConnectEnabled)

        database.isClosed = true
        XCTAssertFalse(store.setAutoConnectEnabled(true))
        XCTAssertFalse(defaults.bool(forKey: "io.cutout.devicePicker.autoConnectEnabled"))
        database.isClosed = false
        XCTAssertFalse(store.autoConnectEnabled)
    }
}

private final class StubSelectionDatabase: DevicePickerSelectionDatabase {
    enum StubError: Error { case closed }

    var isClosed = false
    private var selected: String?
    private var names: [String: String] = [:]
    private var autoConnect: Bool?

    func userVehicleKind(platformIdentifier _: String) throws -> MobileVehicleKindDto? {
        if isClosed { throw StubError.closed }
        return nil
    }

    func saveDeviceName(
        platformIdentifier: String, displayName: String, updatedAtMilliseconds _: UInt64
    ) throws {
        if isClosed { throw StubError.closed }
        names[platformIdentifier] = displayName
    }

    func clearSelectedDevice() throws {
        if isClosed { throw StubError.closed }
        selected = nil
    }

    func rememberSelectedDevice(
        platformIdentifier: String, displayName: String?, updatedAtMilliseconds _: UInt64
    ) throws {
        if isClosed { throw StubError.closed }
        selected = platformIdentifier
        if let displayName { names[platformIdentifier] = displayName }
    }

    func resolveRememberedDevice(
        requestedPlatformIdentifier: String?, legacyPlatformIdentifier _: String?,
        legacyDisplayName _: String?, updatedAtMilliseconds _: UInt64
    ) throws -> MobileRememberedDeviceDto {
        if isClosed { throw StubError.closed }
        return MobileRememberedDeviceDto(
            platformIdentifier: selected,
            displayName: (requestedPlatformIdentifier ?? selected).flatMap { names[$0] },
            migratedSelection: false, migratedName: false)
    }

    func resolveAutoConnectEnabled(legacyEnabled: Bool?) throws -> MobileAutoConnectPreferenceDto {
        if isClosed { throw StubError.closed }
        if let legacyEnabled {
            if autoConnect == nil {
                autoConnect = legacyEnabled
            }
            return MobileAutoConnectPreferenceDto(
                enabled: autoConnect ?? mobileDefaultAutoConnectEnabled(),
                migratedLegacy: true
            )
        }
        return MobileAutoConnectPreferenceDto(
            enabled: autoConnect ?? mobileDefaultAutoConnectEnabled(),
            migratedLegacy: false
        )
    }

    func saveAutoConnectEnabled(enabled: Bool) throws -> Bool {
        if isClosed { throw StubError.closed }
        autoConnect = enabled
        return enabled
    }
}
