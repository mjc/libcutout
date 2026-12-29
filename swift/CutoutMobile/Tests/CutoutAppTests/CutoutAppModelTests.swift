import CoreLocation
import CutoutMobileFFI
import Foundation
import Observation
import Synchronization
import XCTest

@testable import CutoutApp
@testable import CutoutMobile

private struct SharedVescReplayFixture: Decodable {
    struct Notification: Decodable {
        let channel: [UInt8]
        let bytes: [UInt8]
        let speedMillimetresPerSecond: Int64?
        let voltageMillivolts: Int64?

        enum CodingKeys: String, CodingKey {
            case channel
            case bytes
            case speedMillimetresPerSecond = "speed_mmps"
            case voltageMillivolts = "voltage_mv"
        }
    }

    let version: Int
    let notifications: [Notification]
}

private final class AutoConnectFailureDatabase: DevicePickerSelectionDatabase {
    enum StubError: Error { case injectedWriteFailure }

    private var autoConnect: Bool?
    private var failuresRemaining: Int

    init(initialValue: Bool, failuresRemaining: Int) {
        self.autoConnect = initialValue
        self.failuresRemaining = failuresRemaining
    }

    func userVehicleKind(platformIdentifier _: String) throws -> MobileVehicleKindDto? { nil }
    func saveDeviceName(platformIdentifier _: String, displayName _: String, updatedAtMilliseconds _: UInt64) throws {}
    func clearSelectedDevice() throws {}
    func rememberSelectedDevice(
        platformIdentifier _: String, displayName _: String?, updatedAtMilliseconds _: UInt64
    ) throws {}
    func resolveRememberedDevice(
        requestedPlatformIdentifier _: String?, legacyPlatformIdentifier _: String?,
        legacyDisplayName _: String?, updatedAtMilliseconds _: UInt64
    ) throws -> MobileRememberedDeviceDto {
        MobileRememberedDeviceDto(
            platformIdentifier: nil, displayName: nil, migratedSelection: false, migratedName: false)
    }
    func resolveAutoConnectEnabled(legacyEnabled: Bool?) throws -> MobileAutoConnectPreferenceDto {
        if autoConnect == nil { autoConnect = legacyEnabled ?? mobileDefaultAutoConnectEnabled() }
        return MobileAutoConnectPreferenceDto(enabled: autoConnect!, migratedLegacy: legacyEnabled != nil)
    }
    func saveAutoConnectEnabled(enabled: Bool) throws -> Bool {
        if failuresRemaining > 0 {
            failuresRemaining -= 1
            throw StubError.injectedWriteFailure
        }
        autoConnect = enabled
        return enabled
    }
}

private actor PhoneDriveOperationGate {
    private var hasEntered = false
    private var isReleased = false
    private var entryWaiters: [CheckedContinuation<Void, Never>] = []
    private var releaseWaiters: [CheckedContinuation<Void, Never>] = []

    func pause() async {
        hasEntered = true
        let waiters = entryWaiters
        entryWaiters.removeAll()
        waiters.forEach { $0.resume() }
        guard !isReleased else { return }
        await withCheckedContinuation { releaseWaiters.append($0) }
    }

    func waitUntilEntered() async {
        guard !hasEntered else { return }
        await withCheckedContinuation { entryWaiters.append($0) }
    }

    func release() {
        isReleased = true
        let waiters = releaseWaiters
        releaseWaiters.removeAll()
        waiters.forEach { $0.resume() }
    }
}

