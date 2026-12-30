import CutoutMobileFFI
import SQLite3
import XCTest

@testable import CutoutApp
@testable import CutoutMobile

@MainActor
final class MusicFeatureModelTests: XCTestCase {
    func testMusicFeatureModelPersistsProviderAndMonitoringInRustDatabase() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let previousProvider = try database.musicSelectedProvider()
        let previousMonitoring = try database.musicMonitoringEnabled()
        defer {
            _ = try? database.saveMusicSelectedProvider(provider: previousProvider)
            _ = try? database.saveMusicMonitoringEnabled(enabled: previousMonitoring)
        }
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let selection = MusicProviderSelectionStore(database: database, defaults: suite.defaults)
        let monitoring = MusicMonitoringPreferenceStore(database: database, defaults: suite.defaults)
        selection.set(.appleMusic)
        monitoring.setEnabled(false)
        let model = makeModel(
            defaults: suite.defaults,
            providerSelectionStore: selection,
            monitoringPreferenceStore: monitoring
        )

        XCTAssertEqual(model.selectedProvider, .appleMusic)
        XCTAssertFalse(monitoring.isEnabled)
        selection.set(.spotify)
        monitoring.setEnabled(true)
        XCTAssertEqual(try database.musicSelectedProvider(), .spotify)
        XCTAssertTrue(try database.musicMonitoringEnabled())
    }

    func testSpotifyDisconnectRemovesOnlySpotifyHistoryAndPersistsMonitoringOptOut() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState()
        let started = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        defer {
            _ = try? state.stop(atMs: 500)
            _ = try? state.discard()
        }
        let selection = MusicProviderSelectionStore(defaults: suite.defaults)
        selection.set(.spotify)
        let preference = MusicMonitoringPreferenceStore(defaults: suite.defaults)
        preference.setEnabled(true)
        var spotify = observation(atMs: 110).snapshot
        spotify.provider = .spotify
        spotify.item = MobileMusicItemDto(
            identifier: "spotify:track:4uLU6hMCjMI75M1A2tKUQC", title: "Spotify track", artist: "Artist")
        _ = try state.recordMusicEvent(
            snapshot: spotify, kind: .play, monotonicAtMs: 110,
            wallClockAtMs: 1_700_000_000_110, clockUncertaintyMs: 5)
        _ = try state.recordMusicEvent(
            snapshot: observation(atMs: 120).snapshot, kind: .play, monotonicAtMs: 120,
            wallClockAtMs: 1_700_000_000_120, clockUncertaintyMs: 5)
        let model = makeModel(state: state, defaults: suite.defaults)
        model.synchronizeHistory(state.currentMusicHistory())
        model.settingsNowPlaying = MusicNowPlaying(snapshot: spotify)

        let disconnected = await model.disconnectSpotify()

        XCTAssertTrue(disconnected)
        XCTAssertFalse(MusicMonitoringPreferenceStore(defaults: suite.defaults).isEnabled)
        XCTAssertNil(model.settingsNowPlaying)
        XCTAssertEqual(model.timelineEvents.map(\.provider), [.appleMusic])
        XCTAssertEqual(state.currentMusicHistory()?.events.map(\.provider), [.appleMusic])
        XCTAssertEqual(state.currentSnapshot()?.rideID, started.rideID)
        XCTAssertEqual(state.currentMusicHistoryPolicy(), .humanReadable)
        XCTAssertFalse(model.isDisconnectingSpotify)
    }

    func testSpotifyDisconnectReportsFailedDeletionAndCanRetryWithoutReconnect() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState()
        _ = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        defer {
            _ = try? state.stop(atMs: 500)
            _ = try? state.discard()
        }
        var spotify = observation(atMs: 110).snapshot
        spotify.provider = .spotify
        _ = try state.recordMusicEvent(
            snapshot: spotify, kind: .play, monotonicAtMs: 110,
            wallClockAtMs: 1_700_000_000_110, clockUncertaintyMs: 5)
        var connection: OpaquePointer?
        XCTAssertEqual(sqlite3_open(MobileRideMapState.debugDatabasePath, &connection), SQLITE_OK)
        defer { sqlite3_close(connection) }
        XCTAssertEqual(
            sqlite3_exec(
                connection,
                "CREATE TRIGGER reject_spotify_delete BEFORE DELETE ON ride_music_event BEGIN SELECT RAISE(ABORT, 'held'); END",
                nil, nil, nil), SQLITE_OK)
        defer { sqlite3_exec(connection, "DROP TRIGGER IF EXISTS reject_spotify_delete", nil, nil, nil) }
        let selection = MusicProviderSelectionStore(defaults: suite.defaults)
        selection.set(.spotify)
        let preference = MusicMonitoringPreferenceStore(defaults: suite.defaults)
        preference.setEnabled(true)
        let model = makeModel(state: state, defaults: suite.defaults)
        let failed = await model.disconnectSpotify()
        XCTAssertFalse(failed)
        XCTAssertFalse(preference.isEnabled)
        XCTAssertEqual(state.currentMusicHistory()?.events.map(\.provider), [.spotify])
        XCTAssertEqual(sqlite3_exec(connection, "DROP TRIGGER reject_spotify_delete", nil, nil, nil), SQLITE_OK)

        let retried = await model.disconnectSpotify()
        XCTAssertTrue(retried)
        XCTAssertFalse(preference.isEnabled)
        XCTAssertEqual(state.currentMusicHistory()?.events.count, 0)
    }

    func testSpotifyDisconnectRejectsAnObservationWhoseHistoryReadbackFinishesLate() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState()
        _ = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        defer {
            _ = try? state.stop(atMs: 500)
            _ = try? state.discard()
        }
        MusicProviderSelectionStore(defaults: suite.defaults).set(.spotify)
        let model = makeModel(state: state, defaults: suite.defaults)
        let adoptionError = await model.adoptHistoryForNewRideAsync()
        XCTAssertNil(adoptionError)
        var spotify = observation(atMs: 110).snapshot
        spotify.provider = .spotify
        let held = expectation(description: "Spotify history readback held")
        var release: CheckedContinuation<[MobileMusicRideEventDto], Error>?
        let observationTask = try XCTUnwrap(
            model.submitObservation(
                MusicProviderObservation(snapshot: spotify),
                historyReadback: {
                    try await withCheckedThrowingContinuation { continuation in
                        release = continuation
                        held.fulfill()
                    }
                }))
        await fulfillment(of: [held], timeout: 2)
        let staleEvents = try XCTUnwrap(state.currentMusicHistory()).events
        XCTAssertFalse(staleEvents.isEmpty)

        let disconnected = await model.disconnectSpotify()
        release?.resume(returning: staleEvents)
        let accepted = await observationTask.value

        XCTAssertTrue(disconnected)
        XCTAssertFalse(accepted)
        XCTAssertNil(model.settingsNowPlaying)
        XCTAssertTrue(model.timelineEvents.isEmpty)
        XCTAssertEqual(state.currentMusicHistory()?.events.count, 0)
    }

    func testSpotifyCommandFinishingAfterDisconnectIsUnavailable() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState()
        _ = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        defer {
            _ = try? state.stop(atMs: 500)
            _ = try? state.discard()
        }
        var spotify = observation(atMs: 110).snapshot
        spotify.provider = .spotify
        spotify.item = MobileMusicItemDto(
            identifier: "spotify:track:4uLU6hMCjMI75M1A2tKUQC", title: "Spotify track", artist: "Artist")
        _ = try state.recordMusicEvent(
            snapshot: spotify, kind: .play, monotonicAtMs: 110,
            wallClockAtMs: 1_700_000_000_110, clockUncertaintyMs: 5)
        XCTAssertEqual(state.currentMusicHistory()?.events.count, 1)
        let providerStore = MusicProviderSelectionStore(defaults: suite.defaults)
        providerStore.set(.spotify)
        let commandStarted = expectation(description: "Spotify command suspended")
        var releaseCommand: CheckedContinuation<MusicCommandOutcome, Never>?
        let model = makeModel(
            state: state,
            defaults: suite.defaults,
            providerSelectionStore: providerStore,
            providerCommandHandler: { _, _ in
                await withCheckedContinuation { continuation in
                    releaseCommand = continuation
                    commandStarted.fulfill()
                }
            }
        )

        let command = Task { await model.handleCommand(.play) }
        await fulfillment(of: [commandStarted], timeout: 2)
        let disconnected = await model.disconnectSpotify()
        releaseCommand?.resume(returning: .accepted)
        let outcome = await command.value

        XCTAssertTrue(disconnected)
        XCTAssertEqual(outcome, .unavailable)
        XCTAssertNil(model.commandFeedback)
        XCTAssertEqual(state.currentMusicHistory()?.events.count, 0)
    }

    func testNativeSoundCloudRefusesUnavailableCommandsAndAcceptsAvailablePause() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let store = MusicProviderSelectionStore(defaults: suite.defaults)
        store.set(.soundCloud)
        let core = MobileSoundCloudPlayer()
        let response =
            #"{"collection":[{"urn":"soundcloud:tracks:42","title":"Ride song","duration":120000,"permalink_url":"https://soundcloud.com/artist/song","user":{"username":"Uploader"},"access":"playable","streamable":true}]}"#
        let tracks = try core.acceptCatalogue(json: Data(response.utf8))
        guard case .fetch(let id, _) = try core.select(urn: tracks[0].urn) else {
            return XCTFail("Selection must fetch the stream")
        }
        _ = try core.streamResolved(
            id: id, url: "https://playback.media-streaming.soundcloud.cloud/manifest.m3u8?token=session")
        _ = core.playerReady(id: id)
        let model = makeModel(defaults: suite.defaults, providerSelectionStore: store)
        model.nativeSoundCloud = SoundCloudNativePlayer(core: core) { _ in }

        let next = await model.handleCommand(.next)
        let previous = await model.handleCommand(.previous)
        let play = await model.handleCommand(.play)
        XCTAssertEqual(next, .refused)
        XCTAssertEqual(previous, .refused)
        XCTAssertEqual(play, .refused)
        XCTAssertEqual(model.commandStatusText, pevLocalizedText("music.command.refused"))
        XCTAssertEqual(core.snapshot().state, .playing)
        XCTAssertNil(model.nativeSoundCloud.errorText)

        let pause = await model.handleCommand(.pause)
        XCTAssertEqual(pause, .accepted)
        XCTAssertNil(model.commandStatusText)
        XCTAssertEqual(core.snapshot().state, .paused)
    }

    func testHistoryPreferenceStillSavesWhenSQLiteRideHasAlreadyStopped() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState()
        let started = try await state.startGpsOnlyCommand(atMs: 1_000, musicHistoryPolicy: .opaqueItem)
        let rideID = try XCTUnwrap(started.rideID)
        let store = try makePolicyStore(defaults: suite.defaults)
        store.set(.opaqueItem)
        let model = makeModel(state: state, defaults: suite.defaults, historyPolicyStore: store)
        let adoptionError = await model.adoptHistoryForNewRideAsync()
        XCTAssertNil(adoptionError)
        var connection: OpaquePointer?
        XCTAssertEqual(sqlite3_open(MobileRideMapState.debugDatabasePath, &connection), SQLITE_OK)
        defer {
            sqlite3_close(connection)
            _ = try? state.restore(atMs: 2_000)
            _ = try? state.discard()
        }
        // Model the durable lifecycle having advanced before native presentation catches up.
        XCTAssertEqual(
            sqlite3_exec(connection, "UPDATE rides SET state = 'stopped' WHERE id = '\(rideID)'", nil, nil, nil),
            SQLITE_OK)

        let accepted = await model.setHistoryPolicyAsync(.humanReadable)

        XCTAssertTrue(accepted)
        XCTAssertEqual(model.preferredHistoryPolicy, .humanReadable)
        XCTAssertEqual(store.policy, .humanReadable)
        XCTAssertEqual(model.historyPolicy, .disabled)
        XCTAssertNil(model.historySaveError)
        XCTAssertEqual(state.currentMusicHistory()?.status, .redacted)
    }

    func testBackgroundObservationDoesNotRetainMusicModelDuringSQLiteStall() async throws {
        let fixture = try await SQLiteRideStall.make()
        defer { fixture.release.signal() }
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        var model: MusicFeatureModel? = makeModel(state: fixture.state, defaults: suite.defaults)
        weak let releasedModel = model
        _ = try XCTUnwrap(model?.providerLifecycle.beginProviderSession())
        try await fixture.holdWrite()
        model?.sceneDidEnterBackground()
        try await Task.sleep(for: .milliseconds(50))
        model = nil
        XCTAssertFalse(fixture.unlocked.withLock { $0 })
        XCTAssertNil(releasedModel, "A pending background observation must not retain music presentation")
        fixture.release.signal()
        try await fixture.finish()
    }

    func testStaleRideContextFailsStopBeforeOptionalErrorReadbackReturns() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState()
        let retired = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        _ = try state.stop(atMs: 150)
        _ = try state.discard()
        let model = makeModel(
            state: state, defaults: suite.defaults,
            correlationRideIDReader: { retired.rideID })
        let current = try await state.startGpsOnlyCommand(atMs: 200, musicHistoryPolicy: .humanReadable)
        let adoptionError = await model.adoptHistoryForNewRideAsync()
        XCTAssertNil(adoptionError)
        let readHeld = expectation(description: "optional current-ride history query is held after stale context fails")
        var releaseRead: CheckedContinuation<Void, Never>?
        defer { releaseRead?.resume() }
        let coordinator = model.coordinator
        let observation = try XCTUnwrap(
            model.submitObservation(
                self.observation(atMs: 250, identifier: "player-with-stale-history-context"),
                wallClockAtMs: 1_700_000_000_250, clockUncertaintyMs: 9,
                historyReadback: {
                    let events = try await coordinator.recordedEventsAsync()
                    readHeld.fulfill()
                    await withCheckedContinuation { releaseRead = $0 }
                    return events
                }))
        await fulfillment(of: [readHeld], timeout: 2)
        XCTAssertNotNil(model.historySaveError)
        XCTAssertEqual(model.settingsNowPlaying?.item?.identifier, "player-with-stale-history-context")
        XCTAssertEqual(model.settingsNowPlaying?.isCommandAvailable(.pause), true)
        let stop = try state.beginLifecycleCommand(
            event: .stop, expected: XCTUnwrap(current.commandToken), atMs: 300)
        do {
            _ = try await settledMusicStop(state: state, command: stop)
            XCTFail("Stale required context must fail Stop before optional error readback is released")
        } catch let error as MobileRideMapError {
            XCTAssertEqual(error, .storageError("ride music observation is incomplete"))
            guard error == .storageError("ride music observation is incomplete") else { throw error }
        }
        XCTAssertEqual(state.currentSnapshot()?.rideID, current.rideID)
        XCTAssertNotEqual(state.currentSnapshot()?.state, .stopped)
        XCTAssertTrue(
            state.currentMusicEvents().isEmpty,
            "The stale original ride must not reassociate metadata with the current ride")
        let retry = try await state.performLifecycleCommand(
            event: .stop, expected: XCTUnwrap(state.currentSnapshot()?.commandToken), atMs: 301)
        XCTAssertEqual(retry.rideID, current.rideID)
        XCTAssertEqual(retry.state, .stopped)
        releaseRead?.resume()
        releaseRead = nil
        let accepted = await observation.value
        XCTAssertFalse(accepted)
        XCTAssertTrue(state.currentMusicEvents().isEmpty)
        XCTAssertEqual(model.settingsNowPlaying?.item?.identifier, "player-with-stale-history-context")
        _ = try state.discard()
    }

    func testOptionalOldMusicReadbackCannotDelayStopOrOverwriteNewerPresentation() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState()
        let ride = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        let readHeld = expectation(description: "older optional history result is held after required settlement")
        var releaseRead: CheckedContinuation<Void, Never>?
        defer { releaseRead?.resume() }
        let model = makeModel(state: state, defaults: suite.defaults)
        let adoptionError = await model.adoptHistoryForNewRideAsync()
        XCTAssertNil(adoptionError)
        let coordinator = model.coordinator
        let older = try XCTUnwrap(
            model.submitObservation(
                observation(atMs: 200, identifier: "older"),
                wallClockAtMs: 1_700_000_000_200, clockUncertaintyMs: 7,
                historyReadback: {
                    let oldEvents = try await coordinator.recordedEventsAsync()
                    XCTAssertEqual(oldEvents.map(\.itemIdentifier), ["older"])
                    readHeld.fulfill()
                    await withCheckedContinuation { releaseRead = $0 }
                    return oldEvents
                }))
        await fulfillment(of: [readHeld], timeout: 2)
        let newer = try XCTUnwrap(
            model.submitObservation(
                observation(atMs: 250, identifier: "newer"),
                wallClockAtMs: 1_700_000_000_250, clockUncertaintyMs: 9))
        let stop = try state.beginLifecycleCommand(
            event: .stop, expected: XCTUnwrap(ride.commandToken), atMs: 300)
        let stopped = try await settledMusicStop(state: state, command: stop)
        XCTAssertEqual(stopped.rideID, ride.rideID)
        XCTAssertEqual(stopped.state, .stopped)
        let newerAccepted = await newer.value
        XCTAssertTrue(newerAccepted)
        XCTAssertEqual(model.settingsNowPlaying?.item?.identifier, "newer")
        XCTAssertEqual(model.timelineEvents.map(\.itemIdentifier), ["older", "newer"])
        XCTAssertEqual(state.currentMusicEvents().map(\.itemIdentifier), ["older", "newer"])
        releaseRead?.resume()
        releaseRead = nil
        let olderPublished = await older.value
        XCTAssertFalse(olderPublished, "An old optional read cannot reclaim publication after newer classification")
        XCTAssertEqual(model.settingsNowPlaying?.item?.identifier, "newer")
        XCTAssertEqual(model.timelineEvents.map(\.itemIdentifier), ["older", "newer"])
        _ = try state.discard()
    }

    func testStopWaitsForAcceptedHistoryWithoutABluetoothCaptureReceipt() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState()
        let ride = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        let identityHeld = expectation(description: "accepted history observation awaits its original ride identity")
        var releaseIdentity: CheckedContinuation<Void, Never>?
        defer { releaseIdentity?.resume() }
        let model = makeModel(
            state: state, defaults: suite.defaults,
            correlationRideIDReader: {
                identityHeld.fulfill()
                await withCheckedContinuation { releaseIdentity = $0 }
                return ride.rideID
            })
        let adoptionError = await model.adoptHistoryForNewRideAsync()
        XCTAssertNil(adoptionError)
        let pending = try XCTUnwrap(
            model.submitObservation(
                observation(atMs: 200, identifier: "sqlite-before-stop"),
                wallClockAtMs: 1_700_000_000_200, clockUncertaintyMs: 7))
        await fulfillment(of: [identityHeld], timeout: 2)
        // Hold accepted work before its real SQLite receipt. An external writer lock
        // can fail a deferred read-to-write upgrade instead of delaying that receipt.
        let stop = try state.beginLifecycleCommand(
            event: .stop, expected: XCTUnwrap(ride.commandToken), atMs: 300)
        try await Task.sleep(for: .milliseconds(50))
        if case .completed = try state.pollLifecycleCommand(stop) {
            XCTFail("Stop must await its accepted observation's SQLite history receipt")
        }
        releaseIdentity?.resume()
        releaseIdentity = nil

        let accepted = await pending.value
        XCTAssertTrue(accepted)
        let stopped = try await settledMusicStop(state: state, command: stop)
        XCTAssertEqual(stopped.rideID, ride.rideID)
        XCTAssertEqual(stopped.state, .stopped)
        XCTAssertNil(model.historySaveError)
        let events = try await model.coordinator.recordedEventsAsync()
        XCTAssertEqual(events.map(\.itemIdentifier), ["sqlite-before-stop"])
        XCTAssertEqual(events.first?.monotonicAtMs, 200)
        XCTAssertEqual(events.first?.wallClockAtMs, 1_700_000_000_200)
        XCTAssertEqual(events.first?.clockUncertaintyMs, 7)
        XCTAssertEqual(events.first?.sequence, 0)
        _ = try state.discard()
    }

    func testProviderResetMakesUnsettledAcceptedObservationFailStopExplicitly() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState()
        let ride = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        let identityHeld = expectation(description: "accepted observation's original ride identity is held")
        var releaseIdentity: CheckedContinuation<Void, Never>?
        defer { releaseIdentity?.resume() }
        let model = makeModel(
            state: state, defaults: suite.defaults,
            correlationRideIDReader: {
                identityHeld.fulfill()
                await withCheckedContinuation { releaseIdentity = $0 }
                return ride.rideID
            })
        let adoptionError = await model.adoptHistoryForNewRideAsync()
        XCTAssertNil(adoptionError)
        let pending = try XCTUnwrap(
            model.submitObservation(
                observation(atMs: 200, identifier: "retired-before-stop")))
        await fulfillment(of: [identityHeld], timeout: 2)
        let stop = try state.beginLifecycleCommand(
            event: .stop, expected: XCTUnwrap(ride.commandToken), atMs: 300)
        if case .completed = try state.pollLifecycleCommand(stop) {
            XCTFail("Stop must remain pending before its accepted observation settles")
        }
        model.coordinator.resetProviderCorrelation()
        releaseIdentity?.resume()
        releaseIdentity = nil
        let accepted = await pending.value
        XCTAssertFalse(accepted)
        do {
            _ = try await settledMusicStop(state: state, command: stop)
            XCTFail("Provider retirement must not turn an unfinished accepted obligation into successful Stop")
        } catch let error as MobileRideMapError {
            XCTAssertEqual(error, .storageError("ride music observation is incomplete"))
        }
        XCTAssertEqual(state.currentSnapshot()?.rideID, ride.rideID)
        XCTAssertNotEqual(state.currentSnapshot()?.state, .stopped)
        XCTAssertTrue(state.currentMusicEvents().isEmpty)
        let retry = try await state.performLifecycleCommand(
            event: .stop, expected: XCTUnwrap(state.currentSnapshot()?.commandToken), atMs: 301)
        XCTAssertEqual(retry.state, .stopped)
        _ = try state.discard()
    }

    private func settledMusicStop(
        state: MobileRideMapState, command: MobileRideMapLifecycleCommand
    ) async throws -> MobileRideMapSnapshotDto {
        let deadline = ContinuousClock.now + .seconds(3)
        while ContinuousClock.now < deadline {
            if case .completed(let snapshot) = try state.pollLifecycleCommand(command) { return snapshot }
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTFail("Stop did not produce its Rust terminal receipt")
        throw MobileRideMapError.admissionPending
    }

    func testHistoryDeletionPreventsLateReadbackFromRestoringMetadataAndKeepsLivePlayer() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState()
        let ride = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        let readHeld = expectation(description: "committed history's optional presentation readback is held")
        var releaseRead: CheckedContinuation<Void, Never>?
        defer { releaseRead?.resume() }
        let model = makeModel(state: state, defaults: suite.defaults)
        let adoptionError = await model.adoptHistoryForNewRideAsync()
        XCTAssertNil(adoptionError)
        let coordinator = model.coordinator
        let pending = try XCTUnwrap(
            model.submitObservation(
                observation(atMs: 200, identifier: "deleted-track"),
                historyReadback: {
                    let events = try await coordinator.recordedEventsAsync()
                    readHeld.fulfill()
                    await withCheckedContinuation { releaseRead = $0 }
                    return events
                }))
        await fulfillment(of: [readHeld], timeout: 2)
        let deleted = await model.forgetHistory(for: ride.rideID)
        XCTAssertTrue(deleted)
        releaseRead?.resume()
        releaseRead = nil
        _ = await pending.value
        XCTAssertNil(model.coordinator.previousRideHistoryFailure)
        XCTAssertNil(model.historySaveError)
        XCTAssertTrue(model.timelineEvents.isEmpty)
        let playerAccepted = await model.ingestObservationAsync(
            observation(atMs: 300, identifier: "live-player"),
            wallClockAtMs: 1_700_000_000_300, clockUncertaintyMs: 9)
        XCTAssertTrue(playerAccepted)
        XCTAssertEqual(model.settingsNowPlaying?.item?.identifier, "live-player")
        XCTAssertEqual(model.settingsNowPlaying?.isCommandAvailable(.pause), true)
        XCTAssertTrue(state.currentMusicEvents().isEmpty)
        XCTAssertEqual(state.currentMusicHistory()?.status, .deleted)
        let stopped = try state.stop(atMs: 400)
        XCTAssertEqual(stopped.state, .stopped)
        _ = try state.discard()
    }

    func testHistoryDeletionTargetsRequestedRideAfterAnAwaitedIdentityRead() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState()
        let original = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        let readHeld = expectation(description: "deletion's old current-ride identity read held")
        var reads = 0
        var releaseRead: CheckedContinuation<Void, Never>?
        let model = makeModel(
            state: state, defaults: suite.defaults,
            historySnapshotReader: {
                let snapshot = await state.currentSnapshotAsync()
                reads += 1
                if reads == 1 {
                    readHeld.fulfill()
                    await withCheckedContinuation { releaseRead = $0 }
                }
                return snapshot
            })
        let deletion = Task { await model.forgetHistory(for: original.rideID) }
        await fulfillment(of: [readHeld], timeout: 2)
        _ = try state.stop(atMs: 200)
        _ = try state.save()
        let replacement = try await state.startGpsOnlyCommand(atMs: 300, musicHistoryPolicy: .humanReadable)
        _ = try state.recordMusicEvent(
            snapshot: observation(atMs: 400, identifier: "replacement-track").snapshot, kind: .play,
            monotonicAtMs: 400, wallClockAtMs: 1_700_000_000_400, clockUncertaintyMs: 5)
        let retained = try XCTUnwrap(state.currentMusicHistory())
        XCTAssertEqual(retained.events.count, 1)
        releaseRead?.resume()
        let deleted = await deletion.value
        XCTAssertTrue(deleted)
        let oldHistory = try state.storedMusicHistory(rideID: original.rideID)
        let replacementHistory = try state.storedMusicHistory(rideID: replacement.rideID)
        XCTAssertEqual(oldHistory.status, .deleted)
        XCTAssertEqual(replacementHistory.status, .available)
        XCTAssertEqual(replacementHistory.events, retained.events)
        XCTAssertEqual(state.currentMusicHistoryPolicy(), .humanReadable)
        _ = try state.stop(atMs: 500)
        _ = try state.discard()
    }

    func testOlderPolicyReadbackCannotReenableHistoryAfterANewerDisable() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState()
        _ = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .opaqueItem)
        let store = try makePolicyStore(defaults: suite.defaults)
        let readHeld = expectation(description: "older policy mutation awaiting authoritative readback")
        var reads = 0
        var releaseRead: CheckedContinuation<Void, Never>?
        let model = makeModel(
            state: state, defaults: suite.defaults, historyPolicyStore: store,
            historySnapshotReader: {
                let snapshot = await state.currentSnapshotAsync()
                reads += 1
                if reads == 2 {
                    readHeld.fulfill()
                    await withCheckedContinuation { releaseRead = $0 }
                }
                return snapshot
            })
        let older = Task { await model.setHistoryPolicyAsync(.humanReadable) }
        await fulfillment(of: [readHeld], timeout: 2)
        let latestAccepted = await model.setHistoryPolicyAsync(.disabled)
        XCTAssertTrue(latestAccepted)
        XCTAssertEqual(model.historyPolicy, .disabled)
        releaseRead?.resume()
        let olderAccepted = await older.value
        XCTAssertFalse(olderAccepted, "A superseded native publication must report that it was not applied")
        XCTAssertEqual(model.historyPolicy, .disabled)
        XCTAssertEqual(model.preferredHistoryPolicy, .disabled)
        XCTAssertEqual(store.policy, .disabled)
        let durablePolicy = await state.currentMusicHistoryPolicyAsync()
        XCTAssertEqual(durablePolicy, .disabled)
        _ = try state.stop(atMs: 200)
        _ = try state.discard()
    }

    func testClosedHistoryReadDoesNotRetainMusicModelDuringSQLiteStall() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let fixture = try await SQLiteRideStall.make()
        defer { fixture.release.signal() }
        var model: MusicFeatureModel? = makeModel(state: fixture.state, defaults: suite.defaults)
        weak let releasedModel = model
        try await fixture.holdWrite()
        model?.rideMapClosed()
        try await Task.sleep(for: .milliseconds(50))
        model = nil
        XCTAssertFalse(fixture.unlocked.withLock { $0 })
        XCTAssertNil(releasedModel, "A queued history read must not retain music presentation")
        try await fixture.finish()
    }

    func testSavedHistoryPreferenceSurvivesModelRecreationWithoutAnActiveRide() async throws {
        for policy in [MobileMusicHistoryPolicyDto.opaqueItem, .humanReadable] {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let store = try makePolicyStore(defaults: suite.defaults)
            let initial = makeModel(
                state: MobileRideMapState(),
                defaults: suite.defaults,
                historyPolicyStore: store
            )
            let accepted = await initial.setHistoryPolicyAsync(policy)
            XCTAssertTrue(accepted)
            XCTAssertEqual(initial.preferredHistoryPolicy, policy)
            XCTAssertEqual(initial.historyPolicy, .disabled)
            let ingested = await initial.ingestObservationAsync(observation(atMs: 50))
            XCTAssertTrue(ingested)
            XCTAssertNil(initial.historySaveError)
            XCTAssertTrue(initial.timelineEvents.isEmpty)

            let restored = makeModel(state: MobileRideMapState(), defaults: suite.defaults, historyPolicyStore: store)
            restored.synchronizeHistory(nil)

            XCTAssertEqual(restored.preferredHistoryPolicy, policy)
            XCTAssertEqual(restored.historyPolicy, .disabled)
            XCTAssertEqual(store.policy, policy)
        }
    }

    func testRestoredRideRetentionDoesNotReplaceSavedHistoryPreference() async throws {
        for savedPolicy in [MobileMusicHistoryPolicyDto.disabled, .opaqueItem, .humanReadable] {
            for ridePolicy in [MobileMusicHistoryPolicyDto.disabled, .opaqueItem, .humanReadable] {
                let suite = try makeDefaults()
                defer { suite.defaults.removePersistentDomain(forName: suite.name) }
                let store = try makePolicyStore(defaults: suite.defaults)
                store.set(savedPolicy)
                let state = MobileRideMapState()
                _ = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: ridePolicy)
                let model = makeModel(state: state, defaults: suite.defaults, historyPolicyStore: store)

                let error = await model.adoptHistoryForNewRideAsync()

                XCTAssertNil(error)
                XCTAssertEqual(model.preferredHistoryPolicy, savedPolicy)
                XCTAssertEqual(store.policy, savedPolicy)
                XCTAssertEqual(model.historyPolicy, ridePolicy)
                XCTAssertEqual(state.currentMusicHistoryPolicy(), ridePolicy)
            }
        }
    }

    func testClosingRideDisablesEffectivePolicyWithoutChangingPreference() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let store = try makePolicyStore(defaults: suite.defaults)
        store.set(.opaqueItem)
        let state = MobileRideMapState()
        _ = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        let model = makeModel(
            state: state,
            defaults: suite.defaults,
            historyPolicyStore: store
        )

        let adoptionError = await model.adoptHistoryForNewRideAsync()
        XCTAssertNil(adoptionError)
        XCTAssertEqual(model.historyPolicy, .humanReadable)

        model.rideMapClosed()

        XCTAssertEqual(model.historyPolicy, .disabled)
        XCTAssertEqual(model.preferredHistoryPolicy, .opaqueItem)
        XCTAssertEqual(store.policy, .opaqueItem)
    }

    func testHistoryWriteFailurePreservesDistinctPreferenceAndEffectivePolicy() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let store = try makePolicyStore(defaults: suite.defaults)
        store.set(.opaqueItem)
        let state = MobileRideMapState(storageUnavailable: "history write unavailable")
        let model = makeModel(state: state, defaults: suite.defaults, historyPolicyStore: store)
        model.synchronizeHistory(nil)

        let accepted = await model.setHistoryPolicyAsync(.humanReadable)

        XCTAssertFalse(accepted)
        XCTAssertEqual(model.preferredHistoryPolicy, .opaqueItem)
        XCTAssertEqual(store.policy, .opaqueItem)
        XCTAssertEqual(model.historyPolicy, .disabled)
        XCTAssertNotNil(model.historySaveError)
        XCTAssertEqual(model.historyFailureContext, .preferences)
    }

    func testStaleHistoryReadbackCannotUndoPolicyChange() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let store = try makePolicyStore(defaults: suite.defaults)
        store.set(.disabled)
        let state = MobileRideMapState()
        _ = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        let model = makeModel(
            state: state,
            defaults: suite.defaults,
            historyPolicyStore: store
        )
        let adoptionError = await model.adoptHistoryForNewRideAsync()
        XCTAssertNil(adoptionError)
        let staleHistory = try XCTUnwrap(state.currentMusicHistory())
        let staleRevision = model.historyReadbackRevision

        let didSetPolicy = await model.setHistoryPolicyAsync(.opaqueItem)
        XCTAssertTrue(didSetPolicy)
        XCTAssertFalse(model.synchronizeHistory(staleHistory, ifCurrentRevision: staleRevision))

        XCTAssertEqual(model.historyPolicy, .opaqueItem)
        XCTAssertEqual(model.preferredHistoryPolicy, .opaqueItem)
        XCTAssertEqual(store.policy, .opaqueItem)
        XCTAssertEqual(state.currentMusicHistoryPolicy(), .opaqueItem)
    }

    func testDeletingOlderHistoryPreservesPendingCurrentRideReadback() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let store = try makePolicyStore(defaults: suite.defaults)
        store.set(.opaqueItem)
        let state = MobileRideMapState()
        let olderRide = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        _ = try state.stop(atMs: 200)
        _ = try state.save()
        _ = try await state.startGpsOnlyCommand(atMs: 300, musicHistoryPolicy: .humanReadable)
        let model = makeModel(
            state: state,
            defaults: suite.defaults,
            historyPolicyStore: store
        )
        let currentHistory = try XCTUnwrap(state.currentMusicHistory())
        let readbackRevision = model.historyReadbackRevision

        let didForget = await model.forgetHistory(for: olderRide.rideID)
        XCTAssertTrue(didForget)
        XCTAssertTrue(model.synchronizeHistory(currentHistory, ifCurrentRevision: readbackRevision))

        XCTAssertEqual(try state.storedMusicHistory(rideID: olderRide.rideID).status, .deleted)
        XCTAssertEqual(model.historyPolicy, .humanReadable)
        XCTAssertEqual(model.preferredHistoryPolicy, .opaqueItem)
        XCTAssertEqual(state.currentMusicHistoryPolicy(), .humanReadable)
    }

    func testOlderRideAdoptionPreservesReplacementRideReadback() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let store = try makePolicyStore(defaults: suite.defaults)
        store.set(.humanReadable)
        let state = MobileRideMapState()
        let originalRide = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        weak var modelReference: MusicFeatureModel?
        var replacementHistory: MobileMusicHistoryDto?
        var replacementRevision: UInt64?
        var replacementError: Error?
        var didReplace = false
        var reads = 0
        let model = makeModel(
            state: state,
            defaults: suite.defaults,
            historyPolicyStore: store,
            historySnapshotReader: {
                reads += 1
                // The third identity read follows the older operation's awaited history query.
                guard reads == 3 else { return await state.currentSnapshotAsync() }
                didReplace = true
                do {
                    _ = try await state.performLifecycleCommand(
                        event: .stop, expected: XCTUnwrap(state.currentSnapshot()?.commandToken), atMs: 200)
                    _ = try state.save()
                    _ = try await state.startGpsOnlyCommand(atMs: 300, musicHistoryPolicy: .opaqueItem)
                    replacementHistory = state.currentMusicHistory()
                    replacementRevision = modelReference?.historyReadbackRevision
                } catch {
                    replacementError = error
                }
                return await state.currentSnapshotAsync()
            }
        )
        modelReference = model

        let adoptionError = await model.adoptHistoryForNewRideAsync()

        XCTAssertNil(adoptionError)
        XCTAssertNil(replacementError)
        XCTAssertTrue(didReplace)
        XCTAssertNotEqual(state.currentSnapshot()?.rideID, originalRide.rideID)
        XCTAssertTrue(
            model.synchronizeHistory(
                try XCTUnwrap(replacementHistory),
                ifCurrentRevision: try XCTUnwrap(replacementRevision)
            ))
        XCTAssertEqual(model.historyPolicy, .opaqueItem)
        XCTAssertEqual(state.currentMusicHistoryPolicy(), .opaqueItem)
        XCTAssertEqual(model.preferredHistoryPolicy, .humanReadable)
        XCTAssertEqual(store.policy, .humanReadable)
    }

    func testOlderRidePolicyCompletionPreservesReplacementRideReadbackAndTimeline() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let store = try makePolicyStore(defaults: suite.defaults)
        store.set(.disabled)
        let state = MobileRideMapState()
        let originalRide = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .disabled)
        let replacementObservation = observation(atMs: 400)
        weak var modelReference: MusicFeatureModel?
        var replacementHistory: MobileMusicHistoryDto?
        var replacementRevision: UInt64?
        var replacementError: Error?
        var didReplace = false
        var reads = 0
        let model = makeModel(
            state: state,
            defaults: suite.defaults,
            historyPolicyStore: store,
            historySnapshotReader: {
                reads += 1
                // The third identity read follows the older operation's awaited history query.
                guard reads == 3 else { return await state.currentSnapshotAsync() }
                didReplace = true
                do {
                    _ = try await state.performLifecycleCommand(
                        event: .stop, expected: XCTUnwrap(state.currentSnapshot()?.commandToken), atMs: 200)
                    _ = try state.save()
                    _ = try await state.startGpsOnlyCommand(atMs: 300, musicHistoryPolicy: .opaqueItem)
                    _ = try state.recordMusicEvent(
                        snapshot: replacementObservation.snapshot,
                        kind: .play,
                        monotonicAtMs: 400,
                        wallClockAtMs: 1_700_000_000_400,
                        clockUncertaintyMs: 5
                    )
                    replacementHistory = state.currentMusicHistory()
                    replacementRevision = modelReference?.historyReadbackRevision
                } catch {
                    replacementError = error
                }
                return await state.currentSnapshotAsync()
            }
        )
        modelReference = model

        let accepted = await model.setHistoryPolicyAsync(.humanReadable)

        XCTAssertTrue(accepted)
        XCTAssertNil(replacementError)
        XCTAssertTrue(didReplace)
        XCTAssertNotEqual(state.currentSnapshot()?.rideID, originalRide.rideID)
        XCTAssertTrue(model.timelineEvents.isEmpty, "the older completion must not publish the replacement timeline")
        let history = try XCTUnwrap(replacementHistory)
        XCTAssertEqual(history.events.count, 1)
        XCTAssertTrue(model.synchronizeHistory(history, ifCurrentRevision: try XCTUnwrap(replacementRevision)))
        XCTAssertEqual(model.timelineEvents.count, 1)
        XCTAssertNil(model.timelineEvents.first?.title)
        XCTAssertEqual(model.historyPolicy, .opaqueItem)
        XCTAssertEqual(state.currentMusicHistoryPolicy(), .opaqueItem)
        XCTAssertEqual(model.preferredHistoryPolicy, .humanReadable)
        XCTAssertEqual(store.policy, .humanReadable)
    }

    func testStaleHistoryReadbackCannotRestoreDeletedCurrentHistory() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let store = try makePolicyStore(defaults: suite.defaults)
        store.set(.humanReadable)
        let state = MobileRideMapState()
        _ = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        let model = makeModel(
            state: state,
            defaults: suite.defaults,
            historyPolicyStore: store
        )
        let adoptionError = await model.adoptHistoryForNewRideAsync()
        XCTAssertNil(adoptionError)
        let staleHistory = try XCTUnwrap(state.currentMusicHistory())
        let staleRevision = model.historyReadbackRevision
        let rideID = try XCTUnwrap(state.currentSnapshot()?.rideID)

        let didForget = await model.forgetHistory(for: rideID)
        XCTAssertTrue(didForget)
        XCTAssertFalse(model.synchronizeHistory(staleHistory, ifCurrentRevision: staleRevision))

        XCTAssertEqual(state.currentMusicHistory()?.status, .deleted)
        XCTAssertEqual(model.historyPolicy, .disabled)
        XCTAssertEqual(model.preferredHistoryPolicy, .humanReadable)
        XCTAssertEqual(store.policy, .humanReadable)
    }

    func testSoundCloudRestorationAndSwitchingNeverDispatchAppleMusicOrHistory() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let store = MusicProviderSelectionStore(defaults: suite.defaults)
        store.set(.soundCloud)
        let historyStore = try makePolicyStore(defaults: suite.defaults)
        historyStore.set(.humanReadable)
        var commands = [MobileMusicCommandDto]()
        let model = makeModel(
            defaults: suite.defaults, providerSelectionStore: store, historyPolicyStore: historyStore,
            providerCommandHandler: { _, command in
                commands.append(command)
                return .accepted
            })
        model.start(sceneIsActive: true)
        model.refreshSnapshot()
        let snapshot = try XCTUnwrap(model.projectedNowPlaying())
        XCTAssertEqual(snapshot.provider, .soundCloud)
        XCTAssertEqual(snapshot.state, .unavailable)
        XCTAssertNil(snapshot.item)
        let result = await model.handleCommand(.play)
        XCTAssertEqual(result, .refused)
        XCTAssertTrue(commands.isEmpty)
        XCTAssertTrue(model.timelineEvents.isEmpty)
        XCTAssertEqual(model.historyPolicy, .disabled)
        XCTAssertEqual(model.preferredHistoryPolicy, .humanReadable)
        XCTAssertEqual(historyStore.policy, .humanReadable)
        model.sceneDidEnterBackground()
        XCTAssertEqual(model.projectedNowPlaying()?.state, .unavailable)
        model.selectProvider(.appleMusic)
        model.selectProvider(.soundCloud)
        XCTAssertEqual(model.projectedNowPlaying()?.provider, .soundCloud)
        XCTAssertEqual(store.provider, .soundCloud)
        model.stopMonitoring()
    }

    func testNewRideHistoryAdoptionReadsRustPolicyWithoutWritingSavedDefault() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let policyStore = try makePolicyStore(defaults: suite.defaults)
        policyStore.set(.humanReadable)
        let state = MobileRideMapState()
        _ = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .opaqueItem)
        let model = makeModel(
            state: state,
            defaults: suite.defaults,
            historyPolicyStore: policyStore
        )
        model.setHistoryPersistenceError(.storageError("previous ride failure"))

        let error = await model.adoptHistoryForNewRideAsync()

        XCTAssertNil(error)
        XCTAssertEqual(model.historyPolicy, .opaqueItem)
        XCTAssertEqual(state.currentMusicHistoryPolicy(), .opaqueItem)
        XCTAssertEqual(policyStore.policy, .humanReadable)
        XCTAssertTrue(model.timelineEvents.isEmpty)
        XCTAssertFalse(model.historyUnavailable)
        XCTAssertNil(model.historySaveError)

        let ingested = await model.ingestObservationAsync(
            observation(atMs: 200), wallClockAtMs: 1_700_000_000_100)
        XCTAssertTrue(ingested)
        XCTAssertEqual(state.currentMusicHistory()?.status, .redacted)
        XCTAssertNil(state.currentMusicEvents().first?.title)
    }

    func testNewRideHistoryAdoptionPreservesDeletedHistory() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let policyStore = try makePolicyStore(defaults: suite.defaults)
        policyStore.set(.humanReadable)
        let state = MobileRideMapState()
        _ = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .humanReadable)
        try await state.deleteCurrentMusicHistoryAsync()
        let model = makeModel(state: state, defaults: suite.defaults, historyPolicyStore: policyStore)

        let error = await model.adoptHistoryForNewRideAsync()

        XCTAssertNil(error)
        XCTAssertEqual(state.currentMusicHistory()?.status, .deleted)
        XCTAssertEqual(state.currentMusicHistoryPolicy(), .disabled)
        XCTAssertEqual(model.historyPolicy, .disabled)
        XCTAssertEqual(model.preferredHistoryPolicy, .humanReadable)
        XCTAssertTrue(model.timelineEvents.isEmpty)
        XCTAssertEqual(policyStore.policy, .humanReadable)
    }

    func testNewRideHistoryReadbackFailureRemainsVisibleAndClearsTimeline() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let state = MobileRideMapState(storageUnavailable: "history storage unavailable")
        var reportedError: MobileRideMapError?
        let model = makeModel(
            state: state,
            defaults: suite.defaults,
            setRideHistoryError: { reportedError = $0 }
        )

        let error = await model.adoptHistoryForNewRideAsync()

        XCTAssertEqual(error, .storageError("history storage unavailable"))
        XCTAssertEqual(reportedError, error)
        XCTAssertEqual(model.historySaveError, error)
        XCTAssertEqual(model.historyFailureContext, .listeningHistory)
        XCTAssertEqual(model.historyPolicy, .disabled)
        XCTAssertTrue(model.timelineEvents.isEmpty)
    }

    func testSpotifyPlayWithoutSnapshotStillDispatchesExplicitProviderCommand() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let providerStore = MusicProviderSelectionStore(defaults: suite.defaults)
        providerStore.set(.spotify)
        var commands = [(MobileMusicProviderDto, MobileMusicCommandDto)]()
        let music = makeModel(
            defaults: suite.defaults,
            providerSelectionStore: providerStore,
            providerCommandHandler: { provider, command in
                commands.append((provider, command))
                return .accepted
            }
        )

        XCTAssertNil(music.settingsNowPlaying)
        let result = await music.handleCommand(.play)

        XCTAssertEqual(result, .accepted)
        XCTAssertEqual(commands.count, 1)
        XCTAssertEqual(commands.first?.0, .spotify)
        XCTAssertEqual(commands.first?.1, .play)
    }

    func testHistoricalRideReplayPreservesTheLivePlayerWithoutDispatchingCommands() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let rideID = "historical-ride"
        let historyQuery = HistoricalRideQuery(rideID: rideID)
        var providerCommands = [(MobileMusicProviderDto, MobileMusicCommandDto)]()
        let music = makeModel(
            defaults: suite.defaults,
            providerCommandHandler: { provider, command in
                providerCommands.append((provider, command))
                return .unavailable
            }
        )
        let history = RideHistoryModel(
            stateProvider: { historyQuery },
            storageErrorProvider: { nil }
        )
        let ingested = await music.ingestObservationAsync(observation(atMs: 1_000))
        XCTAssertTrue(ingested)
        let playingProjection = try XCTUnwrap(music.settingsNowPlaying)

        history.reload(selecting: rideID)
        await waitUntil("historical ride detail load") {
            history.selectedRideID == rideID
                && !history.isLoading
                && !history.routeLoading
                && !history.detailRouteLoading
        }

        let timeline = try XCTUnwrap(history.detailTimeline)
        let cursor = MobileRideDetailTimelineHandle(timeline: timeline, listeningEvents: [])
        let replay = MobileRideReplayClockHandle(durationMs: timeline.totalDurationMs)
        XCTAssertTrue(replay.play(nowMs: 100).playing)
        let advanced = replay.tick(nowMs: 600)
        XCTAssertEqual(cursor.cursorAt(elapsedMs: advanced.elapsedMs).speedMmPerS, 4_000)
        XCTAssertFalse(replay.pause(nowMs: 600).playing)
        let seek = replay.seek(elapsedMs: 2_000, nowMs: 900)
        XCTAssertEqual(cursor.cursorAt(elapsedMs: seek.elapsedMs).speedMmPerS, 8_000)
        history.clearRouteProjection()
        XCTAssertNil(history.detailTimeline)
        XCTAssertEqual(music.selectedProvider, .appleMusic)
        XCTAssertEqual(music.settingsNowPlaying, playingProjection)
        XCTAssertNil(history.routeError)
        XCTAssertNil(history.detailRouteError)
        XCTAssertFalse(history.detailMusicTimelineUnavailable)
        XCTAssertTrue(
            providerCommands.isEmpty,
            "opening, replaying, seeking and closing a saved ride must leave music alone"
        )
    }

    #if canImport(SpotifyiOS) && os(iOS)
        func testSpotifyCallbackAdmissionSurvivesEitherSceneEventOrder() throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let redirectURL = try XCTUnwrap(URL(string: "cutout-spotify://spotify-login-callback"))
            let callbackURL = try XCTUnwrap(
                URL(string: "cutout-spotify://spotify-login-callback/#access_token=test")
            )

            for callbackBeforeResume in [true, false] {
                let providerStore = MusicProviderSelectionStore(defaults: suite.defaults)
                providerStore.set(.spotify)
                var callbackModel: MusicFeatureModel?
                var callbackAuthorizationID: MobileMusicAuthorizationId?
                var handedOff = [URL]()
                let music = makeModel(
                    defaults: suite.defaults,
                    providerSelectionStore: providerStore,
                    spotifyCallbackHandler: { url in
                        guard let model = callbackModel else { return false }
                        return SpotifyAuthorizationCallbackGate.dispatch(
                            url,
                            redirectURL: redirectURL,
                            authorizationID: callbackAuthorizationID,
                            lifecycle: model.providerLifecycle
                        ) { acceptedURL in
                            handedOff.append(acceptedURL)
                            return true
                        }
                    }
                )
                callbackModel = music
                let lifecycle = music.providerLifecycle
                lifecycle.requestMonitor(request: .authorize)
                XCTAssertEqual(lifecycle.beginMonitor()?.start, .authorize)
                let authorization = try XCTUnwrap(
                    lifecycle.beginAuthorizationEffect(
                        kind: .authorizing,
                        nowMs: 1_000
                    ))
                callbackAuthorizationID = authorization.id
                _ = try XCTUnwrap(lifecycle.beginProviderSession())
                XCTAssertTrue(lifecycle.suspend().observationGap)

                if callbackBeforeResume {
                    XCTAssertTrue(music.handleProviderURL(callbackURL))
                    XCTAssertEqual(
                        lifecycle.finishAuthorization(id: authorization.id),
                        .authorizing
                    )
                }

                XCTAssertEqual(lifecycle.resume(), .restored)
                XCTAssertEqual(lifecycle.beginMonitor()?.start, .observe)

                if !callbackBeforeResume {
                    XCTAssertTrue(music.handleProviderURL(callbackURL))
                    XCTAssertEqual(
                        lifecycle.finishAuthorization(id: authorization.id),
                        .authorizing
                    )
                }

                XCTAssertEqual(handedOff, [callbackURL])
                XCTAssertFalse(music.handleProviderURL(callbackURL))
                XCTAssertEqual(handedOff, [callbackURL], "duplicate callback must not reach the SDK handoff")
            }
        }
    #endif

    func testDeletingHistoryInvalidatesDetailBeforeRustDeleteAndClearsSelection() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 100)
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let policyStore = try makePolicyStore(defaults: suite.defaults)
        let selectedRideID = state.currentSnapshot()?.rideID
        var order = [String]()
        let model = makeModel(
            state: state,
            defaults: suite.defaults,
            historyPolicyStore: policyStore,
            selectedRideID: { selectedRideID },
            invalidateHistory: {
                XCTAssertFalse(state.currentMusicHistory()?.events.isEmpty ?? true)
                order.append("invalidate")
            },
            clearSelectedHistoryMusic: { order.append("selection-clear") }
        )
        let policySet = await model.setHistoryPolicyAsync(.humanReadable)
        XCTAssertTrue(policySet)
        let ingested = await model.ingestObservationAsync(
            observation(atMs: 200), wallClockAtMs: 1_700_000_000_000)
        XCTAssertTrue(ingested)
        let rideID = try XCTUnwrap(state.currentSnapshot()?.rideID)

        let didForget = await model.forgetHistory(for: rideID)
        XCTAssertTrue(didForget)

        XCTAssertEqual(order, ["invalidate", "selection-clear"])
        XCTAssertEqual(model.historyPolicy, .disabled)
        XCTAssertTrue(model.timelineEvents.isEmpty)
        XCTAssertEqual(policyStore.policy, .humanReadable)
        XCTAssertTrue(state.currentMusicEvents().isEmpty)
    }

    func testHiddenPlayerKeepsSettingsProjectionAndMonitoringIntentIndependent() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let visibility = MusicPlayerVisibilityStore()
        let wasHidden = visibility.isHidden
        visibility.setHidden(false)
        defer { visibility.setHidden(wasHidden) }
        let monitoring = MusicMonitoringPreferenceStore(defaults: suite.defaults)
        monitoring.setEnabled(false)
        let model = makeModel(defaults: suite.defaults, monitoringPreferenceStore: monitoring)
        let ingested = await model.ingestObservationAsync(observation(atMs: 10))
        XCTAssertTrue(ingested)
        let settingsProjection = model.settingsNowPlaying

        model.dismissPlayer()

        XCTAssertTrue(model.isPlayerHidden)
        XCTAssertNil(model.nowPlaying)
        XCTAssertEqual(model.settingsNowPlaying, settingsProjection)
        XCTAssertFalse(monitoring.isEnabled)
    }

    func testLateCommandFeedbackCannotOverwriteAfterProviderSwitch() throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let model = makeModel(defaults: suite.defaults)
        let requestID = try XCTUnwrap(model.beginCommandFeedback())
        XCTAssertNotNil(model.commandFeedback)

        model.selectProvider(.spotify)
        _ = model.finishCommand(.failed, provider: .appleMusic, requestID: requestID)

        XCTAssertNil(model.commandFeedback)
    }

    func testHistoryPolicyLoadsFromItsStoreAndRedactsTheRustTimeline() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let policyStore = try makePolicyStore(defaults: suite.defaults)
        policyStore.set(.opaqueItem)
        let state = MobileRideMapState()
        _ = try await state.startGpsOnlyCommand(atMs: 100, musicHistoryPolicy: .opaqueItem)
        let model = makeModel(state: state, defaults: suite.defaults, historyPolicyStore: policyStore)

        XCTAssertEqual(model.historyPolicy, .disabled)
        let adoptionError = await model.adoptHistoryForNewRideAsync()
        XCTAssertNil(adoptionError)
        XCTAssertEqual(model.historyPolicy, .opaqueItem)
        XCTAssertEqual(model.preferredHistoryPolicy, .opaqueItem)
        let enabled = await model.setHistoryPolicyAsync(.humanReadable)
        XCTAssertTrue(enabled)
        let ingested = await model.ingestObservationAsync(observation(atMs: 200))
        XCTAssertTrue(ingested)
        XCTAssertEqual(model.timelineEvents.first?.title, "Track")

        let redacted = await model.setHistoryPolicyAsync(.opaqueItem)
        XCTAssertTrue(redacted)

        XCTAssertEqual(model.timelineEvents.count, 1)
        XCTAssertNil(model.timelineEvents.first?.title)
        XCTAssertNil(model.timelineEvents.first?.artist)
        XCTAssertNil(state.currentMusicEvents().first?.title)
        XCTAssertEqual(policyStore.policy, .opaqueItem)
    }

    func testRestoringPlayerAfterHiddenProviderSwitchDoesNotShowPreviousProvider() async throws {
        let suite = try makeDefaults()
        defer { suite.defaults.removePersistentDomain(forName: suite.name) }
        let visibility = MusicPlayerVisibilityStore()
        let wasHidden = visibility.isHidden
        visibility.setHidden(false)
        defer { visibility.setHidden(wasHidden) }
        let model = makeModel(defaults: suite.defaults)
        model.restorePlayer()
        let ingested = await model.ingestObservationAsync(observation(atMs: 10))
        XCTAssertTrue(ingested)
        model.dismissPlayer()
        model.selectProvider(.spotify)

        model.restorePlayer()

        // The SDK may not have delivered its first observation yet.
        if let nowPlaying = model.nowPlaying {
            XCTAssertEqual(nowPlaying.provider, .spotify)
            XCTAssertEqual(nowPlaying.state, .unavailable)
        }
        XCTAssertNil(model.nowPlaying?.item)
    }

    #if canImport(MediaPlayer) && os(iOS)
        func testActualMonitorTaskUsesPassiveAuthorizationAndCancelsOnBackground() async throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let monitoring = MusicMonitoringPreferenceStore(defaults: suite.defaults)
            monitoring.setEnabled(true)
            let monitor = TestAppleMusicMonitor()
            let pollWaiter = TestMusicMonitorPollWaiter()
            let model = makeModel(
                defaults: suite.defaults,
                monitoringPreferenceStore: monitoring,
                appleMonitor: monitor,
                monitorPollWaiter: { deadlineMs, _ in
                    await pollWaiter.wait(until: deadlineMs)
                }
            )

            model.start(sceneIsActive: true)
            await waitUntil("first monitor poll") { pollWaiter.startedCount == 1 }
            await waitUntil("first monitor presentation") {
                model.settingsNowPlaying?.item?.identifier == "monitor-track"
            }

            XCTAssertEqual(monitor.authorizationPrompts, [false])
            XCTAssertEqual(monitor.startCount, 1)
            XCTAssertEqual(
                monitor.stopCount, 1, "starting a new generation first tears down any prior provider session")
            XCTAssertEqual(model.settingsNowPlaying?.state, MobileMusicPlaybackStateDto.playing)
            XCTAssertEqual(model.settingsNowPlaying?.item?.identifier, "monitor-track")
            XCTAssertTrue(model.timelineEvents.isEmpty)

            model.start(sceneIsActive: true)
            await waitUntil("replacement monitor poll") { pollWaiter.startedCount == 2 }
            XCTAssertEqual(monitor.startCount, 2)
            XCTAssertEqual(monitor.stopCount, 2)

            pollWaiter.releaseNext(returning: false)
            await waitUntil("superseded monitor poll") { pollWaiter.completedCount == 1 }
            XCTAssertEqual(monitor.stopCount, 2, "the superseded task must not stop the replacement monitor")

            model.sceneDidEnterBackground()
            XCTAssertEqual(monitor.stopCount, 3)
            pollWaiter.releaseNext(returning: false)
            await waitUntil("cancelled monitor poll") { pollWaiter.completedCount == 2 }
            await Task.yield()

            XCTAssertEqual(monitor.stopCount, 3, "a stale task must not tear down a later provider session")
            XCTAssertEqual(monitor.suspensionCount, 1)
            XCTAssertFalse(monitor.authorizationPrompts.contains(true))
        }

        func testExplicitShutdownInvalidatesLateMonitorObservationBeforeAdapterTeardown() async throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let monitoring = MusicMonitoringPreferenceStore(defaults: suite.defaults)
            monitoring.setEnabled(true)
            let monitor = TestAppleMusicMonitor()
            let pollWaiter = TestMusicMonitorPollWaiter()
            let model = makeModel(
                defaults: suite.defaults,
                monitoringPreferenceStore: monitoring,
                appleMonitor: monitor,
                monitorPollWaiter: { deadlineMs, _ in
                    await pollWaiter.wait(until: deadlineMs)
                }
            )

            model.start(sceneIsActive: true)
            await waitUntil("monitor poll before shutdown") { pollWaiter.startedCount == 1 }
            await waitUntil("monitor presentation before shutdown") {
                model.settingsNowPlaying?.item?.identifier == "monitor-track"
            }
            let nowPlayingBeforeShutdown = try XCTUnwrap(model.settingsNowPlaying)

            monitor.emitOnNextStop(observation(atMs: 2_000, identifier: "teardown-track"))
            model.stopMonitoring()
            monitor.emit(observation(atMs: 2_000, identifier: "late-track"))
            pollWaiter.releaseNext(returning: false)
            await waitUntil("shutdown poll completion") { pollWaiter.completedCount == 1 }

            XCTAssertEqual(monitor.stopCount, 2)
            XCTAssertEqual(model.settingsNowPlaying, nowPlayingBeforeShutdown)
            XCTAssertTrue(model.timelineEvents.isEmpty)
        }

        func testAppModelDeallocationStopsMusicMonitor() async throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let monitoring = MusicMonitoringPreferenceStore(defaults: suite.defaults)
            monitoring.setEnabled(true)
            let monitor = TestAppleMusicMonitor()
            var model: CutoutAppModel? = CutoutAppModel(
                core: MusicMonitorSessionDriver(),
                musicHistoryPolicyStore: try makePolicyStore(defaults: suite.defaults),
                musicProviderSelectionStore: MusicProviderSelectionStore(defaults: suite.defaults),
                musicMonitoringPreferenceStore: monitoring,
                appleMusicMonitor: monitor
            )
            weak var weakModel = model

            model?.music.start(sceneIsActive: true)
            await waitUntil("app-owned music monitor start") { monitor.startCount == 1 }

            model = nil

            XCTAssertNil(weakModel)
            await waitUntil("app-model deallocation stops music adapter") { monitor.stopCount == 2 }
        }

        func testAppModelKeepsOneMusicMonitorAcrossStartupAndSceneResume() async throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let monitoring = MusicMonitoringPreferenceStore(defaults: suite.defaults)
            monitoring.setEnabled(true)
            let monitor = TestAppleMusicMonitor()
            let model = CutoutAppModel(
                core: MusicMonitorSessionDriver(),
                musicHistoryPolicyStore: try makePolicyStore(defaults: suite.defaults),
                musicProviderSelectionStore: MusicProviderSelectionStore(defaults: suite.defaults),
                musicMonitoringPreferenceStore: monitoring,
                appleMusicMonitor: monitor
            )

            model.start(sceneIsActive: true)
            await waitUntil("root-owned music monitor start") { monitor.startCount == 1 }

            model.start(sceneIsActive: true)
            model.appDidBecomeActive()
            await Task.yield()
            XCTAssertEqual(
                monitor.startCount, 1, "repeated startup and active notifications must not duplicate the monitor")

            model.appDidEnterBackground()
            await waitUntil("root music monitor suspension") { monitor.stopCount >= 2 }
            model.appDidBecomeActive()
            await waitUntil("root music monitor restoration") { monitor.startCount == 2 }

            model.music.stopMonitoring()
            await waitUntil("root music monitor shutdown") { monitor.stopCount >= 4 }
            XCTAssertEqual(monitor.startCount, 2)
        }

        func testExplicitConnectAllowsAuthorizationPrompt() async throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let monitor = TestAppleMusicMonitor()
            let pollWaiter = TestMusicMonitorPollWaiter()
            let model = makeModel(
                defaults: suite.defaults,
                appleMonitor: monitor,
                monitorPollWaiter: { deadlineMs, _ in
                    await pollWaiter.wait(until: deadlineMs)
                }
            )

            model.connect()
            await waitUntil("explicit authorization monitor poll") { pollWaiter.startedCount == 1 }

            XCTAssertEqual(monitor.authorizationPrompts, [true])
            XCTAssertEqual(monitor.startCount, 1)

            model.stopMonitoring()
            pollWaiter.releaseNext(returning: false)
            await waitUntil("explicit authorization monitor cancellation") { pollWaiter.completedCount == 1 }
        }

        func testConnectAllowsAuthorizationPromptForUnauthorizedSnapshot() async throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let monitor = TestAppleMusicMonitor()
            let pollWaiter = TestMusicMonitorPollWaiter()
            let model = makeModel(
                defaults: suite.defaults,
                appleMonitor: monitor,
                monitorPollWaiter: { deadlineMs, _ in
                    await pollWaiter.wait(until: deadlineMs)
                }
            )
            let unauthorized = MusicProviderObservation(
                snapshot: monitor.unauthorizedSnapshot(observedAtMs: 1_000)
            )
            let ingested = await model.ingestObservationAsync(unauthorized)
            XCTAssertTrue(ingested)

            model.connect()
            await waitUntil("explicit authorization monitor poll after unauthorized snapshot") {
                pollWaiter.startedCount == 1
            }

            XCTAssertEqual(monitor.authorizationPrompts, [true])
            XCTAssertEqual(monitor.startCount, 1)

            model.stopMonitoring()
            pollWaiter.releaseNext(returning: false)
            await waitUntil("unauthorized authorization monitor cancellation") { pollWaiter.completedCount == 1 }
        }

        func testConnectReusesAuthorizationForExistingPlaybackSnapshots() async throws {
            let states: [MobileMusicPlaybackStateDto] = [
                .stale, .disconnected, .unavailable, .paused, .stopped, .playing, .buffering, .interrupted,
            ]

            for state in states {
                let suite = try makeDefaults()
                defer { suite.defaults.removePersistentDomain(forName: suite.name) }
                let monitor = TestAppleMusicMonitor()
                let pollWaiter = TestMusicMonitorPollWaiter()
                let model = makeModel(
                    defaults: suite.defaults,
                    appleMonitor: monitor,
                    monitorPollWaiter: { deadlineMs, _ in
                        await pollWaiter.wait(until: deadlineMs)
                    }
                )
                let ingested = await model.ingestObservationAsync(observation(atMs: 1_000, state: state))
                XCTAssertTrue(ingested, "seed \(state)")

                model.connect()
                await waitUntil("passive reconnect for \(state)") { pollWaiter.startedCount == 1 }

                XCTAssertEqual(monitor.authorizationPrompts, [false], "\(state) must reuse saved authorization")
                XCTAssertEqual(monitor.startCount, 1, "\(state) should reconnect the provider")

                model.stopMonitoring()
                pollWaiter.releaseNext(returning: false)
                await waitUntil("reconnect cancellation for \(state)") { pollWaiter.completedCount == 1 }
            }
        }

        func testColdStartRestoreUsesPassiveAuthorizationAndShowsPlayer() async throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let visibility = MusicPlayerVisibilityStore()
            let wasHidden = visibility.isHidden
            visibility.setHidden(true)
            defer { visibility.setHidden(wasHidden) }

            let monitoring = MusicMonitoringPreferenceStore(defaults: suite.defaults)
            XCTAssertFalse(monitoring.isEnabled)
            let monitor = TestAppleMusicMonitor()
            let pollWaiter = TestMusicMonitorPollWaiter()
            let model = makeModel(
                defaults: suite.defaults,
                monitoringPreferenceStore: monitoring,
                appleMonitor: monitor,
                monitorPollWaiter: { deadlineMs, _ in
                    await pollWaiter.wait(until: deadlineMs)
                }
            )
            XCTAssertNil(model.settingsNowPlaying)
            XCTAssertTrue(model.isPlayerHidden)

            model.restorePlayer()
            await waitUntil("cold-start restore monitor poll") { pollWaiter.startedCount == 1 }
            await waitUntil("cold-start restore playback observation") {
                model.settingsNowPlaying?.item?.identifier == "monitor-track"
            }

            XCTAssertEqual(monitor.authorizationPrompts, [false])
            XCTAssertEqual(monitor.startCount, 1)
            XCTAssertTrue(monitoring.isEnabled)
            XCTAssertFalse(model.isPlayerHidden)
            XCTAssertFalse(visibility.isHidden)

            model.stopMonitoring()
            pollWaiter.releaseNext(returning: false)
            await waitUntil("cold-start restore monitor cancellation") { pollWaiter.completedCount == 1 }
        }

        func testRestorePlayerPreservesCurrentFeedbackWhenMonitorIsAlreadyActive() async throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let visibility = MusicPlayerVisibilityStore()
            let wasHidden = visibility.isHidden
            visibility.setHidden(true)
            defer { visibility.setHidden(wasHidden) }

            let monitoring = MusicMonitoringPreferenceStore(defaults: suite.defaults)
            monitoring.setEnabled(true)
            let monitor = TestAppleMusicMonitor()
            let pollWaiter = TestMusicMonitorPollWaiter()
            let model = makeModel(
                defaults: suite.defaults,
                monitoringPreferenceStore: monitoring,
                appleMonitor: monitor,
                monitorPollWaiter: { deadlineMs, _ in
                    await pollWaiter.wait(until: deadlineMs)
                }
            )

            model.connect()
            await waitUntil("active music monitor poll") { pollWaiter.startedCount == 1 }
            await waitUntil("active music monitor observation") { monitor.startCount == 1 }
            let requestID = try XCTUnwrap(model.beginCommandFeedback())
            _ = model.finishCommand(.failed, provider: .appleMusic, requestID: requestID)
            let failedFeedback = try XCTUnwrap(model.commandFeedback)

            model.restorePlayer()

            XCTAssertEqual(model.commandFeedback, failedFeedback)
            XCTAssertEqual(monitor.startCount, 1, "restoring an active player must reuse its monitor")
            XCTAssertFalse(model.isPlayerHidden)

            model.stopMonitoring()
            pollWaiter.releaseNext(returning: false)
            await waitUntil("active music monitor cancellation") { pollWaiter.completedCount == 1 }
        }
    #endif

    #if !os(iOS)
        func testUnavailableMusicCommandPublishesVisibleFeedback() async throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let model = makeModel(defaults: suite.defaults)

            let outcome = await model.handleCommand(.play)

            XCTAssertEqual(outcome, .unavailable)
            XCTAssertEqual(model.commandStatusText, pevLocalizedText("music.command.unavailable"))
        }

        func testOlderSameProviderCompletionAndDismissalCannotReplaceNewerFeedback() throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let model = makeModel(defaults: suite.defaults)
            let first = try XCTUnwrap(model.beginCommandFeedback())
            let second = try XCTUnwrap(model.beginCommandFeedback())

            _ = model.finishCommand(.failed, provider: .appleMusic, requestID: first)
            XCTAssertNil(model.commandStatusText)

            _ = model.finishCommand(.refused, provider: .appleMusic, requestID: second)
            XCTAssertEqual(model.commandStatusText, pevLocalizedText("music.command.refused"))

            model.dismissCommandFeedback(requestID: first)
            XCTAssertEqual(model.commandStatusText, pevLocalizedText("music.command.refused"))
            model.dismissCommandFeedback(requestID: second)
            XCTAssertNil(model.commandStatusText)
        }

        func testSystemAlertDismissalClearsCurrentMusicCommandFeedback() throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let model = makeModel(defaults: suite.defaults)
            let requestID = try XCTUnwrap(model.beginCommandFeedback())
            _ = model.finishCommand(.failed, provider: .appleMusic, requestID: requestID)

            model.dismissCommandFeedback()

            XCTAssertNil(model.commandFeedback)
        }

        func testMusicSetupShowsUnavailableOnUnsupportedPlatform() throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let model = makeModel(defaults: suite.defaults)

            model.connect()

            XCTAssertEqual(model.nowPlaying?.state, .unavailable)
            XCTAssertEqual(model.nowPlaying?.provider, .appleMusic)
        }

        func testValidObservationClearsRecoveredValidationErrorWithoutATransition() async throws {
            let suite = try makeDefaults()
            defer { suite.defaults.removePersistentDomain(forName: suite.name) }
            let model = makeModel(defaults: suite.defaults)
            let capabilities = MobileMusicCapabilitiesDto(
                previous: true,
                play: false,
                pause: true,
                next: true,
                openProvider: true
            )
            func observation(
                atMs: UInt64,
                positionMilliseconds: UInt64?,
                durationMilliseconds: UInt64?
            ) -> MusicProviderObservation {
                MusicProviderObservation(
                    snapshot: MobileMusicSnapshotDto(
                        provider: .appleMusic,
                        sessionId: "session",
                        state: .playing,
                        item: MobileMusicItemDto(identifier: "track-1", title: "Song", artist: "Artist"),
                        positionMilliseconds: positionMilliseconds,
                        durationMilliseconds: durationMilliseconds,
                        observedAtMs: atMs,
                        capabilities: capabilities
                    ))
            }

            let firstIngested = await model.ingestObservationAsync(
                observation(
                    atMs: 1,
                    positionMilliseconds: 10,
                    durationMilliseconds: 100
                ))
            XCTAssertTrue(firstIngested)
            let invalidIngested = await model.ingestObservationAsync(
                observation(
                    atMs: 2,
                    positionMilliseconds: 101,
                    durationMilliseconds: 100
                ))
            XCTAssertFalse(invalidIngested)
            XCTAssertNotNil(model.historySaveError)
            XCTAssertEqual(model.settingsNowPlaying?.state, .stale)
            XCTAssertFalse(model.settingsNowPlaying?.capabilities.pause ?? true)

            let recoveredIngested = await model.ingestObservationAsync(
                observation(
                    atMs: 3,
                    positionMilliseconds: 10,
                    durationMilliseconds: 100
                ))
            XCTAssertTrue(recoveredIngested)
            XCTAssertNil(model.historySaveError)
            XCTAssertEqual(model.settingsNowPlaying?.state, .playing)
            XCTAssertTrue(model.settingsNowPlaying?.capabilities.pause ?? false)
        }
    #endif

    private func makeModel(
        state: MobileRideMapState? = nil,
        defaults: UserDefaults,
        providerSelectionStore: MusicProviderSelectionStore? = nil,
        historyPolicyStore: MusicHistoryPolicyStore? = nil,
        monitoringPreferenceStore: MusicMonitoringPreferenceStore? = nil,
        selectedRideID: @escaping @MainActor () -> String? = { nil },
        invalidateHistory: @escaping @MainActor () -> Void = {},
        clearSelectedHistoryMusic: @escaping @MainActor () -> Void = {},
        setRideHistoryError: @escaping @MainActor (MobileRideMapError) -> Void = { _ in },
        appleMonitor: (any AppleMusicMonitorDriving)? = nil,
        monitorPollWaiter: MusicMonitorPollWaiter? = nil,
        providerCommandHandler: MusicProviderCommandHandler? = nil,
        spotifyCallbackHandler: (@MainActor (URL) -> Bool)? = nil,
        historySnapshotReader: MusicHistorySnapshotReader? = nil,
        correlationRideIDReader: (@MainActor () async -> String?)? = nil
    ) -> MusicFeatureModel {
        let resolvedHistoryPolicyStore =
            historyPolicyStore ?? (try? makePolicyStore(defaults: defaults)) ?? MusicHistoryPolicyStore()
        return MusicFeatureModel(
            providerSelectionStore: providerSelectionStore ?? MusicProviderSelectionStore(defaults: defaults),
            historyPolicyStore: resolvedHistoryPolicyStore,
            monitoringPreferenceStore: monitoringPreferenceStore ?? MusicMonitoringPreferenceStore(defaults: defaults),
            rideMapState: state,
            monotonicNow: { 1_000 },
            invalidateHistoryForDeletion: invalidateHistory,
            selectedHistoryRideID: selectedRideID,
            clearSelectedHistoryMusic: clearSelectedHistoryMusic,
            setRideHistoryError: setRideHistoryError,
            appleMonitor: appleMonitor,
            monitorPollWaiter: monitorPollWaiter,
            providerCommandHandler: providerCommandHandler,
            spotifyCallbackHandler: spotifyCallbackHandler,
            historySnapshotReader: historySnapshotReader,
            correlationRideIDReader: correlationRideIDReader
        )
    }

    private func waitUntil(
        _ description: String,
        maxTurns: Int = 10_000,
        file: StaticString = #filePath,
        line: UInt = #line,
        condition: @escaping @MainActor () -> Bool
    ) async {
        for _ in 0..<maxTurns {
            if condition() { return }
            await Task.yield()
        }
        XCTFail("timed out waiting for \(description)", file: file, line: line)
    }

    private func makeDefaults() throws -> (name: String, defaults: UserDefaults) {
        let name = "MusicFeatureModelTests-\(UUID().uuidString)"
        return (name, try XCTUnwrap(UserDefaults(suiteName: name)))
    }

    private func makePolicyStore(defaults: UserDefaults) throws -> MusicHistoryPolicyStore {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let store = MusicHistoryPolicyStore(database: database)
        store.set(.disabled)
        addTeardownBlock {
            store.set(.disabled)
        }
        return MusicHistoryPolicyStore(database: database, defaults: defaults)
    }

    private func observation(
        atMs: UInt64,
        identifier: String = "track-1",
        state: MobileMusicPlaybackStateDto = .playing
    ) -> MusicProviderObservation {
        MusicProviderObservation(
            snapshot: MobileMusicSnapshotDto(
                provider: .appleMusic,
                sessionId: "feature-test",
                state: state,
                item: MobileMusicItemDto(identifier: identifier, title: "Track", artist: "Artist"),
                positionMilliseconds: nil,
                durationMilliseconds: nil,
                observedAtMs: atMs,
                capabilities: MobileMusicCapabilitiesDto(
                    previous: false,
                    play: true,
                    pause: true,
                    next: false,
                    openProvider: true
                )
            ))
    }
}

