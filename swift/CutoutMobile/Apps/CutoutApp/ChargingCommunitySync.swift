import CutoutMobile
import CutoutMobileFFI
import Foundation
import Observation
import Security

enum ChargingCommunitySyncDebugEnablement {
    static func isSyncEnabled(
        environmentFixtureValue: String?,
        persistedFixtureValue: String?,
        arguments: [String],
        chargingFixtureEnabled: Bool
    ) -> Bool {
        guard environmentFixtureValue == nil,
            persistedFixtureValue == nil,
            !chargingFixtureEnabled
        else { return false }
        return !arguments.contains(where: isFixtureArgument)
    }

    private static func isFixtureArgument(_ argument: String) -> Bool {
        argument.hasPrefix("-CUTOUT_UI_TEST_")
            || argument.hasPrefix("--ui-test-")
            || argument.hasPrefix("--seed-ui-test-")
            || argument.hasPrefix("--fail-ui-test-")
    }
}

#if DEBUG
    private struct ChargingCommunityServiceSyncUITestFixture {
        let baseURL: URL
        let keychainID: String

        static var isRequested: Bool {
            CommandLine.arguments.contains("--ui-test-charging-service-sync")
        }

        static var supportsFixture: Bool {
            #if targetEnvironment(simulator)
                true
            #else
                false
            #endif
        }

        static var current: Self? {
            guard isRequested, supportsFixture else { return nil }
            let environment = ProcessInfo.processInfo.environment
            guard
                CommandLine.arguments.contains("--charging-acceptance"),
                let databaseID = environment["CUTOUT_CHARGING_ACCEPTANCE_DATABASE_ID"],
                UUID(uuidString: databaseID) != nil,
                let baseURLString = environment["CUTOUT_UI_TEST_CHARGING_SERVICE_BASE_URL"],
                let baseURL = URL(string: baseURLString),
                baseURL.scheme == "http",
                baseURL.user == nil,
                baseURL.password == nil,
                ["127.0.0.1", "::1"].contains(baseURL.host?.lowercased() ?? ""),
                baseURL.port.map({ $0 > 0 && $0 <= 65_535 }) == true,
                baseURL.path == "/",
                baseURL.query == nil,
                baseURL.fragment == nil,
                let clientID = environment["CUTOUT_UI_TEST_CHARGING_SERVICE_CLIENT_ID"],
                !clientID.isEmpty,
                clientID.utf8.count <= 64,
                clientID.utf8.allSatisfy({
                    (48...57).contains($0) || (65...90).contains($0)
                        || (97...122).contains($0) || $0 == 45 || $0 == 95
                })
            else { return nil }
            return Self(
                baseURL: baseURL,
                keychainID: "charging-community-sync-ui-test-\(clientID)"
            )
        }
    }

    private struct ChargingCommunityAccountDeletionUITestFixture {
        let baseURL: URL
        let credential: ChargingCommunityCredential
        let keychainID: String

        static var isRequested: Bool {
            CommandLine.arguments.contains("--ui-test-account-deletion")
        }

        static var supportsFixture: Bool {
            #if targetEnvironment(simulator)
                true
            #else
                false
            #endif
        }

        static var current: Self? {
            guard isRequested, supportsFixture else { return nil }
            let environment = ProcessInfo.processInfo.environment
            guard
                let baseURLString = environment["CUTOUT_UI_TEST_ACCOUNT_BASE_URL"],
                let baseURL = URL(string: baseURLString),
                baseURL.scheme == "http",
                ["127.0.0.1", "::1"].contains(baseURL.host?.lowercased() ?? ""),
                baseURL.port != nil,
                let identityID = environment["CUTOUT_UI_TEST_ACCOUNT_ID"], !identityID.isEmpty,
                let token = environment["CUTOUT_UI_TEST_ACCOUNT_TOKEN"], !token.isEmpty,
                let keychainID = environment["CUTOUT_UI_TEST_ACCOUNT_KEYCHAIN_ID"], !keychainID.isEmpty
            else { return nil }
            return Self(
                baseURL: baseURL,
                credential: ChargingCommunityCredential(identityID: identityID, token: token),
                keychainID: keychainID
            )
        }
    }
#endif

struct ChargingCommunityCredential: Codable, Equatable, Sendable {
    let identityID: String
    let token: String
}

enum ChargingCredentialRecord: Equatable, Sendable {
    case registrationStarted
    case ready(ChargingCommunityCredential)
    case deletionPending(ChargingCommunityCredential)
    case deleted
}

protocol ChargingCredentialStore: Sendable {
    func load() async throws -> ChargingCredentialRecord?
    func beginRegistration() async throws -> Bool
    func save(_ credential: ChargingCommunityCredential) async throws
    func markDeletionPending(_ credential: ChargingCommunityCredential) async throws
    func finishDeletion(token: String) async throws
}

enum ChargingCredentialStoreError: Error, Equatable {
    case locked
    case unavailable
}

struct KeychainChargingCredentialStore: ChargingCredentialStore {
    static let productionAccount = "charging-community-identity-v1"
    private let keychainAccount: String

    init(account: String = Self.productionAccount) {
        keychainAccount = account
    }