final class CutoutAppModelTests: XCTestCase {
    @MainActor
    func testRejectedProtocolIdentityCannotReplaceSelectedDeviceOnLivePhase() throws {
        let suiteName = "CutoutAppModelTests.rejectedIdentity.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let selected = CutoutUITestSessionFixture.euc.candidate
        let unrelated = CutoutUITestSessionFixture.vesc.candidate
        let driver = SessionDriverSpy(rows: [selected.pickerRow])
        let model = CutoutAppModel(core: driver, selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults))
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: selected.platformIdentifier))
        driver.emitPhase(.subscribing)

        model.applyProtocolIdentityCandidate(unrelated)
        XCTAssertEqual(model.selectedRideIdentifier, selected.platformIdentifier)
        XCTAssertNil(model.device.protocolIdentityCandidate)
        driver.emitPhase(.live)

        XCTAssertEqual(model.phase, .live)
        XCTAssertEqual(model.selectedRideIdentifier, selected.platformIdentifier)
        XCTAssertEqual(model.selectedConnectionRoute, .electricUnicycle)
    }

    private static let priorCaptureProgress = CaptureProgress(
        elapsedMilliseconds: 63_000,
        notificationCount: 42,
        fileSizeBytes: 12_288,
        queuedMessageCount: 0,
        writerError: nil
    )

    // CutoutAppTests cannot import CutoutMobileTests; keep the target-local
    // durable-write waiter paired with the equivalent mobile-test helper.
    private static func settle(
        _ state: MobileRideMapState,
        _ decision: MobileRideMapDecisionDto,
        file: StaticString = #filePath,
        line: UInt = #line
    ) async -> MobileRideMapDecisionDto {
        guard case .pending = decision else { return decision }
        let deadline = ContinuousClock.now + .seconds(10)
        while ContinuousClock.now < deadline {
            if let terminal = state.pollLocationWrites().first {
                return terminal
            }
            if Task.isCancelled {
                break
            }
            try? await Task.sleep(for: .milliseconds(1))
        }
        XCTFail(
            "timed out waiting for durable ride-map location outcome",
            file: file,
            line: line
        )
        return decision
    }

    private static func settleAdmission(
        _ state: MobileRideMapState,
        _ admission: MobileRideMapConnectionAdmission,
        file: StaticString = #filePath,
        line: UInt = #line
    ) async throws -> MobileRideMapSnapshotDto? {
        let deadline = ContinuousClock.now + .seconds(10)
        while ContinuousClock.now < deadline, !Task.isCancelled {
            switch try state.pollVerifiedConnectionAdmission(admission) {
            case .pending:
                try? await Task.sleep(for: .milliseconds(1))
            case .completed(let snapshot):
                return snapshot
            }
        }
        XCTFail("timed out waiting for verified ride-map admission", file: file, line: line)
        return nil
    }

    @MainActor
    private static func waitUntil(
        _ description: String,
        maxTurns: Int = 10_000,
        file: StaticString = #filePath,
        line: UInt = #line,
        condition: @escaping @MainActor () async -> Bool
    ) async {
        for _ in 0..<maxTurns {
            if await condition() { return }
            await Task.yield()
        }
        XCTFail("timed out waiting for \(description)", file: file, line: line)
    }

    private func loadSharedVescReplayFixture() throws -> SharedVescReplayFixture {
        let repositoryRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let fixtureURL =
            repositoryRoot
            .appendingPathComponent("crates/cutout-mobile-ffi/tests/fixtures/vesc-replay-v1.json")
        return try JSONDecoder().decode(
            SharedVescReplayFixture.self,
            from: Data(contentsOf: fixtureURL)
        )
    }

    override func setUp() {
        super.setUp()
        clear(RideSessionMarkerStore())
        clear(DevicePickerSelectionStore())
        MusicPlayerVisibilityStore().setHidden(false)
        if let database = MobileRideMapState.debugDatabase {
            MusicProviderSelectionStore(database: database).set(.appleMusic)
            MusicMonitoringPreferenceStore(database: database).setEnabled(false)
            MusicHistoryPolicyStore(database: database).set(.disabled)
        }
    }

    override func tearDown() {
        clear(RideSessionMarkerStore())
        clear(DevicePickerSelectionStore())
        MusicPlayerVisibilityStore().setHidden(false)
        if let database = MobileRideMapState.debugDatabase {
            MusicProviderSelectionStore(database: database).set(.appleMusic)
            MusicMonitoringPreferenceStore(database: database).setEnabled(false)
            MusicHistoryPolicyStore(database: database).set(.disabled)
        }
        super.tearDown()
    }

    @MainActor
    func testSessionCallbacksHaveOneExplicitRegistrationOrder() {
        let driver = SessionDriverSpy(rows: [])
        _ = CutoutAppModel(core: driver)

        XCTAssertEqual(
            driver.callbackRegistrationEvents,
            [
                "displayState",
                "phase",
                "reconnectScheduled",
                "scanState",
                "settings",
                "phoneAlarmActions",
                "faultHistory",
                "bmsSnapshot",
                "phoneLocation",
                "rideMapDecision",
                "rideMapSnapshot",
                "rideMapError",
                "rideMapAvailability",
                "protocolIdentity",
                "bluetoothRestoration",
                "captureEvent",
            ]
        )
    }

    @MainActor
    func testPhaseCallbackInvalidatesNestedDevicePresentation() {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        let device = model.device

        XCTAssertTrue(
            observesChange({ _ = device.phase }) {
                driver.emitPhase(.scanning)
            }
        )
        XCTAssertIdentical(model.device, device)
        XCTAssertEqual(device.phase, .scanning)
    }

    #if !os(iOS)
        @MainActor
        func testMusicMonitoringStartsWhenHistoryIsDisabled() async throws {
            let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
            let monitoringPreference = MusicMonitoringPreferenceStore(database: database)
            let previousPreference = monitoringPreference.isEnabled
            monitoringPreference.setEnabled(true)
            defer { monitoringPreference.setEnabled(previousPreference) }
            let model = CutoutAppModel(
                core: SessionDriverSpy(rows: []),
                musicMonitoringPreferenceStore: monitoringPreference
            )

            XCTAssertEqual(model.music.historyPolicy, .disabled)
            model.start()

            await Self.waitUntil("music monitoring starts when history is disabled") {
                model.music.nowPlaying?.provider == .appleMusic
                    && model.music.nowPlaying?.state == .unavailable
            }
        }

        @MainActor
        func testMusicMonitoringWaitsForActiveSceneAfterStartup() async throws {
            let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
            let monitoringPreference = MusicMonitoringPreferenceStore(database: database)
            let previousPreference = monitoringPreference.isEnabled
            monitoringPreference.setEnabled(true)
            defer { monitoringPreference.setEnabled(previousPreference) }
            let model = CutoutAppModel(
                core: SessionDriverSpy(rows: []),
                musicMonitoringPreferenceStore: monitoringPreference
            )

            model.start(sceneIsActive: false)
            try await Task.sleep(for: .milliseconds(50))

            XCTAssertNil(model.music.nowPlaying)

            model.appDidBecomeActive()

            await Self.waitUntil("music monitoring starts after scene becomes active") {
                model.music.nowPlaying?.provider == .appleMusic
                    && model.music.nowPlaying?.state == .unavailable
            }
        }

    #endif

    @MainActor
    func testMusicHistoryDefaultIsAppliedToEachNewRide() async throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let policyStore = MusicHistoryPolicyStore(database: database)
        policyStore.set(.disabled)
        defer { policyStore.set(.disabled) }
        for policy in [MobileMusicHistoryPolicyDto.disabled, .opaqueItem, .humanReadable] {
            let suiteName = "CutoutAppMusicHistoryNewRide-\(UUID().uuidString)"
            let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
            defer { defaults.removePersistentDomain(forName: suiteName) }
            let ridePolicyStore = MusicHistoryPolicyStore(database: database, defaults: defaults)
            let driver = SessionDriverSpy(rows: [])
            let model = CutoutAppModel(
                core: driver,
                musicHistoryPolicyStore: ridePolicyStore
            )

            ridePolicyStore.set(policy)
            XCTAssertEqual(ridePolicyStore.policy, policy)
            let started = await model.startGpsOnlyRide()
            XCTAssertTrue(started)
            XCTAssertEqual(driver.gpsOnlyPolicyAtCompletion, policy)
            XCTAssertEqual(model.music.historyPolicy, policy)
            XCTAssertEqual(driver.rideMapState.currentMusicHistoryPolicy(), policy)
            XCTAssertTrue(model.music.timelineEvents.isEmpty)
            XCTAssertNil(model.music.historySaveError)
        }
    }

    @MainActor
    func testGpsOnlyStartAdoptsCreatedPolicyWithoutWritingChangedDefaultAgain() async throws {
        let suiteName = "CutoutAppMusicHistoryAtomicStart-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let policyStore = MusicHistoryPolicyStore(database: database, defaults: defaults)
        policyStore.set(.disabled)
        defer { policyStore.set(.disabled) }
        policyStore.set(.humanReadable)
        let driver = SessionDriverSpy(rows: [])
        driver.duringGpsOnlyCompletion = { policyStore.set(.disabled) }
        let model = CutoutAppModel(core: driver, musicHistoryPolicyStore: policyStore)

        let started = await model.startGpsOnlyRide()

        XCTAssertTrue(started)
        XCTAssertEqual(driver.gpsOnlyPolicyAtCompletion, .humanReadable)
        XCTAssertEqual(policyStore.policy, .disabled)
        XCTAssertEqual(driver.rideMapState.currentMusicHistoryPolicy(), .humanReadable)
        XCTAssertEqual(model.music.historyPolicy, .humanReadable)
        XCTAssertEqual(driver.rideMapState.currentMusicHistory()?.status, .available)
        XCTAssertTrue(model.music.timelineEvents.isEmpty)
        XCTAssertNil(model.music.historySaveError)
    }

    private func clear(
        _ store: RideSessionMarkerStore,
        file: StaticString = #filePath,
        line: UInt = #line
    ) {
        do {
            try store.clear()
        } catch {
            XCTFail("failed to clear ride session marker store: \(error)", file: file, line: line)
        }
    }

    private func clear(
        _ store: DevicePickerSelectionStore,
        file: StaticString = #filePath,
        line: UInt = #line
    ) {
        do {
            try store.clear()
        } catch {
            XCTFail("failed to clear device picker selection store: \(error)", file: file, line: line)
        }
    }

    @MainActor
    func testProductionControlsUseTheGenericRustSnapshotAndRejectLatePublication() async throws {
        let fixture = CutoutUITestSessionFixture.euc
        var frame = Data(repeating: 0, count: 42)
        frame.replaceSubrange(0..<4, with: [0xdc, 0x5a, 0x5c, 38])
        frame.replaceSubrange(28..<30, with: [0xa7, 0xf8])
        let core = CutoutSessionCore(
            testScript: CutoutSessionTestScript(
                candidate: fixture.candidate, telemetry: fixture.testScript.telemetry,
                protocolNotifications: [frame], connectionDelayMilliseconds: 0
            ))
        let model = CutoutAppModel(core: core)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        await Self.waitUntil("generic controls publication", maxTurns: 100_000) {
            model.phase == .live && model.settings != nil
        }
        let snapshot = try XCTUnwrap(model.settings)
        let token = try XCTUnwrap(snapshot.connection.token)
        XCTAssertEqual(snapshot.connection.readiness, .verified)
        XCTAssertEqual(snapshot.connection.transport, .connected)
        XCTAssertEqual(snapshot.settingDescriptors, core.settings.settingDescriptors)
        XCTAssertEqual(snapshot.descriptor(for: .pwmTiltback)?.access, .writable)
        XCTAssertEqual(snapshot.settingDescriptors.filter { $0.access == .writable }.count, 14)
        XCTAssertFalse(snapshot.validationAuthorized)
        XCTAssertThrowsError(try model.submitDeviceSetting(token: token, id: .pwmTiltback, value: .number(value: 101)))
        {
            XCTAssertEqual($0 as? DeviceSettingSubmissionError, .InvalidValue)
        }
        try model.submitDeviceSetting(token: token, id: .pwmTiltback, value: .number(value: 80))
        try model.submitDeviceSetting(token: token, id: .highBeam, value: .boolean(value: true))
        await Self.waitUntil("unconfirmed request publication") {
            model.settings?.setting(for: .highBeam)?.requested == .boolean(value: true)
        }
        let highBeam = try XCTUnwrap(model.settings?.setting(for: .highBeam))
        XCTAssertEqual(highBeam.status, .sentWithoutConfirmation)
        XCTAssertNil(highBeam.current)
        let tune = DeviceTuneRouteView(
            model: model,
            submitSetting: model.submitDeviceSetting,
            submitAction: model.submitDeviceAction
        )
        XCTAssertTrue(
            observesChange({ _ = tune.body }) {
                _ = core.rideSessionStateHandle.connectionTransportFailed(token: token)
                core.onPhaseChange?(
                    SessionConnectionPresentation(
                        phase: .failed(.sessionFailed("write channel unavailable")),
                        isRecordOnly: core.isRecordOnlyConnection, connection: core.connectionSnapshot))
            }
        )
        core.onSettingsChange?(snapshot)
        XCTAssertNil(model.settings)
        core.disconnectAndScan()
    }

    @MainActor
    func testDeviceTuneRouteDefaultsToDirectApply() {
        let model = CutoutAppModel(core: SessionDriverSpy(rows: []))
        let tune = DeviceTuneRouteView(
            model: model,
            submitSetting: model.submitDeviceSetting,
            submitAction: model.submitDeviceAction
        )
        XCTAssertFalse(tune.reviewBeforeSubmit)
    }

    @MainActor
    func testVescNotificationReachesRideAndDebugThroughTheAppRunner() async throws {
        let fixture = CutoutUITestSessionFixture.vesc
        let replay = try loadSharedVescReplayFixture()
        XCTAssertEqual(replay.version, 1)
        XCTAssertFalse(replay.notifications.isEmpty)
        XCTAssertTrue(
            replay.notifications.allSatisfy {
                Data($0.channel) == BluetoothUuid.vescNordicUartNotify.bytes
            })
        let finalSample = try XCTUnwrap(replay.notifications.last)
        let expectedSpeed = try XCTUnwrap(finalSample.speedMillimetresPerSecond)
        let expectedVoltage = try XCTUnwrap(finalSample.voltageMillivolts)
        let expectedNotificationCount = UInt64(replay.notifications.count)
        let script = CutoutSessionTestScript(
            candidate: fixture.candidate,
            telemetry: nil,
            protocolNotifications: replay.notifications.map { Data($0.bytes) },
            protocolDetectionNotifications: [
                Data([
                    2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114,
                    104, 97, 115, 104, 0, 38, 208, 3,
                ])
            ],
            appliesProtocolNotificationSteps: true,
            connectionDelayMilliseconds: 0
        )
        let core = CutoutSessionCore(testScript: script)
        core.configureVescBoard(
            profile: VescBoardProfile(
                motorPolePairs: 15,
                gearRatioMilli: 1_000,
                wheelCircumference: Distance(value: 2_100),
                batteryType: .liIon,
                batteryCells: 15,
                batteryParallelCells: 1,
                batteryCellModel: .unknown,
                chargeProfile: nil,
                reportsBatteryCurrent: true
            ))
        let model = CutoutAppModel(core: core)

        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        let replayDeadline = ContinuousClock.now + .seconds(10)
        while ContinuousClock.now < replayDeadline, !Task.isCancelled {
            // Earlier packets already have the final speed and voltage; wait for the
            // complete one-shot replay to reach the coalesced display publication.
            if model.phase == .live
                && model.displayState.notificationCount == expectedNotificationCount
                && model.displayState.telemetry?.speed.map({ Int64($0.value) }) == expectedSpeed
                && model.displayState.telemetry?.voltage.map({ Int64($0.value) }) == expectedVoltage
            {
                break
            }
            try await Task.sleep(for: .milliseconds(1))
        }
        XCTAssertEqual(model.phase, .live)
        XCTAssertEqual(model.displayState.notificationCount, expectedNotificationCount)

        XCTAssertTrue(
            model.settings?.settingDescriptors.isEmpty ?? true,
            "VESC telemetry replay without supported Refloat evidence must not invent settings descriptors")
        let tune = DeviceTuneRouteView(
            model: model,
            submitSetting: model.submitDeviceSetting,
            submitAction: model.submitDeviceAction
        )
        _ = tune.body

        let telemetry = try XCTUnwrap(model.displayState.telemetry)
        XCTAssertNotNil(telemetry.speed)
        XCTAssertNotNil(telemetry.voltage)
        XCTAssertEqual(telemetry.speed.map { Int64($0.value) }, expectedSpeed)
        XCTAssertEqual(telemetry.voltage.map { Int64($0.value) }, expectedVoltage)

        let ride = try XCTUnwrap(model.vescRideSnapshot)
        XCTAssertEqual(ride.boardSpeed, telemetry.speed)
        XCTAssertEqual(ride.batteryVoltage, telemetry.voltage)
        XCTAssertEqual(ride.batteryCurrent, telemetry.batteryCurrent)

        let debugRows = vescDebugRows(
            ride,
            phase: model.phase,
            notificationCount: model.displayState.notificationCount
        )
        let voltageRow = try XCTUnwrap(debugRows.first { $0.id == "voltage" })
        if case .available = voltageRow.metricValue {
        } else {
            XCTFail("VESC debug voltage must be populated")
        }
    }

    @MainActor
    func testAvailableBmsRouteDoesNotObserveRideTelemetry() {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        model.liveRide.setSceneActive(true)
        driver.onBmsSnapshotChange?(
            BmsSnapshot(
                availability: .available,
                topology: BmsTopology(
                    layoutLabel: "20S1P",
                    seriesGroupCount: 20,
                    parallelCount: 1,
                    packCount: 1,
                    bmsCount: 1,
                    confidence: .verified
                ),
                voltage: Voltage(value: 72_000)
            )
        )
        let route = EucPackRouteView(
            device: model.device, packScreen: .bmsOverview, selectedGroupIndex: nil, navigate: { _ in })
        XCTAssertFalse(
            observesChange({ _ = route.body }) {
                driver.onDisplayStateChange?(RideDisplayState(notificationCount: 1))
            })
        let screen = PevScreenCatalog.live.presentedBmsScreen(liveBmsSnapshot: model.device.bmsSnapshot)
        XCTAssertFalse(
            observesChange({ _ = EucPackRouteView.rideState(for: screen, device: model.device) }) {
                driver.onDisplayStateChange?(RideDisplayState(notificationCount: 2))
            })
    }

    @MainActor
    func testUnavailableBmsRouteObservesRideTelemetryForItsEstimate() {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        model.liveRide.setSceneActive(true)
        let route = EucPackRouteView(
            device: model.device, packScreen: .bmsOverview, selectedGroupIndex: nil, navigate: { _ in })
        XCTAssertTrue(
            observesChange({ _ = route.body }) {
                driver.onDisplayStateChange?(RideDisplayState(notificationCount: 1))
            })
        let screen = PevScreenCatalog.live.presentedBmsScreen(liveBmsSnapshot: model.device.bmsSnapshot)
        XCTAssertTrue(
            observesChange({ _ = EucPackRouteView.rideState(for: screen, device: model.device) }) {
                driver.onDisplayStateChange?(RideDisplayState(notificationCount: 2))
            })
    }

    @MainActor
    func testVescDebugRouteObservesTelemetryButNotBms() {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        model.liveRide.setSceneActive(true)
        let route = VescDebugRouteView(device: model.device, capture: model.capture)

        XCTAssertFalse(
            observesChange({ _ = route.body }) {
                driver.onBmsSnapshotChange?(
                    BmsSnapshot(
                        topology: BmsTopology(
                            layoutLabel: "20S1P",
                            seriesGroupCount: 20,
                            parallelCount: 1,
                            packCount: 1,
                            bmsCount: 1,
                            confidence: .verified
                        )
                    )
                )
            }
        )
        XCTAssertTrue(
            observesChange({ _ = route.body }) {
                driver.onDisplayStateChange?(RideDisplayState(notificationCount: 1))
            }
        )
    }

    @MainActor
    func testRideMapStateRestoresSnapshotWithoutStartingSessionAndProjectsOnMapAppearance() async throws {
        let driver = SessionDriverSpy(rows: [], rideMapState: MobileRideMapState())
        let connectionState = CutoutSessionStateHandle()
        let token = try XCTUnwrap(
            connectionState.beginConnectionAttempt(
                platformIdentifier: "pev-restored",
                nowMs: 150
            ).token
        )
        _ = connectionState.connectionLinkEstablished(token: token)
        _ = connectionState.observeConnectionNotification(
            token: token,
            bytes: Data([
                2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104,
                0, 38, 208, 3,
            ]))
        _ = connectionState.resolveDeviceSession(
            token: token,
            identificationComplete: true,
            nowMs: 200
        )
        _ = try await Self.settleAdmission(
            driver.rideMapState,
            try driver.rideMapState.beginVerifiedConnectionAdmission(
                connectionState: connectionState,
                token: token,
                atMs: 200
            )
        )
        _ = try driver.rideMapState.startGpsOnly(atMs: 100)
        _ = await Self.settle(
            driver.rideMapState,
            try driver.rideMapState.ingestLocation(
                monotonicMs: 100,
                wallClockUnixMs: 1_700_000_000_100,
                latitudeDegrees: 39.7392,
                longitudeDegrees: -104.9903,
                horizontalAccuracyMeters: 5
            ))
        _ = try await Self.settleAdmission(
            driver.rideMapState,
            try driver.rideMapState.beginVerifiedConnectionAdmission(
                connectionState: connectionState,
                token: token,
                atMs: 200
            )
        )

        let model = CutoutAppModel(core: driver)
        await model.liveRide.restore()?.value
        XCTAssertEqual(driver.startCount, 0)
        XCTAssertEqual(model.liveRide.snapshot?.associatedVehicle, "pev-restored")
        XCTAssertEqual(model.liveRide.snapshot?.summary.pointCount, 1)
        XCTAssertEqual(model.liveRide.telemetryState, .associatedNoTelemetry)
        XCTAssertTrue(model.liveRide.displayPoints.isEmpty)
        model.liveRide.setSceneActive(true)
        model.liveRide.setMapVisible(true)
        await Self.waitUntil("restored ride-map projection") {
            !model.liveRide.displayPoints.isEmpty
        }
        XCTAssertEqual(model.liveRide.displayPoints.count, 1)
    }

    @MainActor
    func testRideMapCommandFailureRemainsVisibleAsTheTypedRustError() async {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)

        let paused = await model.pauseRideMap()
        XCTAssertFalse(paused)
        XCTAssertEqual(model.liveRide.error, .noActiveRide)
        XCTAssertNil(model.rideHistory.error)
        XCTAssertNil(model.rideHistory.routeError)
    }

    @MainActor
    func testMusicDeletionRejectsLateHistoryViewportSuccessAndFailure() async throws {
        for failAfterRelease in [false, true] {
            let driver = SessionDriverSpy(rows: [])
            let query = GatedRideHistoryQuery(
                base: driver.rideMapState,
                failAfterRelease: failAfterRelease
            )
            let model = CutoutAppModel(
                core: driver,
                rideHistoryQueryProvider: { query }
            )
            let started = await model.startGpsOnlyRide()
            XCTAssertTrue(started)
            XCTAssertTrue(model.music.setHistoryPolicy(.humanReadable))
            _ = await Self.settle(
                driver.rideMapState,
                try driver.rideMapState.ingestLocation(
                    monotonicMs: 100,
                    wallClockUnixMs: 1_700_000_000_100,
                    latitudeDegrees: 39.7000,
                    longitudeDegrees: -104.9000,
                    horizontalAccuracyMeters: 5
                ))
            _ = await Self.settle(
                driver.rideMapState,
                try driver.rideMapState.ingestLocation(
                    monotonicMs: 1_100,
                    wallClockUnixMs: 1_700_000_001_100,
                    latitudeDegrees: 39.7001,
                    longitudeDegrees: -104.9000,
                    horizontalAccuracyMeters: 5
                ))
            let snapshot = MobileMusicSnapshotDto(
                provider: .appleMusic,
                sessionId: "session",
                state: .playing,
                item: MobileMusicItemDto(identifier: "track-1", title: "Song", artist: "Artist"),
                positionMilliseconds: nil,
                durationMilliseconds: nil,
                observedAtMs: 1,
                capabilities: MobileMusicCapabilitiesDto(
                    previous: false,
                    play: false,
                    pause: true,
                    next: true,
                    openProvider: true
                )
            )
            XCTAssertTrue(
                model.music.ingestObservation(
                    MusicProviderObservation(snapshot: snapshot),
                    wallClockAtMs: 1_700_000_000_500,
                    clockUncertaintyMs: 5
                ))
            let rideID = try XCTUnwrap(model.liveRide.snapshot?.rideID)
            XCTAssertFalse(driver.rideMapState.currentMusicEvents().isEmpty)
            let stopped = await model.stopRideMap()
            let saved = await model.saveRideMap()
            XCTAssertTrue(stopped)
            XCTAssertTrue(saved)
            XCTAssertFalse(try driver.rideMapState.storedMusicHistory(rideID: rideID).events.isEmpty)
            model.rideHistory.setDateFilter(.allTime)
            await Self.waitUntil("all-time music-history page") {
                !model.rideHistory.isLoading
            }
            model.rideHistory.setIncludeShortRides(true)
            await Self.waitUntil("short-ride music-history page") {
                !model.rideHistory.isLoading
            }
            model.rideHistory.reload(selecting: rideID)
            await Self.waitUntil("music-history route before gated viewport") {
                model.rideHistory.selectedRideID == rideID
                    && !model.rideHistory.isLoading
                    && !model.rideHistory.detailMusicTimeline.isEmpty
                    && !model.rideHistory.routeLoading
            }
            XCTAssertEqual(model.rideHistory.selectedRideID, rideID)
            XCTAssertFalse(model.rideHistory.routeLoading)
            XCTAssertFalse(model.rideHistory.detailRouteLoading)
            XCTAssertFalse(model.rideHistory.detailMusicTimeline.isEmpty)
            let historyPoints = model.rideHistory.displayPoints
            let detailPoints = model.rideHistory.detailDisplayPoints
            XCTAssertFalse(historyPoints.isEmpty)
            XCTAssertFalse(detailPoints.isEmpty)

            query.armNextProjection()
            model.rideHistory.projectDetailViewport(
                MobileGeoBoundsDto(
                    minimumLatitudeDegrees: 39.70009,
                    maximumLatitudeDegrees: 39.70011,
                    minimumLongitudeDegrees: -104.90001,
                    maximumLongitudeDegrees: -104.89999
                ))
            let gatedProjectionStarted = await query.waitUntilGatedProjectionStarts()
            XCTAssertTrue(gatedProjectionStarted)

            let didForget = await model.music.forgetHistory(for: rideID)
            XCTAssertTrue(didForget)
            XCTAssertFalse(model.rideHistory.routeLoading)
            XCTAssertFalse(model.rideHistory.detailRouteLoading)
            XCTAssertEqual(model.rideHistory.detailProjectionRideID, rideID)
            XCTAssertEqual(model.rideHistory.displayPoints, historyPoints)
            XCTAssertEqual(model.rideHistory.detailDisplayPoints, detailPoints)
            XCTAssertTrue(model.rideHistory.detailMusicTimeline.isEmpty)
            XCTAssertNil(model.rideHistory.detailMusicState)

            query.releaseGatedProjection()
            let gatedProjectionFinished = await query.waitUntilGatedProjectionFinishes()
            XCTAssertTrue(gatedProjectionFinished)
            for _ in 0..<20 {
                await Task.yield()
            }
            XCTAssertFalse(model.rideHistory.routeLoading)
            XCTAssertFalse(model.rideHistory.detailRouteLoading)
            XCTAssertNil(model.rideHistory.routeError)
            XCTAssertNil(model.rideHistory.detailRouteError)
            XCTAssertEqual(model.rideHistory.displayPoints, historyPoints)
            XCTAssertEqual(model.rideHistory.detailDisplayPoints, detailPoints)
            XCTAssertTrue(model.rideHistory.detailMusicTimeline.isEmpty)
            XCTAssertNil(model.rideHistory.detailMusicState)

            let priorDetailProjectionVersion = model.rideHistory.detailProjectionVersion
            model.rideHistory.projectDetailViewport(
                MobileGeoBoundsDto(
                    minimumLatitudeDegrees: 39.70009,
                    maximumLatitudeDegrees: 39.70011,
                    minimumLongitudeDegrees: -104.90001,
                    maximumLongitudeDegrees: -104.89999
                ))
            await Self.waitUntil("post-deletion detail projection") {
                !model.rideHistory.detailRouteLoading
                    && model.rideHistory.detailProjectionVersion > priorDetailProjectionVersion
            }
            XCTAssertNil(model.rideHistory.detailRouteError)
            XCTAssertEqual(model.rideHistory.displayPoints, historyPoints)
            XCTAssertEqual(model.rideHistory.detailDisplayPoints.count, 1)
            XCTAssertTrue(model.rideHistory.detailMusicTimeline.isEmpty)
            XCTAssertNil(model.rideHistory.detailMusicState)
        }
    }

    @MainActor
    func testRideMapLifecycleControlsUpdateRecordingState() async {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)

        XCTAssertFalse(model.liveRide.snapshot?.state == .active)
        let started = await model.startGpsOnlyRide()
        XCTAssertTrue(started)
        XCTAssertEqual(driver.tripMeterResetCount, 0)
        XCTAssertEqual(driver.resetRideMapLocationAdmissionCount, 1)
        XCTAssertTrue(model.liveRide.snapshot?.state == .active)
        let paused = await model.pauseRideMap()
        XCTAssertTrue(paused)
        XCTAssertFalse(model.liveRide.snapshot?.state == .active)
        XCTAssertTrue(model.liveRide.snapshot?.state == .paused)
        let resumed = await model.resumeRideMap()
        XCTAssertTrue(resumed)
        let stopped = await model.stopRideMap()
        XCTAssertTrue(stopped)
        XCTAssertFalse(model.liveRide.snapshot?.state == .active)
        XCTAssertFalse(model.liveRide.snapshot?.state == .paused)
    }

    @MainActor
    func testGpsOnlyBackgroundCheckpointsWithoutChangingTheActiveRide() async {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        let started = await model.startGpsOnlyRide()
        XCTAssertTrue(started)

        model.appDidEnterBackground()
        await Self.waitUntil("GPS-only ride checkpoint") { driver.checkpointCount == 1 }

        XCTAssertEqual(model.liveRide.snapshot?.state, .active)
    }

    @MainActor
    func testLiveActivityRequiresValidatedRefloatRatherThanManualVehicleClass() async throws {
        let fixture = CutoutUITestSessionFixture.vesc
        let driver = SessionDriverSpy(rows: [fixture.candidate.pickerRow])
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(core: driver, liveActivityManager: manager)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        await Self.waitUntil("initial activity") { await manager.lastStartedSnapshot != nil }

        let cases: [(VehicleKind, VescApplication?, Bool)] = [
            (.onewheel, .refloat, true), (.eskate, .absent, false),
            (.onewheel, .absent, false), (.onewheel, .pending, false),
            (.unknown, nil, false), (.onewheel, .refloat, true),
        ]
        for (index, item) in cases.enumerated() {
            let (kind, application, expectsBalanceInstruments) = item
            let sessionSnapshot = MobileDeviceSessionSnapshotDto(
                connection: driver.rideSessionStateHandle.connectionAttemptSnapshot(),
                identity: application.map {
                    MobileDeviceIdentityDto(
                        protocol: .vesc, vehicleKind: kind, classificationProvenance: .userProvided,
                        classificationRequirement: .resolved, vescApplication: $0,
                        vescApplicationQuery: $0 == .pending ? .notRequested : .resolved, model: nil)
                })
            driver.onDeviceSessionSnapshotChange?(sessionSnapshot)
            driver.nowValue = UInt64((index + 1) * 2_000)
            let telemetry = TelemetrySnapshot(
                at: driver.now(), speed: Speed(value: Int32(8_000 + index * 2_000)),
                operatingState: .riding, voltage: Voltage(value: 49_800), pwm: DutyCycle(permille: 800))
            let displayed = RideDisplayState(
                speed: SpeedReadout(millimetersPerSecond: Int32(8_000 + index * 2_000)),
                telemetry: telemetry, lastUpdate: driver.now())
            driver.onDisplayStateChange?(displayed)
            let expectedSpeed = LiveActivityRideSnapshot(
                identity: .device("VESC"),
                rideState: EucRideScreenState(phase: .live, displayState: displayed), now: driver.now()
            ).speed
            await Self.waitUntil("activity application \(String(describing: application))") {
                await manager.lastUpdatedSnapshot?.speed == expectedSpeed
            }
            let updated = await manager.lastUpdatedSnapshot
            let snapshot = try XCTUnwrap(updated)
            XCTAssertEqual(snapshot.pwm.progressValue, 0.8, "Raw measured duty remains visible")
            XCTAssertEqual(snapshot.packVoltage.state, .available)
            XCTAssertEqual(snapshot.showsCompactPwmBar, expectsBalanceInstruments)
            XCTAssertEqual(snapshot.headroomSeverity == .reduceAcceleration, expectsBalanceInstruments)
            XCTAssertEqual(
                snapshot.minimalAccessibilitySummary.contains("Reduce acceleration"), expectsBalanceInstruments)
            if !expectsBalanceInstruments {
                XCTAssertEqual(snapshot.headroom.state, .notApplicable)
                XCTAssertEqual(snapshot.compactTrailingValue, snapshot.battery)
                XCTAssertFalse(snapshot.presented(isStale: true).showsCompactPwmBar)
                XCTAssertFalse(
                    snapshot.presented(isStale: true).minimalAccessibilitySummary.contains("Reduce acceleration"))
            }
        }

        let unchangedTime = driver.nowValue
        for application in [VescApplication.pending, .refloat, .absent] {
            let expectsBalanceInstruments = application == .refloat
            driver.onDeviceSessionSnapshotChange?(
                MobileDeviceSessionSnapshotDto(
                    connection: driver.rideSessionStateHandle.connectionAttemptSnapshot(),
                    identity: MobileDeviceIdentityDto(
                        protocol: .vesc, vehicleKind: .onewheel,
                        classificationProvenance: .userProvided, classificationRequirement: .resolved,
                        vescApplication: application,
                        vescApplicationQuery: application == .pending ? .notRequested : .resolved, model: nil)))
            await Self.waitUntil("application evidence bypasses telemetry throttling") {
                let snapshot = await manager.lastUpdatedSnapshot
                return snapshot?.showsCompactPwmBar == expectsBalanceInstruments
                    && (snapshot?.headroomSeverity == .reduceAcceleration) == expectsBalanceInstruments
            }
            XCTAssertEqual(driver.nowValue, unchangedTime, "Evidence changes need no new telemetry or elapsed time")
        }
    }

    @MainActor
    func testBackgroundTelemetryUpdatesActivityWithoutMutatingHiddenRidePresentation() async throws {
        let fixture = CutoutUITestSessionFixture.vesc
        let driver = SessionDriverSpy(rows: [fixture.candidate.pickerRow])
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(core: driver, liveActivityManager: manager)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        driver.nowValue = 100
        let initial = RideDisplayState(
            speed: SpeedReadout(millimetersPerSecond: 8_000),
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(100), speed: Speed(value: 8_000), operatingState: .riding),
            lastUpdate: MonotonicMilliseconds(100)
        )
        driver.onDisplayStateChange?(initial)
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        await Self.waitUntil("initial activity") { await manager.lastStartedSnapshot != nil }
        model.appDidEnterBackground()
        await Self.waitUntil("background lifecycle") {
            driver.rideSessionStateHandle.rideSessionSnapshot().appPresence == .background
        }
        driver.nowValue = 1_200
        let latest = RideDisplayState(
            speed: SpeedReadout(millimetersPerSecond: 16_000),
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(1_200), speed: Speed(value: 16_000), operatingState: .riding),
            lastUpdate: MonotonicMilliseconds(1_200)
        )
        driver.onDisplayStateChange?(latest)
        XCTAssertEqual(model.displayState, initial, "hidden observable ride presentation must stay unchanged")
        let expected = LiveActivityRideSnapshot(
            identity: .device(fixture.candidate.displayName), glyph: .floatwheelAtom,
            rideState: EucRideScreenState(phase: .live, displayState: latest), now: driver.now()
        )
        await Self.waitUntil("background activity telemetry") {
            await manager.lastUpdatedSnapshot?.speed == expected.speed
        }
        let updated = await manager.lastUpdatedSnapshot
        XCTAssertEqual(updated?.speed, expected.speed)
        model.appDidBecomeActive()
        driver.onDisplayStateChange?(latest)
        XCTAssertEqual(model.displayState, latest)
    }

    @MainActor
    func testAppSceneLifecycleGatesLiveProjection() {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        model.start(sceneIsActive: false)

        XCTAssertEqual(driver.presentationActiveChanges, [false])
        XCTAssertFalse(model.liveRide.isSceneActive)

        model.appDidBecomeActive()
        XCTAssertTrue(model.liveRide.isSceneActive)
        XCTAssertEqual(driver.presentationActiveChanges, [false, true])

        model.appDidEnterBackground()
        XCTAssertFalse(model.liveRide.isSceneActive)
        XCTAssertEqual(driver.presentationActiveChanges, [false, true, false])
    }

    @MainActor
    func testRejectedRideMapStartDoesNotResetLocationAdmission() async {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)

        let started = await model.startGpsOnlyRide()
        XCTAssertTrue(started)
        XCTAssertEqual(driver.resetRideMapLocationAdmissionCount, 1)

        let restarted = await model.startGpsOnlyRide()
        XCTAssertFalse(restarted)
        XCTAssertEqual(
            driver.tripMeterResetCount,
            0,
            "GPS-only rides without a verified BLE attempt must not reset the device trip meter"
        )
        XCTAssertEqual(
            driver.resetRideMapLocationAdmissionCount,
            1,
            "a rejected start must not clear location context for the existing ride"
        )
    }

    @MainActor
    func testLiveProjectionGenerationRejectsStaleOrDisabledResults() {
        XCTAssertTrue(
            LiveRideModel.shouldApplyProjection(
                generation: 3,
                currentGeneration: 3,
                enabled: true,
                rideID: "ride-a",
                currentRideID: "ride-a"
            )
        )
        XCTAssertFalse(
            LiveRideModel.shouldApplyProjection(
                generation: 2,
                currentGeneration: 3,
                enabled: true,
                rideID: "ride-a",
                currentRideID: "ride-a"
            )
        )
        XCTAssertFalse(
            LiveRideModel.shouldApplyProjection(
                generation: 3,
                currentGeneration: 3,
                enabled: false,
                rideID: "ride-a",
                currentRideID: "ride-a"
            )
        )
        XCTAssertFalse(
            LiveRideModel.shouldApplyProjection(
                generation: 3,
                currentGeneration: 3,
                enabled: true,
                rideID: "ride-a",
                currentRideID: "ride-b"
            )
        )
        XCTAssertTrue(
            LiveRideModel.shouldApplyProjection(
                generation: 4,
                currentGeneration: 4,
                enabled: true,
                rideID: "ride-b",
                currentRideID: "ride-b"
            )
        )
    }

    @MainActor
    func testLateRideMapErrorCannotOverwriteAnotherRide() {
        let current = MobileRideMapSnapshotDto(
            rideID: "ride-b",
            recordingToken: MobileRideMapRecordingTokenDto(rideId: "ride-b", generation: 4),
            state: .active,
            summary: MobileRideMapSummaryDto(
                pointCount: 0,
                distanceMeters: 0,
                durationMilliseconds: 0
            ),
            segmentCount: 0,
            associatedVehicle: nil
        )
        let staleRide = MobileRideMapErrorContext(
            recordingToken: MobileRideMapRecordingTokenDto(rideId: "ride-a", generation: 3)
        )
        let staleGeneration = MobileRideMapErrorContext(
            recordingToken: MobileRideMapRecordingTokenDto(rideId: "ride-b", generation: 3)
        )
        let currentRide = MobileRideMapErrorContext(
            recordingToken: MobileRideMapRecordingTokenDto(rideId: "ride-b", generation: 4)
        )

        XCTAssertFalse(
            LiveRideModel.shouldApplyError(
                context: staleRide,
                currentSnapshot: current
            ))
        XCTAssertFalse(
            LiveRideModel.shouldApplyError(
                context: staleGeneration,
                currentSnapshot: current
            ))
        XCTAssertTrue(
            LiveRideModel.shouldApplyError(
                context: currentRide,
                currentSnapshot: current
            ))
    }

    func testRouteProjectionUsesRustBoundedProjection() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 100)
        for sequence in 0..<10 {
            _ = await Self.settle(
                state,
                try state.ingestLocation(
                    monotonicMs: UInt64(1_000 + sequence * 1_000),
                    wallClockUnixMs: UInt64(1_700_000_000_000 + sequence * 1_000),
                    latitudeDegrees: 39.7 + Double(sequence) / 10_000,
                    longitudeDegrees: -104.9 - Double(sequence) / 10_000,
                    horizontalAccuracyMeters: 5
                ))
        }

        let projection = try state.projectPoints(budget: 4)
        XCTAssertEqual(projection.sourcePointCount, 10)
        XCTAssertEqual(projection.candidatePointCount, 10)
        XCTAssertEqual(projection.points.count, 4)
        XCTAssertTrue(projection.pointsOmittedByBudget)
        XCTAssertEqual(projection.points.first?.sequence, 0)
        XCTAssertEqual(projection.points.last?.sequence, 9)
    }

    @MainActor
    func testPickerAndCaptureRoutesDoNotObserveRideTelemetry() {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        let picker = DevicePickerRouteView(
            device: model.device, pair: { _ in }, navigate: { _ in })
        let capture = CaptureRouteView(capture: model.capture)

        XCTAssertFalse(
            observesChange({ _ = picker.body }) {
                driver.onDisplayStateChange?(RideDisplayState(notificationCount: 1))
            })
        XCTAssertFalse(
            observesChange({ _ = capture.body }) {
                driver.onDisplayStateChange?(RideDisplayState(notificationCount: 2))
            })
    }

    @MainActor
    func testPickerRouteObservesScanCallbackThroughDeviceOwner() {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        let picker = DevicePickerRouteView(
            device: model.device, pair: { _ in }, navigate: { _ in })

        XCTAssertTrue(
            observesChange({ _ = picker.body }) {
                driver.onScanStateChange?(DevicePickerScanState(status: .scanning, rows: []))
            }
        )
    }

    @MainActor
    func testCaptureProgressInvalidatesOnlyTheCaptureRoute() {
        func observesProgressChange(
            withAvailableBms: Bool = false,
            _ render: (CutoutAppModel) -> Void
        ) -> Bool {
            let driver = SessionDriverSpy(rows: [])
            let model = CutoutAppModel(core: driver)
            if withAvailableBms {
                driver.onBmsSnapshotChange?(
                    BmsSnapshot(
                        topology: BmsTopology(
                            layoutLabel: "20S1P",
                            seriesGroupCount: 20,
                            parallelCount: 1,
                            packCount: 1,
                            bmsCount: 1,
                            confidence: .verified
                        )
                    ))
            }
            let fileURL = URL(fileURLWithPath: "/tmp/ride.cutout")
            model.deliverCaptureEvent(.started(fileURL: fileURL))
            model.deliverCaptureEvent(.progress(Self.priorCaptureProgress))

            return observesChange({ render(model) }) {
                model.deliverCaptureEvent(
                    .progress(
                        CaptureProgress(
                            elapsedMilliseconds: 64_000,
                            notificationCount: 42,
                            fileSizeBytes: 16_384,
                            queuedMessageCount: 1,
                            writerError: nil
                        )))
            }
        }

        XCTAssertTrue(
            observesProgressChange {
                _ = CaptureRouteView(capture: $0.capture).body
            })
        XCTAssertFalse(
            observesProgressChange {
                _ =
                    DevicePickerRouteView(
                        device: $0.device, pair: { _ in }, navigate: { _ in }
                    ).body
            })
        XCTAssertFalse(
            observesProgressChange {
                _ =
                    EucPackRouteView(
                        device: $0.device, packScreen: .bmsOverview, selectedGroupIndex: nil, navigate: { _ in }
                    ).body
            })
        XCTAssertFalse(
            observesProgressChange(withAvailableBms: true) {
                _ =
                    EucPackRouteView(
                        device: $0.device, packScreen: .bmsOverview, selectedGroupIndex: nil, navigate: { _ in }
                    ).body
            })
    }

    @MainActor
    func testRecordOnlyCaptureDoesNotRequireADeviceDescription() {
        let model = CutoutAppModel(core: SessionDriverSpy(rows: []))
        XCTAssertTrue(model.recordOnly(platformIdentifier: "unknown-device", deviceKind: " "))
        XCTAssertNil(model.capture.deviceKind)
        XCTAssertTrue(model.capture.isUserInitiated)
    }

    @MainActor
    func testRedownloadingCameraMediaReplacesItsLocalReferenceAndProvenance() throws {
        let core = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: core)
        XCTAssertTrue(model.recordOnly(platformIdentifier: "unknown-device", deviceKind: " "))
        let origin = try mobileValidateNovatekHttpOrigin(address: "192.168.1.254", port: 80)
        let captureFileName = try XCTUnwrap(model.capture.fileName)
        let captureGeneration = try XCTUnwrap(model.capture.activeGeneration)
        let original = MobileNovatekMediaEntryDto(
            name: "original.TS",
            path: #"A:\Novatek\Movie\FILE001.TS"#,
            sizeBytes: 100,
            timecode: 10,
            time: "2025/01/01 10:00:00",
            attributes: 32
        )
        let replacement = MobileNovatekMediaEntryDto(
            name: "replacement.TS",
            path: original.path,
            sizeBytes: 200,
            timecode: 20,
            time: "2025/01/01 10:00:01",
            attributes: 32
        )
        let firstURL = URL(fileURLWithPath: "/tmp/first-camera-download.mov")
        let replacementURL = URL(fileURLWithPath: "/tmp/replacement-camera-download.mov")

        func completeDownload(_ media: MobileNovatekMediaEntryDto) throws -> MobileCameraMediaProvenanceDto {
            let state = core.rideSessionStateHandle
            let mediaResponse =
                "<LIST><File><NAME>\(media.name)</NAME><FPATH>\(media.path)</FPATH><SIZE>\(media.sizeBytes)</SIZE><TIMECODE>\(media.timecode)</TIMECODE><TIME>\(media.time)</TIME><ATTR>\(media.attributes)</ATTR></File></LIST>"
            _ = try state.configureNovatekReadOnlySession(
                origin: origin,
                firmwareResponse: Data(
                    "<Function><Cmd>3012</Cmd><Status>0</Status><String>R3V1.1_20240411</String></Function>".utf8),
                liveViewResponse: Data(
                    "<LIST><MovieLiveViewLink>rtsp://192.168.1.254/movie</MovieLiveViewLink><PhotoLiveViewLink>rtsp://192.168.1.254/photo</PhotoLiveViewLink></LIST>"
                        .utf8),
                configurationResponse: Data("<Function><Cmd>2016</Cmd><Status>0</Status></Function>".utf8),
                storageResponse: Data("<Function><Cmd>3024</Cmd><Status>0</Status><Value>1</Value></Function>".utf8),
                mediaResponse: Data(mediaResponse.utf8)
            )
            let authorization = try state.authorizeNovatekMediaDownload(path: media.path)
            let association = MobileNovatekMediaDownloadAssociationInput(
                captureGeneration: captureGeneration.dto,
                rideCaptureFileName: captureFileName,
                capturedAtMonotonicMs: media.timecode,
                capturedAtWallClockMs: media.timecode,
                clockUncertainty: .unknown
            )
            return try state.completeNovatekMediaDownload(
                input: MobileNovatekMediaDownloadCompletionInput(
                    operationId: authorization.operationId,
                    actualSize: media.sizeBytes,
                    association: association
                )
            ).provenance!
        }

        model.recordCameraMediaReference(
            captureFileName: captureFileName,
            captureGeneration: captureGeneration,
            provenance: try completeDownload(original),
            localURL: firstURL
        )
        model.recordCameraMediaReference(
            captureFileName: captureFileName,
            captureGeneration: captureGeneration,
            provenance: try completeDownload(replacement),
            localURL: replacementURL
        )

        XCTAssertEqual(model.cameraMediaReferences.count, 1)
        XCTAssertEqual(model.cameraMediaReferences[0].localURL, replacementURL)
        XCTAssertEqual(model.cameraMediaReferences[0].sizeBytes, replacement.sizeBytes)
        XCTAssertEqual(model.cameraMediaReferences[0].cameraTimecode, replacement.timecode)
        XCTAssertEqual(model.cameraMediaReferences[0].cameraTime, replacement.time)
    }

    @MainActor
    func testPairFailureIsVisibleInsteadOfDoingNothing() {
        let model = CutoutAppModel()

        XCTAssertFalse(model.pair(platformIdentifier: "missing-device"))
        XCTAssertEqual(model.phase, .scanning)
        XCTAssertEqual(model.devicePickerScanState?.statusText, "Device is no longer available")
    }

    @MainActor
    func testEucRidePresentationStateOwnsInitialStateVisibility() {
        let row = DevicePickerRow(
            id: "euc-1234",
            title: "EUC",
            subtitle: "Electric unicycle",
            detail: "Device 1234",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: .electricUnicycle
        )
        let model = CutoutAppModel(core: SessionDriverSpy(rows: [row]))

        XCTAssertNil(model.eucRidePresentationState)

        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: row.id))

        XCTAssertEqual(model.eucRidePresentationState?.phase, .discoveringServices)
    }

    @MainActor
    func testSupportedPickerActionStartsTheSelectedConnection() {
        let store = DevicePickerSelectionStore()
        clear(store)
        defer { clear(store) }
        let driver = SessionDriverSpy(
            rows: [
                DevicePickerRow(
                    id: "vesc-1234",
                    title: "VESC",
                    subtitle: "VESC Onewheel",
                    detail: "Device 1234",
                    state: DevicePickerRowState(action: .use),
                    symbolName: "circle.hexagongrid.circle",
                    connectionRoute: nil, protocolFamily: .vesc
                )
            ]
        )
        let model = CutoutAppModel(core: driver)
        model.start()

        XCTAssertTrue(model.pair(platformIdentifier: "vesc-1234"))
        XCTAssertEqual(driver.pairedPlatformIdentifiers, ["vesc-1234"])
        XCTAssertEqual(model.phase, .discoveringServices)
        XCTAssertEqual(model.selectedRideTitle, "VESC")
        XCTAssertEqual(model.selectedConnectionRoute, nil)
    }

    @MainActor
    func testPairPersistsDiscoveredDeviceDisplayName() throws {
        let suiteName = "CutoutAppModelTests.pairDisplayName.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let platformIdentifier = "vesc-\(UUID().uuidString)"
        let row = DevicePickerRow(
            id: platformIdentifier,
            title: "NF2557",
            subtitle: "VESC Onewheel",
            detail: "Discovered device",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: nil, protocolFamily: .vesc
        )
        let driver = SessionDriverSpy(rows: [row])
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults)
        )

        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: platformIdentifier))
        XCTAssertEqual(
            DevicePickerSelectionStore(defaults: defaults).displayName(for: platformIdentifier),
            row.title
        )
    }

    @MainActor
    func testRepeatedUseCannotReplaceAnInFlightConnection() {
        let store = DevicePickerSelectionStore()
        clear(store)
        defer { clear(store) }
        let row = DevicePickerRow(
            id: "vesc-1234",
            title: "VESC",
            subtitle: "VESC Onewheel",
            detail: "Device 1234",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: nil, protocolFamily: .vesc
        )
        let driver = SessionDriverSpy(rows: [row])
        let model = CutoutAppModel(core: driver)
        model.start()

        XCTAssertTrue(model.pair(platformIdentifier: row.id))
        XCTAssertFalse(model.pair(platformIdentifier: row.id))
        XCTAssertEqual(driver.pairedPlatformIdentifiers, [row.id])
    }

    @MainActor
    func testSessionStartIsIdempotentAcrossSwiftUISceneTaskRecreation() {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)

        model.start()
        model.start()

        XCTAssertEqual(driver.startCount, 1)
    }

    @MainActor
    func testDelayedScanningPhaseCannotOverwriteAnActiveConnectionAttempt() {
        let suiteName = #function
        let defaults = UserDefaults(suiteName: suiteName)!
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let driver = SessionDriverSpy(
            rows: [
                DevicePickerRow(
                    id: "vesc-1234",
                    title: "VESC",
                    subtitle: "VESC Onewheel",
                    detail: "Device 1234",
                    state: DevicePickerRowState(action: .use),
                    symbolName: "circle.hexagongrid.circle",
                    connectionRoute: nil, protocolFamily: .vesc
                )
            ]
        )
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults)
        )
        model.start()

        XCTAssertTrue(model.pair(platformIdentifier: "vesc-1234"))
        driver.emitPhase(.scanning)

        XCTAssertEqual(model.phase, .discoveringServices)
        XCTAssertEqual(model.selectedConnectionRoute, nil)
        XCTAssertEqual(driver.pairedPlatformIdentifiers, ["vesc-1234"])
    }

    @MainActor
    func testBrowsingNearbyDoesNotDisconnectOrReplaceLiveSelection() {
        let row = CutoutUITestSessionFixture.vesc.candidate.pickerRow
        let driver = SessionDriverSpy(rows: [row])
        let model = CutoutAppModel(core: driver)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: row.id))
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        let before = model.connectionState
        XCTAssertTrue(before.isConnected)
        model.startScanningForNearbyVehicles()
        XCTAssertEqual(driver.nearbyScanCount, 1)
        XCTAssertEqual(driver.disconnectCount, 0)
        XCTAssertEqual(model.connectionState, before)
    }

    @MainActor
    func testDelayedDiscoveryPhasesCannotDemoteAConnectedRide() {
        let driver = SessionDriverSpy(
            rows: [
                DevicePickerRow(
                    id: "vesc-1234",
                    title: "VESC",
                    subtitle: "VESC Onewheel",
                    detail: "Device 1234",
                    state: DevicePickerRowState(action: .use),
                    symbolName: "circle.hexagongrid.circle",
                    connectionRoute: nil, protocolFamily: .vesc
                )
            ]
        )
        let model = CutoutAppModel(core: driver)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: "vesc-1234"))
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)

        driver.emitPhase(.starting)
        driver.emitPhase(.scanning)

        XCTAssertEqual(model.phase, .live)
        XCTAssertEqual(model.connectionState.navigationIntent(isRecordOnlyCapture: false), .openRide(nil))
        XCTAssertEqual(driver.pairedPlatformIdentifiers, ["vesc-1234"])
    }

    @MainActor
    func testStoredDeviceAutoPairingUsesTheCandidateRideRoute() {
        let cases:
            [(
                id: String, route: DevicePickerConnectionRoute?, protocolFamily: DeviceDetectionProtocolFamily?,
                title: String
            )] = [
                ("euc-1234", .electricUnicycle, nil, "EUC"),
                ("vesc-1234", nil, .vesc, "VESC"),
            ]

        for testCase in cases {
            let suiteName = "CutoutAppModelTests.autoPair.\(testCase.id)"
            let defaults = UserDefaults(suiteName: suiteName)!
            defaults.removePersistentDomain(forName: suiteName)
            defer { defaults.removePersistentDomain(forName: suiteName) }

            let store = DevicePickerSelectionStore(defaults: defaults)
            store.save(platformIdentifier: testCase.id)
            let row = DevicePickerRow(
                id: testCase.id,
                title: testCase.title,
                subtitle: "Supported device",
                detail: "Device 1234",
                state: DevicePickerRowState(action: .use),
                symbolName: "circle.hexagongrid.circle",
                connectionRoute: testCase.route,
                protocolFamily: testCase.protocolFamily
            )
            let driver = SessionDriverSpy(
                rows: [row],
                notifyBluetoothRestorationOnStart: false
            )
            let markerStore = RideSessionMarkerStore(defaults: defaults)
            let model = CutoutAppModel(
                core: driver,
                selectedDeviceStore: store,
                rideSessionMarkerStore: markerStore
            )

            model.start()
            XCTAssertEqual(driver.pairedPlatformIdentifiers, [])
            driver.onBluetoothRestorationResolved?(nil)

            XCTAssertEqual(driver.pairedPlatformIdentifiers, [testCase.id])
            XCTAssertEqual(model.selectedConnectionRoute, testCase.route)
            XCTAssertEqual(model.selectedProtocolFamily, testCase.protocolFamily)
        }
    }

    @MainActor
    func testStoredDeviceAutoPairingRespectsAutoConnectPreference() {
        let cases: [(enabled: Bool, expectedPairs: [String])] = [
            (false, []),
            (true, ["euc-auto-connect"]),
        ]

        for testCase in cases {
            let suiteName = "CutoutAppModelTests.autoConnect.\(testCase.enabled).\(UUID().uuidString)"
            let defaults = UserDefaults(suiteName: suiteName)!
            defaults.removePersistentDomain(forName: suiteName)
            defer { defaults.removePersistentDomain(forName: suiteName) }

            let store = DevicePickerSelectionStore(defaults: defaults)
            store.save(platformIdentifier: "euc-auto-connect")
            store.setAutoConnectEnabled(testCase.enabled)
            let row = DevicePickerRow(
                id: "euc-auto-connect",
                title: "EUC",
                subtitle: "Supported device",
                detail: "Device auto",
                state: DevicePickerRowState(action: .use),
                symbolName: "circle.hexagongrid.circle",
                connectionRoute: .electricUnicycle,
                protocolFamily: nil
            )
            let driver = SessionDriverSpy(
                rows: [row],
                notifyBluetoothRestorationOnStart: false
            )
            let markerStore = RideSessionMarkerStore(defaults: defaults)
            let model = CutoutAppModel(
                core: driver,
                selectedDeviceStore: store,
                rideSessionMarkerStore: markerStore
            )

            XCTAssertEqual(model.autoConnectEnabled, testCase.enabled)
            model.start()
            driver.onBluetoothRestorationResolved?(nil)

            XCTAssertEqual(driver.pairedPlatformIdentifiers, testCase.expectedPairs)
        }
    }

    @MainActor
    func testToggleAutoConnectOffAndOnRearmsRestorationThroughRust() {
        let suiteName = "CutoutAppModelTests.autoConnectToggle.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let store = DevicePickerSelectionStore(defaults: defaults)
        store.save(platformIdentifier: "euc-toggle")
        store.setAutoConnectEnabled(false)
        let row = DevicePickerRow(
            id: "euc-toggle",
            title: "EUC",
            subtitle: "Supported device",
            detail: "Device auto",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: .electricUnicycle,
            protocolFamily: nil
        )
        let driver = SessionDriverSpy(rows: [row], notifyBluetoothRestorationOnStart: false)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: store,
            rideSessionMarkerStore: RideSessionMarkerStore(defaults: defaults)
        )
        model.start()
        driver.onBluetoothRestorationResolved?(nil)
        XCTAssertTrue(driver.pairedPlatformIdentifiers.isEmpty)
        XCTAssertFalse(model.autoConnectEnabled)

        model.setAutoConnectEnabled(true)
        XCTAssertTrue(model.autoConnectEnabled)
        XCTAssertEqual(driver.pairedPlatformIdentifiers, ["euc-toggle"])

        // Toggling off while connected does not disconnect or reset link state.
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        let liveBefore = model.connectionState
        model.setAutoConnectEnabled(false)
        XCTAssertFalse(model.autoConnectEnabled)
        XCTAssertEqual(driver.disconnectCount, 0)
        XCTAssertEqual(model.connectionState, liveBefore)
    }

    @MainActor
    func testAutoConnectWriteFailureReconcilesRustAndPublishedPreference() async throws {
        let suiteName = "CutoutAppModelTests.autoConnectWriteFailure.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let database = AutoConnectFailureDatabase(initialValue: true, failuresRemaining: 1)
        let store = DevicePickerSelectionStore(database: database, defaults: defaults)
        let driver = SessionDriverSpy(rows: [], notifyBluetoothRestorationOnStart: false)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: store,
            rideSessionMarkerStore: RideSessionMarkerStore(defaults: defaults)
        )

        model.setAutoConnectEnabled(false)
        XCTAssertFalse(model.autoConnectEnabled)
        try await waitForAutoConnectState(model, store: store, expected: true)
        XCTAssertTrue(model.autoConnectEnabled)
        let persisted = await store.loadAutoConnectEnabled()
        XCTAssertTrue(persisted)
    }

    @MainActor
    func testOlderAutoConnectWriteFailureDoesNotUndoNewerSuccessfulToggle() async throws {
        let suiteName = "CutoutAppModelTests.autoConnectStaleFailure.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let database = AutoConnectFailureDatabase(initialValue: true, failuresRemaining: 1)
        let store = DevicePickerSelectionStore(database: database, defaults: defaults)
        let driver = SessionDriverSpy(rows: [], notifyBluetoothRestorationOnStart: false)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: store,
            rideSessionMarkerStore: RideSessionMarkerStore(defaults: defaults)
        )

        model.setAutoConnectEnabled(true)
        model.setAutoConnectEnabled(false)
        try await waitForAutoConnectState(model, store: store, expected: false)
        XCTAssertFalse(model.autoConnectEnabled)
        let persisted = await store.loadAutoConnectEnabled()
        XCTAssertFalse(persisted)
    }

    @MainActor
    private func waitForAutoConnectState(
        _ model: CutoutAppModel, store: DevicePickerSelectionStore, expected: Bool,
        file: StaticString = #filePath, line: UInt = #line
    ) async throws {
        for _ in 0..<100 {
            if model.autoConnectEnabled == expected, await store.loadAutoConnectEnabled() == expected { return }
            try await Task.sleep(nanoseconds: 10_000_000)
        }
        XCTFail("Auto-connect preference did not settle to \(expected)", file: file, line: line)
    }

    @MainActor
    func testBrowsingNearbyWhileIdleSuppressesAutoPairingWithoutChangingStage() {
        let suiteName = "CutoutAppModelTests.browseIdle.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let store = DevicePickerSelectionStore(defaults: defaults)
        store.save(platformIdentifier: "euc-saved")
        let row = DevicePickerRow(
            id: "euc-saved",
            title: "EUC",
            subtitle: "Supported device",
            detail: "Device auto",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: .electricUnicycle,
            protocolFamily: nil
        )
        let driver = SessionDriverSpy(rows: [], notifyBluetoothRestorationOnStart: false)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: store,
            rideSessionMarkerStore: RideSessionMarkerStore(defaults: defaults)
        )
        model.start()
        driver.onBluetoothRestorationResolved?(nil)
        XCTAssertTrue(driver.rideSessionStateHandle.linkView().canAutoPair)
        let stageBefore = driver.rideSessionStateHandle.linkView().stage

        model.startScanningForNearbyVehicles()
        XCTAssertEqual(driver.nearbyScanCount, 1)
        XCTAssertEqual(driver.disconnectCount, 0)
        XCTAssertFalse(driver.rideSessionStateHandle.linkView().canAutoPair)
        XCTAssertEqual(driver.rideSessionStateHandle.linkView().stage, stageBefore)
        XCTAssertNil(driver.rideSessionStateHandle.automaticLinkTarget(available: [row.id]))
    }

    @MainActor
    func testStoredProbeEligibleDeviceAutoConnectsThroughProtocolDetection() {
        for alreadyDiscovered in [true, false] {
            let suiteName = "CutoutAppModelTests.autoProbe.\(UUID().uuidString)"
            let defaults = UserDefaults(suiteName: suiteName)!
            defer { defaults.removePersistentDomain(forName: suiteName) }

            let platformIdentifier = "aero-1234"
            let store = DevicePickerSelectionStore(defaults: defaults)
            store.save(platformIdentifier: platformIdentifier, displayName: "NF2557")
            let row = aeroAdvertisementPickerRow(platformIdentifier: platformIdentifier)
            let otherWheel = aeroAdvertisementPickerRow(platformIdentifier: "another-wheel")
            XCTAssertTrue(row.isProbeRecommended)
            let driver = SessionDriverSpy(
                rows: alreadyDiscovered ? [otherWheel, row] : [otherWheel],
                notifyBluetoothRestorationOnStart: false)
            let model = CutoutAppModel(
                core: driver,
                selectedDeviceStore: store,
                rideSessionMarkerStore: RideSessionMarkerStore(defaults: defaults))

            model.start()
            XCTAssertTrue(driver.pairedPlatformIdentifiers.isEmpty)
            driver.onBluetoothRestorationResolved?(nil)
            if !alreadyDiscovered {
                XCTAssertTrue(driver.pairedPlatformIdentifiers.isEmpty)
            }
            let scan = DevicePickerScanState(status: .scanning, rows: [otherWheel, row])
            driver.onScanStateChange?(scan)
            driver.onScanStateChange?(scan)

            XCTAssertEqual(driver.pairedPlatformIdentifiers, [platformIdentifier])
            XCTAssertTrue(driver.probedPlatformIdentifiers.isEmpty)
        }
    }

    @MainActor
    func testSavedAeroAutoConnectsWhenScanSnapshotPrecedesScanningPhase() {
        let suiteName = "CutoutAppModelTests.autoProbeOrdering.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = DevicePickerSelectionStore(defaults: defaults)
        let row = aeroAdvertisementPickerRow(platformIdentifier: "aero-1234")
        store.save(platformIdentifier: row.id, displayName: "NF2557")
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(
            core: driver, selectedDeviceStore: store,
            rideSessionMarkerStore: RideSessionMarkerStore(defaults: defaults))
        model.start()

        driver.emitPhase(.bluetoothUnavailable(rawState: 4))
        let scan = DevicePickerScanState(status: .scanning, rows: [row])
        // The real powered-on callback publishes its scan snapshot before its phase.
        driver.onScanStateChange?(scan)
        XCTAssertTrue(driver.pairedPlatformIdentifiers.isEmpty)
        driver.emitPhase(.scanning)

        XCTAssertEqual(driver.pairedPlatformIdentifiers, [row.id])
        driver.onScanStateChange?(scan)
        driver.emitPhase(.scanning)
        XCTAssertEqual(driver.pairedPlatformIdentifiers, [row.id])
    }

    @MainActor
    func testSavedAeroStaysDisconnectedAfterExplicitDisconnectOrForget() async {
        for forget in [false, true] {
            let suiteName = "CutoutAppModelTests.autoProbeDisconnect.\(UUID().uuidString)"
            let defaults = UserDefaults(suiteName: suiteName)!
            defer { defaults.removePersistentDomain(forName: suiteName) }
            let store = DevicePickerSelectionStore(defaults: defaults)
            let row = aeroAdvertisementPickerRow(platformIdentifier: "aero-1234")
            store.save(platformIdentifier: row.id, displayName: "NF2557")
            let driver = SessionDriverSpy(rows: [row])
            let model = CutoutAppModel(
                core: driver, selectedDeviceStore: store,
                rideSessionMarkerStore: RideSessionMarkerStore(defaults: defaults))
            model.start()
            XCTAssertEqual(driver.pairedPlatformIdentifiers, [row.id])

            if forget {
                await model.forgetSavedDevice()
            } else {
                let disconnected = await model.disconnectTransport()
                XCTAssertTrue(disconnected)
            }
            driver.emitPhase(.bluetoothUnavailable(rawState: 4))
            driver.onScanStateChange?(DevicePickerScanState(status: .scanning, rows: [row]))
            driver.emitPhase(.scanning)

            XCTAssertEqual(driver.pairedPlatformIdentifiers, [row.id])
            XCTAssertEqual(store.platformIdentifier, forget ? nil : row.id)
        }
    }

    @MainActor
    func testProtocolDetectionPickerActionUsesTheUnifiedPairEntryPoint() {
        let suiteName = "CutoutAppModelTests.rejectedPickerAction"
        let defaults = UserDefaults(suiteName: suiteName)!
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let driver = SessionDriverSpy(
            rows: [
                DevicePickerRow(
                    id: "vesc-1234",
                    title: "VESC",
                    subtitle: "VESC Onewheel",
                    detail: "Device 1234",
                    state: DevicePickerRowState(action: .use),
                    symbolName: "circle.hexagongrid.circle",
                    connectionRoute: nil, protocolFamily: .vesc
                )
            ],
            pairingSucceeds: false
        )
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults)
        )
        model.start()

        XCTAssertFalse(model.pair(platformIdentifier: "vesc-1234"))
        XCTAssertEqual(driver.pairedPlatformIdentifiers, ["vesc-1234"])
        XCTAssertEqual(model.phase, .scanning)
        XCTAssertEqual(model.connectionState, .picker)
        XCTAssertEqual(model.devicePickerScanState?.statusText, "Device is no longer available")
        let presentation = DevicePickerConnectionPresentation(
            scanState: model.devicePickerScanState,
            phase: model.phase
        )
        XCTAssertEqual(presentation.title, "Device is no longer available")
        XCTAssertFalse(presentation.showsActivity)
    }

    @MainActor
    func testNonSupportedPickerRowCannotStartTheConnection() {
        let driver = SessionDriverSpy(
            rows: [
                DevicePickerRow(
                    id: "probe-1234",
                    title: "Probe first",
                    subtitle: "Unknown device",
                    detail: "Device 1234",
                    state: DevicePickerRowState(action: .probe),
                    symbolName: "questionmark.circle"
                )
            ]
        )
        let model = CutoutAppModel(core: driver)
        model.start()

        XCTAssertTrue(model.pair(platformIdentifier: "probe-1234"))
        XCTAssertEqual(driver.pairedPlatformIdentifiers, ["probe-1234"])
    }

    @MainActor
    func testProbePickerActionUsesTheProbeOperationInsteadOfRecordOnly() {
        let row = DevicePickerRow(
            id: "probe-1234",
            title: "Probe first",
            subtitle: "Unknown electric unicycle",
            detail: "Device 1234",
            state: DevicePickerRowState(action: .probe),
            symbolName: "questionmark.circle"
        )
        let driver = SessionDriverSpy(rows: [row])
        let model = CutoutAppModel(core: driver)
        model.start()

        XCTAssertTrue(model.pair(platformIdentifier: row.id))
        XCTAssertEqual(driver.pairedPlatformIdentifiers, [row.id])
        XCTAssertTrue(driver.probedPlatformIdentifiers.isEmpty)
        XCTAssertTrue(driver.recordedPlatformIdentifiers.isEmpty)
    }

    @MainActor
    func testManualPickerRowKeepsItsTypedStatusInOneAccessibleElement() {
        let row = DevicePickerRow(
            id: "manual-1234",
            title: "Add device later",
            subtitle: "Manual entry",
            detail: "Device 1234",
            state: .manual(action: "Later"),
            symbolName: "plus.circle"
        )
        let view = ManualPickerRow(row: row)

        XCTAssertEqual(view.accessibilityLabelText, row.title)
        XCTAssertEqual(view.accessibilityValueText, row.state.actionTitle)
    }

    @MainActor
    func testDisconnectKeepsSavedDeviceUntilExplicitForget() async {
        let store = DevicePickerSelectionStore()
        store.save(platformIdentifier: "saved-device")
        defer { clear(store) }
        let model = CutoutAppModel(
            core: SessionDriverSpy(rows: []),
            selectedDeviceStore: store
        )

        let disconnected = await model.disconnectTransport()
        XCTAssertTrue(disconnected)

        XCTAssertEqual(store.platformIdentifier, "saved-device")

        await model.forgetSavedDevice()

        XCTAssertNil(store.platformIdentifier)
    }

    @MainActor
    func testExplicitRetryAfterFailureReturnsToLive() throws {
        let fixture = CutoutUITestSessionFixture.euc
        let driver = SessionDriverSpy(rows: [fixture.candidate.pickerRow])
        let model = CutoutAppModel(core: driver)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        let selection = try XCTUnwrap(model.connectionState.selection)

        // An explicit retry is new progress, unlike unsolicited late phases.
        driver.emitPhase(.failed(.serviceDiscoveryFailed("connection lost")))
        driver.emitPhase(.discoveringServices)
        let retry = SessionConnectionRetry(
            platformIdentifier: selection.platformIdentifier,
            attempt: 1,
            deadline: MonotonicMilliseconds(1_200),
            failure: .connectFailed("connection lost")
        )
        driver.onReconnectScheduled?(retry)
        XCTAssertEqual(model.connectionState, .retrying(selection, retry: retry))
        XCTAssertEqual(model.phase, .discoveringServices)
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        XCTAssertEqual(model.phase, .live)
        XCTAssertEqual(model.connectionState, .connected(selection))
    }

    @MainActor
    func testConnectionFailureKeepsTheRememberedDeviceAndIgnoresLateConnectionCallbacks() {
        let row = DevicePickerRow(
            id: "vesc-1234",
            title: "VESC",
            subtitle: "VESC Onewheel",
            detail: "Device 1234",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: nil, protocolFamily: .vesc
        )
        let store = DevicePickerSelectionStore()
        clear(store)
        defer { clear(store) }
        let driver = SessionDriverSpy(rows: [row])
        let model = CutoutAppModel(core: driver)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: row.id))

        driver.emitPhase(.failed(.connectFailed("timed out")))

        XCTAssertEqual(store.platformIdentifier, row.id)
        XCTAssertTrue(model.hasSavedDevice)
        XCTAssertEqual(model.phase, .failed(.connectFailed("timed out")))
        XCTAssertEqual(
            model.connectionState,
            .failed(
                ConnectionSelection(
                    platformIdentifier: row.id,
                    title: row.title,
                    route: nil, protocolFamily: .vesc
                ),
                .connectFailed("timed out")
            )
        )

        driver.onReconnectScheduled?(
            SessionConnectionRetry(
                platformIdentifier: "other-device",
                attempt: 2,
                deadline: MonotonicMilliseconds(800),
                failure: .connectFailed("timed out")
            )
        )

        XCTAssertEqual(
            model.connectionState,
            .failed(
                ConnectionSelection(
                    platformIdentifier: row.id,
                    title: row.title,
                    route: nil, protocolFamily: .vesc
                ),
                .connectFailed("timed out")
            )
        )

        driver.emitPhase(.discoveringServices)
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)

        XCTAssertEqual(model.phase, .failed(.connectFailed("timed out")))
        XCTAssertEqual(
            model.connectionState,
            .failed(
                ConnectionSelection(
                    platformIdentifier: row.id,
                    title: row.title,
                    route: nil, protocolFamily: .vesc
                ),
                .connectFailed("timed out")
            )
        )
    }

    @MainActor
    func testGenericConnectionProgressDoesNotInventARetryAttempt() {
        let row = DevicePickerRow(
            id: "vesc-1234",
            title: "VESC",
            subtitle: "VESC Onewheel",
            detail: "Device 1234",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: nil, protocolFamily: .vesc
        )
        let driver = SessionDriverSpy(rows: [row])
        let model = CutoutAppModel(core: driver)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: row.id))
        driver.emitPhase(.live)

        XCTAssertEqual(
            model.connectionState,
            .connecting(
                ConnectionSelection(
                    platformIdentifier: row.id,
                    title: row.title,
                    route: nil, protocolFamily: .vesc
                ),
                phase: .discoveringServices
            )
        )
        XCTAssertEqual(model.phase, .discoveringServices)

        driver.emitPhase(.discoveringServices)

        XCTAssertEqual(
            model.connectionState,
            .connecting(
                ConnectionSelection(
                    platformIdentifier: row.id,
                    title: row.title,
                    route: nil, protocolFamily: .vesc
                ),
                phase: .discoveringServices
            )
        )
        XCTAssertEqual(model.connectionStatusText, SessionConnectionPhase.discoveringServices.displayText)
        XCTAssertEqual(model.connectionState.navigationIntent(isRecordOnlyCapture: false), .stay)

        let retry = SessionConnectionRetry(
            platformIdentifier: row.id,
            attempt: 2,
            deadline: MonotonicMilliseconds(800),
            failure: .connectFailed("timed out")
        )
        driver.onReconnectScheduled?(retry)

        XCTAssertEqual(
            model.connectionState,
            .retrying(
                ConnectionSelection(
                    platformIdentifier: row.id,
                    title: row.title,
                    route: nil, protocolFamily: .vesc
                ),
                retry: retry
            )
        )
        XCTAssertEqual(model.connectionStatusText, "Retrying connection…")

        driver.emitPhase(.live)

        XCTAssertEqual(
            model.connectionState,
            .retrying(
                ConnectionSelection(
                    platformIdentifier: row.id,
                    title: row.title,
                    route: nil, protocolFamily: .vesc
                ),
                retry: retry
            )
        )
        XCTAssertEqual(model.phase, .discoveringServices)

        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        XCTAssertEqual(model.connectionState.navigationIntent(isRecordOnlyCapture: false), .openRide(nil))

        driver.onReconnectScheduled?(retry)

        XCTAssertEqual(
            model.connectionState,
            .retrying(
                ConnectionSelection(
                    platformIdentifier: row.id,
                    title: row.title,
                    route: nil, protocolFamily: .vesc
                ),
                retry: retry
            )
        )
        XCTAssertEqual(model.connectionStatusText, "Retrying connection…")

        driver.emitPhase(.failed(.connectFailed("timed out")))
        XCTAssertEqual(model.connectionState.navigationIntent(isRecordOnlyCapture: false), .returnToPicker)
    }

    @MainActor
    func testBluetoothLossCannotLeaveRideConnected() {
        let row = DevicePickerRow(
            id: "vesc-1234",
            title: "VESC",
            subtitle: "VESC Onewheel",
            detail: "Device 1234",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: nil, protocolFamily: .vesc
        )
        for phase in [
            SessionConnectionPhase.bluetoothPermissionDenied,
            .bluetoothUnavailable(rawState: 4),
        ] {
            let driver = SessionDriverSpy(rows: [row])
            let defaults = UserDefaults(suiteName: "CutoutAppModelTests.bluetoothLoss")!
            defaults.removePersistentDomain(forName: "CutoutAppModelTests.bluetoothLoss")
            let model = CutoutAppModel(
                core: driver,
                selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults)
            )
            model.start()
            XCTAssertTrue(model.pair(platformIdentifier: row.id))
            driver.emitPhase(.subscribing)
            driver.emitPhase(.live)
            XCTAssertEqual(
                model.connectionState.navigationIntent(isRecordOnlyCapture: false),
                .openRide(nil)
            )

            driver.emitPhase(phase)

            XCTAssertEqual(model.phase, phase)
            XCTAssertEqual(model.connectionState, .picker)
            XCTAssertEqual(
                model.connectionState.navigationIntent(isRecordOnlyCapture: false),
                .returnToPicker
            )
            defaults.removePersistentDomain(forName: "CutoutAppModelTests.bluetoothLoss")
        }
    }

    @MainActor
    func testLateRetryCannotOverwriteADifferentSelectedDevice() {
        let vesc = DevicePickerRow(
            id: "vesc-1234",
            title: "VESC",
            subtitle: "VESC Onewheel",
            detail: "Device 1234",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: nil, protocolFamily: .vesc
        )
        let euc = DevicePickerRow(
            id: "euc-5678",
            title: "EUC",
            subtitle: "Electric unicycle",
            detail: "Device 5678",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: .electricUnicycle
        )
        let driver = SessionDriverSpy(rows: [vesc, euc])
        let model = CutoutAppModel(core: driver)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: vesc.id))
        XCTAssertTrue(model.pair(platformIdentifier: euc.id))

        driver.onReconnectScheduled?(
            SessionConnectionRetry(
                platformIdentifier: vesc.id,
                attempt: 1,
                deadline: MonotonicMilliseconds(0),
                failure: .connectFailed("timed out")
            )
        )

        XCTAssertEqual(
            model.connectionState,
            .connecting(
                ConnectionSelection(
                    platformIdentifier: euc.id,
                    title: euc.title,
                    route: .electricUnicycle
                ),
                phase: .discoveringServices
            )
        )
    }

    @MainActor
    func testRecordOnlyCaptureKeepsTheRememberedDevice() {
        let store = DevicePickerSelectionStore()
        store.save(platformIdentifier: "saved-device")
        defer { clear(store) }
        let model = CutoutAppModel(core: SessionDriverSpy(rows: []))

        XCTAssertTrue(model.recordOnly(platformIdentifier: "unknown-device", deviceKind: "Unknown device"))

        XCTAssertEqual(store.platformIdentifier, "saved-device")
        XCTAssertTrue(model.hasSavedDevice)
        XCTAssertEqual(model.connectionState.navigationIntent(isRecordOnlyCapture: true), .openCapture)
    }

    @MainActor
    func testUnresolvedProtocolConnectionReturnsToPickerInsteadOfEnteringCapture() {
        let row = DevicePickerRow(
            id: "unknown-1234",
            title: "Unknown PEV",
            subtitle: "Protocol detection required",
            detail: "Device 1234",
            state: DevicePickerRowState(action: .probe),
            symbolName: "questionmark.circle"
        )
        let driver = SessionDriverSpy(rows: [row])
        let model = CutoutAppModel(core: driver)
        model.start()

        XCTAssertTrue(model.pair(platformIdentifier: row.id))
        driver.isRecordOnlyConnection = true
        driver.emitPhase(.live)

        XCTAssertFalse(model.isRecordOnlyCapture)
        XCTAssertNil(model.capture.deviceKind)
        XCTAssertEqual(
            model.connectionState,
            .failed(
                ConnectionSelection(
                    platformIdentifier: row.id,
                    title: row.title,
                    route: nil
                ),
                .identificationFailed(.timedOut)
            )
        )
        XCTAssertEqual(driver.disconnectCount, 1)
        XCTAssertEqual(model.connectionState.navigationIntent(isRecordOnlyCapture: false), .returnToPicker)
    }

    @MainActor
    func testPickerCannotReplaceAnExplicitCaptureAfterLeavingDiagnostics() {
        let row = DevicePickerRow(
            id: "wheel-a", title: "Begode Falcon", subtitle: "", detail: "",
            state: .supported(action: "Connect"), symbolName: "circle"
        )
        let driver = SessionDriverSpy(rows: [row])
        let model = CutoutAppModel(core: driver)
        model.start()
        XCTAssertTrue(model.recordOnly(platformIdentifier: row.id, deviceKind: ""))
        let generation = CaptureGeneration(rawValue: 1)
        let url = URL(fileURLWithPath: "/tmp/manual-capture.jsonl")
        driver.emitCaptureEvent(.started(generation: generation, fileURL: url))

        XCTAssertFalse(model.pair(platformIdentifier: row.id))
        XCTAssertTrue(driver.pairedPlatformIdentifiers.isEmpty)
        XCTAssertEqual(model.capture.activeGeneration, generation)
        XCTAssertTrue(model.isRecordOnlyCapture)
        XCTAssertEqual(model.capture.fileName, url.lastPathComponent)
    }

    @MainActor
    func testUnsolicitedCurrentCaptureTerminationRetiresRecordOnlyMode() {
        let generation = CaptureGeneration(rawValue: 1)
        let url = URL(fileURLWithPath: "/tmp/manual-capture.jsonl")
        for terminal in [CaptureEvent.finished(generation: generation, fileURL: url), .failed(generation: generation)] {
            let driver = SessionDriverSpy(rows: [])
            let model = CutoutAppModel(core: driver)
            XCTAssertTrue(model.recordOnly(platformIdentifier: "wheel-a", deviceKind: ""))
            driver.emitCaptureEvent(.started(generation: generation, fileURL: url))
            driver.emitCaptureEvent(terminal)

            XCTAssertNil(model.capture.activeGeneration)
            XCTAssertFalse(model.isRecordOnlyCapture)
            XCTAssertEqual(model.capture.completed.count, 1)
            XCTAssertTrue(model.recordOnly(platformIdentifier: "wheel-a", deviceKind: ""))
        }
    }

    @MainActor
    func testProgressCannotClearAFailedSaveOrCloseRetryAdmission() async {
        let driver = SessionDriverSpy(rows: [], flushSucceeds: false)
        let model = CutoutAppModel(core: driver)
        XCTAssertTrue(model.recordOnly(platformIdentifier: "wheel-a", deviceKind: ""))
        let generation = CaptureGeneration(rawValue: 1)
        driver.emitCaptureEvent(
            .started(generation: generation, fileURL: URL(fileURLWithPath: "/tmp/manual-capture.jsonl")))
        let saved = await model.capture.finish()
        XCTAssertFalse(saved)
        for tick in 1...3 {
            driver.emitCaptureEvent(
                .progress(
                    generation: generation,
                    CaptureProgress(
                        elapsedMilliseconds: UInt64(tick * 1_000), notificationCount: UInt64(tick),
                        fileSizeBytes: 128, queuedMessageCount: 0,
                        writerError: tick == 2 ? "disk full" : nil,
                        writerFailed: tick == 2
                    )))
            XCTAssertEqual(model.capture.status, .failed)
            XCTAssertEqual(model.capture.recordingSummary, localizedAppText("captures.save_failed"))
            XCTAssertFalse(model.capture.isFinishing)
            XCTAssertEqual(model.capture.activeGeneration, generation)
        }
        let retried = await model.capture.finish()
        XCTAssertFalse(retried)
        XCTAssertEqual(driver.flushCaptureCount, 2)
        XCTAssertEqual(driver.disconnectCount, 0)
    }

    @MainActor
    func testProductionWriterStartFailureDoesNotEnterRecordingFlow() async throws {
        let fixture = CutoutUITestSessionFixture.unknownDevice
        let core = CutoutSessionCore(testScript: fixture.testScript)
        let blockedDirectory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try Data("not a directory".utf8).write(to: blockedDirectory)
        defer { try? FileManager.default.removeItem(at: blockedDirectory) }
        core.captureDirectoryForTesting = blockedDirectory
        let model = CutoutAppModel(core: core)
        let failed = expectation(description: "startup error reaches presentation")
        core.onCaptureEvent = { event in
            model.applyCaptureEvent(event)
            if case .started = event { XCTFail("no writer exists") }
            if case .failed = event { failed.fulfill() }
        }
        // This is the Boolean consumed by the setup sheet before dismissal/navigation.
        XCTAssertFalse(model.recordOnly(platformIdentifier: fixture.candidate.platformIdentifier, deviceKind: ""))
        await fulfillment(of: [failed], timeout: 2)
        XCTAssertEqual(model.capture.status, .failed)
        XCTAssertNil(model.capture.activeGeneration)
        XCTAssertFalse(model.isRecordOnlyCapture)
        XCTAssertFalse(core.isRecordOnlyConnection)
        XCTAssertTrue(model.capture.lifecycle.canStart)
        XCTAssertTrue(model.capture.completed.isEmpty)
    }

    @MainActor
    func testRecordOnlyLabelNeverSelectsAProtocolModel() {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)

        XCTAssertTrue(model.recordOnly(platformIdentifier: "unknown-device", deviceKind: "EUC falcon"))
        XCTAssertEqual(driver.recordedPlatformIdentifiers, ["unknown-device"])
        XCTAssertTrue(driver.pairedPlatformIdentifiers.isEmpty)
        XCTAssertTrue(model.isRecordOnlyCapture)
        XCTAssertEqual(CutoutModelHint(deviceKind: "NOSFET Aero"), .unknown)
    }

    @MainActor
    func testFinishCaptureFlushesOnceBeforeDisconnecting() async {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)

        XCTAssertTrue(model.recordOnly(platformIdentifier: "unknown-device", deviceKind: "Unknown device"))
        let firstFinishSucceeded = await model.capture.finish()
        let secondFinishSucceeded = await model.capture.finish()
        XCTAssertTrue(firstFinishSucceeded)
        XCTAssertFalse(secondFinishSucceeded)

        XCTAssertEqual(driver.flushCaptureCount, 1)
        XCTAssertEqual(driver.disconnectCount, 1)
    }

    @MainActor
    func testCaptureFinishOutlivesAppModelShutdown() async throws {
        let driver = SessionDriverSpy(rows: [])
        var model: CutoutAppModel? = CutoutAppModel(core: driver)
        weak let weakModel = model
        XCTAssertTrue(model?.recordOnly(platformIdentifier: "wheel-a", deviceKind: "") == true)
        let capture = try XCTUnwrap(model?.capture)
        let flushEntered = expectation(description: "capture finish owns the suspended flush")
        var releaseFlush: CheckedContinuation<Void, Never>?
        driver.duringFlushAwait = {
            flushEntered.fulfill()
            await withCheckedContinuation { releaseFlush = $0 }
        }

        let finishWaiter = Task { @MainActor in await capture.finish() }
        await fulfillment(of: [flushEntered], timeout: 2)
        model = nil

        XCTAssertNil(weakModel)
        XCTAssertTrue(capture.isFinishing)
        XCTAssertEqual(driver.flushCaptureCount, 1)
        releaseFlush?.resume()
        let finishSucceeded = await finishWaiter.value

        XCTAssertTrue(finishSucceeded)
        XCTAssertEqual(driver.disconnectCount, 1)
        driver.duringFlushAwait = nil
    }

    @MainActor
    func testOldFlushCannotDisconnectANewCapture() async {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        XCTAssertTrue(model.recordOnly(platformIdentifier: "first", deviceKind: "First"))
        model.deliverCaptureEvent(.started(generation: .init(rawValue: 1), fileURL: URL(fileURLWithPath: "/tmp/first")))
        driver.duringFlush = {
            model.deliverCaptureEvent(
                .started(generation: .init(rawValue: 2), fileURL: URL(fileURLWithPath: "/tmp/second")))
        }
        let accepted = await model.capture.finish()
        XCTAssertFalse(accepted)
        XCTAssertEqual(driver.disconnectCount, 0)
        XCTAssertEqual(model.capture.activeGeneration, .init(rawValue: 2))
        XCTAssertFalse(model.capture.isFinishing)
    }

    @MainActor
    func testCaptureFinishDoesNotDisconnectAnOrdinaryRide() async {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        model.deliverCaptureEvent(.started(fileURL: URL(fileURLWithPath: "/tmp/automatic")))
        let accepted = await model.capture.finish()
        XCTAssertFalse(accepted)
        XCTAssertEqual(driver.disconnectCount, 0)
        XCTAssertEqual(driver.flushCaptureCount, 0)
    }

    @MainActor
    func testFinishCaptureKeepsTheCaptureRouteWhenWriterFlushFails() async {
        let driver = SessionDriverSpy(rows: [], flushSucceeds: false)
        let model = CutoutAppModel(core: driver)

        XCTAssertTrue(model.recordOnly(platformIdentifier: "unknown-device", deviceKind: "Unknown device"))
        let finishSucceeded = await model.capture.finish()
        XCTAssertFalse(finishSucceeded)

        XCTAssertEqual(driver.flushCaptureCount, 1)
        XCTAssertEqual(driver.disconnectCount, 0)
        XCTAssertEqual(model.capture.status, .failed)
    }

    @MainActor
    func testSceneBackgroundExecutesRustRequestedCaptureFlushOncePerTransition() async {
        let fixture = CutoutUITestSessionFixture.vesc
        let driver = SessionDriverSpy(rows: [fixture.candidate.pickerRow])
        let model = CutoutAppModel(core: driver, liveActivityManager: FailingLiveActivityManager(error: nil))
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        driver.onDisplayStateChange?(
            RideDisplayState(
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(100),
                    speed: Speed(value: 8_000),
                    operatingState: .riding
                )
            )
        )
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        for _ in 0..<20 {
            if driver.rideSessionStateHandle.rideSessionSnapshot().phase == .active { break }
            await Task.yield()
        }

        model.appDidEnterBackground()
        for _ in 0..<20 {
            if driver.flushCaptureCount == 1 { break }
            await Task.yield()
        }
        model.appDidEnterBackground()
        for _ in 0..<5 { await Task.yield() }

        XCTAssertEqual(driver.flushCaptureCount, 1)
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().appPresence, .background)

        model.appDidBecomeActive()
        for _ in 0..<20 {
            if driver.rideSessionStateHandle.rideSessionSnapshot().appPresence == .foreground { break }
            await Task.yield()
        }
        model.appDidEnterBackground()
        for _ in 0..<20 {
            if driver.flushCaptureCount == 2 { break }
            await Task.yield()
        }

        XCTAssertEqual(driver.flushCaptureCount, 2)
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().appPresence, .background)
    }

    @MainActor
    func testRecordOnlyCaptureStillFlushesWhenTheAppEntersBackground() async {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        XCTAssertTrue(model.recordOnly(platformIdentifier: "unknown-device", deviceKind: "Unknown device"))

        model.appDidEnterBackground()
        for _ in 0..<20 {
            if driver.flushCaptureCount == 1 { break }
            await Task.yield()
        }

        XCTAssertEqual(driver.flushCaptureCount, 1)
    }

    func testUITestFixtureMarksCaptureFinalizationFailure() {
        XCTAssertFalse(CutoutUITestSessionFixture.unknownDeviceFinishFailure.flushCaptureSucceeds)
    }

    @MainActor
    func testDisconnectIgnoresLateConnectionCallbacks() async {
        let row = DevicePickerRow(
            id: "vesc-1234",
            title: "VESC",
            subtitle: "VESC Onewheel",
            detail: "Device 1234",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: nil, protocolFamily: .vesc
        )
        let driver = SessionDriverSpy(rows: [row])
        driver.protocolIdentityCandidate = DevicePickerDiscoveryCandidate(
            platformIdentifier: row.id,
            displayName: row.title,
            productCategory: row.subtitle,
            evidence: "advertisement",
            detail: row.detail,
            support: .supported(connectionRoute: nil, electricUnicycleModel: nil),
            symbolName: row.symbolName,
            protocolFamily: .vesc
        )
        let model = CutoutAppModel(core: driver)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: row.id))

        let disconnected = await model.disconnectTransport()
        XCTAssertTrue(disconnected)
        XCTAssertEqual(model.phase, .scanning)
        driver.emitPhase(.scanning)
        driver.emitPhase(.discoveringServices)
        driver.onReconnectScheduled?(
            SessionConnectionRetry(
                platformIdentifier: row.id,
                attempt: 1,
                deadline: MonotonicMilliseconds(0),
                failure: .connectFailed("timed out")
            )
        )
        driver.emitPhase(.live)
        driver.emitPhase(.failed(.connectFailed("timed out")))

        XCTAssertEqual(model.phase, .scanning)
        XCTAssertNil(model.selectedRideTitle)
        XCTAssertNil(model.selectedConnectionRoute)
    }

    @MainActor
    func testDisconnectDoesNotTearDownWhenRideCheckpointFails() async {
        let row = DevicePickerRow(
            id: "disconnect-pause-failure",
            title: "Test wheel",
            subtitle: "VESC Onewheel",
            detail: "Device 1234",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: nil, protocolFamily: .vesc
        )
        let driver = SessionDriverSpy(rows: [row])
        driver.disconnectPreparation = { throw MobileRideMapError.storageError("disk unavailable") }
        let model = CutoutAppModel(core: driver)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: row.id))
        let phaseBeforeDisconnect = model.phase

        let disconnected = await model.disconnectTransport()
        XCTAssertFalse(disconnected)

        XCTAssertEqual(driver.disconnectPreparationCount, 1)
        XCTAssertEqual(driver.disconnectCount, 0)
        XCTAssertEqual(model.phase, phaseBeforeDisconnect)
        XCTAssertEqual(model.rideMapCheckpointError, .storageError("disk unavailable"))
    }

    @MainActor
    func testFailedDisconnectRetainsQueuedPhoneDriveNeutralForTheLiveAttempt() async throws {
        try await withActivePhoneDrive { state, token, generation, driver, model in
            let pressed = try XCTUnwrap(
                state.observePhoneDriveContactsAt(
                    token: token, generation: generation,
                    contacts: .single(contactId: 1, region: .throttle),
                    observedAtMs: 3_001, monotonicMs: 3_001
                )?.result.outputs.first { $0.phoneDrive != nil })
            let setpoint = try XCTUnwrap(pressed.phoneDrive)
            XCTAssertTrue(
                state.markPhoneDriveTransport(token: token, write: setpoint, status: .submitted, monotonicMs: 3_001))
            _ = state.cancelPhoneDriveAt(reason: .touchCancelled, monotonicMs: 3_002)
            let output = try XCTUnwrap(
                state.tickPhoneDrive(token: token, monotonicMs: 3_002, canSubmit: true)?
                    .result.outputs.first { $0.phoneDrive != nil })
            let neutral = try XCTUnwrap(output.phoneDrive)
            XCTAssertEqual(neutral.kind, .release)
            XCTAssertEqual(neutral.submitBeforeMs, 3_052)
            XCTAssertEqual(output.bytes, Data([2, 5, 6, 0, 0, 0, 0, 0xcd, 0x85, 3]))
            XCTAssertTrue(
                state.markPhoneDriveTransport(token: token, write: neutral, status: .queued, monotonicMs: 3_002))
            driver.nowValue = 3_003
            driver.disconnectPreparation = { throw MobileRideMapError.storageError("disk unavailable") }

            let disconnected = await model.disconnectTransport()

            XCTAssertFalse(disconnected)
            XCTAssertEqual(driver.disconnectCount, 0)
            XCTAssertTrue(state.connectionAttemptIsCurrent(token: token))
            XCTAssertEqual(state.phoneDriveSnapshot().availability, .ready)
            XCTAssertFalse(state.phoneDriveTransportIsCurrent(token: token, write: setpoint, monotonicMs: 3_003))
            XCTAssertTrue(
                state.phoneDriveTransportIsCurrent(token: token, write: neutral, monotonicMs: 3_051),
                "A failed checkpoint must preserve the queued neutral until its original deadline")
            XCTAssertFalse(state.phoneDriveTransportIsCurrent(token: token, write: neutral, monotonicMs: 3_052))
            XCTAssertTrue(
                state.markPhoneDriveTransport(token: token, write: neutral, status: .submitted, monotonicMs: 3_003))
        }
    }

    @MainActor
    func testDisconnectPreparesPhoneDriveNeutralBeforeRideCheckpointCompletes() async throws {
        try await withActivePhoneDrive { state, token, generation, driver, model in
            let pressed = try XCTUnwrap(
                state.observePhoneDriveContactsAt(
                    token: token, generation: generation,
                    contacts: .single(contactId: 1, region: .throttle),
                    observedAtMs: 3_001, monotonicMs: 3_001
                )?.result.outputs.first { $0.phoneDrive != nil })
            let setpoint = try XCTUnwrap(pressed.phoneDrive)
            XCTAssertTrue(
                state.markPhoneDriveTransport(token: token, write: setpoint, status: .submitted, monotonicMs: 3_001))
            driver.nowValue = 3_002
            var neutralAtCheckpoint: MobilePhoneDriveWriteDto?
            driver.disconnectPreparation = {
                XCTAssertTrue(state.connectionAttemptIsCurrent(token: token))
                XCTAssertEqual(state.phoneDriveSnapshot().availability, .ready)
                XCTAssertFalse(state.phoneDriveTransportIsCurrent(token: token, write: setpoint, monotonicMs: 3_002))
                let output = try XCTUnwrap(
                    state.tickPhoneDrive(token: token, monotonicMs: 3_002, canSubmit: true)?
                        .result.outputs.first { $0.phoneDrive != nil },
                    "The live connection needs neutral while disconnect checkpointing is still pending")
                let neutral = try XCTUnwrap(output.phoneDrive)
                XCTAssertEqual(neutral.kind, .release)
                XCTAssertEqual(output.bytes, Data([2, 5, 6, 0, 0, 0, 0, 0xcd, 0x85, 3]))
                neutralAtCheckpoint = neutral
                throw MobileRideMapError.storageError("disk unavailable")
            }

            let disconnected = await model.disconnectTransport()

            XCTAssertFalse(disconnected)
            XCTAssertEqual(driver.disconnectCount, 0)
            let neutral = try XCTUnwrap(neutralAtCheckpoint)
            XCTAssertTrue(state.phoneDriveTransportIsCurrent(token: token, write: neutral, monotonicMs: 3_003))
        }
    }

    @MainActor
    func testFailedDisconnectPreservesPhoneDriveControllerFaultRefusal() async throws {
        try await withActivePhoneDrive { state, token, _, driver, model in
            // COMM_GET_VALUES_SELECTIVE with only the current fault-code field: ABS_OVER_CURRENT (4).
            let faultFrame = Data([2, 6, 50, 0, 0, 128, 0, 4, 223, 18, 3])
            let fault = try XCTUnwrap(
                state.ingestDeviceSession(
                    token: token,
                    input: MobileSessionInputDto(
                        kind: .notification, monotonicMs: .init(milliseconds: 3_001), maxWriteLen: nil,
                        channel: BluetoothUuid.vescNordicUartNotify.bytes, bytes: faultFrame)))
            XCTAssertTrue(
                fault.result.outputs.contains { output in
                    output.rawTelemetry?.fields.contains { $0.id == 0x8004 && $0.value == 4 } == true
                })
            let initialGeneration = try XCTUnwrap(state.phoneDriveSnapshot().generation)
            XCTAssertThrowsError(
                try state.activatePhoneDrive(
                    token: token, expectedInputGeneration: initialGeneration, monotonicMs: 3_001)
            ) { error in
                XCTAssertEqual(error as? MobilePhoneControlError, .Activation(reason: .controllerFault))
            }
            driver.nowValue = 3_002
            driver.disconnectPreparation = { throw MobileRideMapError.storageError("disk unavailable") }

            let disconnected = await model.disconnectTransport()

            XCTAssertFalse(disconnected)
            XCTAssertEqual(driver.disconnectCount, 0)
            XCTAssertTrue(state.connectionAttemptIsCurrent(token: token))
            let generation = try XCTUnwrap(state.phoneDriveSnapshot().generation)
            _ = state.observePhoneDriveContactsAt(
                token: token, generation: generation, contacts: .released,
                observedAtMs: 3_003, monotonicMs: 3_003)
            let currentGeneration = try XCTUnwrap(state.phoneDriveSnapshot().generation)
            XCTAssertThrowsError(
                try state.activatePhoneDrive(
                    token: token, expectedInputGeneration: currentGeneration, monotonicMs: 3_003)
            ) { error in
                XCTAssertEqual(error as? MobilePhoneControlError, .Activation(reason: .controllerFault))
            }
        }
    }

    @MainActor
    func testLatePhoneDriveLoadForARefreshesRustProjectionAfterSwitchToB() async throws {
        try await withActivePhoneDrive { state, token, _, driver, _ in
            let gate = PhoneDriveOperationGate()
            let model = PhoneDriveModel(
                core: driver,
                loadPreferences: { state, token in
                    let loaded = try await Task.detached {
                        try state.loadPhoneDrivePreferences(token: token)
                    }.value
                    await gate.pause()
                    return loaded
                })
            XCTAssertTrue(model.presentSettings(for: token))

            let load = Task { await model.loadSettings() }
            await gate.waitUntilEntered()
            XCTAssertTrue(model.settingsBusy)

            let replacement = try XCTUnwrap(
                state.beginConnectionAttempt(platformIdentifier: "replacement-board", nowMs: 20_000).token)
            XCTAssertNotEqual(token.generation, replacement.generation)
            model.refresh()
            await gate.release()
            await load.value

            XCTAssertFalse(model.settingsLoaded)
            XCTAssertFalse(model.settingsError)
            XCTAssertFalse(model.settingsBusy)
            XCTAssertEqual(model.snapshot.mode, .disabled)
            XCTAssertEqual(model.snapshot.limits.throttleMilliamps, 3_000)
            XCTAssertEqual(model.snapshot.limits.brakeMilliamps, 3_000)
        }
    }

    @MainActor
    func testDismissedPhoneDriveLoadIgnoresLateStorageErrorAndClearsBusyState() async throws {
        try await withActivePhoneDrive { state, token, _, driver, _ in
            let gate = PhoneDriveOperationGate()
            let model = PhoneDriveModel(
                core: driver,
                loadPreferences: { state, token in
                    _ = try await Task.detached {
                        try state.loadPhoneDrivePreferences(token: token)
                    }.value
                    await gate.pause()
                    throw NSError(domain: "PhoneDriveTests", code: 1)
                })
            XCTAssertTrue(model.presentSettings(for: token))

            let load = Task { await model.loadSettings() }
            await gate.waitUntilEntered()
            XCTAssertTrue(model.settingsBusy)
            XCTAssertNil(model.dismissSettings())
            XCTAssertFalse(model.settingsBusy)
            await gate.release()
            await load.value

            XCTAssertFalse(model.settingsLoaded)
            XCTAssertFalse(model.settingsError)
            XCTAssertFalse(model.settingsBusy)
            XCTAssertEqual(model.snapshot.deviceIdentity, token.platformIdentifier)
        }
    }

    @MainActor
    func testReopenedPhoneDriveSettingsKeepNewLoadBusyWhenOldLoadCompletes() async throws {
        try await withActivePhoneDrive { state, token, _, driver, _ in
            let oldLoadGate = PhoneDriveOperationGate()
            let newLoadGate = PhoneDriveOperationGate()
            var loadCount = 0
            let model = PhoneDriveModel(
                core: driver,
                loadPreferences: { state, token in
                    let loaded = try await Task.detached {
                        try state.loadPhoneDrivePreferences(token: token)
                    }.value
                    loadCount += 1
                    if loadCount == 1 {
                        await oldLoadGate.pause()
                        throw NSError(domain: "PhoneDriveTests", code: 2)
                    }
                    await newLoadGate.pause()
                    return loaded
                })
            XCTAssertTrue(model.presentSettings(for: token))

            let oldLoad = Task { await model.loadSettings() }
            await oldLoadGate.waitUntilEntered()
            XCTAssertTrue(model.settingsBusy)
            XCTAssertNil(model.dismissSettings())
            XCTAssertTrue(model.presentSettings(for: token))

            let newLoad = Task { await model.loadSettings() }
            await newLoadGate.waitUntilEntered()
            XCTAssertTrue(model.settingsBusy)
            await oldLoadGate.release()
            await oldLoad.value

            XCTAssertTrue(model.settingsBusy)
            XCTAssertFalse(model.settingsError)
            XCTAssertFalse(model.settingsLoaded)
            await newLoadGate.release()
            await newLoad.value

            XCTAssertFalse(model.settingsBusy)
            XCTAssertFalse(model.settingsError)
            XCTAssertTrue(model.settingsLoaded)
        }
    }

    @MainActor
    func testCancelledPhoneDriveSaveCannotQueueActivationAfterItsLateCompletion() async throws {
        try await withActivePhoneDrive { state, token, _, driver, _ in
            let gate = PhoneDriveOperationGate()
            let model = PhoneDriveModel(
                core: driver,
                savePreferences: { state, token, mode, throttle, brake in
                    let saved = try await Task.detached {
                        try state.savePhoneDrivePreferences(
                            token: token, mode: mode,
                            throttleAmpsText: throttle, brakeAmpsText: brake
                        )
                    }.value
                    await gate.pause()
                    return saved
                })
            XCTAssertTrue(model.presentSettings(for: token))
            await model.loadSettings()
            XCTAssertTrue(model.settingsLoaded)
            model.updateSettingsMode(.area)

            let save = Task { await model.saveSettingsAndRequestActivation() }
            await gate.waitUntilEntered()
            XCTAssertTrue(model.settingsBusy)
            model.cancel(.navigation)
            let cancelledProjection = state.phoneDriveSnapshot()
            await gate.release()
            let accepted = await save.value

            XCTAssertNil(accepted)
            XCTAssertNil(model.dismissSettings())
            XCTAssertFalse(model.settingsBusy)
            XCTAssertEqual(model.snapshot.generation, cancelledProjection.generation)
            XCTAssertEqual(model.snapshot.phase, cancelledProjection.phase)
            XCTAssertEqual(model.snapshot.mode, cancelledProjection.mode)
            XCTAssertFalse(model.capturesInput)
        }
    }

    @MainActor
    func testCancellationAfterSaveBeforeDismissalDiscardsQueuedActivation() async throws {
        try await withActivePhoneDrive { state, token, _, driver, _ in
            let model = PhoneDriveModel(core: driver)
            XCTAssertTrue(model.presentSettings(for: token))
            await model.loadSettings()
            XCTAssertTrue(model.settingsLoaded)

            let queuedValue = await model.saveSettingsAndRequestActivation()
            let queued = try XCTUnwrap(queuedValue)
            let requestedGeneration = try XCTUnwrap(model.snapshot.generation)
            model.cancel(.navigation)

            XCTAssertNil(model.dismissSettings())
            XCTAssertFalse(model.capturesInput)
            XCTAssertEqual(model.snapshot.availability, .ready)
            let currentGeneration = try XCTUnwrap(model.snapshot.generation)
            XCTAssertNotEqual(requestedGeneration, currentGeneration)
            _ = state.observePhoneDriveContactsAt(
                token: token, generation: currentGeneration, contacts: .released,
                observedAtMs: 3_002, monotonicMs: 3_002)
            XCTAssertThrowsError(
                try state.activatePhoneDrive(
                    token: token, expectedInputGeneration: requestedGeneration, monotonicMs: 3_003)
            ) { error in
                XCTAssertEqual(
                    error as? MobilePhoneControlError,
                    .Activation(reason: .inputGenerationChanged))
            }
            XCTAssertEqual(state.phoneDriveSnapshot().availability, .ready)
            XCTAssertFalse(model.claimActivationDismissal(queued))
        }
    }

    @MainActor
    func testClaimedActivationReceiptDismissesAndActivatesItsOwnSettingsSheet() async throws {
        try await withActivePhoneDrive { state, token, _, driver, _ in
            let model = PhoneDriveModel(core: driver)
            XCTAssertTrue(model.presentSettings(for: token))
            await model.loadSettings()
            model.updateSettingsMode(.area)
            let requestValue = await model.saveSettingsAndRequestActivation()
            let request = try XCTUnwrap(requestValue)

            XCTAssertTrue(model.claimActivationDismissal(request))
            XCTAssertFalse(model.claimActivationDismissal(request))
            let dismissal = try XCTUnwrap(model.dismissSettings())
            XCTAssertEqual(dismissal.id, request.id)
            driver.nowValue = 3_001
            let releaseOutput = try XCTUnwrap(
                state.tickPhoneDrive(token: token, monotonicMs: 3_001, canSubmit: true)?
                    .result.outputs.first { $0.phoneDrive != nil })
            let neutral = try XCTUnwrap(releaseOutput.phoneDrive)
            XCTAssertEqual(neutral.kind, .release)
            XCTAssertTrue(
                state.markPhoneDriveTransport(
                    token: token, write: neutral, status: .submitted, monotonicMs: 3_001))
            _ = state.observePhoneDriveContactsAt(
                token: token, generation: request.expectedInputGeneration, contacts: .released,
                observedAtMs: 3_001, monotonicMs: 3_001)
            XCTAssertTrue(model.activateAfterSettingsDismissal(dismissal))
            guard case .active = state.phoneDriveSnapshot().availability else {
                XCTFail("the claimed activation receipt should arm its current attempt")
                return
            }
        }
    }

    @MainActor
    func testLateActivationCompletionCannotDismissReopenedSettingsForSameDevice() async throws {
        try await withActivePhoneDrive { state, token, _, driver, _ in
            let model = PhoneDriveModel(core: driver)
            XCTAssertTrue(model.presentSettings(for: token))
            await model.loadSettings()
            model.updateSettingsMode(.area)
            let requestValue = await model.saveSettingsAndRequestActivation()
            let oldRequest = try XCTUnwrap(requestValue)

            XCTAssertNil(model.dismissSettings())
            XCTAssertTrue(model.presentSettings(for: token))
            await model.loadSettings()
            XCTAssertTrue(model.settingsLoaded)

            var newSheetPresented = true
            if model.claimActivationDismissal(oldRequest) {
                newSheetPresented = false
            }

            XCTAssertTrue(newSheetPresented)
            XCTAssertTrue(model.settingsLoaded)
            XCTAssertEqual(model.snapshot.availability, .ready)
            XCTAssertEqual(state.phoneDriveSnapshot().availability, .ready)
        }
    }

    @MainActor
    func testLateActivationCompletionCannotDismissSettingsForReplacementDevice() async throws {
        try await withActivePhoneDrive { state, token, _, driver, _ in
            let model = PhoneDriveModel(core: driver)
            XCTAssertTrue(model.presentSettings(for: token))
            await model.loadSettings()
            model.updateSettingsMode(.area)
            let requestValue = await model.saveSettingsAndRequestActivation()
            let oldRequest = try XCTUnwrap(requestValue)
            XCTAssertNil(model.dismissSettings())

            let replacement = try XCTUnwrap(
                state.beginConnectionAttempt(platformIdentifier: "replacement-\(UUID().uuidString)", nowMs: 4_000)
                    .token)
            _ = state.connectionLinkEstablished(token: replacement)
            _ = state.observeConnectionNotification(
                token: replacement,
                bytes: Data([
                    2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0, 38,
                    208, 3,
                ]))
            _ = state.resolveDeviceSession(token: replacement, identificationComplete: false, nowMs: 4_001)
            let linked = try XCTUnwrap(
                state.ingestDeviceSession(
                    token: replacement,
                    input: MobileSessionInputDto(
                        kind: .linkUp, monotonicMs: .init(milliseconds: 4_001), maxWriteLen: nil,
                        channel: Data(), bytes: Data())))
            let query = try XCTUnwrap(linked.result.outputs.compactMap(\.applicationQuery).first)
            XCTAssertTrue(
                state.markApplicationQueryTransport(
                    token: replacement, queryId: query.queryId, fragmentIndex: 0,
                    fragmentCount: 1, status: .submitted, monotonicMs: 4_001))
            _ = state.ingestDeviceSession(
                token: replacement,
                input: MobileSessionInputDto(
                    kind: .tick, monotonicMs: .init(milliseconds: 7_001), maxWriteLen: nil,
                    channel: Data(), bytes: Data()))
            XCTAssertTrue(state.configureConnectionVehicleKind(token: replacement, kind: .eskate))
            model.refresh()
            XCTAssertEqual(state.phoneDriveSnapshot().availability, .ready)
            XCTAssertTrue(model.presentSettings(for: replacement))
            await model.loadSettings()

            var newSheetPresented = true
            if model.claimActivationDismissal(oldRequest) {
                newSheetPresented = false
            }

            XCTAssertTrue(newSheetPresented)
            XCTAssertTrue(model.settingsLoaded)
            XCTAssertEqual(model.snapshot.deviceIdentity, replacement.platformIdentifier)
            XCTAssertEqual(state.phoneDriveSnapshot().availability, .ready)
        }
    }

    @MainActor
    func testPhoneDriveSaveShowsSettingsErrorForInputCancellation() async throws {
        try await withActivePhoneDrive { state, token, _, driver, _ in
            let model = PhoneDriveModel(
                core: driver,
                savePreferences: { _, _, _, _, _ in
                    throw MobilePhoneControlError.InputGenerationChanged
                })
            XCTAssertTrue(model.presentSettings(for: token))
            await model.loadSettings()
            XCTAssertTrue(model.settingsLoaded)

            let saved = await model.saveSettings()

            XCTAssertFalse(saved)
            XCTAssertTrue(model.settingsError)
            XCTAssertFalse(model.limitsError)
            XCTAssertEqual(model.settingsFailureCount, 1)
            XCTAssertFalse(model.capturesInput)
            XCTAssertEqual(state.phoneDriveSnapshot().availability, .ready)

            let repeated = await model.saveSettings()

            XCTAssertFalse(repeated)
            XCTAssertTrue(model.settingsError)
            XCTAssertEqual(model.settingsFailureCount, 2)
        }
    }

    @MainActor
    func testPhoneDriveSaveShowsLimitsErrorOnlyForInvalidLimits() async throws {
        try await withActivePhoneDrive { _, token, _, driver, _ in
            let model = PhoneDriveModel(core: driver)
            XCTAssertTrue(model.presentSettings(for: token))
            await model.loadSettings()
            XCTAssertTrue(model.settingsLoaded)
            model.throttleAmpsText = "NaN"

            let saved = await model.saveSettings()

            XCTAssertFalse(saved)
            XCTAssertTrue(model.limitsError)
            XCTAssertFalse(model.settingsError)
            XCTAssertEqual(model.settingsFailureCount, 1)

            let repeated = await model.saveSettings()

            XCTAssertFalse(repeated)
            XCTAssertTrue(model.limitsError)
            XCTAssertEqual(model.settingsFailureCount, 2)
        }
    }
    @MainActor
    private func withActivePhoneDrive(
        _ test: (CutoutSessionStateHandle, ConnectionAttemptToken, UInt64, SessionDriverSpy, CutoutAppModel)
            async throws -> Void
    ) async throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let state = CutoutSessionStateHandle.withDatabase(database: database)
        let identity = "disconnect-phone-vesc-\(UUID().uuidString)"
        let token = try XCTUnwrap(
            state.beginConnectionAttempt(platformIdentifier: identity, nowMs: 0).token)
        _ = state.connectionLinkEstablished(token: token)
        _ = state.observeConnectionNotification(
            token: token,
            bytes: Data([
                2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0, 38, 208, 3,
            ]))
        _ = state.resolveDeviceSession(token: token, identificationComplete: false, nowMs: 1)
        let linked = try XCTUnwrap(
            state.ingestDeviceSession(
                token: token,
                input: MobileSessionInputDto(
                    kind: .linkUp, monotonicMs: .init(milliseconds: 1), maxWriteLen: nil,
                    channel: Data(), bytes: Data())))
        let query = try XCTUnwrap(linked.result.outputs.compactMap(\.applicationQuery).first)
        XCTAssertTrue(
            state.markApplicationQueryTransport(
                token: token, queryId: query.queryId, fragmentIndex: 0, fragmentCount: 1,
                status: .submitted, monotonicMs: 1))
        _ = state.ingestDeviceSession(
            token: token,
            input: MobileSessionInputDto(
                kind: .tick, monotonicMs: .init(milliseconds: 3_000), maxWriteLen: nil,
                channel: Data(), bytes: Data()))
        XCTAssertTrue(state.configureConnectionVehicleKind(token: token, kind: .eskate))
        XCTAssertEqual(state.phoneDriveSnapshot().availability, .ready)
        _ = try state.setPhoneDriveSettingsPresented(token: token, presented: true)
        _ = try state.loadPhoneDrivePreferences(token: token)
        _ = try state.savePhoneDrivePreferences(
            token: token, mode: .buttons, throttleAmpsText: "3", brakeAmpsText: "3")
        _ = try state.setPhoneDriveSettingsPresented(token: token, presented: false)
        let idleGeneration = try XCTUnwrap(state.phoneDriveSnapshot().generation)
        _ = state.observePhoneDriveContactsAt(
            token: token, generation: idleGeneration, contacts: .released,
            observedAtMs: 3_000, monotonicMs: 3_000)
        let activated = try state.activatePhoneDrive(
            token: token, expectedInputGeneration: idleGeneration, monotonicMs: 3_000)
        let generation = try XCTUnwrap(activated.generation)
        _ = state.observePhoneDriveContactsAt(
            token: token, generation: generation, contacts: .released,
            observedAtMs: 3_000, monotonicMs: 3_000)
        let driver = SessionDriverSpy(rows: [], rideSessionStateHandle: state)
        driver.nowValue = 3_000
        let model = CutoutAppModel(core: driver)
        try await test(state, token, generation, driver, model)
    }

    @MainActor
    func testVerifiedSessionBatterySetupSaveAndResetUseRustState() async throws {
        try await withActivePhoneDrive { state, token, _, _, _ in
            let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
            try database.upsertGarageVehicle(
                record: MobileGarageVehicleUpsertDto(
                    platformIdentifier: token.platformIdentifier,
                    displayName: "Battery setup test",
                    nickname: nil,
                    vehicleKind: .unknown,
                    lastConnectedAtMs: 3_000,
                    lastBatteryPercent: nil,
                    lastVoltageMv: nil,
                    lastOdometerMm: nil,
                    batteryObservedAtMs: nil
                )
            )
            defer { try? database.removeGarageVehicle(platformIdentifier: token.platformIdentifier) }
            _ = state.ingestDeviceSession(
                token: token,
                input: MobileSessionInputDto(
                    kind: .notification,
                    monotonicMs: .init(milliseconds: 3_001),
                    maxWriteLen: nil,
                    channel: BluetoothUuid.vescNordicUartNotify.bytes,
                    bytes: Data([2, 9, 50, 0, 0, 0, 128, 0, 0, 0, 0, 16, 181, 3])
                )
            )
            let restored = try state.restoreConnectionBatterySetup(token: token)
            XCTAssertTrue(restored.canEdit)

            let saved = try state.saveConnectionBatterySetup(
                token: token,
                draft: MobileBatteryDraftDto(
                    expectedRevision: restored.revision,
                    wattHours: "777",
                    ampHours: "",
                    nominalVolts: "",
                    variantId: nil,
                    confirmConflict: false
                )
            )
            XCTAssertEqual(saved.capacityWh, 777)
            XCTAssertEqual(saved.savedWh, 777)
            XCTAssertEqual(saved.source, .rider)
            XCTAssertGreaterThan(saved.packRevision, restored.packRevision)

            let reset = try state.resetConnectionBatterySetup(
                token: token,
                expectedRevision: saved.revision
            )
            XCTAssertNil(reset.savedWh)
            XCTAssertNotEqual(reset.packRevision, saved.packRevision)
        }
    }

    @MainActor
    func testDisconnectKeepsGpsRecordingActive() async throws {
        let driver = SessionDriverSpy(rows: [])
        let started = try await driver.startRideMapGpsOnly(atMs: 1_000, musicHistoryPolicy: .disabled)
        driver.nowValue = 2_000
        let model = CutoutAppModel(core: driver)

        let disconnected = await model.disconnectTransport()
        XCTAssertTrue(disconnected)
        XCTAssertEqual(driver.disconnectCount, 1)
        XCTAssertEqual(driver.rideMapState.currentSnapshot(atMs: 2_000)?.state, .active)
        XCTAssertEqual(driver.rideMapState.currentSnapshot(atMs: 2_000)?.recordingToken, started.recordingToken)
    }

    @MainActor
    func testDisconnectDoesNotAffectAReplacementRide() async throws {
        let driver = SessionDriverSpy(rows: [])
        let original = try await driver.startRideMapGpsOnly(atMs: 1_000, musicHistoryPolicy: .disabled)
        driver.nowValue = 2_000
        driver.disconnectPreparation = {
            let stopped = try await driver.rideMapState.performLifecycleCommand(
                event: .stop,
                expected: try XCTUnwrap(original.commandToken),
                atMs: 2_000
            )
            _ = try await driver.rideMapState.performLifecycleCommand(
                event: .save,
                expected: try XCTUnwrap(stopped.commandToken),
                atMs: 3_000
            )
            _ = try await driver.startRideMapGpsOnly(atMs: 4_000, musicHistoryPolicy: .disabled)
            driver.nowValue = 5_000
        }
        let model = CutoutAppModel(core: driver)

        let disconnected = await model.disconnectTransport()

        XCTAssertFalse(disconnected)
        XCTAssertEqual(model.rideMapCheckpointError, .staleCommand)
        XCTAssertEqual(driver.disconnectCount, 0)
        XCTAssertEqual(driver.rideMapState.currentSnapshot()?.state, .active)
        XCTAssertNotEqual(driver.rideMapState.currentSnapshot()?.rideID, original.rideID)
    }

    @MainActor
    func testDetectedProtocolReplacesAdvertisementDerivedConnectionRoute() {
        let row = DevicePickerRow(
            id: "ambiguous-device",
            title: "Previously connected",
            subtitle: "Personal electric vehicle",
            detail: "Protocol detection required",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: .electricUnicycle
        )
        let driver = SessionDriverSpy(rows: [row])
        let model = CutoutAppModel(core: driver)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: row.id))

        let detected = DevicePickerDiscoveryCandidate(
            platformIdentifier: row.id,
            displayName: "Detected VESC",
            productCategory: "VESC Onewheel",
            evidence: "read-only protocol reply",
            detail: "VESC protocol confirmed",
            support: .supported(connectionRoute: nil, electricUnicycleModel: nil),
            symbolName: row.symbolName,
            protocolFamily: .vesc
        )
        driver.protocolIdentityCandidate = detected
        model.applyProtocolIdentityCandidate(detected)
        driver.emitPhase(.live)

        XCTAssertEqual(model.selectedConnectionRoute, nil)
        XCTAssertEqual(model.selectedRideTitle, "Previously connected")
    }

    @MainActor
    func testWriterProgressDoesNotRepublishAnUnchangedRideCaptureSummary() {
        let model = CutoutAppModel()
        let fileURL = URL(fileURLWithPath: "/tmp/ride.cutout")
        let initial = CaptureProgress(
            elapsedMilliseconds: 1_000,
            notificationCount: 42,
            fileSizeBytes: 4_096,
            queuedMessageCount: 2,
            writerError: nil
        )
        let updated = CaptureProgress(
            elapsedMilliseconds: 2_000,
            notificationCount: 42,
            fileSizeBytes: 8_192,
            queuedMessageCount: 1,
            writerError: nil
        )

        model.deliverCaptureEvent(.started(fileURL: fileURL))
        model.deliverCaptureEvent(.progress(initial))

        XCTAssertFalse(
            observesChange({ _ = model.capture.status?.displayText }) {
                model.deliverCaptureEvent(.progress(updated))
            })
        XCTAssertEqual(model.capture.progress, updated)

        let visibleSummaryChange = CaptureProgress(
            elapsedMilliseconds: 2_100,
            notificationCount: 43,
            fileSizeBytes: 8_384,
            queuedMessageCount: 1,
            writerError: nil
        )
        XCTAssertTrue(
            observesChange({ _ = model.capture.status?.displayText }) {
                model.deliverCaptureEvent(.progress(visibleSummaryChange))
            })
    }

    @MainActor
    func testNewRecordOnlyCaptureCannotReplaceAnActiveWriter() {
        let model = CutoutAppModel(core: SessionDriverSpy(rows: []))
        let priorCapture = URL(fileURLWithPath: "/tmp/prior.cutout")
        let priorProgress = Self.priorCaptureProgress

        model.deliverCaptureEvent(.started(fileURL: priorCapture))
        model.deliverCaptureEvent(.progress(priorProgress))
        model.capture.startLabel(.ride)
        XCTAssertEqual(
            model.capture.status, .labelStarted(label: "Ride", notificationCount: 42, fileName: "prior.cutout"))
        XCTAssertEqual(model.capture.progress, priorProgress)
        XCTAssertEqual(model.capture.activeLabels, [.ride])

        XCTAssertFalse(model.recordOnly(platformIdentifier: "unknown-device", deviceKind: "Unknown device"))

        XCTAssertEqual(
            model.capture.status, .labelStarted(label: "Ride", notificationCount: 42, fileName: "prior.cutout"))
        XCTAssertEqual(model.capture.progress, priorProgress)
        XCTAssertEqual(model.capture.activeLabels, [.ride])
    }

    @MainActor
    func testDelayedCaptureSuccessFromAnOlderWriterCannotReplaceTheCurrentCapture() async throws {
        try await assertDelayedCaptureFinalization(priorWriteOutcome: .accepted)
    }

    @MainActor
    func testDelayedCaptureFailureFromAnOlderWriterCannotReplaceTheCurrentCapture() async throws {
        try await assertDelayedCaptureFinalization(priorWriteOutcome: .failed)
    }

    @MainActor
    func testQuietCapturePublishesElapsedTimeAndFinalProgress() async throws {
        let fixture = CutoutUITestSessionFixture.unknownDevice
        let core = CutoutSessionCore(testScript: fixture.testScript)
        let progressed = expectation(description: "quiet capture updates without notifications")
        let completed = expectation(description: "writer closes")
        var progressReceived = false
        var finalProgress: CaptureProgress?
        var fileURL: URL?
        core.onCaptureEvent = { event in
            switch event {
            case .started(_, let url): fileURL = url
            case .progress(_, let progress):
                finalProgress = progress
                if progress.elapsedMilliseconds >= 1_000, !progressReceived {
                    progressReceived = true
                    XCTAssertEqual(progress.notificationCount, 0)
                    progressed.fulfill()
                }
            case .finished, .databaseFinished:
                XCTAssertGreaterThanOrEqual(finalProgress?.elapsedMilliseconds ?? 0, 1_000)
                completed.fulfill()
            case .failed:
                XCTFail("quiet capture must remain writable")
            case .notificationRecorded, .lifecycle: break
            }
        }
        XCTAssertTrue(core.recordOnly(platformIdentifier: fixture.candidate.platformIdentifier))
        await fulfillment(of: [progressed], timeout: 4)
        core.finishCaptureForTesting()
        await fulfillment(of: [completed], timeout: 3)
        if let fileURL { try FileManager.default.removeItem(at: fileURL) }
    }

    @MainActor
    func testRealCaptureTimerPreservesFailedSaveAndAllowsRetry() async throws {
        let fixture = CutoutUITestSessionFixture.unknownDevice
        let core = CutoutSessionCore(
            testScript: CutoutSessionTestScript(
                candidate: fixture.candidate, telemetry: nil,
                flushCaptureSucceeds: false, connectionDelayMilliseconds: 0
            ))
        let model = CutoutAppModel(core: core)
        let started = expectation(description: "real writer starts")
        let ticks = expectation(description: "timer keeps failed save visible")
        ticks.expectedFulfillmentCount = 2
        let finished = expectation(description: "real writer closes")
        var url: URL?
        var failedSave = false
        var receivedTicks = 0
        core.onCaptureEvent = { event in
            model.applyCaptureEvent(event)
            switch event {
            case .started(_, let fileURL):
                url = fileURL
                started.fulfill()
            case .progress(_, let progress) where failedSave && progress.elapsedMilliseconds >= 1_000:
                XCTAssertEqual(model.capture.status, .failed)
                XCTAssertFalse(model.capture.isFinishing)
                if receivedTicks < 2 {
                    receivedTicks += 1
                    ticks.fulfill()
                }
            case .finished, .databaseFinished: finished.fulfill()
            default: break
            }
        }
        XCTAssertTrue(model.recordOnly(platformIdentifier: fixture.candidate.platformIdentifier, deviceKind: ""))
        await fulfillment(of: [started], timeout: 2)
        let saved = await model.capture.finish()
        XCTAssertFalse(saved)
        failedSave = true
        await fulfillment(of: [ticks], timeout: 4)
        failedSave = false
        let retried = await model.capture.finish()
        XCTAssertFalse(retried)
        XCTAssertTrue(model.isRecordOnlyCapture)
        core.disconnectAndScan()
        await fulfillment(of: [finished], timeout: 2)
        XCTAssertFalse(model.isRecordOnlyCapture)
        if let url { try FileManager.default.removeItem(at: url) }
    }

    @MainActor
    func testNativeDisconnectClosesPersistedLabelsWithoutUIStopActions() async throws {
        let fixture = CutoutUITestSessionFixture.unknownDevice
        let core = CutoutSessionCore(testScript: fixture.testScript)
        let model = CutoutAppModel(core: core)
        let started = expectation(description: "writer starts")
        let completed = expectation(description: "transport loss finalizes writer")
        var url: URL?
        core.onCaptureEvent = { event in
            model.applyCaptureEvent(event)
            if case .started = event { started.fulfill() }
            if case .finished(_, let fileURL, _) = event {
                url = fileURL
                completed.fulfill()
            }
            if case .failed = event { XCTFail("closing labels must remain writable") }
        }
        XCTAssertTrue(model.recordOnly(platformIdentifier: fixture.candidate.platformIdentifier, deviceKind: ""))
        await fulfillment(of: [started], timeout: 2)
        model.capture.startLabel(.ride)
        model.capture.startLabel(.balance)
        core.handleTransportTermination(
            platformIdentifier: fixture.candidate.platformIdentifier, error: nil, reconnect: {})
        await fulfillment(of: [completed], timeout: 3)
        let fileURL = try XCTUnwrap(url)
        defer { try? FileManager.default.removeItem(at: fileURL) }
        let contents = try String(contentsOf: fileURL, encoding: .utf8)
        XCTAssertTrue(contents.contains("capture_label=ride_stop"))
        XCTAssertTrue(contents.contains("capture_label=balancing_stop"))
        XCTAssertFalse(model.isRecordOnlyCapture)
        XCTAssertTrue(model.capture.activeLabels.isEmpty)
    }

    @MainActor
    private func assertDelayedCaptureFinalization(priorWriteOutcome: MobileCaptureWriteOutcomeDto) async throws {
        let fixture = CutoutUITestSessionFixture.euc
        let core = CutoutSessionCore(
            testScript: CutoutSessionTestScript(
                candidate: fixture.candidate,
                telemetry: fixture.testScript.telemetry,
                connectionDelayMilliseconds: 0
            ))
        let model = CutoutAppModel(core: core)
        let firstStarted = expectation(description: "capture A starts")
        let secondStarted = expectation(description: "capture B starts")
        let firstTerminal = expectation(description: "capture A finalizes")
        let finishEntered = expectation(description: "capture A finalization is held")
        let releaseFinish = DispatchSemaphore(value: 0)
        var firstGeneration: CaptureGeneration?
        var secondGeneration: CaptureGeneration?
        var secondFileName: String?
        var captureURLs = [URL]()
        var firstTerminalCount = 0

        core.onCaptureEvent = { event in
            model.applyCaptureEvent(event)
            switch event {
            case .started(let generation, let fileURL):
                captureURLs.append(fileURL)
                if firstGeneration == nil {
                    firstGeneration = generation
                    firstStarted.fulfill()
                } else if secondGeneration == nil {
                    secondGeneration = generation
                    secondFileName = fileURL.lastPathComponent
                    secondStarted.fulfill()
                }
            case .finished(let generation, _, _), .databaseFinished(let generation, _), .failed(let generation):
                if generation == firstGeneration {
                    firstTerminalCount += 1
                    firstTerminal.fulfill()
                    if let secondFileName {
                        XCTAssertEqual(
                            model.capture.status,
                            .recording(label: nil, notificationCount: 0, fileName: secondFileName)
                        )
                    } else {
                        XCTFail("capture B should have started before capture A finalized")
                    }
                }
            case .notificationRecorded, .progress, .lifecycle:
                break
            }
        }

        XCTAssertTrue(core.recordOnly(platformIdentifier: fixture.candidate.platformIdentifier))
        await fulfillment(of: [firstStarted], timeout: 2)
        core.captureFinishWriterGate = {
            finishEntered.fulfill()
            releaseFinish.wait()
        }
        core.finishCaptureForTesting(priorWriteOutcome: priorWriteOutcome)
        await fulfillment(of: [finishEntered], timeout: 2)

        XCTAssertTrue(core.recordOnly(platformIdentifier: fixture.candidate.platformIdentifier))
        await fulfillment(of: [secondStarted], timeout: 2)
        let activeFileName = try XCTUnwrap(secondFileName)
        XCTAssertNotEqual(firstGeneration, secondGeneration)
        XCTAssertEqual(
            model.capture.status,
            .recording(label: nil, notificationCount: 0, fileName: activeFileName)
        )

        releaseFinish.signal()
        await fulfillment(of: [firstTerminal], timeout: 2)
        XCTAssertEqual(firstTerminalCount, 1)
        XCTAssertEqual(model.capture.completed.filter { $0.id == firstGeneration }.count, 1)
        XCTAssertEqual(
            model.capture.status,
            .recording(label: nil, notificationCount: 0, fileName: activeFileName)
        )
        core.captureFinishWriterGate = nil
        core.disconnectAndScan()
        for url in captureURLs {
            try? FileManager.default.removeItem(at: url)
        }
    }

    @MainActor
    func testRejectedRecordOnlyCapturePreservesTheExistingSession() {
        let model = CutoutAppModel(core: SessionDriverSpy(rows: []))
        let priorCapture = URL(fileURLWithPath: "/tmp/prior.cutout")
        let priorProgress = Self.priorCaptureProgress

        model.deliverCaptureEvent(.started(fileURL: priorCapture))
        model.deliverCaptureEvent(.progress(priorProgress))
        model.capture.startLabel(.ride)

        XCTAssertFalse(model.recordOnly(platformIdentifier: "missing-device", deviceKind: "Unknown device"))

        XCTAssertEqual(
            model.capture.status, .labelStarted(label: "Ride", notificationCount: 42, fileName: "prior.cutout"))
        XCTAssertEqual(model.capture.progress, priorProgress)
        XCTAssertEqual(model.capture.activeLabels, [.ride])
    }

    @MainActor
    func testCaptureLabelActionsReplaceAnActiveExclusiveMode() {
        let transitions: [(active: CaptureQuickLabel, replacement: CaptureQuickLabel)] = [
            (CaptureQuickLabel.lowBeamOn, .lowBeamOff),
            (.highBeamOn, .highBeamOff),
            (.pedalsHard, .pedalsSoft),
            (.softwareLock, .softwareUnlock),
        ]

        for (active, replacement) in transitions {
            let driver = SessionDriverSpy(rows: [])
            let model = CutoutAppModel(core: driver)

            model.deliverCaptureEvent(.started(fileURL: URL(fileURLWithPath: "/tmp/labels.jsonl")))
            model.capture.startLabel(active)
            model.capture.startLabel(replacement)

            XCTAssertEqual(model.capture.activeLabels, [replacement])
            XCTAssertEqual(
                model.capture.status,
                .labelStarted(label: replacement.title, notificationCount: 0, fileName: "labels.jsonl"))
            XCTAssertEqual(
                driver.captureAnnotations,
                [
                    "\(active.annotationValue)_start",
                    "\(active.annotationValue)_stop",
                    "\(replacement.annotationValue)_start",
                ]
            )
        }
    }

    @MainActor
    func testLiveActivityStartFailureIsObservableAndRetryable() async {
        let row = DevicePickerRow(
            id: "vesc-1234",
            title: "VESC",
            subtitle: "VESC Onewheel",
            detail: "Device 1234",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: nil, protocolFamily: .vesc
        )
        let driver = SessionDriverSpy(rows: [row])
        let manager = FailingLiveActivityManager(error: .authorizationDenied)
        let model = CutoutAppModel(
            core: driver,
            liveActivityManager: manager
        )
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: row.id))

        await Self.waitUntil("live activity start failure") {
            model.liveActivityError != nil
        }

        XCTAssertEqual(model.liveActivityError, .authorizationDenied)

        XCTAssertFalse(model.pair(platformIdentifier: row.id))
        XCTAssertEqual(driver.pairedPlatformIdentifiers, [row.id])
        await manager.setError(nil)
        model.retryLiveActivity()

        await Self.waitUntil("live activity retry") {
            await manager.startCount == 2
        }

        let startCount = await manager.startCount
        XCTAssertEqual(startCount, 2)
        XCTAssertNil(model.liveActivityError)
    }

    func testLaunchArgumentFixtureOverridesPersistentFixture() {
        let fixture = CutoutUITestSessionFixture.resolve(
            persistedValue: "vesc-live-activity-auto",
            arguments: ["-CUTOUT_UI_TEST_FIXTURE", "euc"]
        )

        XCTAssertFalse(fixture?.startsLive ?? true)
        XCTAssertTrue(fixture?.isEuc ?? false)
    }

    func testLaunchEnvironmentFixtureSurvivesMissingProcessArgument() {
        let fixture = CutoutUITestSessionFixture.resolve(
            environmentValue: "euc",
            persistedValue: nil,
            arguments: []
        )

        XCTAssertTrue(fixture?.isEuc ?? false)
    }

    func testCriticalLiveActivityFixtureStartsLiveWithCriticalPwm() {
        let fixture = CutoutUITestSessionFixture.resolve(
            persistedValue: nil,
            arguments: ["-CUTOUT_UI_TEST_FIXTURE", "vesc-live-activity-critical-auto"]
        )

        XCTAssertTrue(fixture?.startsLive ?? false)
        XCTAssertEqual(fixture?.testScript.telemetry?.pwm?.permille, 850)
    }

    func testUnavailableLiveActivityFixtureStartsLiveWithoutTelemetry() {
        let fixture = CutoutUITestSessionFixture(value: "vesc-live-activity-unavailable-auto")

        XCTAssertTrue(fixture?.startsLive ?? false)
        XCTAssertTrue(fixture?.emitsPendingTelemetry ?? false)
        XCTAssertNil(fixture?.testScript.telemetry)
    }

    func testStaleLiveActivityFixtureStartsLiveWithStaleTelemetry() {
        let fixture = CutoutUITestSessionFixture(value: "vesc-live-activity-stale-auto")

        XCTAssertTrue(fixture?.startsLive ?? false)
        XCTAssertTrue(fixture?.emitsStaleTelemetry ?? false)
        XCTAssertNotNil(fixture?.testScript.telemetry)
    }

    func testBackgroundLiveActivityFixtureDelaysAnIndependentTelemetryUpdate() {
        let fixture = CutoutUITestSessionFixture(value: "vesc-live-activity-dynamic-auto")

        XCTAssertTrue(fixture?.startsLive ?? false)
        XCTAssertEqual(fixture?.testScript.telemetry?.speed, Speed(value: 8_000))
        XCTAssertEqual(fixture?.testScript.telemetryUpdate?.speed, Speed(value: 16_000))
        XCTAssertEqual(fixture?.testScript.telemetryUpdateDelayMilliseconds, 8_000)
    }

    @MainActor
    func testAutoLiveActivityUsesTheCandidateDisplayName() async throws {
        let fixture = CutoutUITestSessionFixture.autoVescLiveActivity
        let manager = FailingLiveActivityManager(error: nil)
        let suiteName = "CutoutAppModelTests.autoLiveActivity.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let selectedDeviceStore = DevicePickerSelectionStore(defaults: defaults)
        let model = CutoutAppModel(
            core: CutoutSessionCore(
                testScript: fixture.testScript,
                selectedDeviceStore: selectedDeviceStore
            ),
            selectedDeviceStore: selectedDeviceStore,
            liveActivityManager: manager
        )

        model.start()
        await Self.waitUntil("auto live activity start") {
            await manager.lastStartedSnapshot != nil
        }

        let snapshot = await manager.lastStartedSnapshot
        XCTAssertEqual(snapshot?.identity.label, fixture.candidate.displayName)
    }

    @MainActor
    func testBluetoothUnavailableUsesTheTypedRustTerminalReason() async throws {
        let suiteName = "CutoutAppModelTests.bluetoothUnavailable.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let fixture = CutoutUITestSessionFixture.vesc
        let driver = SessionDriverSpy(rows: [fixture.candidate.pickerRow])
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(
            core: driver,
            rideSessionMarkerStore: RideSessionMarkerStore(defaults: defaults),
            liveActivityManager: manager
        )
        model.start()
        model.liveRide.setSceneActive(true)
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        driver.onDisplayStateChange?(
            RideDisplayState(
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(100),
                    speed: Speed(value: 8_000),
                    operatingState: .riding
                )
            )
        )
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        await Self.waitUntil("live activity reaches active before bluetooth unavailability") {
            driver.rideSessionStateHandle.rideSessionSnapshot().phase == .active
        }
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().phase, .active)
        driver.emitPhase(.bluetoothUnavailable(rawState: 4))

        await Self.waitUntil("live activity ends after bluetooth unavailability") {
            if case .ended(reason: .unrecoverableSessionFailure) = driver.rideSessionStateHandle.rideSessionSnapshot()
                .phase
            {
                return true
            }
            return false
        }

        let endReason = await manager.lastEndReason
        XCTAssertEqual(
            driver.rideSessionStateHandle.rideSessionSnapshot().phase,
            .ended(reason: .unrecoverableSessionFailure)
        )
        XCTAssertEqual(endReason, .unavailable)
    }

    @MainActor
    func testExhaustedConnectionFailureUsesTheTypedRustTerminalReason() async {
        let fixture = CutoutUITestSessionFixture.vesc
        let driver = SessionDriverSpy(rows: [fixture.candidate.pickerRow])
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(core: driver, liveActivityManager: manager)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        driver.onDisplayStateChange?(
            RideDisplayState(
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(100),
                    speed: Speed(value: 8_000),
                    operatingState: .riding
                )
            )
        )
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        await Self.waitUntil("live activity reaches active before connect failure") {
            driver.rideSessionStateHandle.rideSessionSnapshot().phase == .active
        }

        driver.emitPhase(.failed(.connectFailed("retries exhausted")))
        await Self.waitUntil("live activity ends after reconnect exhausted") {
            if case .ended = driver.rideSessionStateHandle.rideSessionSnapshot().phase { return true }
            return false
        }

        let endReason = await manager.lastEndReason
        XCTAssertEqual(
            driver.rideSessionStateHandle.rideSessionSnapshot().phase,
            .ended(reason: .reconnectExhausted)
        )
        XCTAssertEqual(endReason, .unavailable)
    }

    @MainActor
    func testLiveActivityUsesCanonicalLogicalRideStatisticsWhileBackgrounded() async {
        let suiteName = "CutoutAppModelTests.activityStatistics.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let fixture = CutoutUITestSessionFixture.vesc
        let driver = SessionDriverSpy(rows: [fixture.candidate.pickerRow])
        // This test supplies canonical recording receipts through the display envelope.
        // A restored ride from the shared database must not compete with those receipts.
        driver.setRideMapUnavailable(true)
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(
            core: driver, selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults),
            rideSessionMarkerStore: RideSessionMarkerStore(defaults: defaults), liveActivityManager: manager)
        driver.nowValue = 1_000
        model.start()
        func display(at: UInt64, revision: UInt64, statistics: MobileRideMapLiveActivityStatisticsDto?)
            -> RideDisplayState
        {
            RideDisplayState(
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(at), speed: Speed(value: 0),
                    distance: Distance(value: 1_842_000_000)),
                lastUpdate: MonotonicMilliseconds(at),
                logicalRide: MobileRideMapSnapshotDto(
                    rideID: "logical-ride", revision: revision, state: statistics == nil ? .stopped : .active,
                    summary: MobileRideMapSummaryDto(pointCount: 2, distanceMeters: 161, durationMilliseconds: 65_000),
                    liveActivityStatistics: statistics, segmentCount: 1,
                    associatedVehicle: fixture.candidate.platformIdentifier))
        }
        driver.onDisplayStateChange?(
            display(
                at: 1_000, revision: 1,
                statistics: MobileRideMapLiveActivityStatisticsDto(
                    durationMilliseconds: 65_000, distanceMillimetres: 161_000)))
        // Pairing starts the activity during service discovery, before the live phase.
        // Admit the recording receipt first so the actual start contains canonical statistics.
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        await Self.waitUntil("canonical ride activity statistics") {
            await manager.lastStartedSnapshot?.duration.value == "1:05"
        }
        let started = await manager.lastStartedSnapshot
        XCTAssertEqual(started?.duration.source, .appLifecycle)
        XCTAssertEqual(started?.distance.value, "0.1")
        XCTAssertEqual(started?.distance.source, .appLifecycle)

        model.appDidEnterBackground()
        driver.nowValue = 2_000
        driver.onDisplayStateChange?(
            display(
                at: 2_000, revision: 2,
                statistics: MobileRideMapLiveActivityStatisticsDto(
                    durationMilliseconds: 104_000, distanceMillimetres: 332_000)))
        await Self.waitUntil("locked canonical ride statistics") {
            await manager.lastUpdatedSnapshot?.duration.value == "1:44"
        }
        let background = await manager.lastUpdatedSnapshot
        XCTAssertEqual(background?.distance.value, "0.2")
        XCTAssertNil(model.liveRide.snapshot, "Activity statistics must not require foreground Map presentation")

        driver.nowValue = 3_000
        driver.onDisplayStateChange?(display(at: 3_000, revision: 3, statistics: nil))
        await Self.waitUntil("no logical ride statistics") {
            await manager.lastUpdatedSnapshot?.distance.state == .unavailable
        }
        let terminal = await manager.lastUpdatedSnapshot
        XCTAssertFalse(terminal?.metricGridValues.contains { $0.role == .duration || $0.role == .distance } ?? true)
    }

    @MainActor
    func testCockpitRideDistancePrefersCurrentRecordingBeforeBackfireBoardTrip() {
        let fixture = CutoutUITestSessionFixture.vesc
        let driver = SessionDriverSpy(rows: [fixture.candidate.pickerRow])
        driver.setRideMapUnavailable(true)
        let model = CutoutAppModel(core: driver)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        driver.onDeviceSessionSnapshotChange?(
            MobileDeviceSessionSnapshotDto(
                connection: driver.rideSessionStateHandle.connectionAttemptSnapshot(),
                identity: MobileDeviceIdentityDto(
                    protocol: .backfire, vehicleKind: .eskate,
                    classificationProvenance: .userProvided, classificationRequirement: .resolved,
                    vescApplication: .absent, vescApplicationQuery: .resolved, model: nil)
            )
        )
        model.liveRide.setSceneActive(true)

        func publishRide(revision: UInt64, associatedVehicle: String, pointCount: UInt64) {
            let ride = MobileRideMapSnapshotDto(
                rideID: "ride-for-previous-vehicle",
                revision: revision,
                state: .active,
                summary: MobileRideMapSummaryDto(
                    pointCount: pointCount, distanceMeters: 161, durationMilliseconds: 65_000),
                liveActivityStatistics: MobileRideMapLiveActivityStatisticsDto(
                    durationMilliseconds: 65_000, distanceMillimetres: 161_000),
                segmentCount: 1,
                associatedVehicle: associatedVehicle
            )
            driver.onRideMapSnapshotChange?(ride)
            driver.onDisplayStateChange?(
                RideDisplayState(
                    telemetry: TelemetrySnapshot(
                        at: MonotonicMilliseconds(revision * 1_000), speed: Speed(value: 0),
                        operatingState: .parked, tripDistance: Distance(value: 10_000)),
                    lastUpdate: MonotonicMilliseconds(revision * 1_000),
                    logicalRide: ride)
            )
        }

        publishRide(revision: 1, associatedVehicle: "previous-vehicle", pointCount: 2)
        XCTAssertEqual(model.cockpitRideDistanceMillimetres, 10_000)

        publishRide(revision: 2, associatedVehicle: fixture.candidate.platformIdentifier, pointCount: 0)
        XCTAssertEqual(model.cockpitRideDistanceMillimetres, 10_000)

        publishRide(revision: 3, associatedVehicle: fixture.candidate.platformIdentifier, pointCount: 1)
        XCTAssertEqual(model.cockpitRideDistanceMillimetres, 161_000)
    }

    @MainActor
    func testTransientReconnectKeepsTheLiveActivityStaleAndReusesItsIdentity() async {
        let suiteName = "CutoutAppModelTests.transientReconnect.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let fixture = CutoutUITestSessionFixture.vesc
        let driver = SessionDriverSpy(rows: [fixture.candidate.pickerRow])
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults),
            rideSessionMarkerStore: RideSessionMarkerStore(defaults: defaults),
            liveActivityManager: manager
        )
        driver.nowValue = 100
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        driver.onDisplayStateChange?(
            RideDisplayState(
                speed: SpeedReadout(millimetersPerSecond: 8_000),
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(100),
                    speed: Speed(value: 8_000),
                    operatingState: .riding
                ),
                lastUpdate: MonotonicMilliseconds(100)
            )
        )
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)

        for _ in 0..<200 {
            if await manager.lastStartedSnapshot?.connectionState == .connected,
                driver.rideSessionStateHandle.rideSessionSnapshot().phase == .active
            {
                break
            }
            await Task.yield()
        }
        let identity = driver.rideSessionStateHandle.rideSessionSnapshot().identity

        driver.nowValue = 200
        driver.emitPhase(.discoveringServices)
        driver.onReconnectScheduled?(
            SessionConnectionRetry(
                platformIdentifier: fixture.candidate.platformIdentifier,
                attempt: 1,
                deadline: MonotonicMilliseconds(200),
                failure: .connectFailed("timed out")
            )
        )
        for _ in 0..<200 {
            if driver.rideSessionStateHandle.rideSessionSnapshot().phase == .reconnecting,
                await manager.lastUpdatedSnapshot?.connectionState == .stale
            {
                break
            }
            await Task.yield()
        }

        let endReason = await manager.lastEndReason
        let updatedConnectionState = await manager.lastUpdatedSnapshot?.connectionState
        XCTAssertNil(endReason)
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().identity, identity)
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().phase, .reconnecting)
        XCTAssertEqual(updatedConnectionState, .stale)

        driver.nowValue = 300
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().phase, .reconnecting)
        driver.onDisplayStateChange?(
            RideDisplayState(
                speed: SpeedReadout(millimetersPerSecond: 9_000),
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(300),
                    speed: Speed(value: 9_000),
                    operatingState: .riding
                ),
                lastUpdate: MonotonicMilliseconds(300)
            )
        )
        for _ in 0..<200 {
            if driver.rideSessionStateHandle.rideSessionSnapshot().phase == .active { break }
            await Task.yield()
        }

        let startCount = await manager.startCount
        let reconnectEndReason = await manager.lastEndReason
        XCTAssertEqual(startCount, 1)
        XCTAssertNil(reconnectEndReason)
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().identity, identity)
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().phase, .active)
    }

    @MainActor
    func testRestoredSelectedPeripheralReusesThePersistedRustRideIdentity() async throws {
        let suiteName = "CutoutAppModelTests.restoredRide.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let markerStore = RideSessionMarkerStore(defaults: defaults)
        let selectedDeviceStore = DevicePickerSelectionStore(defaults: defaults)
        let fixture = CutoutUITestSessionFixture.vesc
        let platformIdentifier = fixture.candidate.platformIdentifier
        selectedDeviceStore.save(
            platformIdentifier: platformIdentifier,
            displayName: fixture.candidate.displayName
        )
        let source = CutoutSessionStateHandle()
        let started = try source.reduceRideSession(
            input: .start(platformIdentifier: platformIdentifier)
        )
        markerStore.save(try XCTUnwrap(source.exportRideSessionMarker()))
        let driver = SessionDriverSpy(
            rows: [fixture.candidate.pickerRow],
            restoredPlatformIdentifier: platformIdentifier
        )
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: selectedDeviceStore,
            rideSessionMarkerStore: markerStore,
            liveActivityManager: manager
        )

        driver.nowValue = 100
        model.start()
        XCTAssertEqual(driver.pairedPlatformIdentifiers, [])
        XCTAssertEqual(driver.disconnectCount, 0)
        XCTAssertEqual(model.selectedRideIdentifier, platformIdentifier)

        driver.protocolIdentityCandidate = fixture.candidate
        driver.onProtocolIdentityCandidateChange?(fixture.candidate)
        await Self.waitUntil("restored ride identity") {
            let snapshot = driver.rideSessionStateHandle.rideSessionSnapshot()
            guard snapshot.identity == started.snapshot.identity,
                snapshot.phase == .reconnecting,
                markerStore.marker != nil
            else { return false }
            return await manager.startCount == 1
        }
        driver.nowValue = 200
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().phase, .reconnecting)

        driver.nowValue = 300
        driver.onDisplayStateChange?(
            RideDisplayState(
                speed: SpeedReadout(millimetersPerSecond: 8_000),
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(300),
                    speed: Speed(value: 8_000),
                    operatingState: .riding
                ),
                lastUpdate: MonotonicMilliseconds(300)
            )
        )
        await Self.waitUntil("restored ride active phase") {
            driver.rideSessionStateHandle.rideSessionSnapshot().phase == .active
        }

        XCTAssertEqual(
            driver.rideSessionStateHandle.rideSessionSnapshot().identity,
            started.snapshot.identity
        )
        XCTAssertEqual(model.phase, .live)
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().phase, .active)
        let startCount = await manager.startCount
        XCTAssertEqual(startCount, 1)
        XCTAssertNotNil(markerStore.marker)
    }

    @MainActor
    func testRestoredPeripheralWithoutAPersistedRideResumesTheConnection() async throws {
        let suiteName = "CutoutAppModelTests.unmarkedRestoredRide.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let selectedDeviceStore = DevicePickerSelectionStore(defaults: defaults)
        let fixture = CutoutUITestSessionFixture.vesc
        let platformIdentifier = fixture.candidate.platformIdentifier
        selectedDeviceStore.save(
            platformIdentifier: platformIdentifier,
            displayName: fixture.candidate.displayName
        )
        let driver = SessionDriverSpy(
            rows: [fixture.candidate.pickerRow],
            restoredPlatformIdentifier: platformIdentifier
        )
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: selectedDeviceStore,
            rideSessionMarkerStore: RideSessionMarkerStore(defaults: defaults),
            liveActivityManager: manager
        )

        model.start()

        XCTAssertEqual(driver.pairedPlatformIdentifiers, [])
        XCTAssertEqual(driver.disconnectCount, 0)
        XCTAssertEqual(model.selectedRideIdentifier, platformIdentifier)
        XCTAssertEqual(model.selectedRideTitle, fixture.candidate.displayName)

        driver.protocolIdentityCandidate = fixture.candidate
        driver.onProtocolIdentityCandidateChange?(fixture.candidate)
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)

        XCTAssertEqual(model.phase, .live)
        XCTAssertEqual(
            model.connectionState.navigationIntent(isRecordOnlyCapture: false),
            .openRide(nil)
        )
        await Self.waitUntil("restored connection starts a ride") {
            await manager.startCount == 1
        }
        let startCount = await manager.startCount
        XCTAssertEqual(startCount, 1)
    }

    @MainActor
    func testLateRestorationCallbackCannotReinterpretAnExplicitPairAsRestored() async throws {
        let suiteName = "CutoutAppModelTests.lateRestoration.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let markerStore = RideSessionMarkerStore(defaults: defaults)
        let selectedDeviceStore = DevicePickerSelectionStore(defaults: defaults)
        let fixture = CutoutUITestSessionFixture.vesc
        let platformIdentifier = fixture.candidate.platformIdentifier
        let driver = SessionDriverSpy(
            rows: [fixture.candidate.pickerRow],
            restoredPlatformIdentifier: platformIdentifier,
            notifyBluetoothRestorationOnStart: false
        )
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: selectedDeviceStore,
            rideSessionMarkerStore: markerStore,
            liveActivityManager: manager
        )

        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: platformIdentifier))
        for _ in 0..<200 {
            if markerStore.marker != nil { break }
            await Task.yield()
        }

        driver.onBluetoothRestorationResolved?(platformIdentifier)

        XCTAssertEqual(driver.pairedPlatformIdentifiers, [platformIdentifier])
        let endReason = await manager.lastEndReason
        XCTAssertNil(endReason)
    }

    @MainActor
    func testRestoredDifferentPeripheralPreservesRideWithoutReplacingIt() async throws {
        let suiteName = "CutoutAppModelTests.replacedRestoredRide.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let markerStore = RideSessionMarkerStore(defaults: defaults)
        let selectedDeviceStore = DevicePickerSelectionStore(defaults: defaults)
        let fixture = CutoutUITestSessionFixture.vesc
        let restoredPlatformIdentifier = fixture.candidate.platformIdentifier
        selectedDeviceStore.save(platformIdentifier: restoredPlatformIdentifier)
        let source = CutoutSessionStateHandle()
        _ = try source.reduceRideSession(input: .start(platformIdentifier: "previous-vesc"))
        markerStore.save(try XCTUnwrap(source.exportRideSessionMarker()))
        let driver = SessionDriverSpy(
            rows: [fixture.candidate.pickerRow],
            restoredPlatformIdentifier: restoredPlatformIdentifier
        )
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: selectedDeviceStore,
            rideSessionMarkerStore: markerStore,
            liveActivityManager: manager
        )

        model.start()
        await Self.waitUntil("mismatched restored ride recovery") {
            driver.rideSessionStateHandle.rideSessionSnapshot().phase == .reconnecting
        }

        let endReason = await manager.lastEndReason
        let initialStartCount = await manager.startCount
        XCTAssertNil(endReason)
        XCTAssertEqual(driver.pairedPlatformIdentifiers, [])
        XCTAssertEqual(driver.disconnectCount, 0)
        XCTAssertEqual(model.selectedRideIdentifier, restoredPlatformIdentifier)
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().phase, .reconnecting)
        XCTAssertEqual(initialStartCount, 0)
        XCTAssertNotNil(markerStore.marker)
    }

    @MainActor
    func testLaunchWithoutARestoredPeripheralPreservesThePersistedRide() async throws {
        let suiteName = "CutoutAppModelTests.orphanRide.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let markerStore = RideSessionMarkerStore(defaults: defaults)
        let source = CutoutSessionStateHandle()
        _ = try source.reduceRideSession(input: .start(platformIdentifier: "vesc-platform-id"))
        markerStore.save(try XCTUnwrap(source.exportRideSessionMarker()))
        let driver = SessionDriverSpy(rows: [], restoredPlatformIdentifier: nil)
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(
            core: driver,
            rideSessionMarkerStore: markerStore,
            liveActivityManager: manager
        )

        model.start()
        await Self.waitUntil("ride recovery") {
            driver.rideSessionStateHandle.rideSessionSnapshot().phase == .reconnecting
        }

        XCTAssertEqual(
            driver.rideSessionStateHandle.rideSessionSnapshot().phase,
            .reconnecting
        )
        let endReason = await manager.lastEndReason
        XCTAssertNil(endReason)
        XCTAssertNotNil(markerStore.marker)
    }

    @MainActor
    func testRideRecoveryDoesNotAutoPairAnAlreadyDiscoveredSavedDevice() async throws {
        let suiteName = "CutoutAppModelTests.orphanReplay.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let markerStore = RideSessionMarkerStore(defaults: defaults)
        let selectedDeviceStore = DevicePickerSelectionStore(defaults: defaults)
        let fixture = CutoutUITestSessionFixture.vesc
        let platformIdentifier = fixture.candidate.platformIdentifier
        selectedDeviceStore.save(platformIdentifier: platformIdentifier)
        let source = CutoutSessionStateHandle()
        _ = try source.reduceRideSession(input: .start(platformIdentifier: platformIdentifier))
        markerStore.save(try XCTUnwrap(source.exportRideSessionMarker()))
        let driver = SessionDriverSpy(
            rows: [fixture.candidate.pickerRow],
            restoredPlatformIdentifier: nil
        )
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: selectedDeviceStore,
            rideSessionMarkerStore: markerStore,
            liveActivityManager: FailingLiveActivityManager(error: nil)
        )

        model.start()
        await Self.waitUntil("persisted ride recovery") {
            driver.rideSessionStateHandle.rideSessionSnapshot().phase == .reconnecting
        }

        XCTAssertEqual(driver.pairedPlatformIdentifiers, [])
        XCTAssertNotNil(markerStore.marker)
    }

    @MainActor
    func testScanningLaunchClearsAnOrphanedLiveActivity() async {
        let driver = SessionDriverSpy(rows: [])
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(core: driver, liveActivityManager: manager)

        model.start()
        driver.emitPhase(.scanning)
        for _ in 0..<20 {
            if await manager.lastEndReason != nil { break }
            await Task.yield()
        }

        let endReason = await manager.lastEndReason
        XCTAssertEqual(endReason, .disconnected)
    }

    func testStandardUIFixtureLaunchArgumentSelectsEucFixture() {
        let fixture = CutoutUITestSessionFixture.resolve(
            persistedValue: nil,
            arguments: ["-CUTOUT_UI_TEST_FIXTURE", "euc"]
        )

        XCTAssertTrue(fixture?.isEuc ?? false)
    }

    func testStandardUIFixtureLaunchArgumentSelectsBluetoothPermissionDeniedFixture() {
        let fixture = CutoutUITestSessionFixture.resolve(
            persistedValue: nil,
            arguments: ["-CUTOUT_UI_TEST_FIXTURE", "bluetooth-permission-denied"]
        )

        guard case .permissionDenied? = fixture?.initialBluetoothState else {
            return XCTFail("expected the permission-denied initial Bluetooth state")
        }
    }

    func testProbeTimeoutFixturePublishesTypedIdentificationFailure() {
        let fixture = CutoutUITestSessionFixture(value: "probe-timeout")

        XCTAssertEqual(fixture?.identificationProbeFailure, .timedOut)
        XCTAssertEqual(fixture?.candidate.support, .probeRecommended(disabledReason: "Identity probe required"))
    }

    func testProbeRefusalFixturesPublishTypedIdentificationFailures() {
        XCTAssertEqual(
            CutoutUITestSessionFixture(value: "probe-malformed")?.identificationProbeFailure,
            .malformedResponse
        )
        XCTAssertEqual(
            CutoutUITestSessionFixture(value: "probe-conflict")?.identificationProbeFailure,
            .conflictingEvidence
        )
        XCTAssertEqual(
            CutoutUITestSessionFixture(value: "probe-unsupported")?.identificationProbeFailure,
            .unsupported
        )
    }

    func testStandardUIFixtureLaunchArgumentSelectsEucOverviewFixture() {
        let fixture = CutoutUITestSessionFixture.resolve(
            persistedValue: nil,
            arguments: ["-CUTOUT_UI_TEST_FIXTURE", "euc-overview"]
        )

        XCTAssertEqual(fixture, .eucOverview)
        XCTAssertTrue(fixture?.isEuc ?? false)
    }

    func testStandardUIFixtureLaunchArgumentSurvivesRightToLeftSystemArguments() {
        let fixture = CutoutUITestSessionFixture.resolve(
            persistedValue: nil,
            arguments: [
                "-CUTOUT_UI_TEST_FIXTURE", "euc",
                "-AppleLanguages", "(ar)",
                "-AppleLocale", "ar_SA",
            ]
        )

        XCTAssertTrue(fixture?.isEuc ?? false)
    }

    func testPseudolocalizedStaleVescFixtureUsesTheDeterministicCoreScript() {
        let fixture = CutoutUITestSessionFixture.resolve(
            persistedValue: nil,
            arguments: [
                "-CUTOUT_UI_TEST_FIXTURE", "vesc-stale",
                "-NSDoubleLocalizedStrings", "YES",
                "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL",
            ]
        )

        XCTAssertEqual(fixture?.candidate.platformIdentifier, "ui-test-vesc")
        XCTAssertTrue(fixture?.emitsStaleTelemetry ?? false)
        XCTAssertFalse(fixture?.emitsPendingTelemetry ?? true)
        XCTAssertFalse(fixture?.startsLive ?? true)
    }

    func testRefloatSafetyAndModeFixturesPublishTypedRideState() {
        let warningFixtures: [(String, VescRideWarning)] = [
            ("vesc-low-voltage", .lowVoltage),
            ("vesc-high-voltage", .highVoltage),
            ("vesc-mosfet-temperature", .mosfetTemperature),
            ("vesc-motor-temperature", .motorTemperature),
            ("vesc-current", .current),
            ("vesc-duty-pushback", .dutyPushback),
            ("vesc-temperature-pushback", .temperaturePushback),
            ("vesc-wheelslip", .wheelslip),
            ("vesc-sensors", .sensors),
            ("vesc-low-battery", .lowBattery),
            ("vesc-error", .error),
        ]
        for (fixture, warning) in warningFixtures {
            XCTAssertEqual(
                CutoutUITestSessionFixture(value: fixture)?.testScript.telemetry?.vescWarning,
                warning
            )
        }
        let stopFixtures: [(String, VescRideStopReason)] = [
            ("vesc-pitch-stop", .pitch),
            ("vesc-roll-stop", .roll),
            ("vesc-switch-half-stop", .switchHalf),
            ("vesc-switch-full-stop", .switchFull),
            ("vesc-reverse-stop", .reverse),
            ("vesc-quick-stop", .quickStop),
        ]
        for (fixture, stopReason) in stopFixtures {
            let telemetry = CutoutUITestSessionFixture(value: fixture)?.testScript.telemetry
            XCTAssertEqual(telemetry?.vescStopReason, stopReason)
            XCTAssertEqual(telemetry?.vescWarning, VescRideWarning.none)
        }
        XCTAssertEqual(
            CutoutUITestSessionFixture(value: "vesc-handtest")?.testScript.telemetry?.vescOperatingMode,
            .handtest
        )
        XCTAssertEqual(
            CutoutUITestSessionFixture(value: "vesc-darkride")?.testScript.telemetry?.vescOperatingMode,
            .darkride
        )
        XCTAssertEqual(
            CutoutUITestSessionFixture(value: "vesc-flywheel")?.testScript.telemetry?.vescOperatingMode,
            .flywheel
        )
    }

    func testEucReconnectFixtureKeepsTheEucRoute() {
        let fixture = CutoutUITestSessionFixture(value: "euc-reconnect")

        XCTAssertTrue(fixture?.isEuc ?? false)
        XCTAssertTrue(fixture?.reconnectsAfterFirstLive ?? false)
    }

    func testBluetoothLossFixtureTransitionsAfterLive() {
        let fixture = CutoutUITestSessionFixture(value: "vesc-bluetooth-loss")

        XCTAssertEqual(fixture?.candidate.platformIdentifier, "ui-test-vesc")
        XCTAssertEqual(fixture?.testScript.bluetoothLossAfterFirstLiveMilliseconds, 1_500)
    }

    func testDynamicFixturesPublishASecondTelemetrySample() {
        let cases = [
            ("vesc-dynamic", Speed(value: 8_000), Speed(value: 16_000)),
            ("euc-dynamic", Speed(value: 12_000), Speed(value: 18_000)),
        ]

        for (name, initialSpeed, updatedSpeed) in cases {
            let fixture = CutoutUITestSessionFixture(value: name)
            XCTAssertEqual(fixture?.testScript.telemetry?.speed, initialSpeed)
            XCTAssertEqual(fixture?.testScript.telemetryUpdate?.speed, updatedSpeed)
            XCTAssertEqual(fixture?.testScript.telemetryUpdateDelayMilliseconds, 1_500)
        }
    }
    @MainActor
    func testDiagnosticSetupReflectsDurableConsentAndReportsUnavailableStorage() async throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let state = CutoutSessionStateHandle.withDatabase(database: database)
        let previous = try state.automaticDiagnosticRecordingEnabled()
        _ = try state.setAutomaticDiagnosticRecordingEnabled(enabled: false)
        defer { _ = try? state.setAutomaticDiagnosticRecordingEnabled(enabled: previous) }
        let core = CutoutSessionCore(clock: MonotonicClock(), database: database)
        let model = CutoutAppModel(core: core)
        await model.loadDiagnosticRecordingSetting()
        XCTAssertEqual(model.automaticDiagnosticRecordingEnabled, false)
        let saved = await model.setAutomaticDiagnosticRecordingEnabled(true)
        XCTAssertTrue(saved)
        let relaunched = CutoutAppModel(core: CutoutSessionCore(clock: MonotonicClock(), database: database))
        await relaunched.loadDiagnosticRecordingSetting()
        XCTAssertEqual(relaunched.automaticDiagnosticRecordingEnabled, true)
        let unavailable = CutoutAppModel(core: SessionDriverSpy(rows: []))
        await unavailable.loadDiagnosticRecordingSetting()
        let failed = await unavailable.setAutomaticDiagnosticRecordingEnabled(true)
        XCTAssertFalse(failed)
        XCTAssertEqual(unavailable.automaticDiagnosticRecordingEnabled, false)
        XCTAssertTrue(unavailable.diagnosticSettingsError)
    }

    @MainActor
    func testRideAutostartSetupShowsDurableValueAndRetainsItAfterFailedSave() async throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let state = MobileRideMapState(database: database)
        let previous = try state.rideAutostartEnabled()
        defer { try? state.setRideAutostartEnabled(previous) }
        try state.setRideAutostartEnabled(true)
        let driver = SessionDriverSpy(rows: [], rideMapState: state)
        let model = CutoutAppModel(core: driver)
        XCTAssertNil(model.rideAutostartEnabled)
        await model.loadRideAutostartSetting()
        XCTAssertEqual(model.rideAutostartEnabled, true)
        let saved = await model.setRideAutostartEnabled(false)
        XCTAssertTrue(saved)
        XCTAssertEqual(model.rideAutostartEnabled, false)
        XCTAssertFalse(model.rideAutostartSettingsError)

        let reopenedDriver = SessionDriverSpy(
            rows: [], rideMapState: MobileRideMapState(database: database)
        )
        let reopenedModel = CutoutAppModel(core: reopenedDriver)
        await reopenedModel.loadRideAutostartSetting()
        XCTAssertEqual(reopenedModel.rideAutostartEnabled, false)
        reopenedDriver.setRideMapUnavailable(true)
        let failed = await reopenedModel.setRideAutostartEnabled(true)
        XCTAssertFalse(failed)
        XCTAssertEqual(reopenedModel.rideAutostartEnabled, false)
        XCTAssertTrue(reopenedModel.rideAutostartSettingsError)
        XCTAssertFalse(reopenedModel.rideAutostartSettingsBusy)
    }

    @MainActor
    func testRideAutostartUnavailableStorageDoesNotPretendToSave() async {
        let model = CutoutAppModel(core: SessionDriverSpy(rows: [], rideMapUnavailable: true))
        await model.loadRideAutostartSetting()
        XCTAssertNil(model.rideAutostartEnabled)
        XCTAssertTrue(model.rideAutostartSettingsError)
        let saved = await model.setRideAutostartEnabled(false)
        XCTAssertFalse(saved)
        XCTAssertNil(model.rideAutostartEnabled)
    }

    @MainActor
    func testAutomaticRideSnapshotAdoptsRidePolicyWithoutReplacingPreference() async throws {
        let suiteName = "CutoutAppModelTests.automaticMusicHistory.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let preference = MusicHistoryPolicyStore(database: database, defaults: defaults)
        preference.set(.disabled)
        defer { preference.set(.disabled) }
        preference.set(.humanReadable)
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver, musicHistoryPolicyStore: preference)
        let snapshot = try await driver.rideMapState.startGpsOnlyCommand(
            atMs: 100, musicHistoryPolicy: .opaqueItem
        )

        driver.onRideMapSnapshotChange?(snapshot)
        await Self.waitUntil("automatic ride music policy") {
            model.music.historyPolicy == .opaqueItem
        }

        XCTAssertEqual(model.liveRide.snapshot?.rideID, snapshot.rideID)
        XCTAssertEqual(model.music.preferredHistoryPolicy, .humanReadable)
        XCTAssertEqual(preference.policy, .humanReadable)
        XCTAssertEqual(driver.rideMapState.currentMusicHistory()?.status, .redacted)
    }

    @MainActor
    func testProductionRideMapDecisionReachesAppModelWithoutMapMounted() async throws {
        let fixture = CutoutUITestSessionFixture.autoVescLiveActivity
        let suiteName = "CutoutAppModelTests.rideMapAutoStart.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let selectedDeviceStore = DevicePickerSelectionStore(database: database, defaults: defaults)
        MusicHistoryPolicyStore(database: database).set(.humanReadable)
        selectedDeviceStore.save(platformIdentifier: fixture.candidate.platformIdentifier)
        let core = CutoutSessionCore(
            testScript: fixture.testScript,
            rideMapState: MobileRideMapState(),
            selectedDeviceStore: selectedDeviceStore
        )
        let model = CutoutAppModel(core: core, selectedDeviceStore: selectedDeviceStore)

        core.start()
        XCTAssertTrue(core.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        await Self.waitUntil("production ride-map recording") {
            model.phase == .live && model.liveRide.snapshot?.state == .active
        }
        await Self.waitUntil("production ride music history") {
            model.music.historyPolicy == .humanReadable
                && core.rideMapStateHandle?.currentMusicHistory()?.status == .available
        }
        XCTAssertEqual(model.music.preferredHistoryPolicy, .humanReadable)
        let connection = core.rideSessionStateHandle.connectionAttemptSnapshot()
        XCTAssertEqual(connection.readiness, .verified)
        XCTAssertEqual(connection.transport, .connected)
        XCTAssertEqual(connection.token?.platformIdentifier, fixture.candidate.platformIdentifier)

        core.deliverPhoneLocationsForTesting([
            CLLocation(
                coordinate: CLLocationCoordinate2D(latitude: 39.7392, longitude: -104.9903),
                altitude: 1_600,
                horizontalAccuracy: 4,
                verticalAccuracy: 4,
                course: 0,
                speed: 8,
                timestamp: Date()
            )
        ]
        )
        await Self.waitUntil("app-model ride-map decision") {
            guard case .accepted? = model.liveRide.lastDecision else { return false }
            return true
        }
        XCTAssertGreaterThanOrEqual(model.liveRide.snapshot?.summary.pointCount ?? 0, 1)
        XCTAssertTrue(model.liveRide.displayPoints.isEmpty, "recording must not require a mounted map")
        model.liveRide.setSceneActive(true)
        model.liveRide.setMapVisible(true)
        await Self.waitUntil("app-model live projection") {
            !model.liveRide.displayPoints.isEmpty
        }
    }

    @MainActor
    func testAppMusicPlayerViewNavigationStackOwnershipDefaultsToTrueAndAcceptsFalse() throws {
        let suiteName = "CutoutAppModelTests.musicNavStack.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver, selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults))

        let sheetPlayer = AppMusicPlayerView(model: model)
        XCTAssertTrue(sheetPlayer.usesOwnNavigationStack)
        XCTAssertNil(sheetPlayer.onDone)

        var doneCalled = false
        let pushedPlayer = AppMusicPlayerView(
            model: model,
            usesOwnNavigationStack: false,
            onDone: { doneCalled = true }
        )
        XCTAssertFalse(pushedPlayer.usesOwnNavigationStack)
        pushedPlayer.onDone?()
        XCTAssertTrue(doneCalled)
    }
}

