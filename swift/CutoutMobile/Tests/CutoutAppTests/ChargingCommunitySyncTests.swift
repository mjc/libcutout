import CutoutMobileFFI
import XCTest

@testable import CutoutApp

@MainActor
final class ChargingCommunitySyncTests: XCTestCase {
    func testRoutineSyncAndDeletedAccountHaveNoStatusMessage() {
        for status in [ChargingCommunitySyncStatus.notStarted, .syncing, .synced, .deleted] {
            XCTAssertNil(status.messageKey)
        }
        XCTAssertFalse(ChargingCommunitySyncStatus.deleted.canRetry)
        XCTAssertNotNil(ChargingCommunitySyncStatus.deletionPending.messageKey)
        XCTAssertFalse(ChargingCommunitySyncStatus.deletionPending.canRetry)
        XCTAssertNotNil(ChargingCommunitySyncStatus.offline.messageKey)
        XCTAssertNotNil(ChargingCommunitySyncStatus.conflict.messageKey)
    }

    func testDebugEnablementDisablesSyncForEveryUIFixtureSource() {
        XCTAssertFalse(
            ChargingCommunitySyncDebugEnablement.isSyncEnabled(
                environmentFixtureValue: "bluetooth-unavailable",
                persistedFixtureValue: nil,
                arguments: [],
                chargingFixtureEnabled: false
            ))
        XCTAssertFalse(
            ChargingCommunitySyncDebugEnablement.isSyncEnabled(
                environmentFixtureValue: nil,
                persistedFixtureValue: "euc",
                arguments: [],
                chargingFixtureEnabled: false
            ))
        XCTAssertFalse(
            ChargingCommunitySyncDebugEnablement.isSyncEnabled(
                environmentFixtureValue: nil,
                persistedFixtureValue: nil,
                arguments: ["-CUTOUT_UI_TEST_FIXTURE", "vesc"],
                chargingFixtureEnabled: false
            ))
        XCTAssertFalse(
            ChargingCommunitySyncDebugEnablement.isSyncEnabled(
                environmentFixtureValue: nil,
                persistedFixtureValue: nil,
                arguments: ["--seed-ui-test-charging-spots"],
                chargingFixtureEnabled: false
            ))
        XCTAssertFalse(
            ChargingCommunitySyncDebugEnablement.isSyncEnabled(
                environmentFixtureValue: nil,
                persistedFixtureValue: nil,
                arguments: ["--seed-ui-test-ride-history"],
                chargingFixtureEnabled: false
            ))
        XCTAssertFalse(
            ChargingCommunitySyncDebugEnablement.isSyncEnabled(
                environmentFixtureValue: nil,
                persistedFixtureValue: nil,
                arguments: ["--seed-ui-test-live-route"],
                chargingFixtureEnabled: false
            ))
        XCTAssertFalse(
            ChargingCommunitySyncDebugEnablement.isSyncEnabled(
                environmentFixtureValue: nil,
                persistedFixtureValue: nil,
                arguments: ["--ui-test-ride-secondary-readings", "--fail-ui-test-history-refresh-once"],
                chargingFixtureEnabled: false
            ))
        XCTAssertFalse(
            ChargingCommunitySyncDebugEnablement.isSyncEnabled(
                environmentFixtureValue: nil,
                persistedFixtureValue: nil,
                arguments: [],
                chargingFixtureEnabled: true
            ))
        XCTAssertTrue(
            ChargingCommunitySyncDebugEnablement.isSyncEnabled(
                environmentFixtureValue: nil,
                persistedFixtureValue: nil,
                arguments: ["--ordinary-launch-option"],
                chargingFixtureEnabled: false
            ))
    }

