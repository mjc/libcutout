import CutoutMobileFFI
import Foundation
import XCTest

@testable import CutoutMobile

final class BatteryEstimatorFfiTests: XCTestCase {
    private let vescReply = Data([
        2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0,
        38, 208, 3,
    ])

    func testBatteryEstimatorPreferencesDefaultOffRoundTripAndIsolation() throws {
        let (directory, database) = try openTempDatabase(label: "prefs")
        defer {
            try? database.shutdown()
            try? FileManager.default.removeItem(at: directory)
        }

        let defaultPrefs = try database.batteryEstimatorPreferences(deviceIdentity: "vesc-a")
        XCTAssertFalse(defaultPrefs.enabled)
        XCTAssertEqual(defaultPrefs.mode, .esr)
        XCTAssertNil(defaultPrefs.chemistryOverride)
        XCTAssertNil(defaultPrefs.esrOverrideMilliohms)
        XCTAssertTrue(defaultPrefs.ocvLearningEnabled)
        XCTAssertEqual(defaultPrefs.updatedAtMs, 0)

        let saved = MobileBatteryEstimatorPreferencesDto(
            enabled: true,
            mode: .coulomb,
            chemistryOverride: .liPo,
            esrOverrideMilliohms: 120,
            ocvLearningEnabled: true,
            updatedAtMs: 1_700_000_001_000
        )
        try database.saveBatteryEstimatorPreferences(deviceIdentity: "vesc-a", preferences: saved)

        XCTAssertEqual(
            try database.batteryEstimatorPreferences(deviceIdentity: "vesc-a"),
            saved
        )
        XCTAssertEqual(
            try database.batteryEstimatorPreferences(deviceIdentity: "vesc-b"),
            defaultPrefs
        )

        let lifepo4Prefs = MobileBatteryEstimatorPreferencesDto(
            enabled: true,
            mode: .esr,
            chemistryOverride: .liFePo4,
            esrOverrideMilliohms: nil,
            ocvLearningEnabled: false,
            updatedAtMs: 1_700_000_002_000
        )
        try database.saveBatteryEstimatorPreferences(
            deviceIdentity: "vesc-c",
            preferences: lifepo4Prefs
        )
        XCTAssertEqual(
            try database.batteryEstimatorPreferences(deviceIdentity: "vesc-c"),
            lifepo4Prefs
        )

        for blankIdentity in ["", "   \n\t "] {
            XCTAssertThrowsError(
                try database.batteryEstimatorPreferences(deviceIdentity: blankIdentity)
            ) { error in
                XCTAssertEqual(error as? MobileRideDatabaseError, .StorageFailure)
            }
            XCTAssertThrowsError(
                try database.saveBatteryEstimatorPreferences(
                    deviceIdentity: blankIdentity,
                    preferences: saved
                )
            ) { error in
                XCTAssertEqual(error as? MobileRideDatabaseError, .StorageFailure)
            }
            XCTAssertThrowsError(
                try database.deleteBatteryEstimatorPreferences(deviceIdentity: blankIdentity)
            ) { error in
                XCTAssertEqual(error as? MobileRideDatabaseError, .StorageFailure)
            }
            XCTAssertThrowsError(
                try database.clearBatteryEstimatorState(deviceIdentity: blankIdentity)
            ) { error in
                XCTAssertEqual(error as? MobileRideDatabaseError, .StorageFailure)
            }
        }

        XCTAssertTrue(try database.deleteBatteryEstimatorPreferences(deviceIdentity: "vesc-a"))
        XCTAssertFalse(try database.deleteBatteryEstimatorPreferences(deviceIdentity: "vesc-a"))
        XCTAssertEqual(
            try database.batteryEstimatorPreferences(deviceIdentity: "vesc-a"),
            defaultPrefs
        )
        XCTAssertFalse(try database.clearBatteryEstimatorState(deviceIdentity: "vesc-a"))
    }