    func load() async throws -> ChargingCredentialRecord? {
        let account = keychainAccount
        return try await Task.detached(priority: .userInitiated) {
            try Self.loadSynchronously(account: account)
        }.value
    }

    func beginRegistration() async throws -> Bool {
        let account = keychainAccount
        return try await Task.detached(priority: .userInitiated) {
            try Self.beginRegistrationSynchronously(account: account)
        }.value
    }

    func save(_ credential: ChargingCommunityCredential) async throws {
        let account = keychainAccount
        try await Task.detached(priority: .userInitiated) {
            try Self.saveSynchronously(credential, account: account)
        }.value
    }

    func markDeletionPending(_ credential: ChargingCommunityCredential) async throws {
        let account = keychainAccount
        try await Task.detached(priority: .userInitiated) {
            try Self.markDeletionPendingSynchronously(credential, account: account)
        }.value
    }

    func finishDeletion(token: String) async throws {
        let account = keychainAccount
        try await Task.detached(priority: .userInitiated) {
            try Self.finishDeletionSynchronously(token: token, account: account)
        }.value
    }

    #if DEBUG
        func seedIfMissing(_ credential: ChargingCommunityCredential) async throws -> Bool {
            let account = keychainAccount
            return try await Task.detached(priority: .userInitiated) {
                try Self.seedSynchronously(credential, account: account)
            }.value
        }
    #endif

