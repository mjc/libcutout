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
}

private final class StubSelectionDatabase: DevicePickerSelectionDatabase {
    enum StubError: Error { case closed }

    var isClosed = false
    private var selected: String?
    private var names: [String: String] = [:]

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

    func selectedDevice() throws -> String? {
        if isClosed { throw StubError.closed }
        return selected
    }

    func deviceName(platformIdentifier: String) throws -> String? {
        if isClosed { throw StubError.closed }
        return names[platformIdentifier]
    }

    func migrateDeviceName(
        platformIdentifier: String, displayName: String, updatedAtMilliseconds _: UInt64
    ) throws -> String? {
        if isClosed { throw StubError.closed }
        if names[platformIdentifier] == nil { names[platformIdentifier] = displayName }
        return names[platformIdentifier]
    }

    func resolveRememberedDevice(
        requestedPlatformIdentifier: String?, legacyPlatformIdentifier: String?,
        legacyDisplayName: String?, updatedAtMilliseconds: UInt64
    ) throws -> MobileRememberedDeviceDto {
        if isClosed { throw StubError.closed }
        let migratedSelection = selected == nil && legacyPlatformIdentifier != nil
        if selected == nil {
            selected =
                legacyPlatformIdentifier?.trimmingCharacters(in: .whitespacesAndNewlines)
                .nilIfEmpty
        }
        let identifier = selected
        let nameIdentifier = requestedPlatformIdentifier ?? identifier
        let matchingLegacyName =
            requestedPlatformIdentifier != nil
            || legacyPlatformIdentifier?.trimmingCharacters(in: .whitespacesAndNewlines) == identifier
        let oldName = matchingLegacyName ? legacyDisplayName : nil
        let existingName = nameIdentifier.flatMap { names[$0] }
        let migratedName = oldName != nil && nameIdentifier != nil
        if existingName == nil, let oldName, let nameIdentifier {
            _ = try migrateDeviceName(
                platformIdentifier: nameIdentifier, displayName: oldName,
                updatedAtMilliseconds: updatedAtMilliseconds)
        }
        return MobileRememberedDeviceDto(
            platformIdentifier: identifier, displayName: nameIdentifier.flatMap { names[$0] },
            migratedSelection: migratedSelection, migratedName: migratedName)
    }
}

extension String {
    fileprivate var nilIfEmpty: String? { isEmpty ? nil : self }
}