@MainActor
private func observesChange(_ render: () -> Void, _ change: () -> Void) -> Bool {
    let invalidated = Mutex(false)
    withObservationTracking(render) {
        invalidated.withLock { $0 = true }
    }
    change()
    return invalidated.withLock { $0 }
}

private actor FailingLiveActivityManager: LiveActivityRideLifecycleManaging {
    private var error: LiveActivityRideLifecycleError?
    private(set) var startCount = 0
    private(set) var lastStartedSnapshot: LiveActivityRideSnapshot?
    private(set) var lastUpdatedSnapshot: LiveActivityRideSnapshot?
    private(set) var lastEndReason: LiveActivityRideLifecycleEndReason?

    init(error: LiveActivityRideLifecycleError?) {
        self.error = error
    }

    func start(
        snapshot: LiveActivityRideSnapshot,
        rideSessionIdentity _: LiveActivityRideSessionIdentity,
        staleAfterMilliseconds _: UInt64,
        freshnessExpiresAt _: Date
    ) async throws -> LiveActivityRideStartOutcome {
        startCount += 1
        lastStartedSnapshot = snapshot
        if let error { throw error }
        return .started(activityID: "activity-1")
    }

    func update(
        snapshot: LiveActivityRideSnapshot,
        staleAfterMilliseconds _: UInt64,
        freshnessExpiresAt _: Date
    ) async throws -> LiveActivityRideUpdateOutcome {
        lastUpdatedSnapshot = snapshot
        return LiveActivityRideUpdateOutcome(activityID: "activity-1")
    }

    func end(reason: LiveActivityRideLifecycleEndReason) async throws -> LiveActivityRideEndOutcome {
        lastEndReason = reason
        return LiveActivityRideEndOutcome(activityIDs: ["activity-1"])
    }

    func setError(_ error: LiveActivityRideLifecycleError?) {
        self.error = error
    }
}

