import CutoutMobileFFI
import Foundation
import XCTest

@testable import CutoutMobile

final class VoltageSagModelStoreTests: XCTestCase {
    func testModelIsScopedToOneStableDeviceIdentity() throws {
        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = VoltageSagModelStore(defaults: defaults)
        let model = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 125,
            observations: 7,
            hardwareVerified: true
        )

        store.save(model, for: "wheel-a")

        let restored = try XCTUnwrap(store.load(for: "wheel-a"))
        XCTAssertEqual(restored.schemaVersion, 1)
        XCTAssertEqual(restored.effectiveResistanceMilliohms, 125)
        XCTAssertEqual(restored.observations, 7)
        XCTAssertTrue(restored.hardwareVerified)
        XCTAssertNil(store.load(for: "wheel-b"))
    }

    func testEmptyIdentityCannotRemovePrefixKey() throws {
        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = VoltageSagModelStore(defaults: defaults)
        let prefixKey = "io.cutout.voltage-sag.v1."
        defaults.set("sentinel", forKey: prefixKey)

        XCTAssertNoThrow(try store.remove(for: ""))

        XCTAssertEqual(defaults.string(forKey: prefixKey), "sentinel")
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

        let legacyStore = VoltageSagModelStore(defaults: defaults)
        let model = MobileVoltageSagModelDto(
            schemaVersion: 1,
            effectiveResistanceMilliohms: 140,
            observations: 9,
            hardwareVerified: true
        )
        legacyStore.save(model, for: identity)
        let legacyKey = "io.cutout.voltage-sag.v1.\(identity)"
        XCTAssertNotNil(defaults.data(forKey: legacyKey))

        let dbStore = VoltageSagModelStore(database: database, defaults: defaults)
        let migrated = try XCTUnwrap(dbStore.load(for: identity))
        XCTAssertEqual(migrated, model)
        XCTAssertNil(defaults.data(forKey: legacyKey))
        XCTAssertEqual(try database.voltageSagModel(deviceIdentity: identity), model)
    }

    func testCorruptAndMismatchedLegacyRecordsReturnNil() throws {
        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = VoltageSagModelStore(defaults: defaults)

        defaults.set(Data([0xff, 0x00]), forKey: "io.cutout.voltage-sag.v1.wheel-corrupt")
        XCTAssertNil(store.load(for: "wheel-corrupt"))

        store.save(
            MobileVoltageSagModelDto(
                schemaVersion: 1,
                effectiveResistanceMilliohms: 120,
                observations: 5,
                hardwareVerified: false
            ),
            for: "wheel-a"
        )
        let raw = try XCTUnwrap(defaults.data(forKey: "io.cutout.voltage-sag.v1.wheel-a"))
        defaults.set(raw, forKey: "io.cutout.voltage-sag.v1.wheel-b")
        XCTAssertNil(store.load(for: "wheel-b"))
    }

    func testRustRejectsLegacyRecordsThatFailModelValidation() throws {
        let suiteName = "VoltageSagModelStoreTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = VoltageSagModelStore(defaults: defaults)
        let identity = "wheel-invalid"
        let legacy = Data(
            #"{"schemaVersion":1,"deviceIdentity":"wheel-invalid","effectiveResistanceMilliohms":125,"observations":0,"hardwareVerified":true,"lastLearnedWallClockMilliseconds":1234}"#
                .utf8
        )
        defaults.set(legacy, forKey: "io.cutout.voltage-sag.v1.\(identity)")

        XCTAssertNil(store.load(for: identity))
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

    func testFailedRemoveWritesTombstoneThatClearsDatabaseOnRecovery() throws {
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
        store.save(model, for: "wheel-tombstone")
        XCTAssertEqual(try database.voltageSagModel(deviceIdentity: "wheel-tombstone"), model)

        database.isClosed = true
        XCTAssertThrowsError(try store.remove(for: "wheel-tombstone"))
        XCTAssertEqual(defaults.data(forKey: "io.cutout.voltage-sag.v1.wheel-tombstone"), Data())

        database.isClosed = false
        let recoveredStore = VoltageSagModelStore(database: database, defaults: defaults)
        XCTAssertNil(recoveredStore.load(for: "wheel-tombstone"))
        XCTAssertNil(defaults.data(forKey: "io.cutout.voltage-sag.v1.wheel-tombstone"))
        XCTAssertNil(try database.voltageSagModel(deviceIdentity: "wheel-tombstone"))
    }
}

private final class StubVoltageSagDatabase: VoltageSagModelDatabase {
    enum StubError: Error { case closed }

    var isClosed = false
    private var models: [String: MobileVoltageSagModelDto] = [:]

    func voltageSagModel(deviceIdentity: String) throws -> MobileVoltageSagModelDto? {
        if isClosed { throw StubError.closed }
        return models[deviceIdentity]
    }

    func saveVoltageSagModel(
        deviceIdentity: String, model: MobileVoltageSagModelDto, learnedAtMilliseconds _: UInt64
    ) throws {
        if isClosed { throw StubError.closed }
        models[deviceIdentity] = model
    }

    func removeVoltageSagModel(deviceIdentity: String) throws {
        if isClosed { throw StubError.closed }
        models.removeValue(forKey: deviceIdentity)
    }
}
