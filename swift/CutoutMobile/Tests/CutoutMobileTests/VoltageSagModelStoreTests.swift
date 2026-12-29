import CutoutMobileFFI
import Foundation
import XCTest

@testable import CutoutMobile

final class VoltageSagModelStoreTests: XCTestCase {
    private static let keyPrefix = "io.cutout.voltage-sag.v1."

    func testModelIsScopedToOneStableDeviceIdentity() throws {
        let database = StubVoltageSagDatabase()
        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = VoltageSagModelStore(database: database, defaults: defaults)
        let model = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 125,
            observations: 7,
            hardwareVerified: true
        )

        XCTAssertTrue(store.save(model, for: "wheel-a"))

        let restored = try XCTUnwrap(store.load(for: "wheel-a"))
        XCTAssertEqual(restored.schemaVersion, 1)
        XCTAssertEqual(restored.effectiveResistanceMilliohms, 125)
        XCTAssertEqual(restored.observations, 7)
        XCTAssertTrue(restored.hardwareVerified)
        XCTAssertNil(store.load(for: "wheel-b"))
        XCTAssertNil(defaults.data(forKey: Self.keyPrefix + "wheel-a"))
    }

    func testEmptyIdentityCannotRemovePrefixKey() throws {
        let database = StubVoltageSagDatabase()
        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = VoltageSagModelStore(database: database, defaults: defaults)
        defaults.set("sentinel", forKey: Self.keyPrefix)

        XCTAssertNoThrow(try store.remove(for: ""))

        XCTAssertEqual(defaults.string(forKey: Self.keyPrefix), "sentinel")
    }

    func testSagVerificationUsesPublicVerificationState() throws {
        let state = ChargeEstimateState(
            MobileChargeEstimateStateDto(
                phase: .collectingSamples(
                    samples: 0,
                    observedFor: MobileDurationDto(milliseconds: 0)
                ),
                voltageSag: MobileVoltageSagEstimateDto(
                    deltaMillivolts: -1_250,
                    loadCurrent: BatteryCurrentReading(
                        value: BatteryCurrent.currentOut(milliamps: 10_000),
                        source: .reported,
                        quality: .known,
                        verification: .hardwareVerified
                    ),
                    effectiveResistanceMilliohms: 125,
                    observations: 7,
                    confidence: .medium,
                    calculatedAt: MobileMonotonicMillisDto(milliseconds: 1_000),
                    validUntil: MobileMonotonicMillisDto(milliseconds: 3_000)
                ),
                resetReason: nil
            ))

        XCTAssertEqual(
            try XCTUnwrap(state.voltageSag).loadCurrentVerification,
            VerificationState.hardwareVerified
        )

        let presentation = state.dashboardPresentation
        XCTAssertEqual(
            presentation.metricValue,
            .status(display: "estimating", accessibility: "estimating")
        )
        guard case .voltageSag(let sag, let estimateDetail) = presentation.detail else {
            return XCTFail("expected the source-owned voltage-sag detail")
        }
        XCTAssertEqual(sag.deltaMillivolts, -1_250)
        XCTAssertEqual(estimateDetail, "estimating charge time · 0 samples")
        XCTAssertEqual(sag.detailReadback.voltage, "1.3")
        XCTAssertEqual(sag.detailReadback.current, "10.0 A out")
        XCTAssertEqual(sag.detailReadback.effectiveResistanceMilliohms, 125)

        XCTAssertEqual(TelemetrySnapshot().packVoltageDetail, .unavailable)
        XCTAssertEqual(
            TelemetrySnapshot(voltage: Voltage(value: 84_000)).packVoltageDetail,
            .sagUnavailable
        )
        guard
            case .voltageSag(let packSag) = TelemetrySnapshot(
                voltage: Voltage(value: 84_000),
                chargeEstimate: state
            ).packVoltageDetail
        else {
            return XCTFail("expected the source-owned pack voltage sag detail")
        }
        XCTAssertEqual(packSag, sag)
    }

    func testLegacyUserDefaultsModelMigratesIntoDatabaseAndClearsLegacyKey() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let identity = "wheel-a-\(UUID().uuidString)"
        defer { try? database.removeVoltageSagModel(deviceIdentity: identity) }

        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let model = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 140,
            observations: 9,
            hardwareVerified: true
        )
        let legacyBytes = try XCTUnwrap(
            encodeVoltageSagLegacyRecord(
                deviceIdentity: identity,
                model: model,
                learnedAtMilliseconds: 10_000
            )
        )
        let legacyKey = Self.keyPrefix + identity
        defaults.set(legacyBytes, forKey: legacyKey)

        let dbStore = VoltageSagModelStore(database: database, defaults: defaults)
        let migrated = try XCTUnwrap(dbStore.load(for: identity))
        XCTAssertEqual(migrated, model)
        XCTAssertNil(defaults.data(forKey: legacyKey))
        XCTAssertEqual(try database.voltageSagModel(deviceIdentity: identity), model)
    }

    func testOlderLegacyRecordNeverOverwritesNewerDatabaseRowAndNewerLegacyMigrates() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let identity = "wheel-precedence-\(UUID().uuidString)"
        defer { try? database.removeVoltageSagModel(deviceIdentity: identity) }

        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let older = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 110,
            observations: 4,
            hardwareVerified: false
        )
        let newer = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 150,
            observations: 10,
            hardwareVerified: true
        )
        let newest = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 175,
            observations: 14,
            hardwareVerified: true
        )
        let key = Self.keyPrefix + identity
        let store = VoltageSagModelStore(database: database, defaults: defaults)

        try database.saveVoltageSagModel(
            deviceIdentity: identity, model: newer, learnedAtMilliseconds: 20_000
        )
        let olderLegacy = try XCTUnwrap(
            encodeVoltageSagLegacyRecord(
                deviceIdentity: identity, model: older, learnedAtMilliseconds: 10_000
            )
        )
        defaults.set(olderLegacy, forKey: key)

        XCTAssertEqual(store.load(for: identity), newer)
        XCTAssertNil(defaults.data(forKey: key))
        XCTAssertEqual(try database.voltageSagModel(deviceIdentity: identity), newer)

        let newestLegacy = try XCTUnwrap(
            encodeVoltageSagLegacyRecord(
                deviceIdentity: identity, model: newest, learnedAtMilliseconds: 30_000
            )
        )
        defaults.set(newestLegacy, forKey: key)

        XCTAssertEqual(store.load(for: identity), newest)
        XCTAssertNil(defaults.data(forKey: key))
        XCTAssertEqual(try database.voltageSagModel(deviceIdentity: identity), newest)
    }

    func testDatabaseTombstoneBlocksOlderLegacyRecordAndAllowsNewerModel() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let identity = "wheel-tombstone-\(UUID().uuidString)"
        defer { try? database.removeVoltageSagModel(deviceIdentity: identity) }

        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let model = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 130,
            observations: 6,
            hardwareVerified: true
        )
        let newer = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 165,
            observations: 11,
            hardwareVerified: true
        )
        let key = Self.keyPrefix + identity
        let store = VoltageSagModelStore(database: database, defaults: defaults)

        try database.saveVoltageSagModel(
            deviceIdentity: identity, model: model, learnedAtMilliseconds: 20_000
        )
        try database.removeVoltageSagModelAt(
            deviceIdentity: identity, deletedAtMilliseconds: 25_000
        )

        let staleLegacy = try XCTUnwrap(
            encodeVoltageSagLegacyRecord(
                deviceIdentity: identity, model: model, learnedAtMilliseconds: 24_000
            )
        )
        defaults.set(staleLegacy, forKey: key)

        XCTAssertNil(store.load(for: identity))
        XCTAssertNil(defaults.data(forKey: key))
        XCTAssertNil(try database.voltageSagModel(deviceIdentity: identity))

        let postTombstoneLegacy = try XCTUnwrap(
            encodeVoltageSagLegacyRecord(
                deviceIdentity: identity, model: newer, learnedAtMilliseconds: 26_000
            )
        )
        defaults.set(postTombstoneLegacy, forKey: key)

        XCTAssertEqual(store.load(for: identity), newer)
        XCTAssertNil(defaults.data(forKey: key))
        XCTAssertEqual(try database.voltageSagModel(deviceIdentity: identity), newer)
    }

    func testCorruptAndMismatchedLegacyRecordsDoNotHideDatabaseModel() throws {
        let database = StubVoltageSagDatabase()
        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = VoltageSagModelStore(database: database, defaults: defaults)
        let model = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 120,
            observations: 5,
            hardwareVerified: false
        )

        defaults.set(Data([0xff, 0x00]), forKey: Self.keyPrefix + "wheel-corrupt")
        XCTAssertNil(store.load(for: "wheel-corrupt"))
        XCTAssertNil(defaults.data(forKey: Self.keyPrefix + "wheel-corrupt"))

        XCTAssertTrue(store.save(model, for: "wheel-b"))
        let wrongIdentity = try XCTUnwrap(
            encodeVoltageSagLegacyRecord(
                deviceIdentity: "wheel-a",
                model: MobileVoltageSagModelDto(
                    schemaVersion: 1,
                    effectiveResistanceMilliohms: 190,
                    observations: 9,
                    hardwareVerified: true
                ),
                learnedAtMilliseconds: 99_999_999_999_999
            )
        )
        defaults.set(wrongIdentity, forKey: Self.keyPrefix + "wheel-b")
        XCTAssertEqual(store.load(for: "wheel-b"), model)
        XCTAssertNil(defaults.data(forKey: Self.keyPrefix + "wheel-b"))
    }

    func testRustRejectsInvalidLegacyAndSavedModels() throws {
        let database = StubVoltageSagDatabase()
        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = VoltageSagModelStore(database: database, defaults: defaults)
        let identity = "wheel-invalid"
        let legacy = Data(
            #"{"schemaVersion":1,"deviceIdentity":"wheel-invalid","effectiveResistanceMilliohms":125,"observations":0,"hardwareVerified":true,"lastLearnedWallClockMilliseconds":1234}"#
                .utf8
        )
        defaults.set(legacy, forKey: Self.keyPrefix + identity)

        XCTAssertNil(store.load(for: identity))
        XCTAssertNil(defaults.data(forKey: Self.keyPrefix + identity))
        XCTAssertFalse(
            store.save(
                MobileVoltageSagModelDto(
                    schemaVersion: 1,
                    effectiveResistanceMilliohms: 125,
                    observations: 0,
                    hardwareVerified: true
                ),
                for: identity
            )
        )
    }

    func testFailedSaveAndRemoveNeverWriteUserDefaultsFallbacksOrTombstones() throws {
        let database = StubVoltageSagDatabase()
        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let store = VoltageSagModelStore(database: database, defaults: defaults)
        let model = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 130,
            observations: 6,
            hardwareVerified: true
        )
        let key = Self.keyPrefix + "wheel-fail"

        database.isClosed = true
        XCTAssertFalse(store.save(model, for: "wheel-fail"))
        XCTAssertNil(defaults.data(forKey: key))

        XCTAssertThrowsError(try store.remove(for: "wheel-fail"))
        XCTAssertNil(defaults.data(forKey: key))
    }

    func testInterruptedMigrationKeepsLegacyEntryUntilRetrySucceeds() throws {
        let database = StubVoltageSagDatabase()
        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let identity = "wheel-retry"
        let key = Self.keyPrefix + identity
        let model = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 145,
            observations: 8,
            hardwareVerified: true
        )
        let legacyBytes = try XCTUnwrap(
            encodeVoltageSagLegacyRecord(
                deviceIdentity: identity, model: model, learnedAtMilliseconds: 10_000
            )
        )
        defaults.set(legacyBytes, forKey: key)

        let store = VoltageSagModelStore(database: database, defaults: defaults)
        database.isClosed = true
        XCTAssertNil(store.load(for: identity))
        XCTAssertEqual(defaults.data(forKey: key), legacyBytes)

        database.isClosed = false
        XCTAssertEqual(store.load(for: identity), model)
        XCTAssertNil(defaults.data(forKey: key))
        XCTAssertEqual(database.storedModel(for: identity), model)
    }

    func testLegacyEmptyTombstoneClearsDatabaseOnRetryAfterFailure() throws {
        let database = StubVoltageSagDatabase()
        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let identity = "wheel-legacy-tombstone"
        let key = Self.keyPrefix + identity
        let model = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 130,
            observations: 6,
            hardwareVerified: true
        )
        let store = VoltageSagModelStore(database: database, defaults: defaults)
        XCTAssertTrue(store.save(model, for: identity))
        defaults.set(Data(), forKey: key)

        database.isClosed = true
        XCTAssertNil(store.load(for: identity))
        XCTAssertEqual(defaults.data(forKey: key), Data())

        database.isClosed = false
        XCTAssertNil(store.load(for: identity))
        XCTAssertNil(defaults.data(forKey: key))
        XCTAssertNil(database.storedModel(for: identity))
    }
}