    func testRegistrationIsPersistedBeforeSyncAndQueuedWorkIsReported() async throws {
        let store = MemoryChargingCredentialStore()
        let recorder = SyncRecorder()
        let credential = ChargingCommunityCredential(identityID: "identity", token: "secret")
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                recorder.registrations += 1
                return credential
            },
            synchronize: { token in
                recorder.tokens.append(token)
                recorder.sawPersistedCredential = try await store.load() == .ready(credential)
                return MobileChargingSyncSummaryDto(
                    pendingCount: 2, downloaded: 3, uploaded: 1, outcome: .finished(result: .pending)
                )
            },
            sleep: { _ in },
            enabled: { true }
        )

        let result = await sync.run()

        XCTAssertEqual(result, .pending)
        XCTAssertEqual(recorder.registrations, 1)
        XCTAssertEqual(recorder.tokens, ["secret"])
        XCTAssertTrue(recorder.sawPersistedCredential)
        XCTAssertEqual(sync.pendingCount, 2)
        XCTAssertEqual(sync.downloaded, 3)
        XCTAssertEqual(sync.uploaded, 1)
        let stored = try await store.load()
        XCTAssertEqual(stored, .ready(credential))
    }

    func testKeychainFailureDoesNotRegisterAnotherIdentity() async {
        let store = MemoryChargingCredentialStore(failLoad: .locked)
        let recorder = SyncRecorder()
        let cachedDate = Date(timeIntervalSince1970: 1_700_000_000)
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                recorder.registrations += 1
                return ChargingCommunityCredential(identityID: "new", token: "new-token")
            },
            synchronize: { _ in
                XCTFail("Must not sync without a readable credential")
                throw MobileChargingError.Network
            },
            refreshDirectory: {
                recorder.directoryRefreshes += 1
                return MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 4, uploaded: 0, outcome: .finished(result: .synced)
                )
            },
            readLastUpdated: { UInt64(cachedDate.timeIntervalSince1970 * 1_000) },
            sleep: { _ in },
            enabled: { true }
        )

        let result = await sync.run()
        XCTAssertEqual(result, .storageUnavailable)
        XCTAssertEqual(recorder.registrations, 0)
        XCTAssertEqual(recorder.syncCalls, 0)
        XCTAssertEqual(recorder.directoryRefreshes, 1)
        XCTAssertEqual(sync.downloaded, 4)
        XCTAssertEqual(sync.lastUpdated, cachedDate)
    }

    func testSkippedPublicRefreshKeepsPersistedCacheDate() async {
        let store = MemoryChargingCredentialStore(failLoad: .locked)
        let recorder = SyncRecorder()
        let cachedDate = Date(timeIntervalSince1970: 1_700_000_123)
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                XCTFail("A locked credential must not register")
                return .init(identityID: "", token: "")
            },
            synchronize: { _ in
                XCTFail("A locked credential must not run authenticated sync")
                throw MobileChargingError.Network
            },
            refreshDirectory: {
                recorder.directoryRefreshes += 1
                return MobileChargingSyncSummaryDto(
                    pendingCount: 1, downloaded: 0, uploaded: 0, outcome: .moreWork
                )
            },
            readLastUpdated: { UInt64(cachedDate.timeIntervalSince1970 * 1_000) },
            sleep: { _ in },
            enabled: { true }
        )

        let result = await sync.run()

        XCTAssertEqual(result, .storageUnavailable)
        XCTAssertEqual(recorder.directoryRefreshes, 3)
        XCTAssertEqual(sync.downloaded, 0)
        XCTAssertEqual(sync.lastUpdated, cachedDate)
    }

    func testUncertainRegistrationRequiresExplicitRetry() async {
        let store = MemoryChargingCredentialStore(initial: .registrationStarted)
        let recorder = SyncRecorder()
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                recorder.registrations += 1
                return ChargingCommunityCredential(identityID: "identity", token: "secret")
            },
            synchronize: { _ in
                MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 0, uploaded: 0, outcome: .finished(result: .synced)
                )
            },
            sleep: { _ in },
            enabled: { true }
        )

        let firstResult = await sync.run()
        XCTAssertEqual(firstResult, .registrationUncertain)
        XCTAssertEqual(recorder.registrations, 0)
        let retryResult = await sync.run(explicitRetry: true)
        XCTAssertEqual(retryResult, .synced)
        XCTAssertEqual(recorder.registrations, 1)
    }

    func testLostRegistrationClaimDoesNotRetryIdentityCreationOnExplicitRetry() async {
        let store = MemoryChargingCredentialStore(
            loseRegistrationClaim: true,
            recordAfterLostClaim: .registrationStarted
        )
        let recorder = SyncRecorder()
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                recorder.registrations += 1
                return ChargingCommunityCredential(identityID: "identity", token: "secret")
            },
            synchronize: { _ in
                recorder.syncCalls += 1
                return MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 0, uploaded: 0, outcome: .finished(result: .synced)
                )
            },
            refreshDirectory: {
                recorder.directoryRefreshes += 1
                return MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 0, uploaded: 0, outcome: .finished(result: .synced)
                )
            },
            sleep: { _ in },
            enabled: { true }
        )

        let result = await sync.run(explicitRetry: true)

        XCTAssertEqual(result, .registrationUncertain)
        XCTAssertEqual(recorder.registrations, 0)
        XCTAssertEqual(recorder.syncCalls, 0)
        XCTAssertEqual(recorder.directoryRefreshes, 1)
    }

    func testLostRegistrationClaimUsesAReadyCredentialWithoutRegistering() async {
        let credential = ChargingCommunityCredential(identityID: "identity", token: "secret")
        let store = MemoryChargingCredentialStore(
            loseRegistrationClaim: true,
            recordAfterLostClaim: .ready(credential)
        )
        let recorder = SyncRecorder()
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                recorder.registrations += 1
                return ChargingCommunityCredential(identityID: "new", token: "new-token")
            },
            synchronize: { token in
                recorder.tokens.append(token)
                return MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 0, uploaded: 0,
                    outcome: .finished(result: .synced)
                )
            },
            sleep: { _ in },
            enabled: { true }
        )

        let result = await sync.run(explicitRetry: true)

        XCTAssertEqual(result, .synced)
        XCTAssertEqual(recorder.registrations, 0)
        XCTAssertEqual(recorder.tokens, ["secret"])
    }

    func testConcurrentRequestsCoalesceIntoFollowUpAndUnauthorizedKeepsCredential() async throws {
        let credential = ChargingCommunityCredential(identityID: "identity", token: "secret")
        let store = MemoryChargingCredentialStore(initial: .ready(credential))
        let recorder = SyncRecorder()
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                recorder.registrations += 1
                return ChargingCommunityCredential(identityID: "replacement", token: "replacement")
            },
            synchronize: { _ in
                recorder.syncCalls += 1
                try await Task.sleep(for: .milliseconds(20))
                throw MobileChargingError.Unauthorized
            },
            sleep: { _ in },
            enabled: { true }
        )

        async let first = sync.run()
        async let second = sync.run()
        async let third = sync.run()
        let results = await (first, second, third)

        XCTAssertEqual(results.0, .authenticationRequired)
        XCTAssertEqual(results.1, .authenticationRequired)
        XCTAssertEqual(results.2, .authenticationRequired)
        XCTAssertEqual(recorder.syncCalls, 2)
        XCTAssertEqual(recorder.registrations, 0)
        let stored = try await store.load()
        XCTAssertEqual(stored, .ready(credential))
    }

    func testOverlappingExplicitRetryUpgradesQueuedNextSync() async {
        let store = MemoryChargingCredentialStore(initial: .registrationStarted)
        let recorder = SyncRecorder()
        let gate = SyncRunGate()
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                recorder.registrations += 1
                return ChargingCommunityCredential(identityID: "identity", token: "secret")
            },
            synchronize: { token in
                recorder.syncCalls += 1
                recorder.tokens.append(token)
                return MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 0, uploaded: 0, outcome: .finished(result: .synced)
                )
            },
            refreshDirectory: {
                recorder.directoryRefreshes += 1
                await gate.suspend()
                return MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 0, uploaded: 0, outcome: .finished(result: .synced)
                )
            },
            sleep: { _ in },
            enabled: { true }
        )

        let first = Task { await sync.run(explicitRetry: false) }
        await gate.waitUntilStarted()
        let startedImmediately = sync.start(explicitRetry: true)
        XCTAssertFalse(startedImmediately)
        await gate.resume()
        let result = await first.value

        XCTAssertEqual(result, .synced)
        XCTAssertEqual(recorder.directoryRefreshes, 1)
        XCTAssertEqual(recorder.registrations, 1)
        XCTAssertEqual(recorder.syncCalls, 1)
        XCTAssertEqual(recorder.tokens, ["secret"])
    }

    func testRegistrationFailureWithPersistedStartedRecordReconcilesToUncertain() async throws {
        let store = MemoryChargingCredentialStore()
        let recorder = SyncRecorder()
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                recorder.registrations += 1
                throw MobileChargingError.Network
            },
            synchronize: { _ in
                recorder.syncCalls += 1
                return MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 0, uploaded: 0, outcome: .finished(result: .synced)
                )
            },
            refreshDirectory: {
                recorder.directoryRefreshes += 1
                return MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 2, uploaded: 0, outcome: .finished(result: .synced)
                )
            },
            sleep: { _ in },
            enabled: { true }
        )

        let result = await sync.run()

        XCTAssertEqual(result, .registrationUncertain)
        XCTAssertEqual(recorder.registrations, 1)
        XCTAssertEqual(recorder.syncCalls, 0)
        XCTAssertEqual(recorder.directoryRefreshes, 1)
        let persisted = try await store.load()
        XCTAssertEqual(persisted, .registrationStarted)
    }

    func testRegistrationFailureWithUnreadableReloadReconcilesToStorageUnavailable() async {
        let store = MemoryChargingCredentialStore(failLoadOnCall: 2)
        let recorder = SyncRecorder()
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                recorder.registrations += 1
                throw MobileChargingError.Network
            },
            synchronize: { _ in
                recorder.syncCalls += 1
                return MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 0, uploaded: 0, outcome: .finished(result: .synced)
                )
            },
            refreshDirectory: {
                recorder.directoryRefreshes += 1
                return MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 0, uploaded: 0, outcome: .finished(result: .synced)
                )
            },
            sleep: { _ in },
            enabled: { true }
        )

        let result = await sync.run()

        XCTAssertEqual(result, .storageUnavailable)
        XCTAssertEqual(recorder.registrations, 1)
        XCTAssertEqual(recorder.syncCalls, 0)
        XCTAssertEqual(recorder.directoryRefreshes, 1)
    }

    func testLostRegistrationClaimReconcilesDeletedAndPendingDeletionRecords() async {
        let credential = ChargingCommunityCredential(identityID: "identity", token: "secret")
        let cases: [(ChargingCredentialRecord, ChargingCommunitySyncStatus)] = [
            (.deleted, .deleted),
            (.deletionPending(credential), .deletionPending),
        ]
        for (record, expected) in cases {
            let store = MemoryChargingCredentialStore(
                loseRegistrationClaim: true,
                recordAfterLostClaim: record
            )
            let recorder = SyncRecorder()
            let sync = ChargingCommunitySync(
                credentialStore: store,
                registerIdentity: {
                    recorder.registrations += 1
                    return credential
                },
                synchronize: { _ in
                    recorder.syncCalls += 1
                    return MobileChargingSyncSummaryDto(
                        pendingCount: 0, downloaded: 0, uploaded: 0,
                        outcome: .finished(result: .synced)
                    )
                },
                refreshDirectory: {
                    recorder.directoryRefreshes += 1
                    return MobileChargingSyncSummaryDto(
                        pendingCount: 0, downloaded: 0, uploaded: 0,
                        outcome: .finished(result: .synced)
                    )
                },
                sleep: { _ in },
                enabled: { true }
            )

            let result = await sync.run()

            XCTAssertEqual(result, expected)
            XCTAssertEqual(recorder.registrations, 0)
            XCTAssertEqual(recorder.syncCalls, 0)
            XCTAssertEqual(recorder.directoryRefreshes, 1)
        }
    }

    func testNetworkRetriesAreBounded() async {
        let store = MemoryChargingCredentialStore(
            initial: .ready(ChargingCommunityCredential(identityID: "identity", token: "secret"))
        )
        let recorder = SyncRecorder()
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                XCTFail("Existing identity must be reused")
                return .init(identityID: "", token: "")
            },
            synchronize: { _ in
                recorder.syncCalls += 1
                throw MobileChargingError.Network
            },
            sleep: { _ in recorder.backoffCount += 1 },
            enabled: { true }
        )

        let result = await sync.run()
        XCTAssertEqual(result, .offline)
        XCTAssertEqual(recorder.syncCalls, 3)
        XCTAssertEqual(recorder.backoffCount, 2)
    }

    func testFirstErrorOfNewRunKeepsLastKnownPendingCount() async {
        let store = MemoryChargingCredentialStore(
            initial: .ready(ChargingCommunityCredential(identityID: "identity", token: "secret"))
        )
        var syncCalls = 0
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                XCTFail("Existing identity must be reused")
                return .init(identityID: "", token: "")
            },
            synchronize: { _ in
                syncCalls += 1
                if syncCalls == 1 {
                    return MobileChargingSyncSummaryDto(
                        pendingCount: 6, downloaded: 0, uploaded: 0, outcome: .finished(result: .pending)
                    )
                }
                throw MobileChargingError.Network
            },
            sleep: { _ in },
            enabled: { true }
        )

        let firstResult = await sync.run()
        XCTAssertEqual(firstResult, .pending)
        XCTAssertEqual(sync.pendingCount, 6)
        let secondResult = await sync.run()
        XCTAssertEqual(secondResult, .offline)
        XCTAssertEqual(sync.pendingCount, 6)
    }

    func testConflictOutcomePublishesProgressFromTheTerminalRound() async {
        let store = MemoryChargingCredentialStore(
            initial: .ready(ChargingCommunityCredential(identityID: "identity", token: "secret"))
        )
        let cachedDate = Date(timeIntervalSince1970: 1_700_000_456)
        var dateReads = 0
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                XCTFail("Existing identity must be reused")
                return .init(identityID: "", token: "")
            },
            synchronize: { _ in
                MobileChargingSyncSummaryDto(
                    pendingCount: 2,
                    downloaded: 4,
                    uploaded: 3,
                    outcome: .finished(result: .conflict)
                )
            },
            readLastUpdated: {
                dateReads += 1
                return UInt64(cachedDate.timeIntervalSince1970 * 1_000)
            },
            sleep: { _ in },
            enabled: { true }
        )

        let result = await sync.run()

        XCTAssertEqual(result, .conflict)
        XCTAssertEqual(sync.pendingCount, 2)
        XCTAssertEqual(sync.downloaded, 4)
        XCTAssertEqual(sync.uploaded, 3)
        XCTAssertEqual(dateReads, 2)
        XCTAssertEqual(sync.lastUpdated, cachedDate)
    }

    func testSyncedRoundProjectsStatusAndPrefersPersistedTimestampOverClock() async {
        let store = MemoryChargingCredentialStore(
            initial: .ready(ChargingCommunityCredential(identityID: "identity", token: "secret"))
        )
        let persistedMs: UInt64 = 1_700_000_123_000
        let clockMs: UInt64 = 1_700_000_999_000
        weak var syncRef: ChargingCommunitySync?
        var inFlightStatus: ChargingCommunitySyncStatus?
        var inFlightOwnerStatus: MobileChargingCommunitySyncStatusDto?
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                XCTFail("Existing identity must be reused")
                return .init(identityID: "", token: "")
            },
            synchronize: { _ in
                inFlightStatus = syncRef?.status
                inFlightOwnerStatus = syncRef?.owner.syncSnapshot().status
                return MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 1, uploaded: 0, outcome: .finished(result: .synced)
                )
            },
            readLastUpdated: { persistedMs },
            sleep: { _ in },
            enabled: { true },
            nowUnixMs: { clockMs }
        )
        syncRef = sync

        XCTAssertEqual(sync.status, .notStarted)
        XCTAssertEqual(sync.owner.syncSnapshot().status, .notStarted)
        let result = await sync.run()

        XCTAssertEqual(inFlightStatus, .syncing)
        XCTAssertEqual(inFlightOwnerStatus, .syncing)
        XCTAssertEqual(result, .synced)
        XCTAssertEqual(sync.status, .synced)
        XCTAssertEqual(sync.owner.syncSnapshot().status, .synced)
        XCTAssertEqual(sync.owner.syncSnapshot().lastUpdatedUnixMs, persistedMs)
        XCTAssertEqual(sync.lastUpdated, Date(timeIntervalSince1970: Double(persistedMs) / 1_000))
    }

    func testSyncedRoundRecordsInjectedClockWhenPersistedTimestampIsMissing() async {
        let store = MemoryChargingCredentialStore(
            initial: .ready(ChargingCommunityCredential(identityID: "identity", token: "secret"))
        )
        let clockMs: UInt64 = 1_700_000_777_000
        weak var syncRef: ChargingCommunitySync?
        var observedDuringSync: MobileChargingCommunitySyncStatusDto?
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                XCTFail("Existing identity must be reused")
                return .init(identityID: "", token: "")
            },
            synchronize: { _ in
                MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 0, uploaded: 0, outcome: .finished(result: .synced)
                )
            },
            readLastUpdated: { nil },
            sleep: { _ in },
            enabled: { true },
            nowUnixMs: { clockMs }
        )
        syncRef = sync
        sync.observeRounds(owner: self) { _, _, _ in
            observedDuringSync = syncRef?.owner.syncSnapshot().status
        }

        let result = await sync.run()

        XCTAssertEqual(result, .synced)
        XCTAssertEqual(observedDuringSync, .synced)
        XCTAssertEqual(sync.owner.syncSnapshot().lastUpdatedUnixMs, clockMs)
        XCTAssertEqual(sync.lastUpdated, Date(timeIntervalSince1970: Double(clockMs) / 1_000))
    }

    func testNoIdentityStaysUnregisteredAndCredentialRemainsUntilConfirmation() async throws {
        let store = MemoryDeletionCredentialStore()
        var deletionCalls = 0
        let deletion = ChargingCommunityAccountDeletion(
            credentialStore: store,
            sync: makeDeletionTestSync(store: store),
            deleteAccount: { _ in
                deletionCalls += 1
                return 1
            }
        )

        await deletion.refresh()
        XCTAssertEqual(deletion.state, .noAccount)
        let emptyRecord = try await store.load()
        XCTAssertNil(emptyRecord)
        await deletion.deleteAccount()
        XCTAssertEqual(deletionCalls, 0)
        let stillEmptyRecord = try await store.load()
        XCTAssertNil(stillEmptyRecord)

        let credential = ChargingCommunityCredential(identityID: "account", token: "secret")
        let activeStore = MemoryDeletionCredentialStore(initial: .ready(credential))
        let cancelledFlow = ChargingCommunityAccountDeletion(
            credentialStore: activeStore,
            sync: makeDeletionTestSync(store: activeStore),
            deleteAccount: { _ in
                XCTFail("Confirmation was cancelled, so deletion must not be submitted")
                return 1
            }
        )
        await cancelledFlow.refresh()
        XCTAssertEqual(cancelledFlow.state, .active)
        let activeRecord = try await activeStore.load()
        XCTAssertEqual(activeRecord, .ready(credential))
    }

    func testConfirmedDeletionKeepsCredentialUntilSuccessThenStoresTombstone() async throws {
        let credential = ChargingCommunityCredential(identityID: "account", token: "secret")
        let store = MemoryDeletionCredentialStore(initial: .ready(credential))
        var submittedTokens = [String]()
        let deletion = ChargingCommunityAccountDeletion(
            credentialStore: store,
            sync: makeDeletionTestSync(store: store),
            deleteAccount: { token in
                let recordDuringRequest = try await store.load()
                XCTAssertEqual(recordDuringRequest, .deletionPending(credential))
                submittedTokens.append(token)
                return 42
            }
        )

        await deletion.refresh()
        await deletion.deleteAccount()

        XCTAssertEqual(submittedTokens, ["secret"])
        XCTAssertEqual(deletion.state, .deleted)
        XCTAssertEqual(deletion.completedAtMilliseconds, 42)
        let recordAfterSuccess = try await store.load()
        XCTAssertEqual(recordAfterSuccess, .deleted)
    }

    func testAmbiguousFailureSurvivesRelaunchAndRetriesWithTheOriginalCredential() async throws {
        let credential = ChargingCommunityCredential(identityID: "account", token: "secret")
        let store = MemoryDeletionCredentialStore(initial: .ready(credential))
        var firstAttempt = true
        let firstLaunch = ChargingCommunityAccountDeletion(
            credentialStore: store,
            sync: makeDeletionTestSync(store: store),
            deleteAccount: { _ in
                if firstAttempt {
                    firstAttempt = false
                    throw MobileChargingError.Network
                }
                return 84
            }
        )

        await firstLaunch.refresh()
        await firstLaunch.deleteAccount()
        XCTAssertEqual(firstLaunch.state, .deletionPending)
        let recordAfterAmbiguousFailure = try await store.load()
        XCTAssertEqual(recordAfterAmbiguousFailure, .deletionPending(credential))

        let relaunched = ChargingCommunityAccountDeletion(
            credentialStore: store,
            sync: makeDeletionTestSync(store: store),
            deleteAccount: { token in
                XCTAssertEqual(token, credential.token)
                return 85
            }
        )
        await relaunched.refresh()
        XCTAssertEqual(relaunched.state, .deletionPending)
        await relaunched.deleteAccount()
        XCTAssertEqual(relaunched.state, .deleted)
        let recordAfterRetry = try await store.load()
        XCTAssertEqual(recordAfterRetry, .deleted)
    }

    func testKeychainCleanupFailureRemainsRetryable() async throws {
        let credential = ChargingCommunityCredential(identityID: "account", token: "secret")
        let store = MemoryDeletionCredentialStore(initial: .ready(credential), failFinishDeletionCount: 1)
        var deletionCalls = 0
        let deletion = ChargingCommunityAccountDeletion(
            credentialStore: store,
            sync: makeDeletionTestSync(store: store),
            deleteAccount: { _ in
                deletionCalls += 1
                return UInt64(deletionCalls)
            }
        )

        await deletion.refresh()
        await deletion.deleteAccount()
        XCTAssertEqual(deletion.state, .deletionPending)
        let recordAfterCleanupFailure = try await store.load()
        XCTAssertEqual(recordAfterCleanupFailure, .deletionPending(credential))
        await deletion.deleteAccount()
        XCTAssertEqual(deletion.state, .deleted)
        XCTAssertEqual(deletionCalls, 2)
        let recordAfterCleanupRetry = try await store.load()
        XCTAssertEqual(recordAfterCleanupRetry, .deleted)
    }

    func testConfirmedDeletionClearsObsoleteSyncCounts() async throws {
        let credential = ChargingCommunityCredential(identityID: "account", token: "secret")
        let store = MemoryDeletionCredentialStore(initial: .ready(credential))
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                XCTFail("Deletion must not register an account")
                throw MobileChargingError.Unauthorized
            },
            synchronize: { _ in
                MobileChargingSyncSummaryDto(
                    pendingCount: 2, downloaded: 3, uploaded: 1,
                    outcome: .finished(result: .pending)
                )
            },
            sleep: { _ in }, enabled: { true }
        )
        _ = await sync.run()
        XCTAssertEqual(sync.pendingCount, 2)
        let deletion = ChargingCommunityAccountDeletion(
            credentialStore: store, sync: sync, deleteAccount: { _ in 42 }
        )
        await deletion.refresh()
        await deletion.deleteAccount()
        XCTAssertEqual(deletion.state, .deleted)
        XCTAssertEqual(sync.status, .deleted)
        XCTAssertEqual(sync.pendingCount, 0)
        XCTAssertEqual(sync.downloaded, 0)
        XCTAssertEqual(sync.uploaded, 0)
    }

    func testPendingDeletionFailureResumesOnlyPublicRefreshInTheSameProcess() async throws {
        for failsCleanup in [false, true] {
            let credential = ChargingCommunityCredential(identityID: "account", token: "secret")
            let store = MemoryDeletionCredentialStore(
                initial: .ready(credential), failFinishDeletionCount: failsCleanup ? 1 : 0
            )
            var publicRefreshes = 0
            let sync = ChargingCommunitySync(
                credentialStore: store,
                registerIdentity: {
                    XCTFail("Pending deletion must not register a replacement account")
                    throw MobileChargingError.Unauthorized
                },
                synchronize: { _ in
                    XCTFail("Pending deletion must not synchronize with the old credential")
                    throw MobileChargingError.Unauthorized
                },
                refreshDirectory: {
                    publicRefreshes += 1
                    return MobileChargingSyncSummaryDto(
                        pendingCount: 0, downloaded: 0, uploaded: 0,
                        outcome: .finished(result: .synced)
                    )
                },
                sleep: { _ in }, enabled: { true }
            )
            let deletion = ChargingCommunityAccountDeletion(
                credentialStore: store, sync: sync,
                deleteAccount: { _ in
                    if !failsCleanup { throw MobileChargingError.Network }
                    return 42
                }
            )
            await deletion.refresh()
            await deletion.deleteAccount()
            XCTAssertEqual(deletion.state, .deletionPending)
            XCTAssertEqual(sync.status, .deletionPending)
            let status = await sync.run(explicitRetry: true)
            XCTAssertEqual(status, .deletionPending)
            XCTAssertEqual(publicRefreshes, 1)
        }
    }

    func testDeletedTombstonePreventsRegistrationAndOldIdentitySync() async throws {
        let store = MemoryDeletionCredentialStore(initial: .deleted)
        var registrations = 0
        var syncCalls = 0
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                registrations += 1
                return ChargingCommunityCredential(identityID: "new", token: "new-token")
            },
            synchronize: { _ in
                syncCalls += 1
                return MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 0, uploaded: 0,
                    outcome: .finished(result: .synced)
                )
            },
            sleep: { _ in },
            enabled: { true }
        )

        let result = await sync.run()
        XCTAssertEqual(result, .deleted)
        XCTAssertEqual(registrations, 0)
        XCTAssertEqual(syncCalls, 0)
    }

    private func makeDeletionTestSync(store: any ChargingCredentialStore) -> ChargingCommunitySync {
        ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                XCTFail("Deletion must not register an account")
                return .init(identityID: "", token: "")
            },
            synchronize: { _ in
                MobileChargingSyncSummaryDto(
                    pendingCount: 0, downloaded: 0, uploaded: 0,
                    outcome: .finished(result: .synced)
                )
            },
            sleep: { _ in },
            enabled: { true }
        )
    }
}