@MainActor
private final class SessionDriverSpy: CutoutSessionDriving {
    let rideSessionStateHandle: CutoutSessionStateHandle
    let usesRustSessionCockpitTracking: Bool
    let rideMapState: MobileRideMapState
    private var rideMapUnavailable: Bool
    var rideMapStateHandle: MobileRideMapState? { rideMapUnavailable ? nil : rideMapState }
    let rideMapAvailability: MobileRideMapAvailability = .ready
    var callbackRegistrationEvents = [String]()
    var onPhoneAlarmActionsAvailable: ((MobilePhoneAlarmActionsDto) -> Void)? {
        didSet { recordCallbackRegistration("phoneAlarmActions") }
    }
    private var snapshotCallback: ((MobileDeviceSessionSnapshotDto) -> Void)?
    var onDeviceSessionSnapshotChange: ((MobileDeviceSessionSnapshotDto) -> Void)? {
        get {
            guard let callback = snapshotCallback else { return nil }
            return { [weak self] value in
                self?.fixtureSession = value
                callback(value)
            }
        }
        set { snapshotCallback = newValue }
    }
    private var latestDisplay: RideDisplayState?
    private var displayCallback: ((RideDisplayState) -> Void)?
    func currentRideDisplay() -> RideDisplayState? { latestDisplay }
    var onDisplayStateChange: ((RideDisplayState) -> Void)? {
        get {
            guard let callback = displayCallback else { return nil }
            return { [weak self] value in
                self?.latestDisplay = value
                callback(value)
            }
        }
        set {
            displayCallback = newValue
            recordCallbackRegistration("displayState")
        }
    }
    var onPhaseChange: ((SessionConnectionPresentation) -> Void)? { didSet { recordCallbackRegistration("phase") } }
    private var retryCallback: ((SessionConnectionRetry) -> Void)?
    var onReconnectScheduled: ((SessionConnectionRetry) -> Void)? {
        get {
            guard let callback = retryCallback else { return nil }
            return { [weak self] value in
                self?.fixtureRetry = value
                callback(value)
            }
        }
        set {
            retryCallback = newValue
            recordCallbackRegistration("reconnectScheduled")
        }
    }
    var onCaptureEvent: ((CaptureEvent) -> Void)? { didSet { recordCallbackRegistration("captureEvent") } }
    private var scanCallback: ((DevicePickerScanState) -> Void)?
    var onScanStateChange: ((DevicePickerScanState) -> Void)? {
        get {
            guard let callback = scanCallback else { return nil }
            return { [weak self] value in
                self?.scanState = value
                callback(value)
            }
        }
        set {
            scanCallback = newValue
            recordCallbackRegistration("scanState")
        }
    }
    var onSettingsChange: ((DeviceSettings) -> Void)? { didSet { recordCallbackRegistration("settings") } }
    var onFaultHistoryReadbackChange: ((FaultHistoryReadback?) -> Void)? {
        didSet { recordCallbackRegistration("faultHistory") }
    }
    private var fixtureBms: BmsSnapshot?
    private var bmsCallback: ((BmsSnapshot?) -> Void)?
    func currentBms() -> BmsSnapshot? { fixtureBms }
    var onBmsSnapshotChange: ((BmsSnapshot?) -> Void)? {
        get {
            guard let callback = bmsCallback else { return nil }
            return { [weak self] value in
                self?.fixtureBms = value
                callback(value)
            }
        }
        set {
            bmsCallback = newValue
            recordCallbackRegistration("bmsSnapshot")
        }
    }
    var onPhoneLocationSnapshotChange: ((MobilePhoneLocationSnapshotDto, MonotonicMilliseconds) -> Void)? {
        didSet { recordCallbackRegistration("phoneLocation") }
    }
    var onRideMapDecisionChange: ((MobileRideMapSnapshotDto, MobileRideMapDecisionDto) -> Void)? {
        didSet { recordCallbackRegistration("rideMapDecision") }
    }
    var onRideMapSnapshotChange: ((MobileRideMapSnapshotDto) -> Void)? {
        didSet { recordCallbackRegistration("rideMapSnapshot") }
    }
    var onRideMapErrorChange: ((MobileRideMapErrorEvent) -> Void)? {
        didSet { recordCallbackRegistration("rideMapError") }
    }
    var onRideMapAvailabilityChange: ((MobileRideMapAvailability) -> Void)? {
        didSet { recordCallbackRegistration("rideMapAvailability") }
    }
    var onProtocolIdentityCandidateChange: ((DevicePickerDiscoveryCandidate?) -> Void)? {
        didSet { recordCallbackRegistration("protocolIdentity") }
    }
    var onBluetoothRestorationResolved: ((String?) -> Void)? {
        didSet { recordCallbackRegistration("bluetoothRestoration") }
    }
    // This spy emits UI fixtures without a CoreBluetooth peripheral. Production
    // requires a live Rust token and never fabricates one from a native phase.
    var fixtureLive = false
    private var fixtureRetry: SessionConnectionRetry?
    private var fixtureSession: MobileDeviceSessionSnapshotDto?