private final class StubVoltageSagDatabase: VoltageSagModelDatabase {
    enum StubError: Error { case closed }

    var isClosed = false
    private var models: [String: (model: MobileVoltageSagModelDto, timestamp: UInt64)] = [:]
    private var tombstones: [String: UInt64] = [:]

    func storedModel(for deviceIdentity: String) -> MobileVoltageSagModelDto? {
        models[deviceIdentity]?.model
    }

    func reconcileVoltageSagModel(
        deviceIdentity: String, legacyBytes: Data?, nowMilliseconds: UInt64
    ) throws -> MobileVoltageSagReconcileResultDto {
        if isClosed { throw StubError.closed }
        guard let legacyBytes else {
            return MobileVoltageSagReconcileResultDto(
                model: models[deviceIdentity]?.model,
                clearLegacy: false
            )
        }
        switch inspectVoltageSagLegacyRecord(deviceIdentity: deviceIdentity, bytes: legacyBytes) {
        case .invalid:
            return MobileVoltageSagReconcileResultDto(
                model: models[deviceIdentity]?.model,
                clearLegacy: true
            )
        case .tombstone:
            try removeVoltageSagModelAt(
                deviceIdentity: deviceIdentity,
                deletedAtMilliseconds: nowMilliseconds
            )
            return MobileVoltageSagReconcileResultDto(model: nil, clearLegacy: true)
        case .migrate(let model, let learnedAtMilliseconds):
            if let tombstone = tombstones[deviceIdentity], learnedAtMilliseconds <= tombstone {
                return MobileVoltageSagReconcileResultDto(model: nil, clearLegacy: true)
            }
            if let existing = models[deviceIdentity], learnedAtMilliseconds <= existing.timestamp {
                return MobileVoltageSagReconcileResultDto(model: existing.model, clearLegacy: true)
            }
            tombstones.removeValue(forKey: deviceIdentity)
            models[deviceIdentity] = (model, learnedAtMilliseconds)
            return MobileVoltageSagReconcileResultDto(model: model, clearLegacy: true)
        }
    }