private struct HistoricalRideQuery: FixtureRideHistoryQuerying {
    private let summary: MobileRideMapHistorySummaryDto

    init(rideID: String) {
        summary = MobileRideMapHistorySummaryDto(
            rideID: rideID,
            state: .saved,
            summary: MobileRideMapSummaryDto(
                pointCount: 2,
                distanceMeters: 0,
                durationMilliseconds: 2_000
            ),
            segmentCount: 1,
            createdAtMilliseconds: 0,
            candidateVehicle: nil,
            associatedVehicle: nil,
            associatedVehicleName: nil,
            telemetryState: .associatedNoTelemetry
        )
    }

    func projectRideDetailTimeline(
        rideID: String, maxPoints: UInt32
    ) throws -> MobileProjectedRideDetailTimelineDto {
        let samples = [
            MobileRideDetailSampleInputDto(
                elapsedMs: 0, latitudeE7: 400_000_000, longitudeE7: -105_000_000,
                speedMmPerS: 4_000, headroomPermille: nil, batteryPercent: nil, segmentId: 0),
            MobileRideDetailSampleInputDto(
                elapsedMs: 2_000, latitudeE7: 400_001_000, longitudeE7: -105_000_000,
                speedMmPerS: 8_000, headroomPermille: nil, batteryPercent: nil, segmentId: 0),
        ]
        return MobileProjectedRideDetailTimelineDto(
            timeline: mobileBuildRideDetailTimeline(samples: samples),
            originWallClockMs: 0,
            aggregates: mobileComputeRideDetailAggregates(samples: []))
    }