    func testSessionHandleBatteryEstimatorEligibilityStatusSyncAndPersist() throws {
        let (directory, database) = try openTempDatabase(label: "session")
        defer {
            try? database.shutdown()
            try? FileManager.default.removeItem(at: directory)
        }

        let session = CutoutSessionStateHandle.withDatabase(database: database)

        // Unconnected session is ineligible and reports unsupported statuses.
        let initialEligibility = session.deviceBatteryEstimatorEligibility()
        XCTAssertFalse(initialEligibility.showInSettings)
        XCTAssertEqual(initialEligibility.maxSupportedTier, .ineligible)

        let initialProjection = session.deviceBatteryEstimatorProjection(isStale: false)
        XCTAssertFalse(initialProjection.enabled)
        XCTAssertFalse(initialProjection.active)
        XCTAssertEqual(initialProjection.esrStatus, .unsupported)
        XCTAssertEqual(initialProjection.coulombStatus, .unsupported)
        XCTAssertEqual(initialProjection.ocvStatus, .unsupported)
        XCTAssertFalse(session.anchorDeviceBatteryEstimatorFullCharge())

        // VESC without reported battery current remains ineligible.
        let noCurrentToken = try connectVesc(
            session: session,
            platformIdentifier: "vesc-no-current",
            profile: makeVescProfile(reportsBatteryCurrent: false, includeChargeProfile: true),
            atMs: 1
        )
        ingestVescValues(
            session: session,
            token: noCurrentToken,
            voltageDecivolts: 760,
            currentCentiamps: 1_000,
            atMs: 100
        )
        let ineligibleEligibility = session.deviceBatteryEstimatorEligibility()
        XCTAssertFalse(ineligibleEligibility.showInSettings)
        XCTAssertEqual(ineligibleEligibility.maxSupportedTier, .ineligible)
        XCTAssertEqual(
            session.deviceBatteryEstimatorProjection(isStale: false).esrStatus,
            .unsupported
        )

        // VESC with reported battery current is eligible but stays disabled by default.
        let withCurrentToken = try connectVesc(
            session: session,
            platformIdentifier: "vesc-with-i",
            profile: makeVescProfile(reportsBatteryCurrent: true, includeChargeProfile: true),
            atMs: 200
        )
        let eligible = session.deviceBatteryEstimatorEligibility()
        XCTAssertTrue(eligible.showInSettings)

        let defaultSessionPrefs = session.deviceBatteryEstimatorPreferences()
        XCTAssertFalse(defaultSessionPrefs.enabled)
        XCTAssertEqual(defaultSessionPrefs.mode, .esr)
        XCTAssertTrue(defaultSessionPrefs.ocvLearningEnabled)

        ingestVescValues(
            session: session,
            token: withCurrentToken,
            voltageDecivolts: 760,
            currentCentiamps: 1_000,
            atMs: 300
        )
        let inactiveProjection = session.deviceBatteryEstimatorProjection(isStale: false)
        XCTAssertFalse(inactiveProjection.enabled)
        XCTAssertFalse(inactiveProjection.active)
        XCTAssertEqual(inactiveProjection.esrStatus, .inactive)
        XCTAssertEqual(inactiveProjection.coulombStatus, .inactive)
        XCTAssertEqual(inactiveProjection.ocvStatus, .inactive)
        XCTAssertEqual(inactiveProjection.selectedSocSource, .inactive)

        // Enabling with a LiPo override and ingesting a sample activates the estimator.
        let enabledPrefs = MobileBatteryEstimatorPreferencesDto(
            enabled: true,
            mode: .coulomb,
            chemistryOverride: .liPo,
            esrOverrideMilliohms: 120,
            ocvLearningEnabled: true,
            updatedAtMs: 0
        )
        let afterApply = session.applyDeviceBatteryEstimatorPreferences(preferences: enabledPrefs)
        XCTAssertTrue(afterApply.enabled)
        XCTAssertEqual(afterApply.activeMode, .coulomb)
        XCTAssertEqual(afterApply.eligibility.maxSupportedTier, .fullHybridWithOcvLearning)
        XCTAssertTrue(afterApply.eligibility.supportsOcvLearning)

        ingestVescValues(
            session: session,
            token: withCurrentToken,
            voltageDecivolts: 760,
            currentCentiamps: 1_000,
            atMs: 400
        )
        let activeProjection = session.deviceBatteryEstimatorProjection(isStale: false)
        XCTAssertTrue(activeProjection.enabled)
        XCTAssertTrue(activeProjection.active)
        XCTAssertEqual(activeProjection.activeMode, .coulomb)
        XCTAssertEqual(activeProjection.observedVoltageMv, 76_000)
        XCTAssertEqual(activeProjection.esrStatus, .active)
        XCTAssertEqual(activeProjection.ocvStatus, .learning)

        // Stale telemetry pauses all active subsystems.
        let staleProjection = session.deviceBatteryEstimatorProjection(isStale: true)
        XCTAssertEqual(staleProjection.esrStatus, .paused)
        XCTAssertEqual(staleProjection.coulombStatus, .paused)
        XCTAssertEqual(staleProjection.ocvStatus, .paused)

        // Full-charge anchor, persist, reset, and database sync round-trip cleanly.
        XCTAssertTrue(session.anchorDeviceBatteryEstimatorFullCharge())
        try session.persistDeviceBatteryEstimatorState(
            deviceIdentity: "vesc-with-i",
            updatedAtMs: 1_700_000_006_000
        )
        session.resetDeviceBatteryEstimator()

        let persistedPrefs = MobileBatteryEstimatorPreferencesDto(
            enabled: true,
            mode: .coulomb,
            chemistryOverride: .liPo,
            esrOverrideMilliohms: 150,
            ocvLearningEnabled: false,
            updatedAtMs: 1_700_000_005_000
        )
        try database.saveBatteryEstimatorPreferences(
            deviceIdentity: "vesc-with-i",
            preferences: persistedPrefs
        )

        let synced = try session.syncDeviceBatteryEstimatorFromDatabase(
            deviceIdentity: "vesc-with-i"
        )
        XCTAssertTrue(synced.enabled)
        XCTAssertEqual(synced.activeMode, .coulomb)
        XCTAssertEqual(synced.eligibility, session.deviceBatteryEstimatorEligibility())

        let appliedPrefs = session.deviceBatteryEstimatorPreferences()
        XCTAssertTrue(appliedPrefs.enabled)
        XCTAssertEqual(appliedPrefs.mode, .coulomb)
        XCTAssertEqual(appliedPrefs.chemistryOverride, .liPo)
        XCTAssertEqual(appliedPrefs.esrOverrideMilliohms, 150)
        XCTAssertFalse(appliedPrefs.ocvLearningEnabled)
        XCTAssertEqual(appliedPrefs.updatedAtMs, 0)

        XCTAssertTrue(try database.clearBatteryEstimatorState(deviceIdentity: "vesc-with-i"))
        XCTAssertFalse(try database.clearBatteryEstimatorState(deviceIdentity: "vesc-with-i"))

        // Detached session rejects database sync and persist with StorageFailure.
        let detached = CutoutSessionStateHandle()
        XCTAssertThrowsError(
            try detached.syncDeviceBatteryEstimatorFromDatabase(deviceIdentity: "vesc-with-i")
        ) { error in
            XCTAssertEqual(error as? MobileRideDatabaseError, .StorageFailure)
        }
        XCTAssertThrowsError(
            try detached.persistDeviceBatteryEstimatorState(
                deviceIdentity: "vesc-with-i",
                updatedAtMs: 1_700_000_007_000
            )
        ) { error in
            XCTAssertEqual(error as? MobileRideDatabaseError, .StorageFailure)
        }
    }