    func currentLink() -> MobileLinkViewDto {
        var view = rideSessionStateHandle.linkView()
        if let fixtureSession, fixtureSession.connection == view.session.connection {
            view.session = fixtureSession
        }
        if let retry = fixtureRetry, view.platformIdentifier == retry.platformIdentifier {
            view.stage = .retrying
            view.diagnostic = retry.failure.linkDiagnostic
            view.retry = MobileConnectionRetryDto(
                token: 0, attempt: UInt32(retry.attempt),
                platformIdentifier: retry.platformIdentifier, deadlineMs: retry.deadline.rawValue)
        }
        if fixtureLive, [.subscribing, .identified, .starting, .scanning].contains(view.stage) {
            view.stage = .live
        }
        return view
    }

    private func projectProgress(_ event: SessionConnectionPresentation) -> MobileLinkViewDto {
        var view = rideSessionStateHandle.observeLink(
            event: event.linkEvent, label: nil, diagnostic: event.phase.linkDiagnostic)
        if view.accepted { fixtureLive = false }
        if event.phase == .live, !event.isRecordOnly, event.connection.token == nil,
            view.stage == .subscribing || view.stage == .identified
        {
            fixtureLive = true
            view.stage = .live
            view.accepted = true
        }
        return view
    }

    var nearbyScanCount = 0
    func beginNearbyScan() { nearbyScanCount += 1 }