private actor MemoryDeletionCredentialStore: ChargingCredentialStore {
    private var record: ChargingCredentialRecord?
    private var finishDeletionFailures: Int

    init(initial: ChargingCredentialRecord? = nil, failFinishDeletionCount: Int = 0) {
        record = initial
        finishDeletionFailures = failFinishDeletionCount
    }

    func load() async throws -> ChargingCredentialRecord? { record }

    func beginRegistration() async throws -> Bool {
        guard record == nil else { return false }
        record = .registrationStarted
        return true
    }

    func save(_ credential: ChargingCommunityCredential) async throws {
        guard record == .registrationStarted else { throw ChargingCredentialStoreError.unavailable }
        record = .ready(credential)
    }

    func markDeletionPending(_ credential: ChargingCommunityCredential) async throws {
        guard record == .ready(credential) || record == .deletionPending(credential) else {
            throw ChargingCredentialStoreError.unavailable
        }
        record = .deletionPending(credential)
    }

    func finishDeletion(token: String) async throws {
        guard case .deletionPending(let credential) = record, credential.token == token else {
            throw ChargingCredentialStoreError.unavailable
        }
        if finishDeletionFailures > 0 {
            finishDeletionFailures -= 1
            throw ChargingCredentialStoreError.unavailable
        }
        record = .deleted
    }
}