    func projectStoredPoints(
        rideID: String,
        budget: UInt32,
        viewport: MobileGeoBoundsDto?,
        privacy: MobileRideMapRoutePrivacyPolicy,
        cancellation: MobileRideMapProjectionCancellation?
    ) throws -> MobileRideMapRouteProjection {
        _ = (rideID, budget, viewport, privacy, cancellation)
        return MobileRideMapRouteProjection(
            points: [],
            segments: [],
            sourcePointCount: 0,
            sourceSegmentCount: 0,
            candidatePointCount: 0,
            candidateSegmentCount: 0,
            displayedSegmentCount: 0,
            backgroundGapCount: 0,
            presence: .emptyRide
        )
    }

    func storedMusicHistoryAsync(rideID: String) async throws -> MobileMusicHistoryDto {
        _ = rideID
        return MobileMusicHistoryDto(status: .unavailable, events: [])
    }

    func storedHistoryVehicleOptions() throws -> [MobileRideMapHistoryVehicleOptionDto] {
        []
    }

    func storedHistoryRide(rideID: String) throws -> MobileRideMapHistorySummaryDto? {
        summary.rideID == rideID ? summary : nil
    }

    func storedHistoryRide(
        rideID: String,
        filter: MobileRideHistoryFilterDto
    ) throws -> MobileRideMapHistorySummaryDto? {
        guard summary.rideID == rideID,
            filter.createdAfterMilliseconds.map({ summary.createdAtMilliseconds >= $0 }) ?? true,
            filter.vehicleIdentity == nil,
            filter.searchText.map({ summary.rideID.localizedCaseInsensitiveContains($0) }) ?? true
        else { return nil }
        return summary
    }