    func saveValidatedVoltageSagModel(
        deviceIdentity: String, model: MobileVoltageSagModelDto, learnedAtMilliseconds: UInt64
    ) throws -> Bool {
        if isClosed { throw StubError.closed }
        guard
            encodeVoltageSagLegacyRecord(
                deviceIdentity: deviceIdentity,
                model: model,
                learnedAtMilliseconds: learnedAtMilliseconds
            ) != nil
        else {
            return false
        }
        if let tombstone = tombstones[deviceIdentity], learnedAtMilliseconds <= tombstone {
            return true
        }
        if let existing = models[deviceIdentity], learnedAtMilliseconds < existing.timestamp {
            return true
        }
        tombstones.removeValue(forKey: deviceIdentity)
        models[deviceIdentity] = (model, learnedAtMilliseconds)
        return true
    }

    func removeVoltageSagModelAt(
        deviceIdentity: String, deletedAtMilliseconds: UInt64
    ) throws {
        if isClosed { throw StubError.closed }
        let existingTs = models[deviceIdentity]?.timestamp ?? 0
        let tombstoneTs = tombstones[deviceIdentity] ?? 0
        tombstones[deviceIdentity] = max(deletedAtMilliseconds, existingTs, tombstoneTs)
        models.removeValue(forKey: deviceIdentity)
    }
}