private actor MemoryChargingCredentialStore: ChargingCredentialStore {
    private var record: ChargingCredentialRecord?
    private let loadFailure: ChargingCredentialStoreError?
    private let failLoadOnCall: Int?
    private var loadCalls = 0
    private let loseRegistrationClaim: Bool
    private let recordAfterLostClaim: ChargingCredentialRecord?
    private let beforeLoad: (@Sendable () async -> Void)?

    init(
        initial: ChargingCredentialRecord? = nil,
        failLoad: ChargingCredentialStoreError? = nil,
        failLoadOnCall: Int? = nil,
        loseRegistrationClaim: Bool = false,
        recordAfterLostClaim: ChargingCredentialRecord? = nil,
        beforeLoad: (@Sendable () async -> Void)? = nil
    ) {
        record = initial
        loadFailure = failLoad
        self.failLoadOnCall = failLoadOnCall
        self.loseRegistrationClaim = loseRegistrationClaim
        self.recordAfterLostClaim = recordAfterLostClaim
        self.beforeLoad = beforeLoad
    }

    func load() async throws -> ChargingCredentialRecord? {
        loadCalls += 1
        if let loadFailure { throw loadFailure }
        if let failLoadOnCall, loadCalls == failLoadOnCall {
            throw ChargingCredentialStoreError.unavailable
        }
        let snapshot = record
        await beforeLoad?()
        return snapshot
    }

    func beginRegistration() async throws -> Bool {
        if loseRegistrationClaim {
            record = recordAfterLostClaim
            return false
        }
        guard record == nil else { return false }
        record = .registrationStarted
        return true
    }

    func save(_ credential: ChargingCommunityCredential) async throws {
        guard record == .registrationStarted else {
            throw ChargingCredentialStoreError.unavailable
        }
        record = .ready(credential)
    }

    func markDeletionPending(_ credential: ChargingCommunityCredential) async throws {
        guard record == .ready(credential) || record == .deletionPending(credential) else {
            throw ChargingCredentialStoreError.unavailable
        }
        record = .deletionPending(credential)
    }

    func finishDeletion(token: String) async throws {
        guard case .deletionPending(let credential) = record, credential.token == token else {
            throw ChargingCredentialStoreError.unavailable
        }
        record = .deleted
    }
}