    private static func query(account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Bundle.main.bundleIdentifier ?? "io.cutout.mobile",
            kSecAttrAccount as String: account,
        ]
    }

    private static func loadSynchronously(account: String) throws -> ChargingCredentialRecord? {
        var request = query(account: account)
        request[kSecReturnData as String] = true
        request[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = result as? Data else {
            throw storeError(status)
        }
        do {
            let stored = try JSONDecoder().decode(StoredCredential.self, from: data)
            switch stored.phase {
            case .registrationStarted:
                return .registrationStarted
            case .ready:
                guard let identityID = stored.identityID, let token = stored.token else {
                    throw ChargingCredentialStoreError.unavailable
                }
                return .ready(ChargingCommunityCredential(identityID: identityID, token: token))
            case .deletionPending:
                guard let identityID = stored.identityID, let token = stored.token else {
                    throw ChargingCredentialStoreError.unavailable
                }
                return .deletionPending(ChargingCommunityCredential(identityID: identityID, token: token))
            case .deleted:
                return .deleted
            }
        } catch let error as ChargingCredentialStoreError {
            throw error
        } catch {
            throw ChargingCredentialStoreError.unavailable
        }
    }

    private static func beginRegistrationSynchronously(account: String) throws -> Bool {
        let data = try JSONEncoder().encode(StoredCredential(phase: .registrationStarted))
        var request = query(account: account)
        request[kSecValueData as String] = data
        request[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(request as CFDictionary, nil)
        if status == errSecSuccess { return true }
        if status == errSecDuplicateItem { return false }
        throw storeError(status)
    }

    private static func saveSynchronously(_ credential: ChargingCommunityCredential, account: String) throws {
        guard try loadSynchronously(account: account) == .registrationStarted else {
            throw ChargingCredentialStoreError.unavailable
        }
        let data = try JSONEncoder().encode(
            StoredCredential(
                phase: .ready, identityID: credential.identityID, token: credential.token
            )
        )
        let status = SecItemUpdate(
            query(account: account) as CFDictionary,
            [kSecValueData as String: data] as CFDictionary
        )
        guard status == errSecSuccess else { throw storeError(status) }
    }

    private static func markDeletionPendingSynchronously(
        _ credential: ChargingCommunityCredential, account: String
    ) throws {
        let current = try loadSynchronously(account: account)
        guard current == .ready(credential) || current == .deletionPending(credential) else {
            throw ChargingCredentialStoreError.unavailable
        }
        let data = try JSONEncoder().encode(
            StoredCredential(phase: .deletionPending, identityID: credential.identityID, token: credential.token)
        )
        let status = SecItemUpdate(
            query(account: account) as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        guard status == errSecSuccess else { throw storeError(status) }
    }

    private static func finishDeletionSynchronously(token: String, account: String) throws {
        guard case .deletionPending(let credential) = try loadSynchronously(account: account), credential.token == token
        else {
            throw ChargingCredentialStoreError.unavailable
        }
        // Preserve the item as a tombstone so account admission cannot recreate an identity.
        let data = try JSONEncoder().encode(StoredCredential(phase: .deleted))
        let status = SecItemUpdate(
            query(account: account) as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        guard status == errSecSuccess else { throw storeError(status) }
    }

    #if DEBUG
        private static func seedSynchronously(
            _ credential: ChargingCommunityCredential, account: String
        ) throws -> Bool {
            let data = try JSONEncoder().encode(
                StoredCredential(
                    phase: .ready, identityID: credential.identityID, token: credential.token
                )
            )
            var request = query(account: account)
            request[kSecValueData as String] = data
            request[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            let status = SecItemAdd(request as CFDictionary, nil)
            if status == errSecSuccess { return true }
            if status == errSecDuplicateItem { return false }
            throw storeError(status)
        }
    #endif

    private static func storeError(_ status: OSStatus) -> ChargingCredentialStoreError {
        status == errSecInteractionNotAllowed || status == errSecAuthFailed ? .locked : .unavailable
    }

    private struct StoredCredential: Codable {
        enum Phase: String, Codable {
            case registrationStarted
            case ready
            case deletionPending
            case deleted
        }

        let phase: Phase
        var identityID: String?
        var token: String?

        init(phase: Phase, identityID: String? = nil, token: String? = nil) {
            self.phase = phase
            self.identityID = identityID
            self.token = token
        }
    }
}

typealias ChargingCommunitySyncCounts = MobileChargingSyncSummaryDto

enum ChargingCommunitySyncStatus: Equatable, Sendable {
    case notStarted
    case syncing
    case synced
    case pending
    case offline
    case authenticationRequired
    case conflict
    case rejected
    case throttled
    case storageUnavailable
    case registrationUncertain
    case deletionPending
    case deleted
}

@MainActor
@Observable
final class ChargingCommunitySync {
    typealias RegisterIdentity = @MainActor () async throws -> ChargingCommunityCredential
    typealias Synchronize = @MainActor (String) async throws -> ChargingCommunitySyncCounts
    typealias RefreshDirectory = @MainActor () async throws -> ChargingCommunitySyncCounts
    typealias ReadLastUpdated = @MainActor () async throws -> UInt64?
    typealias Sleep = @MainActor (Duration) async throws -> Void
    typealias RoundObserver = @MainActor (UInt64, ChargingCommunitySyncStatus, UInt32) async -> Void

    private final class WeakRoundObserver {
        weak var owner: AnyObject?
        let handler: RoundObserver

        init(owner: AnyObject, handler: @escaping RoundObserver) {
            self.owner = owner
            self.handler = handler
        }
    }

    static let shared = makeShared()

    private static func makeShared() -> ChargingCommunitySync {
        #if DEBUG
            if ChargingCommunityServiceSyncUITestFixture.isRequested {
                guard let fixture = ChargingCommunityServiceSyncUITestFixture.current else {
                    return ChargingCommunitySync(
                        credentialStore: KeychainChargingCredentialStore(
                            account: "charging-community-sync-ui-test-unconfigured"
                        ),
                        registerIdentity: { throw MobileChargingError.Unavailable },
                        synchronize: { _ in throw MobileChargingError.Unavailable },
                        refreshDirectory: { throw MobileChargingError.Unavailable },
                        sleep: waitForRetry,
                        enabled: { false }
                    )
                }
                return ChargingCommunitySync(
                    credentialStore: KeychainChargingCredentialStore(account: fixture.keychainID),
                    registerIdentity: {
                        let identity = try await mobileRegisterChargingIdentityAtLoopback(
                            baseUrl: fixture.baseURL.absoluteString
                        )
                        return ChargingCommunityCredential(
                            identityID: identity.identityId, token: identity.token
                        )
                    },
                    synchronize: { token in
                        let database = try await RustPersistenceStore.open()
                        return try await database.synchronizeChargingSpotsAtLoopback(
                            token: token, baseUrl: fixture.baseURL.absoluteString
                        )
                    },
                    refreshDirectory: {
                        let database = try await RustPersistenceStore.open()
                        return try await database.refreshChargingDirectoryAtLoopback(
                            baseUrl: fixture.baseURL.absoluteString
                        )
                    },
                    readLastUpdated: {
                        let database = try await RustPersistenceStore.open()
                        return try await database.chargingDirectoryLastUpdatedMs()
                    },
                    sleep: waitForRetry,
                    enabled: { true }
                )
            }
        #endif
        return ChargingCommunitySync(
            credentialStore: defaultCredentialStore(),
            registerIdentity: {
                let identity = try await mobileRegisterChargingIdentity()
                return ChargingCommunityCredential(
                    identityID: identity.identityId, token: identity.token
                )
            },
            synchronize: { token in
                let database = try await RustPersistenceStore.open()
                return try await database.synchronizeChargingSpots(token: token)
            },
            refreshDirectory: {
                let database = try await RustPersistenceStore.open()
                return try await database.refreshChargingDirectory()
            },
            readLastUpdated: {
                let database = try await RustPersistenceStore.open()
                return try await database.chargingDirectoryLastUpdatedMs()
            },
            sleep: waitForRetry,
            enabled: {
                #if DEBUG
                    ChargingCommunitySyncDebugEnablement.isSyncEnabled(
                        environmentFixtureValue: ProcessInfo.processInfo.environment["CUTOUT_UI_TEST_FIXTURE"],
                        persistedFixtureValue: UserDefaults.standard.string(forKey: "CUTOUT_UI_TEST_FIXTURE"),
                        arguments: CommandLine.arguments,
                        chargingFixtureEnabled: CutoutUITestChargingFixture.isEnabled
                    )
                #else
                    true
                #endif
            }
        )
    }

    private static func defaultCredentialStore() -> KeychainChargingCredentialStore {
        #if DEBUG
            if ChargingCommunityServiceSyncUITestFixture.isRequested {
                return KeychainChargingCredentialStore(
                    account: ChargingCommunityServiceSyncUITestFixture.current?.keychainID
                        ?? "charging-community-sync-ui-test-unconfigured"
                )
            }
            if ChargingCommunityAccountDeletionUITestFixture.isRequested {
                return KeychainChargingCredentialStore(
                    account: ChargingCommunityAccountDeletionUITestFixture.current?.keychainID
                        ?? "charging-community-ui-test-unconfigured"
                )
            }
        #endif
        return KeychainChargingCredentialStore()
    }

    private static func waitForRetry(_ duration: Duration) async throws {
        try await Task.sleep(for: duration)
    }

    private let credentialStore: any ChargingCredentialStore
    private let registerIdentity: RegisterIdentity
    private let synchronize: Synchronize
    private let refreshDirectory: RefreshDirectory?
    private let readLastUpdated: ReadLastUpdated?
    private let sleep: Sleep
    private let enabled: @MainActor () -> Bool
    private let nowUnixMs: @MainActor () -> UInt64
    let owner = MobileChargingCommunityOwner()
    private var activeLoop: (id: UUID, task: Task<ChargingCommunitySyncStatus, Never>)?
    private var roundObservers: [WeakRoundObserver] = []
    private var snapshot: MobileChargingSyncSnapshotDto

    var status: ChargingCommunitySyncStatus { Self.syncStatus(from: snapshot.status) }
    var pendingCount: UInt32 { snapshot.pendingCount }
    var downloaded: UInt32 { snapshot.downloaded }
    var uploaded: UInt32 { snapshot.uploaded }
    var lastUpdated: Date? {
        snapshot.lastUpdatedUnixMs.map { Date(timeIntervalSince1970: Double($0) / 1_000) }
    }

    init(
        credentialStore: any ChargingCredentialStore,
        registerIdentity: @escaping RegisterIdentity,
        synchronize: @escaping Synchronize,
        refreshDirectory: RefreshDirectory? = nil,
        readLastUpdated: ReadLastUpdated? = nil,
        sleep: @escaping Sleep,
        enabled: @escaping @MainActor () -> Bool,
        nowUnixMs: @escaping @MainActor () -> UInt64 = {
            UInt64(max(0, (Date().timeIntervalSince1970 * 1_000).rounded(.down)))
        }
    ) {
        self.credentialStore = credentialStore
        self.registerIdentity = registerIdentity
        self.synchronize = synchronize
        self.refreshDirectory = refreshDirectory
        self.readLastUpdated = readLastUpdated
        self.sleep = sleep
        self.enabled = enabled
        self.nowUnixMs = nowUnixMs
        self.snapshot = owner.syncSnapshot()
    }

    private func publishSnapshot() {
        snapshot = owner.syncSnapshot()
    }

    func observeRounds(owner: AnyObject, handler: @escaping RoundObserver) {
        roundObservers.removeAll { $0.owner == nil }
        roundObservers.append(WeakRoundObserver(owner: owner, handler: handler))
    }

    @discardableResult
    func start(explicitRetry: Bool = false) -> Bool {
        guard enabled() else { return false }
        let plan = owner.requestSync(explicitRetry: explicitRetry)
        guard plan.runNow else { return false }
        publishSnapshot()
        _ = startLoop(startingWith: plan)
        return true
    }

    @discardableResult
    func run(explicitRetry: Bool = false) async -> ChargingCommunitySyncStatus {
        guard enabled() else { return status }
        let plan = owner.requestSync(explicitRetry: explicitRetry)
        guard plan.runNow else {
            if let activeTask = activeLoop?.task { return await activeTask.value }
            return status
        }
        publishSnapshot()
        let task = startLoop(startingWith: plan)
        return await task.value
    }

    private struct RoundOutcome {
        let status: MobileChargingCommunitySyncStatusDto
        let syncedAtUnixMs: UInt64?

        init(
            status: MobileChargingCommunitySyncStatusDto,
            syncedAtUnixMs: UInt64? = nil
        ) {
            self.status = status
            self.syncedAtUnixMs = syncedAtUnixMs
        }
    }

    private func startLoop(
        startingWith initialPlan: MobileChargingCommunitySyncPlan
    ) -> Task<ChargingCommunitySyncStatus, Never> {
        let loopID = UUID()
        let task = Task { [weak self] () -> ChargingCommunitySyncStatus in
            guard let self else { return .notStarted }
            defer {
                if self.activeLoop?.id == loopID { self.activeLoop = nil }
            }
            var currentPlan = initialPlan
            while true {
                let outcome = await self.perform(
                    explicitRetry: currentPlan.explicitRetry,
                    generation: currentPlan.generation
                )
                guard
                    !Task.isCancelled,
                    let finished = self.owner.finishSyncRound(
                        generation: currentPlan.generation,
                        status: outcome.status,
                        syncedAtUnixMs: outcome.syncedAtUnixMs
                    )
                else {
                    return Self.syncStatus(from: outcome.status)
                }
                self.snapshot = finished
                let result = Self.syncStatus(from: finished.status)
                await self.notifyRoundObservers(
                    generation: currentPlan.generation,
                    result: result,
                    downloadedCount: finished.downloaded
                )
                guard let nextPlan = self.owner.nextSync(generation: currentPlan.generation) else {
                    return result
                }
                currentPlan = nextPlan
                self.publishSnapshot()
            }
        }
        activeLoop = (id: loopID, task: task)
        return task
    }

    private func notifyRoundObservers(
        generation: UInt64,
        result: ChargingCommunitySyncStatus,
        downloadedCount: UInt32
    ) async {
        roundObservers.removeAll { $0.owner == nil }
        let handlers = roundObservers.map(\.handler)
        for handler in handlers {
            guard owner.isSyncCurrent(generation: generation), !Task.isCancelled else { return }
            await handler(generation, result, downloadedCount)
        }
    }

    /// An explicit report can register a contributor without uploading queued edits.
    func credentialForReport() async throws -> ChargingCommunityCredential {
        guard enabled() else { throw MobileChargingError.Unavailable }
        return try await credentialForExplicitAction()
    }

    /// Called only after the user confirms a private capture action.
    func credentialForCaptureSubmission() async throws -> ChargingCommunityCredential {
        try await credentialForExplicitAction(explicitRetry: true)
    }

    /// Cancellation and deletion may reuse an account, but cannot create one.
    func existingCredentialForCaptureSubmission() async throws -> ChargingCommunityCredential? {
        let generation = owner.currentGeneration()
        let stored = try await credentialStore.load()
        try Task.checkCancellation()
        let ticket = owner.admitCredential(credential: credentialState(stored), explicitRetry: false)
        guard ticket.generation == generation, owner.isCurrent(generation: generation) else {
            throw MobileChargingError.Unavailable
        }
        guard ticket.admission == .synchronize, case .ready(let credential) = stored else { return nil }
        return credential
    }

    private func credentialForExplicitAction(explicitRetry: Bool = false) async throws -> ChargingCommunityCredential {
        let generation = owner.currentGeneration()
        let stored = try await credentialStore.load()
        try Task.checkCancellation()
        let ticket = owner.admitCredential(
            credential: credentialState(stored), explicitRetry: explicitRetry
        )
        guard ticket.generation == generation, owner.isCurrent(generation: generation) else {
            throw MobileChargingError.Unavailable
        }
        let selectedCredential: ChargingCommunityCredential
        switch ticket.admission {
        case .synchronize:
            guard case .ready(let credential) = stored else { throw MobileChargingError.Unauthorized }
            selectedCredential = credential
        case .beginRegistration:
            if try await credentialStore.beginRegistration() {
                selectedCredential = try await registerAndPersist(generation: ticket.generation)
            } else {
                guard case .ready(let credential) = try await credentialStore.load() else {
                    throw MobileChargingError.Unauthorized
                }
                selectedCredential = credential
            }
        case .publicRefresh:
            throw MobileChargingError.Unavailable
        case .registerIdentity:
            selectedCredential = try await registerAndPersist(generation: ticket.generation)
        case .requireExplicitRetry:
            throw MobileChargingError.Unauthorized
        }
        try Task.checkCancellation()
        guard owner.isCurrent(generation: ticket.generation) else {
            throw MobileChargingError.Unavailable
        }
        return selectedCredential
    }

    func cancel(clearQueued: Bool = true) {
        let task = activeLoop?.task
        activeLoop = nil
        owner.cancelSync(clearQueued: clearQueued)
        task?.cancel()
    }

    func cancelAndWait() async {
        let task = activeLoop?.task
        cancel(clearQueued: true)
        if let task { _ = await task.value }
    }

    func operationGeneration() -> UInt64 { owner.currentGeneration() }

    func isOperationCurrent(_ generation: UInt64) -> Bool { owner.isCurrent(generation: generation) }

    func isDeletionCurrent(_ generation: UInt64) -> Bool {
        owner.isDeletionCurrent(generation: generation)
    }

    @discardableResult
    func pauseForAccountDeletion() async -> UInt64 {
        let generation = owner.beginDeletion()
        publishSnapshot()
        let task = activeLoop?.task
        activeLoop = nil
        task?.cancel()
        if let task { _ = await task.value }
        return generation
    }

    @discardableResult
    func resumeAfterUnmarkedDeletionFailure(generation: UInt64) -> Bool {
        owner.abortDeletion(generation: generation)
    }

    @discardableResult
    func allowPublicRefreshAfterDeletion(generation: UInt64) -> Bool {
        guard owner.finishDeletion(generation: generation, deleted: true) else { return false }
        publishSnapshot()
        return true
    }

    @discardableResult
    func allowPublicRefreshWhileDeletionPending(generation: UInt64) -> Bool {
        guard owner.finishDeletion(generation: generation, deleted: false) else { return false }
        publishSnapshot()
        return true
    }

    private func perform(explicitRetry: Bool, generation: UInt64) async -> RoundOutcome {
        guard owner.isSyncCurrent(generation: generation) else {
            return RoundOutcome(status: .notStarted)
        }
        await refreshPersistedLastUpdated(generation: generation)
        guard !Task.isCancelled else { return RoundOutcome(status: .notStarted) }
        let stored: ChargingCredentialRecord?
        do {
            stored = try await credentialStore.load()
            try Task.checkCancellation()
        } catch is CancellationError {
            return RoundOutcome(status: .notStarted)
        } catch {
            return RoundOutcome(
                status: await reconcileRegistrationFailure(
                    generation: generation, persisted: .unreadable, error: error
                )
            )
        }
        let ticket = owner.admitCredential(
            credential: credentialState(stored), explicitRetry: explicitRetry
        )
        guard owner.isSyncCurrent(generation: generation), owner.isCurrent(generation: ticket.generation) else {
            return RoundOutcome(status: .notStarted)
        }
        let credential: ChargingCommunityCredential
        switch ticket.admission {
        case .synchronize:
            guard case .ready(let saved) = stored else { return RoundOutcome(status: .storageUnavailable) }
            credential = saved
        case .registerIdentity:
            switch await registerForSync(generation: generation, ticketGeneration: ticket.generation) {
            case .ready(let saved): credential = saved
            case .finished(let terminal): return RoundOutcome(status: terminal)
            }
        case .beginRegistration:
            let beganRegistration: Bool
            do {
                beganRegistration = try await credentialStore.beginRegistration()
                try Task.checkCancellation()
            } catch is CancellationError {
                return RoundOutcome(status: .notStarted)
            } catch {
                return RoundOutcome(
                    status: await reconcileRegistrationFailure(generation: generation, error: error)
                )
            }
            if beganRegistration {
                switch await registerForSync(generation: generation, ticketGeneration: ticket.generation) {
                case .ready(let saved): credential = saved
                case .finished(let terminal): return RoundOutcome(status: terminal)
                }
            } else {
                let (currentRecord, persisted) = await reloadCredentialState()
                guard !Task.isCancelled, owner.isSyncCurrent(generation: generation) else {
                    return RoundOutcome(status: .notStarted)
                }
                guard
                    let resolution = owner.reconcileLostRegistrationClaim(
                        generation: generation, persisted: persisted
                    )
                else {
                    return RoundOutcome(status: .notStarted)
                }
                if case .useReadyCredential = resolution, case .ready(let saved) = currentRecord {
                    credential = saved
                } else {
                    return RoundOutcome(
                        status: await finishRegistrationResolution(resolution, generation: generation)
                    )
                }
            }
        case .publicRefresh:
            guard
                let resolution = owner.reconcilePublicRefresh(
                    generation: generation, persisted: credentialState(stored)
                )
            else {
                return RoundOutcome(status: .notStarted)
            }
            return RoundOutcome(
                status: await finishRegistrationResolution(resolution, generation: generation)
            )
        case .requireExplicitRetry:
            await refreshUnauthenticatedDirectory(generation: generation)
            return RoundOutcome(status: .registrationUncertain)
        }

        do {
            let result = try await driveSync(generation: generation) {
                try await self.synchronize(credential.token)
            }
            guard owner.isSyncCurrent(generation: generation) else { return RoundOutcome(status: .notStarted) }
            if result == .authenticationRequired {
                await refreshUnauthenticatedDirectory(generation: generation)
            }
            if result == .synced {
                let persisted = await refreshPersistedLastUpdated(generation: generation)
                return RoundOutcome(
                    status: status(for: result),
                    syncedAtUnixMs: persisted ? nil : nowUnixMs()
                )
            }
            if downloaded > 0 {
                await refreshPersistedLastUpdated(generation: generation)
            }
            return RoundOutcome(status: status(for: result))
        } catch {
            return RoundOutcome(status: status(for: error, generation: generation))
        }
    }

    private func refreshUnauthenticatedDirectory(generation: UInt64) async {
        guard let refreshDirectory else { return }
        _ = try? await driveSync(generation: generation, request: refreshDirectory)
        await refreshPersistedLastUpdated(generation: generation)
    }

    /// Both public and authenticated requests follow the same Rust continuation.
    private func driveSync(generation: UInt64, request: RefreshDirectory) async throws -> MobileChargingSyncResult {
        while owner.isSyncCurrent(generation: generation) {
            try Task.checkCancellation()
            let step: MobileChargingSyncStep?
            do {
                let summary = try await request()
                try Task.checkCancellation()
                step = owner.observeSyncSummary(generation: generation, summary: summary)
            } catch is CancellationError {
                throw CancellationError()
            } catch {
                let failure = (error as? MobileChargingError) ?? .StorageFailure
                step = owner.observeSyncError(generation: generation, error: failure)
            }
            guard let step else { throw CancellationError() }
            publishSnapshot()
            switch step.action {
            case .nextRound: continue
            case .retry(let delay): try await sleep(.seconds(Int64(delay)))
            case .finished(let result): return result
            }
        }
        throw CancellationError()
    }

    @discardableResult
    private func refreshPersistedLastUpdated(generation: UInt64) async -> Bool {
        guard owner.isSyncCurrent(generation: generation), !Task.isCancelled, let readLastUpdated else {
            return false
        }
        do {
            let timestamp = try await readLastUpdated()
            try Task.checkCancellation()
            guard
                let timestamp,
                let updated = owner.recordSyncLastUpdated(generation: generation, unixMs: timestamp)
            else {
                return false
            }
            snapshot = updated
            return true
        } catch {
            // Keep the last known cache date when the local database cannot be read.
            return false
        }
    }

    private enum RegistrationStepOutcome {
        case ready(ChargingCommunityCredential)
        case finished(MobileChargingCommunitySyncStatusDto)
    }

    private func registerForSync(
        generation: UInt64, ticketGeneration: UInt64
    ) async -> RegistrationStepOutcome {
        do {
            let saved = try await registerAndPersist(generation: ticketGeneration)
            return .ready(saved)
        } catch is CancellationError {
            return .finished(.notStarted)
        } catch {
            return .finished(await reconcileRegistrationFailure(generation: generation, error: error))
        }
    }

    private func reloadCredentialState() async -> (ChargingCredentialRecord?, MobileChargingSyncCredentialState) {
        do {
            let record = try await credentialStore.load()
            return (record, credentialState(record))
        } catch {
            return (nil, .unreadable)
        }
    }

    private func reconcileRegistrationFailure(
        generation: UInt64, persisted: MobileChargingSyncCredentialState? = nil, error: Error
    ) async -> MobileChargingCommunitySyncStatusDto {
        let observed: MobileChargingSyncCredentialState
        if let persisted {
            observed = persisted
        } else {
            (_, observed) = await reloadCredentialState()
        }
        guard !Task.isCancelled, owner.isSyncCurrent(generation: generation) else { return .notStarted }
        let failure = (error as? MobileChargingError) ?? .StorageFailure
        guard
            let resolution = owner.reconcileRegistrationFailure(
                generation: generation, persisted: observed, error: failure
            )
        else {
            return .notStarted
        }
        return await finishRegistrationResolution(resolution, generation: generation)
    }

    private func finishRegistrationResolution(
        _ resolution: MobileChargingRegistrationResolution, generation: UInt64
    ) async -> MobileChargingCommunitySyncStatusDto {
        await refreshUnauthenticatedDirectory(generation: generation)
        guard owner.isSyncCurrent(generation: generation) else { return .notStarted }
        switch resolution {
        case .useReadyCredential:
            return .storageUnavailable
        case .registrationUncertain:
            return .registrationUncertain
        case .deletionPending:
            return .deletionPending
        case .deleted:
            return .deleted
        case .publicRefresh(let result):
            return status(for: result)
        }
    }

    private func registerAndPersist(generation: UInt64) async throws -> ChargingCommunityCredential {
        let credential = try await registerIdentity()
        guard owner.isCurrent(generation: generation) else { throw MobileChargingError.Unavailable }
        try await credentialStore.save(credential)
        try Task.checkCancellation()
        return credential
    }

    private func credentialState(
        _ record: ChargingCredentialRecord?
    ) -> MobileChargingSyncCredentialState {
        switch record {
        case .ready: .ready
        case .registrationStarted: .registrationStarted
        case .deletionPending: .deletionPending
        case .deleted: .deleted
        case nil: .missing
        }
    }

    private func status(for result: MobileChargingSyncResult) -> MobileChargingCommunitySyncStatusDto {
        switch result {
        case .synced: .synced
        case .pending: .pending
        case .offline: .offline
        case .authenticationRequired: .authenticationRequired
        case .conflict: .conflict
        case .rejected: .rejected
        case .throttled: .throttled
        case .storageUnavailable: .storageUnavailable
        }
    }

    private func status(for error: Error, generation: UInt64) -> MobileChargingCommunitySyncStatusDto {
        if error is CancellationError { return .notStarted }
        if error is ChargingCredentialStoreError {
            guard owner.isSyncCurrent(generation: generation) else { return .notStarted }
            return .storageUnavailable
        }
        guard let error = error as? MobileChargingError else {
            guard owner.isSyncCurrent(generation: generation) else { return .notStarted }
            return .storageUnavailable
        }
        guard let result = owner.syncResultForError(generation: generation, error: error) else {
            return .notStarted
        }
        return status(for: result)
    }

    private static func syncStatus(
        from status: MobileChargingCommunitySyncStatusDto
    ) -> ChargingCommunitySyncStatus {
        switch status {
        case .notStarted: .notStarted
        case .syncing: .syncing
        case .synced: .synced
        case .pending: .pending
        case .offline: .offline
        case .authenticationRequired: .authenticationRequired
        case .conflict: .conflict
        case .rejected: .rejected
        case .throttled: .throttled
        case .storageUnavailable: .storageUnavailable
        case .registrationUncertain: .registrationUncertain
        case .deletionPending: .deletionPending
        case .deleted: .deleted
        }
    }
}

enum ChargingCommunityAccountDeletionState: Equatable, Sendable {
    case loading
    case noAccount
    case active
    case registrationUncertain
    case deleting
    case deletionPending
    case deleted
    case failed
}

@MainActor
@Observable
final class ChargingCommunityAccountDeletion {
    typealias DeleteAccount = @MainActor (String) async throws -> UInt64
    typealias SeedCredentialIfMissing = @MainActor (ChargingCommunityCredential) async throws -> Bool

    static let shared = makeShared()

    private static func makeShared() -> ChargingCommunityAccountDeletion {
        #if DEBUG
            if ChargingCommunityAccountDeletionUITestFixture.isRequested {
                guard let fixture = ChargingCommunityAccountDeletionUITestFixture.current else {
                    return ChargingCommunityAccountDeletion(
                        credentialStore: KeychainChargingCredentialStore(
                            account: "charging-community-ui-test-unconfigured"
                        ),
                        sync: .shared,
                        deleteAccount: { _ in throw ChargingCredentialStoreError.unavailable }
                    )
                }
                let store = KeychainChargingCredentialStore(account: fixture.keychainID)
                return ChargingCommunityAccountDeletion(
                    credentialStore: store,
                    sync: .shared,
                    deleteAccount: { token in
                        guard token == fixture.credential.token else {
                            throw MobileChargingError.Unauthorized
                        }
                        let database = try await RustPersistenceStore.open()
                        let receipt = try await database.deleteCommunityAccountAtLoopback(
                            token: token, baseUrl: fixture.baseURL.absoluteString
                        )
                        return receipt.completedAtMilliseconds
                    },
                    seedCredential: fixture.credential,
                    seedCredentialIfMissing: { credential in
                        try await store.seedIfMissing(credential)
                    }
                )
            }
        #endif

        let store = KeychainChargingCredentialStore()
        return ChargingCommunityAccountDeletion(
            credentialStore: store,
            sync: .shared,
            deleteAccount: { token in
                let database = try await RustPersistenceStore.open()
                let receipt = try await database.deleteCommunityAccount(token: token)
                return receipt.completedAtMilliseconds
            }
        )
    }

    private let credentialStore: any ChargingCredentialStore
    private let sync: ChargingCommunitySync
    private let submitDeletion: DeleteAccount
    private let seedCredential: ChargingCommunityCredential?
    private let seedCredentialIfMissing: SeedCredentialIfMissing?
    private(set) var state: ChargingCommunityAccountDeletionState = .loading
    private(set) var lastError: String?
    private(set) var completedAtMilliseconds: UInt64?

    init(
        credentialStore: any ChargingCredentialStore,
        sync: ChargingCommunitySync,
        deleteAccount: @escaping DeleteAccount,
        seedCredential: ChargingCommunityCredential? = nil,
        seedCredentialIfMissing: SeedCredentialIfMissing? = nil
    ) {
        self.credentialStore = credentialStore
        self.sync = sync
        self.submitDeletion = deleteAccount
        self.seedCredential = seedCredential
        self.seedCredentialIfMissing = seedCredentialIfMissing
    }

    func refresh() async {
        guard state != .deleting else { return }
        let currentGeneration = sync.operationGeneration()
        state = .loading
        lastError = nil
        do {
            var record = try await credentialStore.load()
            if record == nil, let seedCredential, let seedCredentialIfMissing {
                _ = try await seedCredentialIfMissing(seedCredential)
                record = try await credentialStore.load()
            }
            guard sync.isOperationCurrent(currentGeneration) else { return }
            switch record {
            case .ready: state = .active
            case .deletionPending: state = .deletionPending
            case .deleted: state = .deleted
            case .registrationStarted: state = .registrationUncertain
            case nil: state = .noAccount
            }
        } catch {
            guard sync.isOperationCurrent(currentGeneration) else { return }
            state = .failed
            lastError = error.localizedDescription
        }
    }

    func deleteAccount() async {
        guard state == .active || state == .deletionPending else { return }
        var deletionWasMarked = state == .deletionPending
        state = .deleting
        lastError = nil
        let currentGeneration = await sync.pauseForAccountDeletion()
        do {
            let record = try await credentialStore.load()
            guard sync.isDeletionCurrent(currentGeneration) else { return }
            let credential: ChargingCommunityCredential
            switch record {
            case .ready(let saved), .deletionPending(let saved):
                credential = saved
            case .deleted:
                guard sync.allowPublicRefreshAfterDeletion(generation: currentGeneration) else { return }
                state = .deleted
                return
            case .registrationStarted, nil:
                guard sync.resumeAfterUnmarkedDeletionFailure(generation: currentGeneration) else { return }
                state = .noAccount
                return
            }

            if record == .ready(credential) {
                try await credentialStore.markDeletionPending(credential)
            }
            deletionWasMarked = true
            guard sync.isDeletionCurrent(currentGeneration) else { return }
            let completedAt = try await submitDeletion(credential.token)
            guard sync.isDeletionCurrent(currentGeneration) else { return }
            try await credentialStore.finishDeletion(token: credential.token)
            guard sync.allowPublicRefreshAfterDeletion(generation: currentGeneration) else { return }
            completedAtMilliseconds = completedAt
            state = .deleted
        } catch {
            guard sync.isDeletionCurrent(currentGeneration) else { return }
            if deletionWasMarked {
                guard sync.allowPublicRefreshWhileDeletionPending(generation: currentGeneration) else { return }
                state = .deletionPending
            } else {
                guard sync.resumeAfterUnmarkedDeletionFailure(generation: currentGeneration) else { return }
                state = .active
            }
            lastError = error.localizedDescription
        }
    }
}