    func verifyEuc(_ identifier: String) throws {
        // Drive the real side of the test through the Rust connection and protocol verifier.
        let session = rideSessionStateHandle
        let token = try XCTUnwrap(
            session.beginConnectionAttempt(platformIdentifier: identifier, nowMs: 0).token)
        _ = session.connectionLinkEstablished(token: token)
        for bytes in CutoutUITestSessionFixture.euc.testScript.protocolNotifications {
            _ = session.observeConnectionNotification(token: token, bytes: bytes)
        }
        _ = session.resolveDeviceSession(token: token, identificationComplete: true, nowMs: 1)
        let linked = session.deviceSessionSnapshot()
        XCTAssertEqual(linked.connection.readiness, .verified)
        onDeviceSessionSnapshotChange?(linked)
        emitPhase(.subscribing)
    }

    func emitPhase(_ phase: SessionConnectionPhase) {
        if let retry = fixtureRetry {
            guard phase != .live else { return }
            if phase == .subscribing, rideSessionStateHandle.linkView().stage == .failed {
                _ = rideSessionStateHandle.observeLink(
                    event: .select(identifier: retry.platformIdentifier),
                    label: rideSessionStateHandle.linkView().label, diagnostic: nil)
            }
            fixtureRetry = nil
        }
        let event = SessionConnectionPresentation(
            phase: phase, isRecordOnly: isRecordOnlyConnection, connection: connectionSnapshot)
        let view = projectProgress(event)
        if view.disconnectUnidentified { disconnectAndScan() }
        if view.accepted { onPhaseChange?(event) }
    }

    var protocolIdentityCandidate: DevicePickerDiscoveryCandidate?
    var isRecordOnlyConnection = false
    var electricUnicycleModel: ElectricUnicycleModel?
    var settings: DeviceSettings {
        rideSessionStateHandle.settings()
    }
    var scanState: DevicePickerScanState
    private let pairingSucceeds: Bool
    private let connectSavedVehicleSucceeds: Bool
    private let flushSucceeds: Bool
    private let restoredPlatformIdentifier: String?
    private let notifyBluetoothRestorationOnStart: Bool
    private(set) var pairedPlatformIdentifiers = [String]()
    private(set) var savedVehicleConnectRequests = [(platformIdentifier: String, displayName: String?)]()
    private(set) var startCount = 0
    private(set) var presentationActiveChanges: [Bool] = []
    func setPresentationActive(_ active: Bool) { presentationActiveChanges.append(active) }
    private(set) var probedPlatformIdentifiers = [String]()
    private(set) var recordedPlatformIdentifiers = [String]()
    private(set) var captureAnnotations = [String]()
    private(set) var flushCaptureCount = 0
    private(set) var checkpointCount = 0
    var checkpointOperation: (() async throws -> Void)?
    private(set) var gpsOnlyPolicyAtCompletion: MobileMusicHistoryPolicyDto?
    var duringGpsOnlyCompletion: (() -> Void)?
    private(set) var disconnectPreparationCount = 0
    var disconnectPreparation: (() async throws -> Void)?
    var duringFlush: (() -> Void)?
    var duringFlushAwait: (@MainActor () async -> Void)?
    private(set) var disconnectCount = 0
    private(set) var tripMeterResetCount = 0
    private(set) var resetRideMapLocationAdmissionCount = 0
    var nowValue: UInt64 = 0

    private func recordCallbackRegistration(_ name: String) {
        callbackRegistrationEvents.append(name)
    }

    init(
        rows: [DevicePickerRow],
        rideSessionStateHandle: CutoutSessionStateHandle = CutoutSessionStateHandle(),
        usesRustSessionCockpitTracking: Bool = false,
        rideMapState: MobileRideMapState? = nil,
        pairingSucceeds: Bool = true,
        connectSavedVehicleSucceeds: Bool? = nil,
        flushSucceeds: Bool = true,
        restoredPlatformIdentifier: String? = nil,
        notifyBluetoothRestorationOnStart: Bool = true,
        rideMapUnavailable: Bool = false
    ) {
        self.rideSessionStateHandle = rideSessionStateHandle
        self.usesRustSessionCockpitTracking = usesRustSessionCockpitTracking
        scanState = DevicePickerScanState(status: .scanning, rows: rows)
        self.pairingSucceeds = pairingSucceeds
        self.connectSavedVehicleSucceeds = connectSavedVehicleSucceeds ?? pairingSucceeds
        self.flushSucceeds = flushSucceeds
        self.restoredPlatformIdentifier = restoredPlatformIdentifier
        self.notifyBluetoothRestorationOnStart = notifyBluetoothRestorationOnStart
        self.rideMapUnavailable = rideMapUnavailable
        let state =
            rideMapState
            ?? RustPersistenceStore.shared.map(MobileRideMapState.init(database:))
            ?? MobileRideMapState()
        if rideMapState == nil, state.currentSnapshot() != nil {
            _ = try? state.discard()
        }
        self.rideMapState = state
        _ = try? state.observeLocationEnvironment(
            MobileRideMapLocationEnvironmentDto(
                authorization: .whenInUse,
                servicesEnabled: true,
                temporarilyUnavailable: false
            )
        )
    }

    func setRideMapUnavailable(_ unavailable: Bool) {
        rideMapUnavailable = unavailable
    }

    func start() {
        startCount += 1
        if notifyBluetoothRestorationOnStart {
            onBluetoothRestorationResolved?(restoredPlatformIdentifier)
            if restoredPlatformIdentifier != nil {
                // Match the core's selection-then-progress restoration publication.
                emitPhase(.discoveringServices)
            }
        }
        onScanStateChange?(scanState)
    }

    func pair(platformIdentifier: String) -> Bool {
        pairedPlatformIdentifiers.append(platformIdentifier)
        return pairingSucceeds
    }

    func pair(platformIdentifier: String, model _: ElectricUnicycleModel) -> Bool {
        pair(platformIdentifier: platformIdentifier)
    }

    func connectSavedVehicle(platformIdentifier: String, displayName: String?) -> Bool {
        savedVehicleConnectRequests.append((platformIdentifier, displayName))
        return connectSavedVehicleSucceeds
    }

    func probe(platformIdentifier: String) -> Bool {
        probedPlatformIdentifiers.append(platformIdentifier)
        return true
    }

    func recordOnly(platformIdentifier: String, note _: String?, annotations _: [String]) -> Bool {
        guard let generation = rideSessionStateHandle.beginCapture(origin: .manual) else { return false }
        _ = rideSessionStateHandle.captureWriterStarted(generation: generation)
        recordedPlatformIdentifiers.append(platformIdentifier)
        onCaptureEvent?(.lifecycle(rideSessionStateHandle.captureLifecycleSnapshot()))
        onCaptureEvent?(.started(generation: CaptureGeneration(rawValue: generation.value), fileURL: captureURL))
        return true
    }

    func recordCaptureSettingsObservation(
        generation _: CaptureGeneration, draft _: MobileCaptureSettingsDraftDto
    ) async throws -> MobileCaptureSettingsObservationDto {
        throw MobileCaptureResearchError.NotRecording
    }
    func captureSettingsObservations(generation _: CaptureGeneration) throws -> [MobileCaptureSettingsObservationDto] {
        throw MobileCaptureResearchError.NotRecording
    }
    func captureSettingsReadbackBatch(
        generation _: CaptureGeneration, requests _: [MobileCaptureResearchReadbackRequestDto]
    ) async throws -> [MobileCaptureResearchReadbackDto] {
        throw MobileCaptureResearchError.NotRecording
    }
    func annotateCapture(key _: String, value _: String) -> Bool { false }

    private let captureURL = URL(fileURLWithPath: "/tmp/manual-capture.jsonl")

    func emitCaptureEvent(_ event: CaptureEvent) {
        deliverCaptureFixture(event, owner: rideSessionStateHandle, origin: .manual) { onCaptureEvent?($0) }
    }
    private var captureLabelState = MobileCaptureLabels()
    private var captureLabelGeneration: CaptureGeneration?
    func changeCaptureLabel(generation: CaptureGeneration, action: MobileCaptureLabelActionDto) throws
        -> [MobileCaptureLabelDto]
    {
        guard rideSessionStateHandle.captureLifecycleSnapshot().attempt?.generation.value == generation.rawValue else {
            throw MobileCaptureAnnotationError.NotRecording
        }
        if captureLabelGeneration != generation {
            captureLabelGeneration = generation
            captureLabelState = MobileCaptureLabels()
        }
        switch action {
        case .start(let label): captureAnnotations += captureLabelState.start(label: label)
        case .stop(let label):
            if let annotation = captureLabelState.stop(label: label) { captureAnnotations.append(annotation) }
        }
        return captureLabelState.active()
    }

    func checkpointRideMap() async throws {
        checkpointCount += 1
        try await checkpointOperation?()
    }
    func prepareRideMapForDisconnect(
        expectedRecordingToken: MobileRideMapRecordingTokenDto?,
        connectionGeneration _: UInt64
    ) async throws {
        disconnectPreparationCount += 1
        try await disconnectPreparation?()
        _ = try rideMapState.prepareDisconnect(expected: expectedRecordingToken, atMs: nowValue)
    }
    func flushCapture() async -> Bool {
        flushCaptureCount += 1
        duringFlush?()
        await duringFlushAwait?()
        if !flushSucceeds, let generation = rideSessionStateHandle.captureLifecycleSnapshot().attempt?.generation {
            _ = rideSessionStateHandle.captureWriterFailed(generation: generation)
            onCaptureEvent?(.lifecycle(rideSessionStateHandle.captureLifecycleSnapshot()))
        }
        return flushSucceeds
    }

    func finishCapture() async -> Bool {
        guard let generation = rideSessionStateHandle.captureLifecycleSnapshot().attempt?.generation,
            let token = rideSessionStateHandle.beginCaptureFinish(generation: generation)
        else { return false }
        onCaptureEvent?(.lifecycle(rideSessionStateHandle.captureLifecycleSnapshot()))
        let flushed = await flushCapture()
        let accepted =
            rideSessionStateHandle.finishCaptureFlush(token: token, outcome: flushed ? .flushed : .rejected)
            == .writerOnly
        onCaptureEvent?(.lifecycle(rideSessionStateHandle.captureLifecycleSnapshot()))
        if accepted {
            disconnectAndScan()
            emitCaptureEvent(.finished(generation: CaptureGeneration(rawValue: generation.value), fileURL: captureURL))
        }
        return accepted
    }

    func disconnectAndScan() {
        disconnectCount += 1
    }

    @discardableResult
    func resetTripMeterForNewRide(token: ConnectionAttemptToken) -> Bool {
        guard rideSessionStateHandle.connectionAttemptSnapshot().token == token else { return false }
        tripMeterResetCount += 1
        return true
    }

    func resetRideMapLocationAdmission() {
        resetRideMapLocationAdmissionCount += 1
    }

    func startRideMapGpsOnly(atMs: UInt64, musicHistoryPolicy: MobileMusicHistoryPolicyDto) async throws
        -> MobileRideMapSnapshotDto
    {
        let snapshot = try await rideMapState.startGpsOnlyCommand(atMs: atMs, musicHistoryPolicy: musicHistoryPolicy)
        gpsOnlyPolicyAtCompletion = rideMapState.currentMusicHistoryPolicy()
        duringGpsOnlyCompletion?()
        return snapshot
    }

    func pauseRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws -> MobileRideMapSnapshotDto {
        try await rideMapState.performLifecycleCommand(event: .pause, expected: expected, atMs: atMs)
    }

    func resumeRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws -> MobileRideMapSnapshotDto {
        try await rideMapState.performLifecycleCommand(event: .resume, expected: expected, atMs: atMs)
    }

    func stopRideMap(expected: MobileRideMapCommandTokenDto, atMs: UInt64) async throws -> MobileRideMapSnapshotDto {
        try await rideMapState.performLifecycleCommand(event: .stop, expected: expected, atMs: atMs)
    }