    private func openTempDatabase(label: String) throws -> (URL, RideDatabaseHandle) {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            "CutoutMobile-BatteryEstimatorFfiTests-\(label)-\(UUID().uuidString)",
            isDirectory: true
        )
        try FileManager.default.createDirectory(
            at: directory,
            withIntermediateDirectories: true
        )
        let databasePath = directory.appendingPathComponent("rides.sqlite").path
        let database = try openRideDatabase(path: databasePath)
        return (directory, database)
    }

    private func makeVescProfile(
        reportsBatteryCurrent: Bool,
        includeChargeProfile: Bool
    ) -> VescBoardProfile {
        let chargeProfile: MobileChargeProfileDto? =
            includeChargeProfile
            ? MobileChargeProfileDto(
                sessionId: 1,
                profileId: 1,
                capacityMilliampHours: 15_000,
                capacitySource: .hardwareMeasured,
                verification: .hardwareVerified,
                chargeFlowVerification: .hardwareVerified
            )
            : nil
        return VescBoardProfile(
            motorPolePairs: 15,
            gearRatioMilli: 1_000,
            wheelCircumference: Distance(value: 2_100),
            batteryType: .liIon,
            batteryCells: 20,
            batteryParallelCells: 4,
            batteryCellModel: .unknown,
            chargeProfile: chargeProfile,
            reportsBatteryCurrent: reportsBatteryCurrent
        )
    }

    private func connectVesc(
        session: CutoutSessionStateHandle,
        platformIdentifier: String,
        profile: VescBoardProfile,
        atMs: UInt64
    ) throws -> MobileConnectionAttemptTokenDto {
        let token = try XCTUnwrap(
            session.beginConnectionAttempt(
                platformIdentifier: platformIdentifier,
                nowMs: atMs
            ).token
        )
        _ = session.connectionLinkEstablished(token: token)
        XCTAssertTrue(session.configureConnectionVescProfile(token: token, profile: profile))
        _ = session.observeConnectionNotification(token: token, bytes: vescReply)
        _ = session.resolveDeviceSession(
            token: token,
            identificationComplete: false,
            nowMs: atMs + 1
        )
        _ = session.ingestDeviceSession(
            token: token,
            input: MobileSessionInputDto(
                kind: .linkUp,
                monotonicMs: MobileMonotonicMillisDto(milliseconds: atMs + 1),
                maxWriteLen: nil,
                channel: Data(),
                bytes: Data()
            )
        )
        return token
    }

    private func ingestVescValues(
        session: CutoutSessionStateHandle,
        token: MobileConnectionAttemptTokenDto,
        voltageDecivolts: Int16,
        currentCentiamps: Int32,
        atMs: UInt64
    ) {
        let frame = vescValuesFrame(
            voltageDecivolts: voltageDecivolts,
            currentCentiamps: currentCentiamps
        )
        _ = session.ingestDeviceSession(
            token: token,
            input: MobileSessionInputDto(
                kind: .notification,
                monotonicMs: MobileMonotonicMillisDto(milliseconds: atMs),
                maxWriteLen: nil,
                channel: BluetoothUuid.vescNordicUartNotify.bytes,
                bytes: frame
            )
        )
    }

    private func vescValuesFrame(voltageDecivolts: Int16, currentCentiamps: Int32) -> Data {
        let mask: UInt32 = (1 << 3) | (1 << 8)
        let currentBits = UInt32(bitPattern: currentCentiamps)
        let voltageBits = UInt16(bitPattern: voltageDecivolts)
        let payload: [UInt8] = [
            50,
            UInt8(truncatingIfNeeded: mask >> 24),
            UInt8(truncatingIfNeeded: mask >> 16),
            UInt8(truncatingIfNeeded: mask >> 8),
            UInt8(truncatingIfNeeded: mask),
            UInt8(truncatingIfNeeded: currentBits >> 24),
            UInt8(truncatingIfNeeded: currentBits >> 16),
            UInt8(truncatingIfNeeded: currentBits >> 8),
            UInt8(truncatingIfNeeded: currentBits),
            UInt8(truncatingIfNeeded: voltageBits >> 8),
            UInt8(truncatingIfNeeded: voltageBits),
        ]
        let crc = crc16Xmodem(payload)
        var frame = Data([2, UInt8(payload.count)])
        frame.append(contentsOf: payload)
        frame.append(contentsOf: [UInt8(crc >> 8), UInt8(truncatingIfNeeded: crc), 3])
        return frame
    }

    private func crc16Xmodem(_ bytes: [UInt8]) -> UInt16 {
        var crc: UInt16 = 0
        for byte in bytes {
            crc ^= UInt16(byte) << 8
            for _ in 0..<8 {
                if (crc & 0x8000) != 0 {
                    crc = (crc << 1) ^ 0x1021
                } else {
                    crc <<= 1
                }
            }
        }
        return crc
    }
}