    func storedHistoryPage(
        cursor: MobileRideCursorDto?,
        limit: UInt32,
        filter: MobileRideHistoryFilterDto?
    ) throws -> MobileRideMapHistoryPageDto {
        _ = (cursor, limit, filter)
        return MobileRideMapHistoryPageDto(summaries: [summary], nextCursor: nil)
    }
}

#if canImport(MediaPlayer) && os(iOS)
    @MainActor
    final class TestAppleMusicMonitor: AppleMusicMonitorDriving {
        private(set) var authorizationPrompts = [Bool]()
        private(set) var startCount = 0
        private(set) var stopCount = 0
        private(set) var suspensionCount = 0
        private var onObservation: (@MainActor (MusicProviderObservation) -> Void)?
        private var onNextStopObservation: MusicProviderObservation?

        func requestAuthorization(allowPrompt: Bool) async -> Bool {
            authorizationPrompts.append(allowPrompt)
            return true
        }

        func unauthorizedSnapshot(observedAtMs: UInt64) -> MobileMusicSnapshotDto {
            MobileMusicSnapshotDto(
                provider: .appleMusic,
                sessionId: "test-monitor",
                state: .unauthorized,
                item: nil,
                positionMilliseconds: nil,
                durationMilliseconds: nil,
                observedAtMs: observedAtMs,
                capabilities: .init(previous: false, play: false, pause: false, next: false, openProvider: true)
            )
        }

        func startMonitoring(
            observedAtMs: @escaping @MainActor () -> UInt64,
            onObservation: @escaping @MainActor (MusicProviderObservation) -> Void
        ) async {
            startCount += 1
            self.onObservation = onObservation
            onObservation(
                MusicProviderObservation(
                    snapshot: MobileMusicSnapshotDto(
                        provider: .appleMusic,
                        sessionId: "test-monitor",
                        state: .playing,
                        item: .init(identifier: "monitor-track", title: "Track", artist: "Artist"),
                        positionMilliseconds: nil,
                        durationMilliseconds: nil,
                        observedAtMs: observedAtMs(),
                        capabilities: .init(previous: false, play: true, pause: true, next: false, openProvider: true)
                    )))
        }

        func emit(_ observation: MusicProviderObservation) {
            onObservation?(observation)
        }

        func emitOnNextStop(_ observation: MusicProviderObservation) {
            onNextStopObservation = observation
        }

        func stopMonitoring() {
            stopCount += 1
            if let onNextStopObservation {
                self.onNextStopObservation = nil
                onObservation?(onNextStopObservation)
            }
        }

        func applySuspension(_ suspension: MobileMusicProviderSuspension) {
            _ = suspension
            suspensionCount += 1
        }

        func refreshObservation(observedAtMs: UInt64) {
            _ = observedAtMs
        }
    }

    @MainActor
    private final class MusicMonitorSessionDriver: CutoutSessionDriving {
        let rideSessionStateHandle = CutoutSessionStateHandle()
        var onDisplayStateChange: ((RideDisplayState) -> Void)?
        var onPhaseChange: ((SessionConnectionPresentation) -> Void)?
        var onReconnectScheduled: ((SessionConnectionRetry) -> Void)?
        var onCaptureEvent: ((CaptureEvent) -> Void)?
        var onScanStateChange: ((DevicePickerScanState) -> Void)?
        var onSettingsChange: ((DeviceSettings) -> Void)?
        var onFaultHistoryReadbackChange: ((FaultHistoryReadback?) -> Void)?
        var onBmsSnapshotChange: ((BmsSnapshot?) -> Void)?
        var onPhoneLocationSnapshotChange: ((MobilePhoneLocationSnapshotDto, MonotonicMilliseconds) -> Void)?
        var onRideMapDecisionChange: ((MobileRideMapSnapshotDto, MobileRideMapDecisionDto) -> Void)?
        var onRideMapSnapshotChange: ((MobileRideMapSnapshotDto) -> Void)?
        var onRideMapErrorChange: ((MobileRideMapErrorEvent) -> Void)?
        var onRideMapAvailabilityChange: ((MobileRideMapAvailability) -> Void)?
        var onProtocolIdentityCandidateChange: ((DevicePickerDiscoveryCandidate?) -> Void)?
        var onBluetoothRestorationResolved: ((String?) -> Void)?
        var protocolIdentityCandidate: DevicePickerDiscoveryCandidate? { nil }
        var electricUnicycleModel: ElectricUnicycleModel? { nil }
        var settings: DeviceSettings { rideSessionStateHandle.settings() }

        func start() {}
        func pair(platformIdentifier: String) -> Bool { false }
        func pair(platformIdentifier: String, model: ElectricUnicycleModel) -> Bool { false }
        func probe(platformIdentifier: String) -> Bool { false }
        func recordOnly(platformIdentifier: String, note: String?, annotations: [String]) -> Bool { false }
        func changeCaptureLabel(
            generation: CaptureGeneration,
            action: MobileCaptureLabelActionDto
        ) throws -> [MobileCaptureLabelDto] { [] }
        func recordCaptureSettingsObservation(
            generation _: CaptureGeneration, draft _: MobileCaptureSettingsDraftDto
        ) async throws -> MobileCaptureSettingsObservationDto {
            throw MobileCaptureResearchError.NotRecording
        }
        func captureSettingsObservations(generation _: CaptureGeneration) throws
            -> [MobileCaptureSettingsObservationDto]
        {
            throw MobileCaptureResearchError.NotRecording
        }
        func captureSettingsReadbackBatch(
            generation _: CaptureGeneration, requests _: [MobileCaptureResearchReadbackRequestDto]
        ) async throws -> [MobileCaptureResearchReadbackDto] {
            throw MobileCaptureResearchError.NotRecording
        }
        func annotateCapture(key: String, value: String) -> Bool { false }
        func flushCapture() async -> Bool { true }
        func finishCapture() async -> Bool { true }
        func disconnectAndScan() {}
        func submitDeviceSetting(token: ConnectionAttemptToken, id: DeviceSettingID, value: DeviceSettingValue) throws {
        }
        func submitDeviceAction(token: ConnectionAttemptToken, id: DeviceActionID) throws {}
        func now() -> MonotonicMilliseconds { MonotonicMilliseconds(0) }
        func startRideMapGpsOnly(atMs: UInt64, musicHistoryPolicy: MobileMusicHistoryPolicyDto) async throws
            -> MobileRideMapSnapshotDto
        {
            throw MobileRideMapError.storageError("ride map unavailable")
        }
        func pauseRideMap(expected _: MobileRideMapCommandTokenDto, atMs _: UInt64) async throws
            -> MobileRideMapSnapshotDto
        {
            throw MobileRideMapError.storageError("ride map unavailable")
        }
        func resumeRideMap(expected _: MobileRideMapCommandTokenDto, atMs _: UInt64) async throws
            -> MobileRideMapSnapshotDto
        {
            throw MobileRideMapError.storageError("ride map unavailable")
        }
        func stopRideMap(expected _: MobileRideMapCommandTokenDto, atMs _: UInt64) async throws
            -> MobileRideMapSnapshotDto
        {
            throw MobileRideMapError.storageError("ride map unavailable")
        }
        func saveRideMap(expected _: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto {
            throw MobileRideMapError.storageError("ride map unavailable")
        }
        func discardRideMap(expected _: MobileRideMapCommandTokenDto) async throws -> MobileRideMapSnapshotDto {
            throw MobileRideMapError.storageError("ride map unavailable")
        }
    }

    @MainActor
    private final class TestMusicMonitorPollWaiter {
        private var continuations = [CheckedContinuation<Bool, Never>]()
        private(set) var startedCount = 0
        private(set) var completedCount = 0

        func wait(until _: UInt64) async -> Bool {
            startedCount += 1
            let result = await withCheckedContinuation { continuations.append($0) }
            completedCount += 1
            return result
        }

        func releaseNext(returning result: Bool) {
            guard !continuations.isEmpty else { return }
            continuations.removeFirst().resume(returning: result)
        }
    }
#endif