@MainActor
private final class SyncRecorder {
    var registrations = 0
    var syncCalls = 0
    var directoryRefreshes = 0
    var backoffCount = 0
    var tokens = [String]()
    var sawPersistedCredential = false
}

@MainActor
final class ChargingContentReportTests: XCTestCase {
    func testCaptureCancellationAndDeletionOnlyLoadAnExistingCredential() async throws {
        let credential = ChargingCommunityCredential(identityID: UUID().uuidString, token: "test-token")
        let records: [ChargingCredentialRecord?] = [nil, .registrationStarted, .deletionPending(credential), .deleted]
        for record in records {
            let store = MemoryChargingCredentialStore(initial: record)
            var registrations = 0
            let sync = ChargingCommunitySync(
                credentialStore: store,
                registerIdentity: {
                    registrations += 1
                    return credential
                },
                synchronize: { _ in throw MobileChargingError.Network },
                sleep: { _ in }, enabled: { false }
            )
            let received = try await sync.existingCredentialForCaptureSubmission()
            XCTAssertNil(received)
            XCTAssertEqual(registrations, 0)
        }
    }

    func testExplicitCaptureCredentialDoesNotEnableChargingSyncOrUploadQueuedEdits() async throws {
        let credential = ChargingCommunityCredential(identityID: UUID().uuidString, token: "test-token")
        let store = MemoryChargingCredentialStore()
        var registrations = 0
        var queuedUploads = 0
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                registrations += 1
                return credential
            },
            synchronize: { _ in
                queuedUploads += 1
                throw MobileChargingError.Network
            },
            sleep: { _ in }, enabled: { false }
        )

        let received = try await sync.credentialForCaptureSubmission()
        XCTAssertEqual(received, credential)
        XCTAssertEqual(registrations, 1)
        XCTAssertEqual(queuedUploads, 0)
        XCTAssertEqual(sync.status, .notStarted)
        do {
            _ = try await sync.credentialForReport()
            XCTFail("Charging report enablement must retain its existing guard")
        } catch {
            XCTAssertEqual(error as? MobileChargingError, .Unavailable)
        }
    }

    func testExplicitCaptureSendRetriesAFailedRegistrationWithoutSyncingChargingEdits() async throws {
        let credential = ChargingCommunityCredential(identityID: UUID().uuidString, token: "test-token")
        let store = MemoryChargingCredentialStore()
        var registrations = 0
        var uploads = 0
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                registrations += 1
                if registrations == 1 { throw MobileChargingError.Network }
                return credential
            },
            synchronize: { _ in
                uploads += 1
                throw MobileChargingError.Network
            },
            sleep: { _ in }, enabled: { false }
        )
        do {
            _ = try await sync.credentialForCaptureSubmission()
            XCTFail("The first registration request must fail")
        } catch {
            XCTAssertEqual(error as? MobileChargingError, .Network)
        }
        XCTAssertEqual(registrations, 1)
        let received = try await sync.credentialForCaptureSubmission()
        XCTAssertEqual(received, credential)
        XCTAssertEqual(registrations, 2)
        XCTAssertEqual(uploads, 0)
        XCTAssertEqual(sync.status, .notStarted)
    }

    func testExplicitCaptureCredentialRejectsAReadThatCrossesAccountDeletionABA() async throws {
        let entered = expectation(description: "Capture credential load suspended")
        let gate = ReportCredentialLoadGate(entered: entered)
        let credential = ChargingCommunityCredential(identityID: UUID().uuidString, token: "test-token")
        let store = MemoryChargingCredentialStore(
            initial: .ready(credential), beforeLoad: { await gate.suspend() }
        )
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: { throw MobileChargingError.Network },
            synchronize: { _ in throw MobileChargingError.Network },
            sleep: { _ in }, enabled: { false }
        )
        let request = Task { try await sync.credentialForCaptureSubmission() }
        await fulfillment(of: [entered], timeout: 2)
        let deletionGeneration = await sync.pauseForAccountDeletion()
        try await store.markDeletionPending(credential)
        try await store.finishDeletion(token: credential.token)
        XCTAssertTrue(sync.allowPublicRefreshAfterDeletion(generation: deletionGeneration))
        await gate.resume()

        do {
            _ = try await request.value
            XCTFail("A stale capture credential must not survive account deletion")
        } catch {
            XCTAssertEqual(error as? MobileChargingError, .Unavailable)
        }
    }

    func testDisabledFixtureCannotRegisterOrSubmitToTheLiveService() async {
        var registrations = 0
        let sync = ChargingCommunitySync(
            credentialStore: MemoryChargingCredentialStore(),
            registerIdentity: {
                registrations += 1
                throw MobileChargingError.Network
            },
            synchronize: { _ in throw MobileChargingError.Network },
            sleep: { _ in }, enabled: { false }
        )
        do {
            _ = try await sync.credentialForReport()
            XCTFail("Fixture service access must remain disabled")
        } catch {
            XCTAssertEqual(error as? MobileChargingError, .Unavailable)
        }
        XCTAssertEqual(registrations, 0)
    }

    func testRetryPreservesTheOriginalReportAndOnlyAReceiptShowsSuccess() async {
        var requests = [MobileChargingContentReport]()
        let model = ChargingContentReportModel(remoteID: UUID().uuidString) { report in
            requests.append(report)
            if requests.count == 1 { throw MobileChargingError.Network }
            return MobileChargingReportReceiptDto(reportId: "confirmed-report")
        }
        model.details = "Offensive instructions."
        await model.send()
        XCTAssertEqual(model.state, .failed("charging.report.failed"))
        model.details = "A later edit cannot change an ambiguous report."
        await model.send()
        XCTAssertEqual(model.state, .sent("confirmed-report"))
        XCTAssertEqual(requests.count, 2)
        XCTAssertEqual(requests[0].operationId(), requests[1].operationId())
        await model.send()
        XCTAssertEqual(requests.count, 2)
    }

    func testReopenedSheetUsesRustPendingReportAndRejectsDeletedAccountReceipt() async {
        let owner = MobileChargingCommunityOwner()
        let spot = UUID().uuidString
        let first = ChargingContentReportModel(remoteID: spot, owner: owner) { _ in
            throw MobileChargingError.Network
        }
        first.details = "Access changed"
        await first.send()
        let next = ChargingContentReportModel(remoteID: spot, owner: owner) { _ in
            let generation = owner.beginDeletion()
            XCTAssertTrue(owner.finishDeletion(generation: generation, deleted: true))
            return MobileChargingReportReceiptDto(reportId: "late")
        }
        XCTAssertTrue(next.hasPendingReport)
        XCTAssertEqual(next.details, "Access changed")
        await next.send()
        XCTAssertFalse(next.hasPendingReport)
        XCTAssertEqual(next.state, .failed("charging.report.unavailable"))
    }

    func testInvalidReportDetailsRemainEditableWithoutSending() async {
        var submissions = 0
        let model = ChargingContentReportModel(remoteID: UUID().uuidString) { _ in
            submissions += 1
            return MobileChargingReportReceiptDto(reportId: "should-not-send")
        }
        model.details = String(repeating: "é", count: 501)
        await model.send()
        XCTAssertEqual(model.state, .failed("charging.report.invalid_details"))
        XCTAssertFalse(model.hasPendingReport)
        XCTAssertEqual(submissions, 0)
    }

    func testReportPresentsPausedOrDeletedPublicIdentityAsUnavailable() async {
        let model = ChargingContentReportModel(remoteID: UUID().uuidString) { _ in
            throw MobileChargingError.Unavailable
        }

        await model.send()

        XCTAssertEqual(model.state, .failed("charging.report.unavailable"))
    }

    func testExplicitReportRegistersAndPersistsWithoutSyncingQueuedContributions() async throws {
        let store = MemoryChargingCredentialStore()
        let credential = ChargingCommunityCredential(
            identityID: UUID().uuidString, token: String(repeating: "a", count: 64))
        var registrations = 0
        var syncCalls = 0
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                registrations += 1
                return credential
            },
            synchronize: { _ in
                syncCalls += 1
                throw MobileChargingError.Network
            },
            sleep: { _ in }, enabled: { true }
        )
        let received = try await sync.credentialForReport()
        XCTAssertEqual(received, credential)
        let persisted = try await store.load()
        XCTAssertEqual(persisted, .ready(credential))
        let again = try await sync.credentialForReport()
        XCTAssertEqual(again, credential)
        XCTAssertEqual(registrations, 1)
        XCTAssertEqual(syncCalls, 0)
    }

    func testReportAdmissionPausesWithAccountDeletionAndResumesAfterUnmarkedFailure() async throws {
        let credential = ChargingCommunityCredential(identityID: UUID().uuidString, token: "test-token")
        let store = MemoryChargingCredentialStore(initial: .ready(credential))
        let sync = reportSync(store: store)
        let deletionGeneration = await sync.pauseForAccountDeletion()
        do {
            _ = try await sync.credentialForReport()
            XCTFail("Deleting an account must stop new report admission")
        } catch {
            XCTAssertEqual(error as? MobileChargingError, .Unavailable)
        }
        XCTAssertTrue(sync.resumeAfterUnmarkedDeletionFailure(generation: deletionGeneration))
        let restored = try await sync.credentialForReport()
        XCTAssertEqual(restored, credential)
    }

    func testAccountDeletionRejectsAReadyCredentialLoadedAfterThePause() async {
        let entered = expectation(description: "Report credential load suspended")
        let gate = ReportCredentialLoadGate(entered: entered)
        let credential = ChargingCommunityCredential(identityID: UUID().uuidString, token: "test-token")
        let store = MemoryChargingCredentialStore(
            initial: .ready(credential), beforeLoad: { await gate.suspend() }
        )
        let sync = reportSync(store: store)
        let report = Task { try await sync.credentialForReport() }
        await fulfillment(of: [entered], timeout: 2)
        await sync.pauseForAccountDeletion()
        await gate.resume()
        do {
            _ = try await report.value
            XCTFail("A ready credential read must not cross account-deletion admission")
        } catch {
            XCTAssertEqual(error as? MobileChargingError, .Unavailable)
        }
    }

    func testAccountDeletionRejectsCredentialFromRegistrationClaimRace() async throws {
        let entered = expectation(description: "second report credential load suspended")
        let gate = ReportCredentialLoadGate(entered: entered)
        let credential = ChargingCommunityCredential(identityID: UUID().uuidString, token: "test-token")
        let store = MemoryChargingCredentialStore(
            loseRegistrationClaim: true,
            recordAfterLostClaim: .ready(credential),
            beforeLoad: { await gate.suspendSecondLoad() }
        )
        let sync = reportSync(store: store)
        let report = Task { try await sync.credentialForReport() }
        await fulfillment(of: [entered], timeout: 2)

        await sync.pauseForAccountDeletion()
        try await store.markDeletionPending(credential)
        await gate.resume()

        do {
            _ = try await report.value
            XCTFail("A report must not return a credential after deletion admission closes")
        } catch {
            XCTAssertEqual(error as? MobileChargingError, .Unavailable)
        }
    }

    func testAccountDeletionABARejectsStaleLostClaimCredentialAfterPublicRefreshResumes() async throws {
        let credential = ChargingCommunityCredential(identityID: UUID().uuidString, token: "test-token")
        for completesDeletion in [false, true] {
            let entered = expectation(description: "second report credential load suspended")
            let gate = ReportCredentialLoadGate(entered: entered)
            let store = MemoryChargingCredentialStore(
                loseRegistrationClaim: true,
                recordAfterLostClaim: .ready(credential),
                beforeLoad: { await gate.suspendSecondLoad() }
            )
            let sync = reportSync(store: store)
            let report = Task { try await sync.credentialForReport() }
            await fulfillment(of: [entered], timeout: 2)

            let deletionGeneration = await sync.pauseForAccountDeletion()
            try await store.markDeletionPending(credential)
            if completesDeletion {
                try await store.finishDeletion(token: credential.token)
                XCTAssertTrue(sync.allowPublicRefreshAfterDeletion(generation: deletionGeneration))
            } else {
                XCTAssertTrue(sync.allowPublicRefreshWhileDeletionPending(generation: deletionGeneration))
            }
            await gate.resume()

            do {
                _ = try await report.value
                XCTFail("A stale credential must not cross completed or pending deletion")
            } catch {
                XCTAssertEqual(error as? MobileChargingError, .Unavailable)
            }
        }
    }

    func testAccountDeletionRejectsFirstCredentialSnapshotAfterDeletionCompletes() async throws {
        let entered = expectation(description: "first report credential load suspended")
        let gate = ReportCredentialLoadGate(entered: entered)
        let credential = ChargingCommunityCredential(identityID: UUID().uuidString, token: "test-token")
        let store = MemoryChargingCredentialStore(
            initial: .ready(credential), beforeLoad: { await gate.suspend() }
        )
        let sync = reportSync(store: store)
        let report = Task { try await sync.credentialForReport() }
        await fulfillment(of: [entered], timeout: 2)

        let deletionGeneration = await sync.pauseForAccountDeletion()
        try await store.markDeletionPending(credential)
        try await store.finishDeletion(token: credential.token)
        XCTAssertTrue(sync.allowPublicRefreshAfterDeletion(generation: deletionGeneration))
        await gate.resume()

        do {
            _ = try await report.value
            XCTFail("A stale first-load credential must not cross completed deletion")
        } catch {
            XCTAssertEqual(error as? MobileChargingError, .Unavailable)
        }
    }

    func testStaleDeletionCompletionCannotClearOrFinishNewerDeletionState() async {
        let sync = reportSync(store: MemoryChargingCredentialStore())
        let staleGeneration = await sync.pauseForAccountDeletion()
        let currentGeneration = await sync.pauseForAccountDeletion()

        XCTAssertNotEqual(staleGeneration, currentGeneration)
        XCTAssertFalse(sync.allowPublicRefreshAfterDeletion(generation: staleGeneration))
        XCTAssertFalse(sync.allowPublicRefreshWhileDeletionPending(generation: staleGeneration))
        XCTAssertFalse(sync.resumeAfterUnmarkedDeletionFailure(generation: staleGeneration))
        XCTAssertTrue(sync.isDeletionCurrent(currentGeneration))
        XCTAssertEqual(sync.status, .notStarted)

        XCTAssertTrue(sync.allowPublicRefreshWhileDeletionPending(generation: currentGeneration))
        XCTAssertEqual(sync.status, .deletionPending)
        XCTAssertFalse(sync.allowPublicRefreshAfterDeletion(generation: staleGeneration))
        XCTAssertFalse(sync.allowPublicRefreshWhileDeletionPending(generation: staleGeneration))
        XCTAssertFalse(sync.resumeAfterUnmarkedDeletionFailure(generation: staleGeneration))
        XCTAssertEqual(sync.status, .deletionPending)
    }

    private func reportSync(store: any ChargingCredentialStore) -> ChargingCommunitySync {
        ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                XCTFail("An existing account must not be registered again")
                throw MobileChargingError.Network
            },
            synchronize: { _ in throw MobileChargingError.Network },
            sleep: { _ in }, enabled: { true }
        )
    }

    func testReportDoesNotRecreateAnUncertainIdentity() async {
        let store = MemoryChargingCredentialStore(initial: .registrationStarted)
        var registrations = 0
        let sync = ChargingCommunitySync(
            credentialStore: store,
            registerIdentity: {
                registrations += 1
                throw MobileChargingError.Network
            },
            synchronize: { _ in throw MobileChargingError.Network },
            sleep: { _ in }, enabled: { true }
        )
        do {
            _ = try await sync.credentialForReport()
            XCTFail("Uncertain registration must require the existing explicit recovery")
        } catch {
            XCTAssertEqual(error as? MobileChargingError, .Unauthorized)
        }
        XCTAssertEqual(registrations, 0)
    }

    func testReportPublicRefreshAdmissionDoesNotRecreateDeletedIdentities() async {
        let credential = ChargingCommunityCredential(identityID: UUID().uuidString, token: "test-token")
        for record in [ChargingCredentialRecord.deletionPending(credential), .deleted] {
            let store = MemoryChargingCredentialStore(initial: record)
            var registrations = 0
            let sync = ChargingCommunitySync(
                credentialStore: store,
                registerIdentity: {
                    registrations += 1
                    throw MobileChargingError.Network
                },
                synchronize: { _ in throw MobileChargingError.Network },
                sleep: { _ in }, enabled: { true }
            )
            do {
                _ = try await sync.credentialForReport()
                XCTFail("Public refresh admission must not recreate a deleted identity")
            } catch {
                XCTAssertEqual(error as? MobileChargingError, .Unavailable)
            }
            XCTAssertEqual(registrations, 0)
        }
    }
}

private actor SyncRunGate {
    private var continuation: CheckedContinuation<Void, Never>?
    private var started: CheckedContinuation<Void, Never>?
    private var isStarted = false

    func suspend() async {
        await withCheckedContinuation {
            continuation = $0
            isStarted = true
            started?.resume()
            started = nil
        }
    }

    func waitUntilStarted() async {
        if isStarted { return }
        await withCheckedContinuation { started = $0 }
    }

    func resume() {
        continuation?.resume()
        continuation = nil
    }
}

private actor ReportCredentialLoadGate {
    private let entered: XCTestExpectation
    private var continuation: CheckedContinuation<Void, Never>?
    private var loadCount = 0

    init(entered: XCTestExpectation) {
        self.entered = entered
    }

    func suspend() async {
        await withCheckedContinuation {
            continuation = $0
            entered.fulfill()
        }
    }

    func suspendSecondLoad() async {
        loadCount += 1
        guard loadCount == 2 else { return }
        await withCheckedContinuation {
            continuation = $0
            entered.fulfill()
        }
    }

    func resume() {
        continuation?.resume()
        continuation = nil
    }
}