    func saveRideMap(expected: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto {
        try await rideMapState.performLifecycleCommand(event: .save, expected: expected, atMs: nowValue)
    }

    func discardRideMap(expected: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto {
        try await rideMapState.performLifecycleCommand(event: .discard, expected: expected, atMs: nowValue)
    }

    func submitDeviceSetting(token: ConnectionAttemptToken, id: DeviceSettingID, value: DeviceSettingValue) throws {
        _ = try rideSessionStateHandle.submitSetting(token: token, id: id, value: value, monotonicMs: nowValue)
        onSettingsChange?(settings)
    }
    func submitDeviceAction(token: ConnectionAttemptToken, id: DeviceActionID) throws {
        _ = try rideSessionStateHandle.submitAction(token: token, id: id, monotonicMs: nowValue)
        onSettingsChange?(settings)
    }
    func now() -> MonotonicMilliseconds {
        MonotonicMilliseconds(nowValue)
    }
}

extension CutoutAppModelTests {
    @MainActor
    func testEmptyStartupMarkerCompletionStartsAlreadyLiveConnection() async throws {
        try await assertEmptyStartupMarkerCompletionStartsLiveConnection(restoredPeripheral: false)
    }

    @MainActor
    func testEmptyStartupMarkerCompletionStartsAlreadyLiveRestoredPeripheral() async throws {
        try await assertEmptyStartupMarkerCompletionStartsLiveConnection(restoredPeripheral: true)
    }

    @MainActor
    private func assertEmptyStartupMarkerCompletionStartsLiveConnection(restoredPeripheral: Bool) async throws {
        let fixture = try await SQLiteRideStall.make()
        defer { fixture.release.signal() }
        let vehicle = CutoutUITestSessionFixture.vesc
        let store = RideSessionMarkerStore(database: fixture.database)
        try store.clear()
        await store.waitForPersistence()
        let suiteName = "CutoutAppModelTests.delayedEmptyMarker.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let driver = SessionDriverSpy(
            rows: [vehicle.candidate.pickerRow], rideMapState: fixture.state,
            restoredPlatformIdentifier: restoredPeripheral ? vehicle.candidate.platformIdentifier : nil)
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(
            core: driver, selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults),
            rideSessionMarkerStore: store, liveActivityManager: manager)
        driver.nowValue = 2_000
        _ = await model.liveRide.restore()?.value
        try await fixture.holdWrite()
        model.start()

        // Deliver every connection callback while startup still owns the marker read.
        // No new telemetry or phase callback is delivered after that read settles.
        driver.protocolIdentityCandidate = vehicle.candidate
        driver.onProtocolIdentityCandidateChange?(vehicle.candidate)
        driver.emitPhase(.subscribing)
        driver.onDisplayStateChange?(
            RideDisplayState(
                speed: SpeedReadout(millimetersPerSecond: 8_000),
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(2_000), speed: Speed(value: 8_000), operatingState: .riding),
                lastUpdate: MonotonicMilliseconds(2_000)))
        driver.emitPhase(.live)
        XCTAssertEqual(model.phase, .live)
        let connectedSelection = ConnectionState.connected(
            ConnectionSelection(
                platformIdentifier: vehicle.candidate.platformIdentifier,
                title: vehicle.candidate.displayName,
                route: nil, protocolFamily: .vesc))
        XCTAssertEqual(model.connectionState, connectedSelection)
        XCTAssertEqual(model.connectionState.navigationIntent(isRecordOnlyCapture: false), .openRide(nil))
        XCTAssertFalse(fixture.unlocked.withLock { $0 })
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().phase, .idle)

        fixture.release.signal()
        await Self.waitUntil("empty marker completion reconciles the already-live connection") {
            let snapshot = driver.rideSessionStateHandle.rideSessionSnapshot()
            return snapshot.phase == .active && snapshot.activity == .active(activityId: "activity-1")
        }
        XCTAssertEqual(model.phase, .live)
        XCTAssertEqual(model.connectionState, connectedSelection)
        XCTAssertEqual(model.connectionState.navigationIntent(isRecordOnlyCapture: false), .openRide(nil))
        XCTAssertEqual(driver.rideSessionStateHandle.rideSessionSnapshot().phase, .active)
        let startCount = await manager.startCount
        XCTAssertEqual(startCount, 1)
        XCTAssertEqual(driver.pairedPlatformIdentifiers, [])
        await store.waitForPersistence()
        XCTAssertNotNil(store.marker)
        try store.clear()
        await store.waitForPersistence()
        try await fixture.finish()
    }

    @MainActor
    func testStartupMarkerLoadDoesNotBlockMainDuringSQLiteStall() async throws {
        let fixture = try await SQLiteRideStall.make()
        defer { fixture.release.signal() }
        let driver = SessionDriverSpy(rows: [], rideMapState: fixture.state)
        let model = CutoutAppModel(
            core: driver,
            rideSessionMarkerStore: RideSessionMarkerStore(database: fixture.database)
        )
        driver.nowValue = 2_000
        _ = await model.liveRide.restore()?.value
        try await fixture.holdWrite()
        model.start()
        XCTAssertFalse(fixture.unlocked.withLock { $0 }, "Startup marker load must not synchronously wait on Main")
        XCTAssertEqual(driver.startCount, 1)
        fixture.release.signal()
        try await fixture.finish()
    }
}

extension CutoutAppModelTests {
    @MainActor
    func testExplicitPairFencesDelayedStartupMarkerAndBluetoothRestoration() async throws {
        let fixture = try await SQLiteRideStall.make()
        defer { fixture.release.signal() }
        let vehicle = CutoutUITestSessionFixture.vesc
        let source = CutoutSessionStateHandle()
        let prior = try source.reduceRideSession(
            input: .start(platformIdentifier: vehicle.candidate.platformIdentifier))
        let store = RideSessionMarkerStore(database: fixture.database)
        store.save(try XCTUnwrap(source.exportRideSessionMarker()))
        await store.waitForPersistence()
        let driver = SessionDriverSpy(
            rows: [vehicle.candidate.pickerRow], rideMapState: fixture.state, notifyBluetoothRestorationOnStart: false)
        let manager = FailingLiveActivityManager(error: nil)
        let model = CutoutAppModel(core: driver, rideSessionMarkerStore: store, liveActivityManager: manager)
        driver.nowValue = 2_000
        _ = await model.liveRide.restore()?.value
        try await fixture.holdWrite()
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: vehicle.candidate.platformIdentifier))
        driver.onBluetoothRestorationResolved?(vehicle.candidate.platformIdentifier)
        driver.onDisplayStateChange?(
            RideDisplayState(
                speed: SpeedReadout(millimetersPerSecond: 8_000),
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(2_000), speed: Speed(value: 8_000), operatingState: .riding),
                lastUpdate: MonotonicMilliseconds(2_000)))
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        fixture.release.signal()
        await Self.waitUntil("explicit pair starts its own ride identity") {
            driver.rideSessionStateHandle.rideSessionSnapshot().phase == .active
        }
        XCTAssertNotEqual(driver.rideSessionStateHandle.rideSessionSnapshot().identity, prior.snapshot.identity)
        XCTAssertEqual(driver.pairedPlatformIdentifiers, [vehicle.candidate.platformIdentifier])
        try store.clear()
        await store.waitForPersistence()
        try await fixture.finish()
    }

    @MainActor
    func testGarageAndNearbyShareOneAdmissionForTheSameBoard() {
        let row = CutoutUITestSessionFixture.vesc.candidate.pickerRow
        let vehicle = MobileGarageVehicleDto(
            platformIdentifier: row.id, displayName: "Space Cadet", nickname: nil, vehicleKind: .onewheel,
            lastConnectedAtMs: 1, lastBatteryPercent: 98, lastVoltageMv: 62_400,
            lastOdometerMm: nil, batteryObservedAtMs: 1)
        for garageFirst in [true, false] {
            let driver = SessionDriverSpy(rows: [row])
            let suite = "CutoutAppModelTests.entryPoints.\(UUID().uuidString)"
            let defaults = UserDefaults(suiteName: suite)!
            defer { defaults.removePersistentDomain(forName: suite) }
            let model = CutoutAppModel(
                core: driver, selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults),
                rideSessionMarkerStore: RideSessionMarkerStore(defaults: defaults))
            model.start()
            if garageFirst {
                XCTAssertTrue(model.connectGarageVehicle(vehicle))
                XCTAssertFalse(model.pair(platformIdentifier: row.id))
            } else {
                XCTAssertTrue(model.pair(platformIdentifier: row.id))
                XCTAssertFalse(model.connectGarageVehicle(vehicle))
            }
            XCTAssertEqual(driver.savedVehicleConnectRequests.count + driver.pairedPlatformIdentifiers.count, 1)
            XCTAssertEqual(model.connectionState.selection?.platformIdentifier, row.id)
        }
    }

    @MainActor
    func testConnectGarageVehicleKeepsConnectingStateWhenMissingFromScanUntilFailure() throws {
        let vehicle = MobileGarageVehicleDto(
            platformIdentifier: "garage-cold-launch",
            displayName: "Lynx",
            nickname: nil,
            vehicleKind: .electricUnicycle,
            lastConnectedAtMs: 1_700_000_000_000,
            lastBatteryPercent: 90,
            lastVoltageMv: 148_000,
            lastOdometerMm: nil,
            batteryObservedAtMs: 1_700_000_000_000
        )
        let driver = SessionDriverSpy(rows: [], pairingSucceeds: true)
        let model = CutoutAppModel(core: driver)
        model.start()

        XCTAssertEqual(
            model.device.garageActionState(for: vehicle.platformIdentifier),
            GarageVehicleConnectionActionState.connect)

        XCTAssertTrue(model.connectGarageVehicle(vehicle))
        XCTAssertEqual(driver.savedVehicleConnectRequests.count, 1)
        XCTAssertEqual(driver.savedVehicleConnectRequests.first?.platformIdentifier, vehicle.platformIdentifier)
        XCTAssertEqual(driver.pairedPlatformIdentifiers, [])

        guard case .connecting(let selection, phase: .discoveringServices) = model.connectionState else {
            return XCTFail("Expected .connecting state when cold-launch Garage Connect queues discovery")
        }
        XCTAssertEqual(selection.platformIdentifier, vehicle.platformIdentifier)

        XCTAssertEqual(
            model.device.garageActionState(for: vehicle.platformIdentifier),
            GarageVehicleConnectionActionState.connecting)

        try driver.verifyEuc(vehicle.platformIdentifier)
        driver.emitPhase(.live)
        XCTAssertEqual(model.device.garageActionState(for: vehicle.platformIdentifier), .connected)
        XCTAssertFalse(model.device.garageActionState(for: vehicle.platformIdentifier).isActionable)
        XCTAssertFalse(GarageVehicleConnectionActionState.saved.isActionable)

        driver.emitPhase(.failed(.connectFailed("Device is no longer available")))
        XCTAssertEqual(
            model.device.garageActionState(for: vehicle.platformIdentifier),
            GarageVehicleConnectionActionState.retry)
    }

    @MainActor
    func testGarageMutationsPublishTheCurrentRustRowsEvenWhenAwaitedInReverse() async throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let id = "garage-order-\(UUID().uuidString)"
        defer { try? database.removeGarageVehicle(platformIdentifier: id) }
        try database.upsertGarageVehicle(
            record: MobileGarageVehicleUpsertDto(
                platformIdentifier: id, displayName: "Board", nickname: nil, vehicleKind: .onewheel,
                lastConnectedAtMs: 1, lastBatteryPercent: 0, lastVoltageMv: nil,
                lastOdometerMm: nil, batteryObservedAtMs: 1))
        let model = CutoutAppModel(core: SessionDriverSpy(rows: []), garageDatabase: database)
        let load = model.refreshGarageVehicles()
        let first = model.renameGarageVehicle(platformIdentifier: id, nickname: "First")
        let second = model.renameGarageVehicle(platformIdentifier: id, nickname: "  Last  ")
        await second.value
        await first.value
        await load.value
        XCTAssertNil(model.garageError)
        XCTAssertEqual(model.garageVehicles.first { $0.platformIdentifier == id }?.nickname, "Last")
        await model.removeGarageVehicle(platformIdentifier: id).value
        XCTAssertNil(model.garageError)
        XCTAssertFalse(model.garageVehicles.contains { $0.platformIdentifier == id })
    }

    @MainActor
    func testGarageSnapshotDoesNotRestampBatteryOnStaleDisconnectOrBatteryFreeTelemetry() async throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let platformID = "garage-battery-\(UUID().uuidString)"
        defer { try? database.removeGarageVehicle(platformIdentifier: platformID) }
        let row = DevicePickerRow(
            id: platformID,
            title: "Lynx",
            subtitle: "Electric unicycle",
            detail: "Garage test wheel",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: .electricUnicycle
        )
        let driver = SessionDriverSpy(rows: [row], rideMapState: MobileRideMapState())
        let model = CutoutAppModel(core: driver, garageDatabase: database)
        model.start()

        XCTAssertTrue(model.pair(platformIdentifier: platformID))
        driver.nowValue = 2_000
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        driver.onDisplayStateChange?(
            RideDisplayState(
                speed: SpeedReadout(millimetersPerSecond: 6_000),
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(2_000),
                    speed: Speed(value: 6_000),
                    operatingState: .riding,
                    voltage: Voltage(value: 126_000),
                    batteryLevelReported: BatteryLevel(value: 91),
                    batteryLevelReportedObservedAt: MonotonicMilliseconds(2_500),
                    batteryLevelEstimated: BatteryLevel(value: 82),
                    batteryLevelEstimatedObservedAt: MonotonicMilliseconds(1_900)
                ),
                lastUpdate: MonotonicMilliseconds(2_000)
            )
        )
        await Self.waitUntil("initial garage battery snapshot persisted") {
            model.garageVehicles.contains { $0.platformIdentifier == platformID && $0.batteryObservedAtMs != nil }
        }
        let persistedInitial = try XCTUnwrap(
            try database.listGarageVehicles().first { $0.platformIdentifier == platformID }
        )
        let initialObservedAtMs = try XCTUnwrap(persistedInitial.batteryObservedAtMs)
        XCTAssertEqual(persistedInitial.lastBatteryPercent, 82)
        XCTAssertEqual(
            initialObservedAtMs, persistedInitial.lastConnectedAtMs,
            "Garage saves wall time, not the monotonic sample clock")
        XCTAssertEqual(persistedInitial.lastVoltageMv, 126_000)

        // A battery-only update while voltage is still fresh must retain voltage rather than wiping it to nil.
        driver.nowValue = 2_500
        driver.onDisplayStateChange?(
            RideDisplayState(
                speed: SpeedReadout(millimetersPerSecond: 6_500),
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(2_500),
                    speed: Speed(value: 6_500),
                    operatingState: .riding,
                    voltage: Voltage(value: 126_000),
                    voltageObservedAt: MonotonicMilliseconds(2_000),
                    batteryLevelReported: BatteryLevel(value: 81),
                    batteryLevelReportedObservedAt: MonotonicMilliseconds(2_500)
                ),
                lastUpdate: MonotonicMilliseconds(2_500)
            )
        )
        await Self.waitUntil("battery-only delta updates percent without wiping voltage") {
            ((try? database.listGarageVehicles().first { $0.platformIdentifier == platformID }?.lastBatteryPercent)
                ?? 0) == 81
        }
        let afterBatteryOnly = try XCTUnwrap(
            try database.listGarageVehicles().first { $0.platformIdentifier == platformID }
        )
        let afterBatteryOnlyObservedAt = try XCTUnwrap(afterBatteryOnly.batteryObservedAtMs)
        XCTAssertEqual(afterBatteryOnly.lastVoltageMv, 126_000)

        // Forced disconnect while snapshot is still fresh (repeated at = 2_500) must not erase voltage or restamp battery.
        driver.nowValue = 2_600
        let disconnectedFresh = await model.disconnectTransport()
        XCTAssertTrue(disconnectedFresh)
        await Self.waitUntil("fresh disconnect garage upsert commits") {
            ((try? database.listGarageVehicles().first { $0.platformIdentifier == platformID }?.lastConnectedAtMs) ?? 0)
                >= afterBatteryOnly.lastConnectedAtMs
        }
        let afterFreshDisconnect = try XCTUnwrap(
            try database.listGarageVehicles().first { $0.platformIdentifier == platformID }
        )
        XCTAssertEqual(afterFreshDisconnect.lastBatteryPercent, 81)
        XCTAssertEqual(afterFreshDisconnect.lastVoltageMv, 126_000)
        XCTAssertEqual(afterFreshDisconnect.batteryObservedAtMs, afterBatteryOnlyObservedAt)

        // Reconnect and send a stale disconnect snapshot later.
        XCTAssertTrue(model.pair(platformIdentifier: platformID))
        driver.nowValue = 2_700
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        driver.onDisplayStateChange?(
            RideDisplayState(
                speed: SpeedReadout(millimetersPerSecond: 6_600),
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(2_700),
                    speed: Speed(value: 6_600),
                    operatingState: .riding,
                    voltage: Voltage(value: 126_000),
                    batteryLevelReported: BatteryLevel(value: 81),
                    batteryLevelReportedObservedAt: MonotonicMilliseconds(2_700)
                ),
                lastUpdate: MonotonicMilliseconds(2_700)
            )
        )
        // Advance well beyond telemetry freshness limit so latestPlatformDisplayState is stale on disconnect.
        driver.nowValue = 30_000
        let disconnected = await model.disconnectTransport()
        XCTAssertTrue(disconnected)
        await Self.waitUntil("disconnect garage upsert commits") {
            ((try? database.listGarageVehicles().first { $0.platformIdentifier == platformID }?.lastConnectedAtMs) ?? 0)
                >= afterFreshDisconnect.lastConnectedAtMs
        }
        let afterDisconnect = try XCTUnwrap(
            try database.listGarageVehicles().first { $0.platformIdentifier == platformID }
        )
        let preSpeedOnlyObservedAt = try XCTUnwrap(afterDisconnect.batteryObservedAtMs)
        XCTAssertEqual(afterDisconnect.lastBatteryPercent, 81)
        XCTAssertEqual(afterDisconnect.lastVoltageMv, 126_000)

        // Reconnect and send fresh speed-only telemetry (no battery % or voltage).
        XCTAssertTrue(model.pair(platformIdentifier: platformID))
        driver.nowValue = 40_000
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)
        driver.onDisplayStateChange?(
            RideDisplayState(
                speed: SpeedReadout(millimetersPerSecond: 7_500),
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(40_000),
                    speed: Speed(value: 7_500),
                    operatingState: .riding
                ),
                lastUpdate: MonotonicMilliseconds(40_000)
            )
        )
        await Self.waitUntil("garage connected timestamp updates without re-stamping battery") {
            ((try? database.listGarageVehicles().first { $0.platformIdentifier == platformID }?.lastConnectedAtMs) ?? 0)
                >= afterDisconnect.lastConnectedAtMs
        }
        let afterSpeedOnly = try XCTUnwrap(
            try database.listGarageVehicles().first { $0.platformIdentifier == platformID }
        )
        XCTAssertEqual(afterSpeedOnly.lastBatteryPercent, 81)
        XCTAssertEqual(afterSpeedOnly.lastVoltageMv, 126_000)
        XCTAssertEqual(afterSpeedOnly.batteryObservedAtMs, preSpeedOnlyObservedAt)
        XCTAssertGreaterThanOrEqual(preSpeedOnlyObservedAt, initialObservedAtMs)
    }

    @MainActor
    func testSetupDisplayPreferencesPersistUnderDefaultAndSurviveVehicleKindSettlement() async throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        defer {
            _ = try? database.saveRideDisplayPreferences(
                deviceIdentity: "default",
                preferences: mobileDefaultRideDisplayPreferences(vehicleKind: .unknown)
            )
        }

        let driver1 = SessionDriverSpy(rows: [], rideMapState: MobileRideMapState())
        let model1 = CutoutAppModel(core: driver1, garageDatabase: database)
        model1.start()

        let customized = MobileRideDisplayPreferencesDto(
            faceStyle: .horizon,
            palette: .trailPine,
            tiles: [.power, .packVoltage, .batteryCurrent, .controllerTemperature],
            showSessionStrip: false,
            showEstimatedRange: false,
            useMetricUnits: true,
            alarmHeadroomPermille: 200
        )
        model1.saveRideDisplayPreferences(customized)
        await model1.waitForRideDisplayPreferences()
        XCTAssertEqual(model1.rideDisplayPreferences, customized)
        let storedDefault = try database.rideDisplayPreferences(
            deviceIdentity: "default",
            vehicleKind: .unknown
        )
        XCTAssertEqual(storedDefault, customized)

        // A newly created model (e.g. cold launch opening Setup) loads the saved "default" prefs.
        let model2 = CutoutAppModel(core: driver1, garageDatabase: database)
        await model2.waitForRideDisplayPreferences()
        XCTAssertEqual(model2.rideDisplayPreferences, customized)
        model2.loadRideDisplayPreferencesForSetup()
        await model2.waitForRideDisplayPreferences()
        XCTAssertEqual(model2.rideDisplayPreferences, customized)

        // Connecting a brand-new unknown device inherits "default" and keeps in-flight edits when vehicleKind settles.
        let platformID = "setup-vesc-\(UUID().uuidString)"
        let row = DevicePickerRow(
            id: platformID,
            title: "VESC",
            subtitle: "VESC Controller",
            detail: "Discovered VESC",
            state: DevicePickerRowState(action: .use),
            symbolName: "circle.hexagongrid.circle",
            connectionRoute: nil,
            protocolFamily: .vesc
        )
        let driver3 = SessionDriverSpy(rows: [row], rideMapState: MobileRideMapState())
        let model3 = CutoutAppModel(core: driver3, garageDatabase: database)
        model3.start()
        await model3.waitForRideDisplayPreferences()
        XCTAssertEqual(model3.rideDisplayPreferences, customized)

        XCTAssertTrue(model3.pair(platformIdentifier: platformID))
        await model3.waitForRideDisplayPreferences()
        XCTAssertEqual(model3.rideDisplayPreferences, customized)

        let updatedForDevice = MobileRideDisplayPreferencesDto(
            faceStyle: .horizon,
            palette: .graphiteSignal,
            tiles: [.packVoltage, .batteryCurrent, .motorCurrent, .controllerTemperature],
            showSessionStrip: true,
            showEstimatedRange: true,
            useMetricUnits: false,
            alarmHeadroomPermille: 250
        )
        model3.saveRideDisplayPreferences(updatedForDevice)
        // Simulate vehicleKind settling while the save is in-flight.
        driver3.onDeviceSessionSnapshotChange?(
            MobileDeviceSessionSnapshotDto(
                connection: driver3.rideSessionStateHandle.connectionAttemptSnapshot(),
                identity: MobileDeviceIdentityDto(
                    protocol: .vesc,
                    vehicleKind: .onewheel,
                    classificationProvenance: .userProvided,
                    classificationRequirement: .resolved,
                    vescApplication: .absent,
                    vescApplicationQuery: .resolved,
                    model: nil
                )
            )
        )
        driver3.emitPhase(.subscribing)
        driver3.emitPhase(.live)
        await model3.waitForRideDisplayPreferences()
        XCTAssertEqual(model3.rideDisplayPreferences, updatedForDevice)
    }

    @MainActor
    func testDemoSessionPreemptsOnRealPairingAndLivePhase() {
        let fixture = CutoutUITestSessionFixture.vesc
        let driver = SessionDriverSpy(rows: [fixture.candidate.pickerRow])
        let model = CutoutAppModel(core: driver)
        model.start()

        model.startDemoSession(profile: .electricUnicycle)
        XCTAssertTrue(model.isDemoActive)
        XCTAssertEqual(model.device.phase, .live)
        XCTAssertEqual(model.device.selectedConnectionRoute, .electricUnicycle)

        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        XCTAssertFalse(model.isDemoActive)

        model.startDemoSession(profile: .vescBalanceBoard)
        XCTAssertTrue(model.isDemoActive)
        driver.emitPhase(.discoveringServices)
        XCTAssertFalse(model.isDemoActive)

        XCTAssertTrue(
            RideMapHistoryContentView.hasActiveFilters(
                searchText: "",
                dateFilter: .last30Days,
                vehicleFilter: nil,
                includeShortRides: false,
                hasSelectedWeek: true
            )
        )
    }

    @MainActor
    func testFakeRustDeviceDemoDrivesProductionAppModelAcrossAllProfilesWithoutDatabaseWrites() async throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let mapState = MobileRideMapState(database: database)
        let garageCountBefore = try database.listGarageVehicles().count
        let historyCountBefore = try mapState.storedSummaries(limit: 50).count

        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver, garageDatabase: database)
        model.start()

        // 1. EUC demo: live BMS, headroom, settings readback while parked/riding, dropout & exit
        model.startDemoSession(profile: .electricUnicycle, baseMonotonicMs: 50_000)
        XCTAssertTrue(model.isDemoActive)
        XCTAssertEqual(model.device.phase, .live)
        XCTAssertEqual(model.device.selectedConnectionRoute, .electricUnicycle)
        XCTAssertNotNil(model.bmsSnapshot)
        XCTAssertNotNil(model.device.settings)

        model.demoStep(toMs: 24_000)
        XCTAssertNotNil(model.cockpitHeadroomProjection(at: model.currentMonotonicTime).latestHeadroomPermille)
        XCTAssertNotNil(model.cockpitSessionPeaks.maxSpeedMmPerS)
        XCTAssertFalse(model.isDemoTelemetryLost)

        let token = try XCTUnwrap(model.device.deviceSessionSnapshot?.connection.token)
        model.setDemoParked(true)
        XCTAssertTrue(model.isDemoParked)
        try model.submitDeviceSetting(token: token, id: .pedalHardness, value: .number(value: 88))
        XCTAssertEqual(
            model.device.settings?.setting(for: .pedalHardness)?.current,
            .number(value: 88)
        )
        XCTAssertEqual(model.device.settings?.setting(for: .pedalHardness)?.status, .confirmed)

        model.setDemoParked(false)
        try model.submitDeviceSetting(token: token, id: .highBeam, value: .boolean(value: true))
        XCTAssertEqual(
            model.device.settings?.setting(for: .highBeam)?.requested,
            .boolean(value: true)
        )

        let tripDistanceBeforeDropout = try XCTUnwrap(model.cockpitRideDistanceMillimetres)
        model.demoInjectDropout(durationMs: 3_500)
        XCTAssertTrue(model.isDemoTelemetryLost)
        XCTAssertEqual(model.cockpitRideDistanceMillimetres, tripDistanceBeforeDropout)
        XCTAssertEqual(model.watchFrame().state, .delayed)
        let staleEfficiency = model.rideEfficiencyTracker.projection(
            nowMs: model.currentMonotonicTime.rawValue,
            isStale: model.isDemoTelemetryLost
        )
        XCTAssertEqual(staleEfficiency.status, .unavailable)
        XCTAssertNil(staleEfficiency.whPerKmTenths)
        XCTAssertNil(staleEfficiency.estimatedRangeMeters)
        model.demoStep(toMs: 28_000)
        XCTAssertFalse(model.isDemoTelemetryLost)

        let disconnected = await model.disconnectTransport()
        XCTAssertTrue(disconnected)
        XCTAssertFalse(model.isDemoActive)
        XCTAssertEqual(model.device.connectionState, .picker)
        XCTAssertNil(model.device.settings)
        XCTAssertNil(model.bmsSnapshot)

        // 2. VESC Float, E-Skate, Scooter, E-Bike, E-Moto profiles bind cleanly
        for profile in [
            MobileDemoVehicleProfileDto.vescBalanceBoard,
            .electricSkateboard,
            .electricScooter,
            .electricBike,
            .electricMotorcycle,
        ] {
            model.startDemoSession(profile: profile)
            XCTAssertTrue(model.isDemoActive)
            XCTAssertEqual(model.device.phase, .live)
            XCTAssertEqual(model.currentCockpitVehicleKind, DemoVehicleProfileCatalog.vehicleKind(for: profile))
            XCTAssertTrue(
                opensBoardRideShell(route: model.selectedConnectionRoute, protocolFamily: model.selectedProtocolFamily))

            if profile == .electricSkateboard {
                let editor = try XCTUnwrap(model.makeVescDrivetrainEditor())
                await editor.load()
                XCTAssertEqual(editor.wheelDiameterMm, "90")
            }

            model.exitDemoSession()
            XCTAssertFalse(model.isDemoActive)
        }

        // Strict isolation: zero writes to garage_vehicles or ride history
        XCTAssertEqual(try database.listGarageVehicles().count, garageCountBefore)
        XCTAssertEqual(try mapState.storedSummaries(limit: 50).count, historyCountBefore)
    }

    @MainActor
    func testDemoChargingToggleIsVescBalanceBoardOnlyAndResetsOnExit() {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        model.start()

        model.startDemoSession(profile: .electricUnicycle, baseMonotonicMs: 50_000)
        XCTAssertTrue(model.isDemoActive)
        XCTAssertFalse(model.demoSupportsCharging)
        XCTAssertFalse(model.isDemoCharging)
        model.setDemoCharging(true)
        XCTAssertFalse(model.isDemoCharging, "Non-balance demo profiles must ignore charging toggles")

        model.exitDemoSession()
        XCTAssertFalse(model.isDemoActive)

        model.startDemoSession(profile: .electricSkateboard, baseMonotonicMs: 50_000)
        XCTAssertFalse(model.demoSupportsCharging)
        model.exitDemoSession()

        model.startDemoSession(profile: .vescBalanceBoard, baseMonotonicMs: 50_000)
        XCTAssertTrue(model.isDemoActive)
        XCTAssertTrue(model.demoSupportsCharging)
        XCTAssertFalse(model.isDemoCharging)
        model.setDemoCharging(true)
        XCTAssertTrue(model.isDemoCharging)
        model.setDemoCharging(false)
        XCTAssertFalse(model.isDemoCharging)

        model.setDemoCharging(true)
        XCTAssertTrue(model.isDemoCharging)
        model.exitDemoSession()
        XCTAssertFalse(model.isDemoActive)
        XCTAssertFalse(model.isDemoCharging)
        XCTAssertFalse(model.demoSupportsCharging)
    }

    @MainActor
    func testRustBackedESkateDemoDeliversSignedPowerCurrentAndObservationClocks() throws {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        model.start()

        model.startDemoSession(profile: .electricSkateboard, baseMonotonicMs: 50_000)
        XCTAssertTrue(model.isDemoActive)
        XCTAssertEqual(model.device.phase, .live)
        XCTAssertEqual(model.currentCockpitVehicleKind, .eskate)

        func step(to elapsedMs: UInt64) throws -> TelemetrySnapshot {
            model.demoStep(toMs: elapsedMs)
            let clock = MonotonicMilliseconds(50_000 + elapsedMs)
            let telemetry = try XCTUnwrap(model.displayState.telemetry)
            XCTAssertEqual(telemetry.at, clock)
            XCTAssertEqual(telemetry.batteryCurrentObservedAt, clock)
            XCTAssertEqual(telemetry.voltageObservedAt, clock)
            return telemetry
        }

        // The Rust supplement preserves the simulator's signed milliamp sample after VESC ingestion.
        // 10,000 ms: moving draw.
        let draw = try step(to: 10_000)
        XCTAssertEqual(draw.batteryCurrent, BatteryCurrent.currentOut(milliamps: 25_392))
        XCTAssertEqual(draw.powerFlow, PowerFlowDirection.discharge)
        XCTAssertGreaterThan(try XCTUnwrap(draw.powerPresentation.power).value, 0)

        // 45,000 ms: free rolling. Zero current is a measured zero, not missing data.
        let coast = try step(to: 45_000)
        XCTAssertEqual(coast.batteryCurrent, BatteryCurrent.zero)
        XCTAssertEqual(coast.powerFlow, PowerFlowDirection.zero)
        XCTAssertEqual(coast.powerPresentation.power, Power(value: 0))

        // 52,000 ms: regenerative braking. Incoming current must keep its negative power.
        let regen = try step(to: 52_000)
        XCTAssertEqual(regen.batteryCurrent, BatteryCurrent.currentIn(milliamps: 8_229))
        XCTAssertEqual(regen.powerFlow, PowerFlowDirection.regeneration)
        XCTAssertLessThan(try XCTUnwrap(regen.powerPresentation.power).value, 0)

        // 56,000 ms: draw resumes after the 55,000 ms phase boundary.
        let resumedDraw = try step(to: 56_000)
        XCTAssertEqual(resumedDraw.batteryCurrent, BatteryCurrent.currentOut(milliamps: 19_881))
        XCTAssertEqual(resumedDraw.powerFlow, PowerFlowDirection.discharge)
        XCTAssertGreaterThan(try XCTUnwrap(resumedDraw.powerPresentation.power).value, 0)

        model.exitDemoSession()
        XCTAssertFalse(model.isDemoActive)
        XCTAssertNil(model.demoDriver)
        XCTAssertEqual(model.device.connectionState, .picker)
        XCTAssertNil(model.displayState.telemetry)

        // The retired demo driver no longer advances app-model telemetry.
        model.demoStep(toMs: 60_000)
        XCTAssertNil(model.displayState.telemetry)
    }

    @MainActor
    func testRustSessionCockpitTrackingReadsPeaksAndHeadroomFromDriverState() throws {
        let fakeDevice = MobileFakeDemoDevice.withBaseMs(profile: .electricUnicycle, baseMonotonicMs: 50_000)
        _ = fakeDevice.step(elapsedMs: 24_000, alarmHeadroomPermille: 200)
        let state = fakeDevice.sessionState()
        let driver = SessionDriverSpy(
            rows: [], rideSessionStateHandle: state, usesRustSessionCockpitTracking: true)
        let model = CutoutAppModel(core: driver)
        let traceNowMs: UInt64 = 74_000
        let expectedPeaks = state.deviceCockpitSessionPeaks()
        let expectedHeadroom = state.deviceCockpitHeadroomTrace(
            nowMs: traceNowMs,
            staleAfterMs: RideTelemetryFreshnessPolicy.staleAfter.rawValue,
            alarmThresholdPermille: model.rideDisplayPreferences.alarmHeadroomPermille
        )

        XCTAssertEqual(model.cockpitSessionPeaks.maxSpeedMmPerS, expectedPeaks.maxSpeedMmPerS)
        XCTAssertNotNil(model.cockpitSessionPeaks.maxSpeedMmPerS)
        XCTAssertEqual(
            model.cockpitHeadroomProjection(at: MonotonicMilliseconds(traceNowMs)).latestHeadroomPermille,
            expectedHeadroom.latestHeadroomPermille
        )
        XCTAssertNotNil(model.cockpitHeadroomProjection(at: MonotonicMilliseconds(traceNowMs)).latestHeadroomPermille)
    }

    @MainActor
    func testRustSessionCockpitTrackingResetsDriverStateOnDisconnect() async {
        let fakeDevice = MobileFakeDemoDevice.withBaseMs(profile: .electricUnicycle, baseMonotonicMs: 50_000)
        _ = fakeDevice.step(elapsedMs: 24_000, alarmHeadroomPermille: 200)
        let state = fakeDevice.sessionState()
        let driver = SessionDriverSpy(
            rows: [], rideSessionStateHandle: state, usesRustSessionCockpitTracking: true)
        let model = CutoutAppModel(core: driver)
        XCTAssertNotNil(model.cockpitSessionPeaks.maxSpeedMmPerS)
        XCTAssertNotNil(model.cockpitHeadroomProjection(at: MonotonicMilliseconds(74_000)).latestHeadroomPermille)

        let disconnected = await model.disconnectTransport()
        XCTAssertTrue(disconnected)

        XCTAssertNil(model.cockpitSessionPeaks.maxSpeedMmPerS)
        XCTAssertNil(model.cockpitHeadroomProjection(at: MonotonicMilliseconds(74_000)).latestHeadroomPermille)
    }

    @MainActor
    func testHorizonOperatingProjectionTransitionsAndDisconnectReset() async {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        model.start()

        let footpadBoth = FootpadTelemetry(state: 0x03, contactState: .both)

        let ready = model.resolveHorizonOperatingProjection(
            vehicleKind: .onewheel,
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(1_000),
                speed: Speed(value: 0),
                speedObservedAt: MonotonicMilliseconds(1_000),
                operatingState: .parked
            ),
            batteryPercent: 72,
            displayKind: .balanceVesc,
            isStale: false,
            linkStage: .live
        )
        XCTAssertEqual(ready.label, .ready)
        XCTAssertEqual(ready.displayText, "Ready")
        XCTAssertFalse(ready.isMoving)

        let balancing = model.resolveHorizonOperatingProjection(
            vehicleKind: .onewheel,
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(2_000),
                speed: Speed(value: 0),
                speedObservedAt: MonotonicMilliseconds(2_000),
                operatingState: .riding,
                footpad: footpadBoth,
                footpadContactObservedAt: MonotonicMilliseconds(2_000)
            ),
            batteryPercent: 72,
            displayKind: .balanceVesc,
            isStale: false,
            linkStage: .live
        )
        XCTAssertEqual(balancing.label, .balancing)
        XCTAssertFalse(balancing.isMoving)
        XCTAssertTrue(balancing.padGlowEngaged)

        let parkedAfterContactExpires = model.resolveHorizonOperatingProjection(
            vehicleKind: .onewheel,
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(9_000),
                speed: Speed(value: 0),
                speedObservedAt: MonotonicMilliseconds(9_000),
                operatingState: .parked,
                footpad: footpadBoth,
                footpadContactObservedAt: MonotonicMilliseconds(2_000)
            ),
            batteryPercent: 72,
            displayKind: .balanceVesc,
            isStale: false,
            linkStage: .live,
            freshReadingsAt: MonotonicMilliseconds(9_000)
        )
        XCTAssertEqual(parkedAfterContactExpires.label, .parked)

        let parked = model.resolveHorizonOperatingProjection(
            vehicleKind: .onewheel,
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(3_000),
                speed: Speed(value: 0),
                speedObservedAt: MonotonicMilliseconds(3_000),
                operatingState: .parked
            ),
            batteryPercent: 72,
            displayKind: .balanceVesc,
            isStale: false,
            linkStage: .live
        )
        XCTAssertEqual(parked.label, .parked)
        XCTAssertEqual(parked.displayText, "Parked")
        XCTAssertFalse(parked.isMoving)

        let charging = model.resolveHorizonOperatingProjection(
            vehicleKind: .onewheel,
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(4_000),
                speed: Speed(value: 0),
                speedObservedAt: MonotonicMilliseconds(4_000),
                operatingState: .unknown,
                chargeMode: .charging
            ),
            batteryPercent: 84,
            displayKind: .balanceVesc,
            isStale: false,
            linkStage: .live
        )
        XCTAssertEqual(charging.label, .charging)
        XCTAssertTrue(charging.usesChargeHero)
        XCTAssertTrue(charging.chargeSparkActive)
        XCTAssertTrue(charging.usesChargePanel)

        let full = model.resolveHorizonOperatingProjection(
            vehicleKind: .onewheel,
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(5_000),
                speed: Speed(value: 0),
                speedObservedAt: MonotonicMilliseconds(5_000),
                operatingState: .unknown,
                chargeMode: .charging
            ),
            batteryPercent: 100,
            displayKind: .balanceVesc,
            isStale: false,
            linkStage: .live
        )
        XCTAssertEqual(full.label, .batteryFull)
        XCTAssertTrue(full.usesChargeHero)
        XCTAssertFalse(full.chargeSparkActive)

        let chargeStopped = model.resolveHorizonOperatingProjection(
            vehicleKind: .onewheel,
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(6_000),
                speed: Speed(value: 0),
                speedObservedAt: MonotonicMilliseconds(6_000),
                operatingState: .unknown,
                chargeMode: .notCharging
            ),
            batteryPercent: 92,
            displayKind: .balanceVesc,
            isStale: false,
            linkStage: .live
        )
        XCTAssertEqual(chargeStopped.label, .chargingStopped)
        XCTAssertFalse(chargeStopped.usesChargeHero)
        XCTAssertTrue(chargeStopped.usesChargePanel)

        let stale = model.resolveHorizonOperatingProjection(
            vehicleKind: .onewheel,
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(7_000),
                speed: Speed(value: 4_500),
                speedObservedAt: MonotonicMilliseconds(7_000),
                operatingState: .riding,
                power: Power(value: 350_000)
            ),
            batteryPercent: 91,
            displayKind: .balanceVesc,
            isStale: true,
            linkStage: .live
        )
        XCTAssertEqual(stale.label, .dataStale)
        XCTAssertTrue(stale.isMissing)

        let restored = model.resolveHorizonOperatingProjection(
            vehicleKind: .onewheel,
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(8_000),
                speed: Speed(value: 4_500),
                speedObservedAt: MonotonicMilliseconds(8_000),
                operatingState: .riding,
                power: Power(value: 350_000)
            ),
            batteryPercent: 91,
            displayKind: .balanceVesc,
            isStale: false,
            linkStage: .live
        )
        XCTAssertEqual(restored.label, .riding)
        XCTAssertTrue(restored.isRestoredTransition)

        model.resetHorizonOperatingState()
        let freshReady = model.resolveHorizonOperatingProjection(
            vehicleKind: .onewheel,
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(9_000),
                speed: Speed(value: 0),
                speedObservedAt: MonotonicMilliseconds(9_000),
                operatingState: .parked
            ),
            batteryPercent: 91,
            displayKind: .balanceVesc,
            isStale: false,
            linkStage: .live
        )
        XCTAssertEqual(freshReady.label, .ready)
        XCTAssertFalse(freshReady.isRestoredTransition)
    }

    @MainActor
    func testStoppedSkateboardHasNoPadGlow() {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        model.start()
        let projection = model.resolveHorizonOperatingProjection(
            vehicleKind: .eskate,
            telemetry: TelemetrySnapshot(
                at: MonotonicMilliseconds(2_000),
                speed: Speed(value: 0),
                operatingState: .riding
            ),
            batteryPercent: 72,
            displayKind: .standardVesc,
            isStale: false,
            linkStage: .live
        )

        XCTAssertFalse(projection.padGlowEngaged)
    }

    func testVescDebugFootpadRowFollowsRustVehicleCapability() throws {
        let skateboard = VescRideSnapshot(
            title: "Standard skateboard", vehicleKind: .eskate, application: .absent,
            controllerState: .armed)
        let onewheel = VescRideSnapshot(
            title: "Refloat Onewheel", vehicleKind: .onewheel, application: .refloat,
            controllerState: .armed, footpad: FootpadTelemetry(state: 3, contactState: .both))

        XCTAssertFalse(
            vescDebugRows(skateboard, phase: .live, notificationCount: 1).contains { $0.id == "footpad" })
        XCTAssertTrue(
            vescDebugRows(onewheel, phase: .live, notificationCount: 1).contains { $0.id == "footpad" })
    }

    @MainActor
    func testRideRoutesRejectStaleSpeedFieldsDespiteFreshAggregateTelemetry() {
        let now = MonotonicMilliseconds(10_000)
        let staleSpeedAt = MonotonicMilliseconds(1_000)
        let telemetry = TelemetrySnapshot(
            at: now,
            speed: Speed(value: 4_500),
            speedObservedAt: staleSpeedAt,
            operatingState: .unknown
        )
        let eucState = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(telemetry: telemetry, lastUpdate: now)
        )
        XCTAssertFalse(
            HorizonRideRouteProjection.eucSpeedAvailable(
                state: eucState, aggregateIsFresh: true, now: now))

        let untimestampedTelemetry = TelemetrySnapshot(at: now, speed: Speed(value: 4_500))
        let untimestampedEucState = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(telemetry: untimestampedTelemetry, lastUpdate: now)
        )
        XCTAssertFalse(
            HorizonRideRouteProjection.eucSpeedAvailable(
                state: untimestampedEucState, aggregateIsFresh: true, now: now),
            "A fresh aggregate cannot make an untimestamped speed sample fresh"
        )

        let vescSnapshot = VescRideSnapshot(
            title: "VESC", vehicleKind: .eskate, application: .absent,
            controllerState: .armed, boardSpeed: Speed(value: 4_500),
            speedObservedAt: staleSpeedAt, lastUpdate: now)
        let freshOtherSpeed = TelemetrySnapshot(
            at: now, speed: Speed(value: 4_500), speedObservedAt: now)
        XCTAssertFalse(
            HorizonRideRouteProjection.vescSpeedAvailable(
                snapshot: vescSnapshot, telemetry: freshOtherSpeed, aggregateIsFresh: true, now: now),
            "The VESC route follows the timestamp for the speed value rendered by its snapshot"
        )
        let untimestampedSnapshot = VescRideSnapshot(
            title: "VESC", vehicleKind: .eskate, application: .absent,
            controllerState: .armed, boardSpeed: Speed(value: 4_500), lastUpdate: now)
        XCTAssertFalse(
            HorizonRideRouteProjection.vescSpeedAvailable(
                snapshot: untimestampedSnapshot,
                telemetry: freshOtherSpeed,
                aggregateIsFresh: true,
                now: now
            ),
            "The rendered snapshot's speed requires its own observation timestamp"
        )
    }

    @MainActor
    func testEucRouteOperatingProjectionUsesFreshReadingsTimeForSpeed() {
        let now = MonotonicMilliseconds(10_000)
        let model = CutoutAppModel(core: SessionDriverSpy(rows: []))
        let state = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(
                telemetry: TelemetrySnapshot(
                    at: now,
                    speed: Speed(value: 4_500),
                    speedObservedAt: MonotonicMilliseconds(1_000),
                    operatingState: .unknown
                ),
                lastUpdate: now
            )
        )

        let projection = HorizonRideRouteProjection.eucOperatingProjection(
            model: model,
            state: state,
            vehicleKind: .onewheel,
            displayKind: .balanceVesc,
            isStale: false,
            now: now
        )

        XCTAssertFalse(projection.isMoving)
    }

    @MainActor
    func testSceneSaveSurvivesForcedRefreshAndIndependentDisplaySave() async throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let original = try database.horizonScenePreferences(deviceIdentity: "default")
        defer { _ = try? database.saveHorizonScenePreferences(deviceIdentity: "default", preferences: original) }
        let model = CutoutAppModel(
            core: SessionDriverSpy(rows: [], rideMapState: MobileRideMapState()),
            garageDatabase: database
        )
        model.loadRideDisplayPreferencesForSetup()
        let scene = MobileHorizonScenePreferencesDto(season: .winter, skyTime: .night)
        model.saveHorizonScenePreferences(scene)
        model.loadRideDisplayPreferencesForSetup()
        model.saveRideDisplayPreferences(model.rideDisplayPreferences)
        await model.waitForRideDisplayPreferences()
        XCTAssertEqual(model.horizonScenePreferences, scene)
        XCTAssertEqual(try database.horizonScenePreferences(deviceIdentity: "default"), scene)
        model.loadRideDisplayPreferencesForSetup()
        await model.waitForRideDisplayPreferences()
        XCTAssertEqual(model.horizonScenePreferences, scene)
    }

    @MainActor
    func testRideDisplayPreviewUsesSelectedVehicleIdentityAndFreshSpeedWithoutTuneTelemetryObservation() {
        let now = MonotonicMilliseconds(50_000)
        let model = CutoutAppModel(core: SessionDriverSpy(rows: []))

        XCTAssertNil(HorizonRideRouteProjection.rideDisplayVehicleTitle(model: model))
        XCTAssertNil(
            HorizonRideRouteProjection.rideDisplayPreviewSpeedReading(
                model: model,
                now: now
            )
        )

        model.startDemoSession(profile: .electricUnicycle, baseMonotonicMs: 50_000)
        XCTAssertNotNil(HorizonRideRouteProjection.rideDisplayVehicleTitle(model: model))
        XCTAssertNotNil(
            HorizonRideRouteProjection.rideDisplayPreviewSpeedReading(
                model: model,
                now: model.currentMonotonicTime
            )
        )

        let sampleTime = model.currentMonotonicTime
        let sample = HorizonRideRouteProjection.rideDisplayPreviewSpeedReading(model: model, now: sampleTime)
        XCTAssertEqual(sample?.remainingMilliseconds, 2_001)
        XCTAssertEqual(sample?.expiresAtMilliseconds, sampleTime.rawValue + 2_001)
        XCTAssertNil(
            HorizonRideRouteProjection.rideDisplayPreviewSpeedReading(
                model: model, now: MonotonicMilliseconds(sampleTime.rawValue + 2_001)
            ))

        let tune = DeviceTuneRouteView(
            model: model,
            submitSetting: model.submitDeviceSetting,
            submitAction: model.submitDeviceAction
        )
        XCTAssertFalse(
            observesChange({ _ = tune.body }) {
                model.device.displayState = RideDisplayState(
                    speed: SpeedReadout(millimetersPerSecond: 11_000),
                    telemetry: TelemetrySnapshot(
                        at: now,
                        speed: Speed(value: 11_000),
                        speedObservedAt: now,
                        operatingState: .riding
                    ),
                    lastUpdate: now
                )
            }
        )

        model.demoInjectDropout()
        XCTAssertNil(
            HorizonRideRouteProjection.rideDisplayPreviewSpeedReading(
                model: model,
                now: model.currentMonotonicTime
            )
        )

        model.startDemoSession(profile: .electricSkateboard, baseMonotonicMs: 50_000)
        XCTAssertNotNil(HorizonRideRouteProjection.rideDisplayVehicleTitle(model: model))
        XCTAssertNotNil(
            HorizonRideRouteProjection.rideDisplayPreviewSpeedReading(
                model: model,
                now: model.currentMonotonicTime
            )
        )
        model.exitDemoSession()
    }

    @MainActor
    func testHorizonOperatingSubtitleRequiresTrustedPowerDirection() {
        let model = CutoutAppModel(core: SessionDriverSpy(rows: []))
        let drawAt = MonotonicMilliseconds(10_000)
        let contradictoryRegen = model.resolveHorizonOperatingProjection(
            vehicleKind: .scooter,
            telemetry: TelemetrySnapshot(
                at: drawAt,
                speed: Speed(value: 4_500),
                speedObservedAt: drawAt,
                operatingState: .riding,
                batteryCurrent: .currentOut(milliamps: 12_000),
                batteryCurrentObservedAt: drawAt,
                power: Power(value: -640_000),
                powerDomain: .batteryPack,
                powerObservedAt: drawAt
            ),
            batteryPercent: 72,
            displayKind: .standardVesc,
            isStale: false,
            linkStage: .live,
            freshReadingsAt: drawAt
        )
        XCTAssertEqual(contradictoryRegen.label, .riding)
        XCTAssertTrue(contradictoryRegen.isMoving)

        let regenAt = MonotonicMilliseconds(11_000)
        let trustedRegen = model.resolveHorizonOperatingProjection(
            vehicleKind: .scooter,
            telemetry: TelemetrySnapshot(
                at: regenAt,
                speed: Speed(value: 4_500),
                speedObservedAt: regenAt,
                operatingState: .riding,
                batteryCurrent: .currentIn(milliamps: 6_400),
                batteryCurrentObservedAt: regenAt,
                power: Power(value: -640_000),
                powerDomain: .batteryPack,
                powerObservedAt: regenAt
            ),
            batteryPercent: 72,
            displayKind: .standardVesc,
            isStale: false,
            linkStage: .live,
            freshReadingsAt: regenAt
        )
        XCTAssertEqual(trustedRegen.label, .regen)
    }

    @MainActor
    private func efficiencyRide(vehicleKnown: Bool = true) -> (CutoutAppModel, SessionDriverSpy) {
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver)
        model.start()
        driver.emitPhase(.live)
        driver.fixtureLive = true
        model.device.refreshLink()
        if vehicleKnown {
            driver.onDeviceSessionSnapshotChange?(
                MobileDeviceSessionSnapshotDto(
                    connection: driver.rideSessionStateHandle.connectionAttemptSnapshot(),
                    identity: MobileDeviceIdentityDto(
                        protocol: .veteranLeaperkimNosfet, vehicleKind: .electricUnicycle,
                        classificationProvenance: .protocol, classificationRequirement: .resolved,
                        vescApplication: .absent, vescApplicationQuery: .resolved, model: nil)))
        }
        XCTAssertEqual(model.currentCockpitVehicleKind, vehicleKnown ? .electricUnicycle : .unknown)
        return (model, driver)
    }

    @MainActor
    func testRideEfficiencyDoesNotIntegratePowerOutsideBatteryPackDomain() {
        func sendMovingSample(
            to model: CutoutAppModel,
            driver: SessionDriverSpy,
            timestamp: UInt64,
            powerDomain: MobilePowerMeasurementDomainDto,
            powerMilliwatts: Int64 = 800_000,
            batteryCurrent: BatteryCurrent? = .currentOut(milliamps: 12_000)
        ) {
            driver.nowValue = timestamp
            let at = MonotonicMilliseconds(timestamp)
            let telemetry = TelemetrySnapshot(
                at: at,
                speed: Speed(value: 10_000),
                speedObservedAt: at,
                operatingState: .riding,
                batteryCurrent: batteryCurrent,
                batteryCurrentObservedAt: batteryCurrent == nil ? nil : at,
                power: Power(value: powerMilliwatts),
                powerDomain: powerDomain,
                powerObservedAt: at
            )
            driver.onDisplayStateChange?(
                RideDisplayState(
                    speed: SpeedReadout(millimetersPerSecond: 10_000),
                    telemetry: telemetry,
                    lastUpdate: at
                )
            )
        }

        for powerDomain in [MobilePowerMeasurementDomainDto.unknown, .motor, .rider] {
            let (nonPackModel, nonPackDriver) = efficiencyRide()
            sendMovingSample(to: nonPackModel, driver: nonPackDriver, timestamp: 20_000, powerDomain: powerDomain)
            sendMovingSample(to: nonPackModel, driver: nonPackDriver, timestamp: 50_000, powerDomain: powerDomain)
            let nonPackEfficiency = nonPackModel.rideEfficiencyTracker.projection(nowMs: 50_000, isStale: false)
            XCTAssertEqual(nonPackEfficiency.status, .unavailable, "Unexpected efficiency for \(powerDomain)")
            XCTAssertNil(nonPackEfficiency.whPerKmTenths, "Unexpected efficiency for \(powerDomain)")
        }

        for known in [false, true] {
            let (packModel, packDriver) = efficiencyRide(vehicleKnown: known)
            for timestamp in stride(from: 20_000, through: 50_000, by: 1_000) {
                sendMovingSample(
                    to: packModel, driver: packDriver, timestamp: UInt64(timestamp), powerDomain: .batteryPack)
            }
            let packEfficiency = packModel.rideEfficiencyTracker.projection(nowMs: 50_000, isStale: false)
            XCTAssertEqual(packEfficiency.status, known ? .ready : .unavailable)
            if known {
                XCTAssertNotNil(packEfficiency.whPerKmTenths)
            } else {
                XCTAssertNil(packEfficiency.whPerKmTenths)
            }
        }

        let (contradictoryModel, contradictoryDriver) = efficiencyRide()
        sendMovingSample(
            to: contradictoryModel,
            driver: contradictoryDriver,
            timestamp: 20_000,
            powerDomain: .batteryPack,
            powerMilliwatts: -800_000
        )
        sendMovingSample(
            to: contradictoryModel,
            driver: contradictoryDriver,
            timestamp: 50_000,
            powerDomain: .batteryPack,
            powerMilliwatts: -800_000
        )
        let contradictoryEfficiency = contradictoryModel.rideEfficiencyTracker.projection(
            nowMs: 50_000, isStale: false)
        XCTAssertEqual(contradictoryEfficiency.status, .unavailable)
        XCTAssertNil(contradictoryEfficiency.whPerKmTenths)
    }

    @MainActor
    func testRideEfficiencyUsesFreshEstimatedBatteryWhenReportedSourceIsStale() {
        let (model, driver) = efficiencyRide()

        for timestamp in stride(from: 20_000, through: 50_000, by: 1_000) {
            driver.nowValue = UInt64(timestamp)
            let at = MonotonicMilliseconds(UInt64(timestamp))
            let telemetry = TelemetrySnapshot(
                at: at,
                speed: Speed(value: 10_000),
                speedObservedAt: at,
                operatingState: .riding,
                batteryCurrent: .currentOut(milliamps: 12_000),
                batteryCurrentObservedAt: at,
                power: Power(value: 800_000),
                powerDomain: .batteryPack,
                powerObservedAt: at,
                packCapacityWh: 900,
                batteryLevelReported: BatteryLevel(value: 81),
                batteryLevelReportedObservedAt: MonotonicMilliseconds(UInt64(timestamp - 2_001)),
                batteryLevelEstimated: BatteryLevel(value: 74),
                batteryLevelEstimatedObservedAt: at
            )
            driver.onDisplayStateChange?(
                RideDisplayState(
                    speed: SpeedReadout(millimetersPerSecond: 10_000),
                    telemetry: telemetry,
                    lastUpdate: at
                )
            )
        }

        let projection = model.rideEfficiencyTracker.projection(nowMs: 50_000, isStale: false)
        XCTAssertEqual(projection.status, .ready)
        XCTAssertNotNil(projection.estimatedRangeMeters)
    }

    @MainActor
    func testDemoSessionProducesFreshWatchFrameAndUnitPreferenceToggle() async throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let driver = SessionDriverSpy(rows: [])
        let model = CutoutAppModel(core: driver, garageDatabase: database)
        model.start()
        await model.waitForRideDisplayPreferences()

        model.startDemoSession(profile: .electricUnicycle, baseMonotonicMs: 50_000)
        model.demoStep(toMs: 24_000)

        let metricPrefs = MobileRideDisplayPreferencesDto(
            faceStyle: .horizon,
            palette: .graphiteSignal,
            tiles: [.packVoltage, .batteryCurrent, .motorCurrent, .controllerTemperature],
            showSessionStrip: true,
            showEstimatedRange: true,
            useMetricUnits: true,
            alarmHeadroomPermille: 200
        )
        model.saveRideDisplayPreferences(metricPrefs)
        await model.waitForRideDisplayPreferences()

        let metricFrame = model.watchFrame()
        XCTAssertEqual(metricFrame.state, .live)
        XCTAssertTrue(metricFrame.fresh(at: Date()))
        XCTAssertEqual(metricFrame.rideMode, .balance)
        XCTAssertEqual(metricFrame.unit, "km/h")
        XCTAssertNotNil(metricFrame.speed)

        let imperialPrefs = MobileRideDisplayPreferencesDto(
            faceStyle: .horizon,
            palette: .graphiteSignal,
            tiles: [.packVoltage, .batteryCurrent, .motorCurrent, .controllerTemperature],
            showSessionStrip: true,
            showEstimatedRange: true,
            useMetricUnits: false,
            alarmHeadroomPermille: 250
        )
        model.saveRideDisplayPreferences(imperialPrefs)
        await model.waitForRideDisplayPreferences()

        let imperialFrame = model.watchFrame()
        XCTAssertEqual(imperialFrame.state, .live)
        XCTAssertEqual(imperialFrame.unit, "mph")

        model.startDemoSession(profile: .electricSkateboard)
        XCTAssertEqual(model.watchFrame().rideMode, .drive)

        model.exitDemoSession()
        XCTAssertNotEqual(model.watchFrame().state, .live)
    }

    @MainActor
    func testDemoWatchFrameIgnoresCachedRealDeviceTelemetryAndHonorsDropout() async throws {
        let suiteName = "CutoutAppModelTests.demoWatchCache.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let selected = CutoutUITestSessionFixture.euc.candidate
        let driver = SessionDriverSpy(rows: [selected.pickerRow])
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults),
            garageDatabase: database
        )
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: selected.platformIdentifier))
        try driver.verifyEuc(selected.platformIdentifier)
        await model.waitForRideDisplayPreferences()

        driver.nowValue = 10_000
        driver.emitPhase(.live)
        driver.onDisplayStateChange?(
            RideDisplayState(
                telemetry: TelemetrySnapshot(
                    at: .init(9_900),
                    speed: .init(value: 9_000),
                    speedObservedAt: .init(9_900),
                    batteryLevelReported: .init(value: 42),
                    batteryLevelReportedObservedAt: .init(9_900)
                ),
                lastUpdate: .init(9_900)
            )
        )
        let realFrame = model.watchFrame()
        XCTAssertEqual(realFrame.state, .live)
        XCTAssertEqual(realFrame.battery, 42)

        // Starting Demo after a real session must isolate Demo telemetry from cached real BLE state.
        model.startDemoSession(profile: .electricSkateboard, baseMonotonicMs: 50_000)
        model.demoStep(toMs: 24_000)
        let demoFrame = model.watchFrame()
        XCTAssertEqual(demoFrame.state, .live)
        XCTAssertEqual(demoFrame.rideMode, .drive)
        XCTAssertNotEqual(demoFrame.battery, 42)

        // Signal loss dropout marks watchFrame delayed immediately.
        model.demoInjectDropout()
        XCTAssertEqual(model.watchFrame().state, .delayed)

        // The real sample ages while the demo clock advances independently.
        driver.nowValue = 20_000
        // Exiting Demo must not resurrect the stale real BLE display cache.
        model.exitDemoSession()
        XCTAssertNotEqual(model.watchFrame().state, .live)

        // Expired nonzero speed on an otherwise fresh charging sample keeps Watch in .charging.
        driver.nowValue = 20_000
        driver.emitPhase(.live)
        driver.onDisplayStateChange?(
            RideDisplayState(
                telemetry: TelemetrySnapshot(
                    at: .init(19_900),
                    speed: .init(value: 4_000),
                    speedObservedAt: .init(10_000),  // expired relative to 20_000
                    operatingState: .standing,
                    batteryLevelReported: .init(value: 80),
                    batteryLevelReportedObservedAt: .init(19_900),
                    chargeMode: .charging
                ),
                lastUpdate: .init(19_900)
            )
        )
        let chargingFrame = model.watchFrame()
        XCTAssertEqual(chargingFrame.state, .charging)
        XCTAssertNil(chargingFrame.speed)

        // Expired 100% battery does not classify an otherwise fresh charging frame as BatteryFull (missing battery).
        driver.nowValue = 25_000
        driver.onDisplayStateChange?(
            RideDisplayState(
                telemetry: TelemetrySnapshot(
                    at: .init(24_900),
                    operatingState: .charging,
                    batteryLevelReported: .init(value: 100),
                    batteryLevelReportedObservedAt: .init(15_000),  // expired relative to 25_000
                    chargeMode: .charging
                ),
                lastUpdate: .init(24_900)
            )
        )
        let expiredBatteryCharging = model.watchFrame()
        XCTAssertEqual(expiredBatteryCharging.state, .charging)
        XCTAssertNil(expiredBatteryCharging.battery)
    }

    @MainActor
    func testCurrentCockpitVehicleKindStaysUnknownWithoutVerifiedSessionIdentity() async throws {
        let suiteName = "CutoutAppModelTests.unknownKind.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let selected = CutoutUITestSessionFixture.euc.candidate
        let driver = SessionDriverSpy(rows: [selected.pickerRow])
        let model = CutoutAppModel(
            core: driver,
            selectedDeviceStore: DevicePickerSelectionStore(defaults: defaults)
        )
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: selected.platformIdentifier))
        XCTAssertEqual(model.selectedConnectionRoute, .electricUnicycle)
        // Selected connection route must not substitute for live verified session vehicle identity.
        XCTAssertEqual(model.currentCockpitVehicleKind, .unknown)
        XCTAssertEqual(model.watchFrame().rideMode, .unavailable)
    }

    @MainActor
    func testCurrentCockpitVehicleKindTracksSameAttemptIdentitySettlement() throws {
        let selected = CutoutUITestSessionFixture.vesc.candidate
        let driver = SessionDriverSpy(rows: [selected.pickerRow])
        let model = CutoutAppModel(core: driver)
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: selected.platformIdentifier))

        let token = try XCTUnwrap(
            driver.rideSessionStateHandle.beginConnectionAttempt(
                platformIdentifier: selected.platformIdentifier, nowMs: 1
            ).token
        )
        _ = driver.rideSessionStateHandle.connectionLinkEstablished(token: token)
        _ = driver.rideSessionStateHandle.observeConnectionNotification(
            token: token,
            bytes: Data([
                2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101, 114, 104, 97, 115, 104, 0, 38, 208,
                3,
            ])
        )
        _ = driver.rideSessionStateHandle.resolveDeviceSession(
            token: token, identificationComplete: false, nowMs: 2
        )
        let linked = try XCTUnwrap(
            driver.rideSessionStateHandle.ingestDeviceSession(
                token: token,
                input: MobileSessionInputDto(
                    kind: .linkUp, monotonicMs: .init(milliseconds: 2), maxWriteLen: nil,
                    channel: Data(), bytes: Data())))
        let query = try XCTUnwrap(linked.result.outputs.compactMap(\.applicationQuery).first)
        XCTAssertTrue(
            driver.rideSessionStateHandle.markApplicationQueryTransport(
                token: token, queryId: query.queryId, fragmentIndex: 0, fragmentCount: 1,
                status: .submitted, monotonicMs: 2))
        _ = driver.rideSessionStateHandle.ingestDeviceSession(
            token: token,
            input: MobileSessionInputDto(
                kind: .tick, monotonicMs: .init(milliseconds: 3_000), maxWriteLen: nil,
                channel: Data(), bytes: Data()))
        let verifiedUnknown = driver.rideSessionStateHandle.deviceSessionSnapshot()
        let unknownIdentity = try XCTUnwrap(verifiedUnknown.identity)
        XCTAssertEqual(verifiedUnknown.connection.readiness, .verified)
        XCTAssertEqual(unknownIdentity.vehicleKind, .unknown)
        XCTAssertEqual(unknownIdentity.classificationRequirement, .userSelectionRequired)
        XCTAssertEqual(unknownIdentity.vescApplication, .absent)
        driver.onDeviceSessionSnapshotChange?(verifiedUnknown)
        driver.emitPhase(.subscribing)
        driver.emitPhase(.live)

        func rideLayout(for kind: MobileVehicleKindDto) -> MobileHorizonRideLayoutProjectionDto {
            mobileResolveHorizonRideLayout(
                input: MobileHorizonRideLayoutInputDto(
                    connectionGeneration: verifiedUnknown.connection.generation,
                    vehicleKind: kind,
                    isRefloatPackage: false,
                    speedAvailable: true,
                    batteryAvailable: true,
                    headroomAvailable: true,
                    powerAvailable: true,
                    footpadAvailable: true
                )
            )
        }

        XCTAssertEqual(model.phase, .live)
        XCTAssertEqual(model.currentCockpitVehicleKind, .unknown)
        XCTAssertEqual(rideLayout(for: model.currentCockpitVehicleKind).mode, .unavailable)
        XCTAssertEqual(model.device.deviceSessionSnapshot?.connection.token, token)

        driver.nowValue = 40_000
        let staleAt = MonotonicMilliseconds(1_000)
        driver.onDisplayStateChange?(
            RideDisplayState(
                speed: SpeedReadout(millimetersPerSecond: 12_000),
                telemetry: TelemetrySnapshot(
                    at: staleAt,
                    speed: Speed(value: 12_000),
                    speedObservedAt: staleAt,
                    operatingState: .riding,
                    pwmObservedAt: staleAt,
                    pwm: DutyCycle(permille: 900),
                    footpad: FootpadTelemetry(state: 3, contactState: .both)
                ),
                lastUpdate: staleAt
            )
        )

        let pendingLayout = rideLayout(for: model.currentCockpitVehicleKind)
        XCTAssertEqual(pendingLayout.mode, .unavailable)
        XCTAssertEqual(model.watchFrame().state, .delayed)

        XCTAssertTrue(
            driver.rideSessionStateHandle.configureConnectionVehicleKind(token: token, kind: .scooter))
        let resolvedScooter = driver.rideSessionStateHandle.deviceSessionSnapshot()
        XCTAssertEqual(resolvedScooter.connection.generation, verifiedUnknown.connection.generation)
        XCTAssertEqual(resolvedScooter.identity?.classificationRequirement, .resolved)
        XCTAssertEqual(resolvedScooter.identity?.classificationProvenance, .userProvided)
        driver.onDeviceSessionSnapshotChange?(resolvedScooter)

        XCTAssertEqual(model.currentCockpitVehicleKind, .scooter)
        let resolvedLayout = rideLayout(for: model.currentCockpitVehicleKind)
        XCTAssertEqual(resolvedLayout.mode, .drive)
        XCTAssertEqual(resolvedScooter.connection.readiness, .verified)
        XCTAssertEqual(resolvedScooter.connection.generation, verifiedUnknown.connection.generation)
        XCTAssertEqual(model.device.deviceSessionSnapshot?.connection.token, token)
        XCTAssertEqual(driver.rideSessionStateHandle.connectionAttemptSnapshot().token, token)
        XCTAssertEqual(driver.pairedPlatformIdentifiers, [selected.platformIdentifier])
        XCTAssertEqual(driver.disconnectCount, 0)

        let resolvedFrame = model.watchFrame()
        XCTAssertEqual(resolvedFrame.rideMode, .drive)
        XCTAssertEqual(resolvedFrame.state, .delayed)
        XCTAssertNil(resolvedFrame.speed, "The stale pre-settlement display signal must stay hidden")
        XCTAssertNil(resolvedFrame.footpad)
        XCTAssertNil(resolvedFrame.duty)
    }
}
