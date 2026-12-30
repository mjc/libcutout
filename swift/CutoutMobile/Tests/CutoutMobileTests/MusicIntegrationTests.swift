import CoreGraphics
import CutoutMobileFFI
import SwiftUI
import XCTest

@testable import CutoutMobile

#if os(macOS)
    import AppKit
#endif

final class MusicIntegrationTests: XCTestCase {
    func testSpotifyLiveAndHistoryLinksUseActualProviderItemIdentity() {
        let identifier = "spotify:track:4uLU6hMCjMI75M1A2tKUQC"
        let item = MobileMusicItemDto(identifier: identifier, title: "Song", artist: "Artist")
        let live = MusicNowPlaying(provider: .spotify, state: .playing, item: item)
        let history = MobileMusicRideEventDto(
            sequence: 0, provider: .spotify, itemIdentifier: identifier,
            title: "Song", artist: "Artist", kind: .play, observedAtMs: 100,
            monotonicAtMs: 100, wallClockAtMs: 1_700_000_000_100, clockUncertaintyMs: 5)
        let expected = "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"
        XCTAssertEqual(live.spotifyContentURL?.absoluteString, expected)
        XCTAssertEqual(history.spotifyContentURL?.absoluteString, expected)
        XCTAssertNil(MusicNowPlaying(provider: .appleMusic, state: .playing, item: item).spotifyContentURL)
        var local = history
        local.itemIdentifier = "spotify:local:artist:album:song"
        XCTAssertNil(local.spotifyContentURL)
    }

    func testSoundCloudSelectionRestoresWithoutFallingBackToAppleMusic() throws {
        let name = "soundcloud-selection-\(UUID())"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        let store = MusicProviderSelectionStore(defaults: defaults)
        store.set(.soundCloud)
        XCTAssertEqual(MusicProviderSelectionStore(defaults: defaults).provider, .soundCloud)
        XCTAssertTrue(MobileMusicProviderDto.allCases.contains(.soundCloud))
        XCTAssertEqual(MobileMusicProviderDto.soundCloud.monitoringMode, .appHandoffOnly)
    }

    func testSoundCloudPresentationHasOnlyExplicitAppOpening() {
        let player = MusicNowPlaying(snapshot: soundcloudUnavailableSnapshot(nowMs: 10))
        XCTAssertFalse(player.requiresSetup)
        XCTAssertFalse(player.showsCompactPlayer)
        XCTAssertTrue(player.availableTransportCommands.isEmpty)
        XCTAssertTrue(player.isCommandAvailable(.openProvider))
        XCTAssertEqual(player.statusText, pevLocalizedText("music.soundcloud.unavailable"))
        XCTAssertEqual(player.title, "SoundCloud")
        XCTAssertNil(player.item)
    }

    func testListeningHistoryFailureDoesNotClaimPreferencesFailedToSave() {
        XCTAssertEqual(MusicHistoryFailureContext.preferences.message, pevLocalizedText("music.history.save_error"))
        XCTAssertEqual(
            MusicHistoryFailureContext.listeningHistory.message, pevLocalizedText("music.history.record_error"))
        XCTAssertNotEqual(
            MusicHistoryFailureContext.preferences.message, MusicHistoryFailureContext.listeningHistory.message)
    }

    @MainActor
    func testSoundCloudAdapterOpensOnlyTheAdmittedLocalURL() async {
        var opened = [URL]()
        let adapter = SoundCloudProviderAdapter(
            lifecycle: MobileMusicProviderLifecycle(), effects: MusicProviderEffectExecutor(), nowMs: { 10 },
            openURL: { url, completion in
                opened.append(url)
                completion(true)
                completion(false)
            }
        )
        let refused = await adapter.perform(.play)
        XCTAssertEqual(refused, .refused)
        XCTAssertTrue(opened.isEmpty)
        let openedResult = await adapter.perform(.openProvider)
        XCTAssertEqual(openedResult, .accepted)
        XCTAssertEqual(opened.map(\.absoluteString), ["soundcloud://"])
        adapter.stop()
    }

    @MainActor
    func testSoundCloudStopResolvesPendingOpeningAndRejectsItsLateCallback() async throws {
        var reply: (@MainActor @Sendable (Bool) -> Void)?
        let lifecycle = MobileMusicProviderLifecycle()
        let adapter = SoundCloudProviderAdapter(
            lifecycle: lifecycle, effects: MusicProviderEffectExecutor(), nowMs: { 10 },
            openURL: { _, completion in reply = completion }
        )
        let command = Task { await adapter.perform(.openProvider) }
        for _ in 0..<10_000 {
            if reply != nil { break }
            await Task.yield()
        }
        let completion = try XCTUnwrap(reply)
        adapter.applyCompletion(lifecycle.cancelMonitor())
        adapter.stop()
        let result = await command.value
        XCTAssertEqual(result, .unavailable)
        completion(true)
        completion(false)
    }

    @MainActor
    func testSoundCloudMissingAppReportsFailureWithoutClaimingPlayback() async {
        let adapter = SoundCloudProviderAdapter(
            lifecycle: MobileMusicProviderLifecycle(), effects: MusicProviderEffectExecutor(), nowMs: { 10 },
            openURL: { _, completion in completion(false) }
        )
        let result = await adapter.perform(.openProvider)
        XCTAssertEqual(result, .failed)
        let snapshot = soundcloudUnavailableSnapshot(nowMs: 20)
        XCTAssertEqual(snapshot.state, .unavailable)
        XCTAssertNil(snapshot.item)
        adapter.stop()
    }

    func testSpotifyPlaybackTransportPrefersAppRemoteAndUsesWebAsFallback() {
        XCTAssertEqual(musicPlaybackTransport(appRemoteConnected: true, webPlaybackAuthorized: true), .appRemote)
        XCTAssertEqual(musicPlaybackTransport(appRemoteConnected: true, webPlaybackAuthorized: false), .appRemote)
        XCTAssertEqual(musicPlaybackTransport(appRemoteConnected: false, webPlaybackAuthorized: true), .webApi)
        XCTAssertEqual(musicPlaybackTransport(appRemoteConnected: false, webPlaybackAuthorized: false), .unavailable)
    }

    @MainActor
    func testCompactPlayerRequiresContentAndRespectsDismissal() {
        func inset(_ playing: MusicNowPlaying?, hidden: Bool = false) -> MusicCompactPlayerInset<EmptyView> {
            MusicCompactPlayerInset(
                nowPlaying: playing, isHidden: hidden,
                onCommand: { _ in }, onOpenDetails: {}, onOpenSettings: {}, onDismiss: {},
                showsTrailingAccessory: false, trailingAccessory: EmptyView()
            )
        }
        XCTAssertFalse(inset(nil).showsPlayer, "A provider preference is not a player")
        XCTAssertFalse(inset(MusicNowPlaying(provider: .spotify, state: .unauthorized)).showsPlayer)
        let track = MobileMusicItemDto(identifier: "track", title: "Song", artist: "Artist")
        let playing = MusicNowPlaying(provider: .spotify, state: .playing, item: track)
        XCTAssertTrue(inset(playing).showsPlayer)
        XCTAssertFalse(inset(playing, hidden: true).showsPlayer)
        let recovery = MusicNowPlaying(provider: .spotify, state: .disconnected, item: track)
        XCTAssertTrue(inset(recovery).showsPlayer, "A retained track may offer recovery")
    }

    func testNowPlayingAccessibilitySummarySpeaksLocalizedPlaybackStateWithTrackMetadata() {
        let item = MobileMusicItemDto(identifier: "track-1", title: "Song", artist: "Artist")
        for state in [MobileMusicPlaybackStateDto.playing, .paused] {
            let nowPlaying = MusicNowPlaying(provider: .appleMusic, state: state, item: item)
            XCTAssertEqual(
                nowPlaying.accessibilitySummary,
                [
                    MobileMusicProviderDto.appleMusic.title,
                    "Song",
                    "Artist",
                    pevLocalizedText(musicPlaybackTitleKey(state: state)),
                ].joined(separator: ", ")
            )
        }
    }

    func testNowPlayingAccessibilitySummaryDoesNotRepeatStateUsedAsMissingMetadataTitle() {
        for state in [MobileMusicPlaybackStateDto.paused, .buffering, .disconnected, .stale] {
            let nowPlaying = MusicNowPlaying(provider: .spotify, state: state)
            XCTAssertEqual(
                nowPlaying.accessibilitySummary,
                [
                    MobileMusicProviderDto.spotify.title,
                    pevLocalizedText(musicPlaybackTitleKey(state: state)),
                ].joined(separator: ", ")
            )
        }
    }

    func testMissingArtistDoesNotInventTheProviderAsTrackMetadata() {
        let item = MobileMusicItemDto(identifier: "episode", title: "Podcast episode", artist: nil)
        let nowPlaying = MusicNowPlaying(provider: .spotify, state: .playing, item: item)
        XCTAssertEqual(nowPlaying.title, "Podcast episode")
        XCTAssertEqual(nowPlaying.artist, "")
        XCTAssertEqual(nowPlaying.accessibilitySummary, "Spotify, Podcast episode, Playing")
    }

    #if os(macOS)
        @MainActor
        func testAbsentArtworkReservesTheBrandedPlaceholderPanel() {
            for size: CGFloat in [32, 84] {
                let host = NSHostingView(
                    rootView: MusicArtworkView(artwork: nil, size: size, cornerRadius: 8, accessibilityLabel: "")
                )
                XCTAssertEqual(host.fittingSize.width, size, accuracy: 0.5)
                XCTAssertEqual(host.fittingSize.height, size, accuracy: 0.5)
            }
        }
    #endif

    func testSpotifyHandoffPlaybackConfirmationUsesRustIdentityAndDeadline() throws {
        let lifecycle = MobileMusicProviderLifecycle()
        let first = try XCTUnwrap(lifecycle.beginPlayHandoff(nowMs: 100))
        XCTAssertNil(lifecycle.observePlayHandoff(id: first.id, state: .playing, observedAtMs: 99))
        XCTAssertNil(lifecycle.observePlayHandoff(id: first.id, state: .paused, observedAtMs: 110))
        XCTAssertEqual(lifecycle.observePlayHandoff(id: first.id, state: .playing, observedAtMs: 120), .accepted)
        XCTAssertNil(lifecycle.expirePlayHandoff(id: first.id, nowMs: first.deadlineMs))

        let second = try XCTUnwrap(lifecycle.beginPlayHandoff(nowMs: 200))
        XCTAssertNotEqual(first.id, second.id)
        XCTAssertNil(lifecycle.observePlayHandoff(id: first.id, state: .playing, observedAtMs: 210))
        XCTAssertNil(lifecycle.expirePlayHandoff(id: second.id, nowMs: second.deadlineMs - 1))
        XCTAssertEqual(lifecycle.expirePlayHandoff(id: second.id, nowMs: second.deadlineMs), .timedOut)
    }

    func testSpotifyRenewalFailureOnlyRequiresNewAuthorizationForRejectedCredentials() {
        XCTAssertFalse(
            SpotifyAuthorizationFailure.requiresNewAuthorization(
                domain: "NSURLErrorDomain", code: -1202, description: "Server certificate revoked"
            ))
        XCTAssertFalse(
            SpotifyAuthorizationFailure.requiresNewAuthorization(
                domain: "SPTSessionManagerErrorDomain",
                code: -1,
                description: "access token expired during a network timeout"
            ))
        XCTAssertFalse(
            SpotifyAuthorizationFailure.requiresNewAuthorization(
                domain: "NSURLErrorDomain",
                code: -1009,
                description: "The Internet connection appears to be offline"
            ))
        XCTAssertFalse(
            SpotifyAuthorizationFailure.requiresNewAuthorization(
                domain: "SPTSessionManagerErrorDomain",
                code: 401,
                description: "Unauthorized token refresh endpoint"
            ))
        XCTAssertFalse(
            SpotifyAuthorizationFailure.requiresNewAuthorization(
                domain: "SPTSessionManagerErrorDomain",
                code: 401,
                description: "Invalid token"
            ))
        XCTAssertTrue(
            SpotifyAuthorizationFailure.requiresNewAuthorization(
                domain: "SPTSessionManagerErrorDomain",
                code: 401,
                description: "invalid_grant"
            ))
        XCTAssertTrue(
            SpotifyAuthorizationFailure.requiresNewAuthorization(
                domain: "SPTSessionManagerErrorDomain",
                code: -1,
                description: "Refresh token revoked"
            ))
    }

    func testSpotifyRenewalFailureClassifiesWrappedRejectedGrantAndTransientCause() {
        let rejectedGrant = NSError(
            domain: "SpotifyOAuthErrorDomain",
            code: 400,
            userInfo: [NSLocalizedDescriptionKey: "invalid_grant"]
        )
        let wrappedGrant = NSError(
            domain: "SPTSessionManagerErrorDomain",
            code: -1,
            userInfo: [NSLocalizedDescriptionKey: "Renew session failed", NSUnderlyingErrorKey: rejectedGrant]
        )
        XCTAssertEqual(SpotifyAuthorizationFailure.classify(wrappedGrant), .rejectedGrant)

        let networkError = NSError(
            domain: NSURLErrorDomain,
            code: NSURLErrorTimedOut,
            userInfo: [NSLocalizedDescriptionKey: "The request timed out"]
        )
        let wrappedNetwork = NSError(
            domain: "SPTSessionManagerErrorDomain",
            code: -1,
            userInfo: [NSLocalizedDescriptionKey: "Renew session failed", NSUnderlyingErrorKey: networkError]
        )
        XCTAssertEqual(SpotifyAuthorizationFailure.classify(wrappedNetwork), .recoverable)

        let cancelledError = NSError(
            domain: NSURLErrorDomain,
            code: NSURLErrorCancelled,
            userInfo: [NSLocalizedDescriptionKey: "cancelled"]
        )
        let wrappedCancel = NSError(
            domain: "SPTSessionManagerErrorDomain",
            code: -1,
            userInfo: [NSLocalizedDescriptionKey: "Renew session failed", NSUnderlyingErrorKey: cancelledError]
        )
        XCTAssertEqual(SpotifyAuthorizationFailure.classify(wrappedCancel), .cancelled)
    }

    func testSpotifyPermissionUpgradeFailureKeepsTheExistingGrant() {
        XCTAssertTrue(
            SpotifyAuthorizationFailure.preservesSavedSession(
                isRenewal: false, hasSavedSession: true, classification: .rejectedGrant))
        XCTAssertTrue(
            SpotifyAuthorizationFailure.preservesSavedSession(
                isRenewal: false, hasSavedSession: true, classification: .recoverable))
        XCTAssertTrue(
            SpotifyAuthorizationFailure.preservesSavedSession(
                isRenewal: false, hasSavedSession: true, classification: .cancelled))
        XCTAssertFalse(
            SpotifyAuthorizationFailure.preservesSavedSession(
                isRenewal: false, hasSavedSession: false, classification: .recoverable))
        XCTAssertFalse(
            SpotifyAuthorizationFailure.preservesSavedSession(
                isRenewal: true, hasSavedSession: true, classification: .rejectedGrant))
        XCTAssertTrue(
            SpotifyAuthorizationFailure.preservesSavedSession(
                isRenewal: true, hasSavedSession: true, classification: .recoverable))
        XCTAssertTrue(
            SpotifyAuthorizationFailure.preservesSavedSession(
                isRenewal: true, hasSavedSession: true, classification: .cancelled))
    }

    func testSpotifyRenewalFailureWaitsForMonitoringRestartBeforeRetry() {
        let renewalOwner = MobileSpotifyRenewalOwner()
        XCTAssertTrue(renewalOwner.automaticRenewalAllowed())

        renewalOwner.recordRenewalFailed()
        for _ in 0..<5 {
            XCTAssertFalse(renewalOwner.automaticRenewalAllowed())
        }

        renewalOwner.beginMonitoring()
        XCTAssertTrue(renewalOwner.automaticRenewalAllowed())

        renewalOwner.recordRenewalFailed()
        renewalOwner.recordSessionAccepted()
        XCTAssertTrue(renewalOwner.automaticRenewalAllowed())

        let webFirst = renewalOwner.recordWebFailure(kind: .unauthorized, canAttemptRenewal: true)
        XCTAssertEqual(webFirst, .renew)
        XCTAssertTrue(renewalOwner.webRenewalAttempted())
        let webSecond = renewalOwner.recordWebFailure(kind: .unauthorized, canAttemptRenewal: true)
        XCTAssertEqual(webSecond, .unavailable)
        XCTAssertEqual(renewalOwner.playbackState(), .unavailable)
    }

    func testSpotifySettingsOfferReauthorizationOnlyForUnauthorizedSession() {
        XCTAssertFalse(
            MusicSettingsPresentation.showsReauthorize(
                provider: .spotify, state: nil
            ))
        XCTAssertFalse(
            MusicSettingsPresentation.showsReauthorize(
                provider: .spotify, state: .disconnected
            ))
        XCTAssertFalse(
            MusicSettingsPresentation.showsReauthorize(
                provider: .spotify, state: .stale
            ))
        XCTAssertTrue(
            MusicSettingsPresentation.showsReauthorize(
                provider: .spotify, state: .unauthorized
            ))
        XCTAssertFalse(
            MusicSettingsPresentation.showsReauthorize(
                provider: .appleMusic, state: .unauthorized
            ))
    }

    func testLostSpotifyUpdatesKeepTheTrackAndOfferReconnect() {
        let nowPlaying = MusicNowPlaying(
            provider: .spotify,
            state: .stale,
            item: .init(identifier: "spotify:track:example", title: "Last song", artist: "Artist")
        )
        XCTAssertEqual(nowPlaying.title, "Last song")
        XCTAssertEqual(nowPlaying.statusText, "Can’t get playback")
        XCTAssertFalse(nowPlaying.requiresSetup)
        XCTAssertEqual(
            MusicSettingsPresentation.connectionActionTitle(
                provider: nowPlaying.provider, state: nowPlaying.state
            ), "Reconnect Spotify")
        XCTAssertFalse(
            MusicSettingsPresentation.showsReauthorize(
                provider: nowPlaying.provider, state: nowPlaying.state
            ))
    }

    func testUnavailableMusicWithoutAPlayingItemDoesNotOccupyMapSpace() {
        XCTAssertFalse(MusicNowPlaying(provider: .spotify, state: .unavailable).showsCompactPlayer)
        for state in [MobileMusicPlaybackStateDto.stopped, .disconnected, .stale] {
            let nowPlaying = MusicNowPlaying(provider: .spotify, state: state)
            XCTAssertFalse(
                nowPlaying.showsCompactPlayer, "No retained item means no compact recovery shell during \(state)")
            XCTAssertFalse(nowPlaying.requiresSetup, "\(state) does not invalidate authorization")
            let retained = MusicNowPlaying(
                provider: .spotify, state: state,
                item: .init(identifier: "track", title: "Song", artist: "Artist")
            )
            XCTAssertTrue(retained.showsCompactPlayer, "Retained metadata must keep recovery available during \(state)")
        }
        for state in [MobileMusicPlaybackStateDto.buffering, .interrupted] {
            let nowPlaying = MusicNowPlaying(provider: .spotify, state: state)
            XCTAssertTrue(nowPlaying.showsCompactPlayer, "keep the player during \(state)")
            XCTAssertFalse(nowPlaying.requiresSetup, "\(state) does not invalidate authorization")
        }
        XCTAssertTrue(
            MusicNowPlaying(
                provider: .spotify,
                state: .disconnected,
                item: MobileMusicItemDto(identifier: "track", title: "Song", artist: "Artist")
            ).showsCompactPlayer)
        XCTAssertTrue(MusicNowPlaying(provider: .spotify, state: .playing).showsCompactPlayer)
    }

    func testEmptySpotifyRecoveryDoesNotOccupyMapSpaceEvenWithPlayCapability() {
        let nowPlaying = MusicNowPlaying(
            provider: .spotify, state: .unavailable,
            capabilities: .init(previous: false, play: true, pause: false, next: false, openProvider: true)
        )
        XCTAssertFalse(nowPlaying.showsCompactPlayer)
        XCTAssertFalse(nowPlaying.requiresSetup)
        XCTAssertEqual(nowPlaying.playPauseCommand, .play, "Explicit provider access must remain usable")
    }

    func testRecoverableSpotifyUnavailableStateKeepsPlayInsteadOfSetup() {
        let nowPlaying = MusicNowPlaying(
            provider: .spotify,
            state: .unavailable,
            item: .init(identifier: "spotify:track:example", title: "Last song", artist: "Artist"),
            capabilities: .init(previous: false, play: true, pause: false, next: false, openProvider: true)
        )

        XCTAssertTrue(nowPlaying.showsCompactPlayer)
        XCTAssertFalse(nowPlaying.requiresSetup)
        XCTAssertEqual(nowPlaying.playPauseCommand, .play)
        XCTAssertTrue(nowPlaying.isCommandAvailable(.play))
    }

    @MainActor
    private func makeCoordinator(
        rideMapState: MobileRideMapState?
    ) -> MusicIntegrationCoordinator {
        MusicIntegrationCoordinator(
            rideMapState: rideMapState,
            lifecycle: MobileMusicProviderLifecycle()
        )
    }

    func testMusicCommandFeedbackPresentsEveryNonAcceptedOutcome() {
        XCTAssertNil(MusicCommandFeedback(requestID: .init(value: 1), outcome: .accepted).messageKey)
        XCTAssertEqual(
            MusicCommandFeedback(requestID: .init(value: 2), outcome: .refused).messageKey,
            "music.command.refused"
        )
        XCTAssertEqual(
            MusicCommandFeedback(requestID: .init(value: 3), outcome: .failed).messageKey,
            "music.command.failed"
        )
        XCTAssertEqual(
            MusicCommandFeedback(requestID: .init(value: 4), outcome: .unavailable).messageKey,
            "music.command.unavailable"
        )
    }

    @MainActor
    func testProviderTransportCompletesMissingDelayedAndDuplicateCallbacksOnce() async throws {
        let lifecycle = MobileMusicProviderLifecycle()
        let coordinator = MusicProviderTransportExecutor(
            lifecycle: lifecycle,
            effects: MusicProviderEffectExecutor(),
            nowMs: { 0 }
        )
        let provider = try! XCTUnwrap(lifecycle.beginProviderSession())
        var callbacks = [(MobileMusicTransportRequestId, MusicCommandOutcome)]()

        let first = try XCTUnwrap(
            lifecycle.beginTransportEffect(
                owner: .provider(providerGeneration: provider),
                command: .play,
                nowMs: 1_000
            ))
        XCTAssertTrue(
            coordinator.register(
                providerGeneration: provider,
                effect: first,
                completion: { callbacks.append(($0, $1)) }
            ))
        XCTAssertNil(
            lifecycle.beginTransportEffect(
                owner: .provider(providerGeneration: provider),
                command: .play,
                nowMs: 1_001
            ))
        coordinator.expire(providerGeneration: provider, requestID: first.id, nowMs: 10_999)
        XCTAssertTrue(callbacks.isEmpty)
        coordinator.expire(providerGeneration: provider, requestID: first.id, nowMs: 11_000)
        coordinator.finish(providerGeneration: provider, requestID: first.id, accepted: true)
        coordinator.finish(providerGeneration: provider, requestID: first.id, accepted: false)
        XCTAssertEqual(callbacks.map(\.1), [.failed])

        let second = try XCTUnwrap(
            lifecycle.beginTransportEffect(
                owner: .provider(providerGeneration: provider),
                command: .play,
                nowMs: 11_001
            ))
        XCTAssertTrue(
            coordinator.register(
                providerGeneration: provider,
                effect: second,
                completion: { callbacks.append(($0, $1)) }
            ))
        coordinator.finish(providerGeneration: provider, requestID: second.id, accepted: true)
        coordinator.finish(providerGeneration: provider, requestID: second.id, accepted: false)
        XCTAssertEqual(callbacks.map(\.1), [.failed, .accepted])
    }

    @MainActor
    func testProviderTransportDisconnectResumesPendingCommandAndRejectsLateCallback() throws {
        let lifecycle = MobileMusicProviderLifecycle()
        let coordinator = MusicProviderTransportExecutor(
            lifecycle: lifecycle,
            effects: MusicProviderEffectExecutor(),
            nowMs: { 0 }
        )
        let provider = try! XCTUnwrap(lifecycle.beginProviderSession())
        var callbacks = [(MobileMusicTransportRequestId, MusicCommandOutcome)]()
        let request = try XCTUnwrap(
            lifecycle.beginTransportEffect(
                owner: .provider(providerGeneration: provider),
                command: .play,
                nowMs: 100
            ))
        XCTAssertTrue(
            coordinator.register(
                providerGeneration: provider,
                effect: request,
                completion: { callbacks.append(($0, $1)) }
            ))

        coordinator.apply(lifecycle.retireProviderSession(id: provider))
        coordinator.finish(providerGeneration: provider, requestID: request.id, accepted: true)

        XCTAssertEqual(callbacks.map(\.0), [request.id])
        XCTAssertEqual(callbacks.map(\.1), [.unavailable])
    }

    func testSpotifyCallbackAcceptsObservedRootSlashWithoutAcceptingAnotherPath() throws {
        let configured = try XCTUnwrap(URL(string: "cutout-spotify://spotify-login-callback"))
        let returned = try XCTUnwrap(URL(string: "cutout-spotify://spotify-login-callback/#access_token=test"))
        XCTAssertEqual(configured.scheme, returned.scheme)
        XCTAssertEqual(configured.host, returned.host)
        XCTAssertEqual(configured.path, "")
        XCTAssertEqual(returned.path, "/")
        XCTAssertTrue(musicCallbackPathMatches(expected: configured.path, actual: returned.path))
        XCTAssertFalse(musicCallbackPathMatches(expected: configured.path, actual: "/another-callback"))
    }

    @MainActor
    func testSpotifyEpisodeWithoutArtistStillUpdatesPlayingTitle() async throws {
        let coordinator = makeCoordinator(rideMapState: nil)
        let snapshot = MobileMusicSnapshotDto(
            provider: .spotify,
            sessionId: "spotify-app-remote",
            state: .playing,
            item: .init(
                identifier: "spotify:episode:example",
                title: "Episode title",
                artist: ""
            ),
            positionMilliseconds: 1_777_678,
            durationMilliseconds: 3_783_235,
            observedAtMs: 1_100,
            capabilities: .init(previous: false, play: false, pause: true, next: true, openProvider: true)
        )
        _ = try await coordinator.ingestAsync(
            snapshot: snapshot, wallClockAtMs: 1_700_000_000_000, clockUncertaintyMs: 1)
        XCTAssertEqual(coordinator.nowPlaying?.title, "Episode title")
        XCTAssertEqual(coordinator.nowPlaying?.state, .playing)
        XCTAssertEqual(coordinator.nowPlaying?.playPauseCommand, .pause)
        XCTAssertNil(coordinator.nowPlaying?.item?.artist)
    }

    func testMissingSpotifyMetadataDoesNotHideConnectionStatus() {
        let disconnected = MusicNowPlaying(provider: .spotify, state: .disconnected)
        XCTAssertEqual(disconnected.title, pevLocalizedText("music.state.disconnected"))
        XCTAssertEqual(disconnected.statusText, pevLocalizedText("music.state.disconnected"))
        let playing = MusicNowPlaying(
            provider: .spotify, state: .playing,
            item: .init(identifier: "spotify:track:example", title: nil, artist: nil)
        )
        XCTAssertEqual(playing.title, pevLocalizedText("music.state.playing"))
        XCTAssertNil(playing.statusText)
    }

    func testMissingMetadataUsesPlaybackStateInsteadOfInventingStoppedPlayback() {
        for state in [MobileMusicPlaybackStateDto.playing, .paused, .buffering, .stale, .unauthorized] {
            let playing = MusicNowPlaying(provider: .spotify, state: state)
            XCTAssertEqual(playing.title, pevLocalizedText(musicPlaybackTitleKey(state: state)))
            XCTAssertNotEqual(playing.title, pevLocalizedText("music.not_playing"))
        }
    }

    func testProviderFailureStatesKeepSetupActionAvailable() {
        for state in [
            MobileMusicPlaybackStateDto.unauthorized,
            .unavailable,
        ] {
            XCTAssertTrue(
                MusicNowPlaying(provider: .spotify, state: state).requiresSetup,
                "expected setup action for \(state)"
            )
        }
        for state in [
            MobileMusicPlaybackStateDto.playing,
            .paused,
            .buffering,
            .interrupted,
            .stopped,
            .disconnected,
            .stale,
        ] {
            XCTAssertFalse(
                MusicNowPlaying(provider: .spotify, state: state).requiresSetup,
                "did not expect setup action for \(state)"
            )
        }
    }

    func testProviderMonitoringModeMatchesSupportedLifecycle() {
        XCTAssertEqual(
            MobileMusicProviderDto.appleMusic.monitoringMode,
            .appleMusicSystemPlayer
        )
        #if canImport(SpotifyiOS) && os(iOS)
            XCTAssertEqual(MobileMusicProviderDto.spotify.monitoringMode, .spotifyAppRemote)
        #else
            XCTAssertEqual(MobileMusicProviderDto.spotify.monitoringMode, .unavailable)
        #endif
    }

    func testPlayerStateFreshnessExpiresOnlyAfterRustObservationDeadline() {
        let lifecycle = MobileMusicProviderLifecycle()

        XCTAssertFalse(lifecycle.isPlayerStateStale(nowMs: 30_000))
        lifecycle.markPlayerStateObserved(nowMs: 1_000)
        XCTAssertFalse(lifecycle.isPlayerStateStale(nowMs: 31_000))
        XCTAssertTrue(lifecycle.isPlayerStateStale(nowMs: 31_001))

        lifecycle.markPlayerStateObserved(nowMs: 31_001)
        XCTAssertFalse(lifecycle.isPlayerStateStale(nowMs: 61_001))
        _ = lifecycle.beginProviderSession()
        _ = lifecycle.suspend()
        XCTAssertFalse(lifecycle.isPlayerStateStale(nowMs: UInt64.max))
    }

    @MainActor
    func testSpotifyTransportStaysUnavailableUntilAppRemoteIsProven() async {
        let adapter = SpotifyProviderAdapter()

        let outcomes = await [
            adapter.perform(.previous),
            adapter.perform(.play),
            adapter.perform(.pause),
            adapter.perform(.next),
        ]

        XCTAssertEqual(outcomes, [.unavailable, .unavailable, .unavailable, .unavailable])
    }

    func testMusicHistoryPolicyStoreUsesRustDatabaseAndReopenKeepsFutureRideChoice() async throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let store = MusicHistoryPolicyStore(database: database)
        store.set(.disabled)
        defer { store.set(.disabled) }

        XCTAssertEqual(store.policy, .disabled)
        let older = try XCTUnwrap(store.beginUpdate(.disabled))
        let newer = try XCTUnwrap(store.beginUpdate(.humanReadable))
        XCTAssertGreaterThan(newer.revision, older.revision)
        XCTAssertEqual(store.commitUpdate(older)?.status, .superseded)
        XCTAssertEqual(store.commitUpdate(newer)?.status, .committed)
        XCTAssertEqual(store.policy, .humanReadable)
        for policy in MobileMusicHistoryPolicyDto.allCases {
            store.set(policy)
            XCTAssertEqual(store.policy, policy)
        }
        store.set(.humanReadable)
        let freshStore = MusicHistoryPolicyStore(database: database)
        XCTAssertEqual(freshStore.policy, .humanReadable)
        let state = MobileRideMapState(database: database)
        _ = try state.restore(atMs: 1_000)
        _ = try await state.startGpsOnlyCommand(atMs: 1_001, musicHistoryPolicy: freshStore.policy)
        XCTAssertEqual(state.currentMusicHistoryPolicy(), .humanReadable)
    }

    func testMusicHistoryLegacyImportDoesNotReplaceAnExistingRustChoice() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let store = MusicHistoryPolicyStore(database: database)
        store.set(.disabled)
        defer { store.set(.disabled) }
        let writer = try MobileMusicHistoryPolicyOwner(database: database, legacyPolicy: nil)
        let request = writer.beginUpdate(policy: .humanReadable)
        XCTAssertEqual(writer.commitUpdate(requestId: request.requestId).status, .committed)

        let suite = "MusicHistoryLegacy-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        defaults.set("opaque_item", forKey: "io.cutout.music.history-policy.default")
        let storeWithLegacyValue = MusicHistoryPolicyStore(database: database, defaults: defaults)
        XCTAssertEqual(storeWithLegacyValue.policy, .humanReadable)
        XCTAssertNil(defaults.string(forKey: "io.cutout.music.history-policy.default"))
    }

    func testMusicPreferencesPreserveUnknownStoredValuesWithoutEnablingHistory() throws {
        let suiteName = "MusicPreferencesMigrationTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let providerKey = "io.cutout.music.provider.selected"
        let historyKey = "io.cutout.music.history-policy.default"
        let providerStore = MusicProviderSelectionStore(defaults: defaults)
        let historyStore = MusicHistoryPolicyStore()

        let unset = musicPreferencesFromStorage(provider: nil, historyPolicy: nil)
        XCTAssertEqual(unset.provider, .appleMusic)
        XCTAssertEqual(unset.historyPolicy, .disabled)
        XCTAssertNil(unset.migratedProviderKey)
        XCTAssertNil(unset.migratedHistoryPolicyKey)

        for raw in ["", "opaque-item", "human-readable", "HUMAN_READABLE", "deleted", "future_value"] {
            defaults.set(raw, forKey: providerKey)
            defaults.set(raw, forKey: historyKey)
            XCTAssertEqual(providerStore.provider, .appleMusic)
            XCTAssertEqual(historyStore.policy, .disabled)
            XCTAssertEqual(defaults.string(forKey: providerKey), raw)
            XCTAssertEqual(defaults.string(forKey: historyKey), raw)
        }
    }

    func testMusicProviderSelectionStoreDefaultsToAppleMusicAndRoundTrips() throws {
        let suiteName = "MusicProviderSelectionStoreTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let store = MusicProviderSelectionStore(defaults: defaults)

        XCTAssertEqual(store.provider, .appleMusic)
        store.set(.spotify)
        XCTAssertEqual(store.provider, .spotify)
        store.set(.appleMusic)
        XCTAssertEqual(store.provider, .appleMusic)
    }

    func testMusicMonitoringPreferenceStoreDefaultsOffAndRoundTrips() throws {
        let suiteName = "MusicMonitoringPreferenceStoreTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let store = MusicMonitoringPreferenceStore(defaults: defaults)

        XCTAssertFalse(store.isEnabled)
        store.setEnabled(true)
        XCTAssertTrue(store.isEnabled)
        store.setEnabled(false)
        XCTAssertFalse(store.isEnabled)
    }

    func testMusicProviderSelectionStoreUsesRustDatabaseAndImportsLegacyKeyOnce() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let previous = try database.musicSelectedProvider()
        defer { _ = try? database.saveMusicSelectedProvider(provider: previous) }

        let suiteName = "MusicProviderSelectionLegacy-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let key = "io.cutout.music.provider.selected"
        let seed = MusicProviderSelectionStore(database: database, defaults: defaults)
        seed.set(.appleMusic)
        defaults.set("spotify", forKey: key)

        let store = MusicProviderSelectionStore(database: database, defaults: defaults)
        XCTAssertNil(defaults.string(forKey: key))
        XCTAssertEqual(store.provider, .appleMusic)

        store.set(.soundCloud)
        defaults.set("spotify", forKey: key)
        let reopened = MusicProviderSelectionStore(database: database, defaults: defaults)
        XCTAssertNil(defaults.string(forKey: key))
        XCTAssertEqual(reopened.provider, .soundCloud)
    }

    func testMusicMonitoringPreferenceStoreUsesRustDatabaseAndImportsLegacyKeyOnce() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        let previous = try database.musicMonitoringEnabled()
        defer { _ = try? database.saveMusicMonitoringEnabled(enabled: previous) }

        let suiteName = "MusicMonitoringLegacy-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let key = "io.cutout.music.monitoring.enabled"

        let store = MusicMonitoringPreferenceStore(database: database, defaults: defaults)
        store.setEnabled(true)
        defaults.set(false, forKey: key)
        let reopened = MusicMonitoringPreferenceStore(database: database, defaults: defaults)
        XCTAssertNil(defaults.object(forKey: key))
        XCTAssertTrue(reopened.isEnabled)
        reopened.setEnabled(false)
        XCTAssertFalse(MusicMonitoringPreferenceStore(database: database).isEnabled)
    }

    @MainActor
    func testCoordinatorProjectsSequenceAndFailureStateFromRustOwner() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 2_000)
        defer {
            _ = try? state.stop(atMs: 2_100)
            _ = try? state.discard()
        }
        try state.setMusicHistoryPolicy(.humanReadable)
        let coordinator = MusicIntegrationCoordinator(
            rideMapState: state,
            lifecycle: MobileMusicProviderLifecycle()
        )
        coordinator.restoreHistoryPolicy(.humanReadable)
        let first = MobileMusicSnapshotDto(
            provider: .appleMusic,
            sessionId: "rust-owner-test",
            state: .playing,
            item: MobileMusicItemDto(identifier: "track-a", title: "A", artist: "Artist"),
            positionMilliseconds: nil,
            durationMilliseconds: nil,
            observedAtMs: 2_000,
            capabilities: .init(previous: true, play: false, pause: true, next: true, openProvider: true)
        )
        _ = try await coordinator.ingestAsync(snapshot: first, wallClockAtMs: 1_700_000_002_000, clockUncertaintyMs: 5)
        XCTAssertNotNil(coordinator.lastRecordedSequence)
        coordinator.resetProviderCorrelation()
        XCTAssertNil(coordinator.lastRecordedSequence)
        coordinator.clearPresentationHistoryFailures()
        XCTAssertNil(coordinator.previousRideHistoryFailure)
    }

    @MainActor
    func testProviderResetDropsCorrelationWithoutWritingAnEvent() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        try state.setMusicHistoryPolicy(.humanReadable)
        let lifecycle = MobileMusicProviderLifecycle()
        let coordinator = MusicIntegrationCoordinator(rideMapState: state, lifecycle: lifecycle)

        let playing = MobileMusicSnapshotDto(
            provider: .appleMusic,
            sessionId: "apple",
            state: .playing,
            item: MobileMusicItemDto(identifier: "track-1", title: "Song", artist: "Artist"),
            positionMilliseconds: nil,
            durationMilliseconds: nil,
            observedAtMs: 1_000,
            capabilities: .init(previous: true, play: false, pause: true, next: true, openProvider: true)
        )
        _ = try await coordinator.ingestAsync(
            snapshot: playing,
            wallClockAtMs: 1_700_000_000_000,
            clockUncertaintyMs: 5
        )

        coordinator.resetProviderCorrelation()

        _ = try await coordinator.ingestAsync(
            snapshot: .init(
                provider: .spotify,
                sessionId: "spotify",
                state: .unavailable,
                item: nil,
                positionMilliseconds: nil,
                durationMilliseconds: nil,
                observedAtMs: 1_001,
                capabilities: .init(previous: false, play: false, pause: false, next: false, openProvider: true)
            ),
            wallClockAtMs: 1_700_000_000_001,
            clockUncertaintyMs: 5
        )

        XCTAssertEqual(coordinator.nowPlaying?.provider, .spotify)
        XCTAssertEqual(coordinator.nowPlaying?.state, .unavailable)
        XCTAssertNil(coordinator.lastRecordedSequence)
        let events = try await coordinator.recordedEventsAsync()
        XCTAssertEqual(events.count, 1)
    }

    @MainActor
    func testEnablingHistorySeedsTheCurrentTrackAfterDisabledObservation() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        let coordinator = makeCoordinator(rideMapState: state)
        let playing = MobileMusicSnapshotDto(
            provider: .appleMusic,
            sessionId: "apple",
            state: .playing,
            item: MobileMusicItemDto(identifier: "track-1", title: "Song", artist: "Artist"),
            positionMilliseconds: nil,
            durationMilliseconds: nil,
            observedAtMs: 1_000,
            capabilities: .init(previous: true, play: false, pause: true, next: true, openProvider: true)
        )

        _ = try await coordinator.ingestAsync(
            snapshot: playing,
            wallClockAtMs: 1_700_000_000_000,
            clockUncertaintyMs: 5
        )
        try await coordinator.setHistoryPolicyAsync(.humanReadable)
        let nextObservation = MobileMusicSnapshotDto(
            provider: playing.provider,
            sessionId: playing.sessionId,
            state: playing.state,
            item: playing.item,
            positionMilliseconds: playing.positionMilliseconds,
            durationMilliseconds: playing.durationMilliseconds,
            observedAtMs: 1_001,
            capabilities: playing.capabilities
        )
        _ = try await coordinator.ingestAsync(
            snapshot: nextObservation,
            wallClockAtMs: 1_700_000_000_001,
            clockUncertaintyMs: 5
        )

        let events = try await coordinator.recordedEventsAsync()
        XCTAssertEqual(events.count, 1)
    }

    func testRustMusicMonitorLifecycleInvalidatesOlderEffects() throws {
        let lifecycle = MobileMusicProviderLifecycle()
        lifecycle.requestMonitor(request: .observe)
        let first = try XCTUnwrap(lifecycle.beginMonitor())

        XCTAssertEqual(lifecycle.classifyMonitor(generation: first.generation), .current)

        _ = lifecycle.suspend()

        XCTAssertEqual(lifecycle.classifyMonitor(generation: first.generation), .stale)
        _ = lifecycle.resume()
        let second = try XCTUnwrap(lifecycle.beginMonitor())
        XCTAssertEqual(lifecycle.classifyMonitor(generation: second.generation), .current)
        XCTAssertEqual(lifecycle.classifyMonitor(generation: first.generation), .stale)
    }

    func testMusicAccessibilityAnnouncementsDeduplicateProjectedState() {
        var tracker = MusicAccessibilityAnnouncementTracker()
        let playing = nowPlaying(trackID: "track-1")

        XCTAssertEqual(tracker.next(for: playing), playing.accessibilitySummary)
        XCTAssertNil(tracker.next(for: playing))

        let paused = MusicNowPlaying(
            provider: .appleMusic,
            state: .paused,
            item: playing.item,
            capabilities: .init(
                previous: true,
                play: true,
                pause: false,
                next: true,
                openProvider: true
            )
        )
        XCTAssertEqual(tracker.next(for: paused), paused.accessibilitySummary)
        XCTAssertNil(tracker.next(for: paused))

        let pausedWithDifferentCapabilities = MusicNowPlaying(
            provider: .appleMusic,
            state: .paused,
            item: paused.item,
            capabilities: .init(
                previous: false,
                play: true,
                pause: false,
                next: false,
                openProvider: true
            )
        )
        XCTAssertNil(tracker.next(for: pausedWithDifferentCapabilities))
    }

    func testArtworkCacheReusesOnlyBoundedArtworkForTheSameItem() {
        var cache = MusicArtworkCache()
        var loadCount = 0
        let artwork = testArtwork(gray: 0.25)

        let first = cache.artwork(for: "track-1") {
            loadCount += 1
            return artwork
        }
        let second = cache.artwork(for: "track-1") {
            loadCount += 1
            return artwork
        }

        XCTAssertEqual(first, artwork)
        XCTAssertEqual(second, artwork)
        XCTAssertEqual(loadCount, 1)

        _ = cache.artwork(for: "track-2") {
            loadCount += 1
            return nil
        }
        XCTAssertEqual(loadCount, 2)
        XCTAssertNil(
            cache.artwork(for: nil) {
                loadCount += 1
                return artwork
            })
        XCTAssertEqual(loadCount, 2)
    }

    func testArtworkCacheRejectsOldTrackAfterIdentityChanges() {
        var cache = MusicArtworkCache()
        let first = testArtwork(gray: 0.25)
        let second = testArtwork(gray: 0.75)

        cache.insert(first, for: "spotify:track:first")
        XCTAssertEqual(cache.cachedArtwork(for: "spotify:track:first"), first)
        XCTAssertNil(cache.cachedArtwork(for: "spotify:track:second"))

        cache.insert(second, for: "spotify:track:second")
        XCTAssertNil(cache.cachedArtwork(for: "spotify:track:first"))
        XCTAssertEqual(cache.cachedArtwork(for: "spotify:track:second"), second)
    }

    @MainActor
    func testProviderArtworkReachesPresentationOnlyNowPlaying() async throws {
        let rideMapState = MobileRideMapState()
        _ = try rideMapState.startGpsOnly(atMs: 1_000)
        let coordinator = makeCoordinator(rideMapState: rideMapState)
        try await coordinator.setHistoryPolicyAsync(.humanReadable)
        let snapshot = MobileMusicSnapshotDto(
            provider: .spotify,
            sessionId: "spotify-app-remote",
            state: .playing,
            item: .init(identifier: "spotify:track:artwork", title: "Track", artist: "Artist"),
            positionMilliseconds: 1,
            durationMilliseconds: 2,
            observedAtMs: 1_100,
            capabilities: .init(previous: true, play: false, pause: true, next: true, openProvider: true)
        )
        let artwork = testArtwork(gray: 0.25)

        let firstOutcome = try await coordinator.ingestAsync(
            observation: MusicProviderObservation(snapshot: snapshot, artwork: artwork),
            wallClockAtMs: 1_700_000_000_000,
            clockUncertaintyMs: 1
        )

        XCTAssertEqual(firstOutcome, .recorded)
        let recordedEvents = try await coordinator.recordedEventsAsync()
        XCTAssertEqual(recordedEvents.count, 1)
        XCTAssertEqual(coordinator.nowPlaying?.artwork, artwork)

        let updatedSnapshot = MobileMusicSnapshotDto(
            provider: snapshot.provider,
            sessionId: snapshot.sessionId,
            state: snapshot.state,
            item: snapshot.item,
            positionMilliseconds: 2,
            durationMilliseconds: snapshot.durationMilliseconds,
            observedAtMs: 1_200,
            capabilities: snapshot.capabilities
        )
        let updatedArtwork = testArtwork(gray: 0.75)
        let secondOutcome = try await coordinator.ingestAsync(
            observation: MusicProviderObservation(snapshot: updatedSnapshot, artwork: updatedArtwork),
            wallClockAtMs: 1_700_000_000_100,
            clockUncertaintyMs: 1
        )

        XCTAssertNil(secondOutcome)
        XCTAssertEqual(coordinator.nowPlaying?.artwork, updatedArtwork)
        let updatedEvents = try await coordinator.recordedEventsAsync()
        XCTAssertEqual(updatedEvents, recordedEvents)
        XCTAssertEqual(updatedEvents.count, 1)
    }

    func testArtworkRejectsImagesLargerThanThePresentationBound() {
        XCTAssertNil(
            MusicArtwork(
                image: testImage(width: MusicArtwork.maxPixelDimension + 1, gray: 0.5)
            )
        )
    }

    private func nowPlaying(trackID: String) -> MusicNowPlaying {
        MusicNowPlaying(
            provider: .appleMusic,
            state: .playing,
            item: MobileMusicItemDto(identifier: trackID, title: trackID, artist: "Artist"),
            capabilities: .init(previous: true, play: false, pause: true, next: true, openProvider: true)
        )
    }

    func testNowPlayingProjectsPlayPauseAndMetadata() {
        let snapshot = MobileMusicSnapshotDto(
            provider: .appleMusic,
            sessionId: "system-music-player",
            state: .playing,
            item: MobileMusicItemDto(
                identifier: "track-1",
                title: "Song",
                artist: "Artist"
            ),
            positionMilliseconds: 10,
            durationMilliseconds: 100,
            observedAtMs: 1_000,
            capabilities: MobileMusicCapabilitiesDto(
                previous: true,
                play: false,
                pause: true,
                next: true,
                openProvider: true
            )
        )

        let nowPlaying = MusicNowPlaying(snapshot: snapshot)

        XCTAssertEqual(nowPlaying.title, "Song")
        XCTAssertEqual(nowPlaying.artist, "Artist")
        XCTAssertEqual(nowPlaying.playPauseCommand, .pause)
        XCTAssertTrue(nowPlaying.supports(.next))
    }

    func testStaleProjectionPreservesMetadataButDisablesTransport() {
        let playing = nowPlaying(trackID: "track-1")

        let stale = playing.staleProjection

        XCTAssertEqual(stale.state, .stale)
        XCTAssertEqual(stale.item, playing.item)
        XCTAssertEqual(stale.artwork, playing.artwork)
        XCTAssertTrue(stale.isCommandAvailable(.openProvider))
        XCTAssertFalse(stale.isCommandAvailable(.previous))
        XCTAssertFalse(stale.isCommandAvailable(.pause))
        XCTAssertFalse(stale.isCommandAvailable(.next))
        XCTAssertTrue(stale.availableTransportCommands.isEmpty)
    }

    func testCachedObservationProjectsRequestedTimestampWithoutChangingState() {
        let observation = MusicProviderObservation(
            snapshot: .init(
                provider: .appleMusic,
                sessionId: "system-music-player",
                state: .playing,
                item: .init(identifier: "track-1", title: "Song", artist: "Artist"),
                positionMilliseconds: nil,
                durationMilliseconds: nil,
                observedAtMs: 1_000,
                capabilities: .init(
                    previous: true,
                    play: false,
                    pause: true,
                    next: true,
                    openProvider: true
                )
            )
        )

        let projected = observation.observedAt(2_000)

        XCTAssertEqual(projected.snapshot.observedAtMs, 2_000)
        XCTAssertEqual(projected.snapshot.state, MobileMusicPlaybackStateDto.playing)
        XCTAssertEqual(projected.snapshot.capabilities, observation.snapshot.capabilities)
    }

    func testStaleStateRejectsRetainedSkipCapabilities() {
        let stale = MusicNowPlaying(
            provider: .spotify,
            state: .stale,
            item: .init(identifier: "track-1", title: "Song", artist: "Artist"),
            capabilities: .init(
                previous: true,
                play: false,
                pause: false,
                next: true,
                openProvider: true
            )
        )

        XCTAssertFalse(stale.isCommandAvailable(.previous))
        XCTAssertFalse(stale.isCommandAvailable(.next))
        XCTAssertTrue(stale.isCommandAvailable(.openProvider))
    }

    @MainActor
    func testCoordinatorTruncatesOversizedExplicitRecordBeforeProjectingIt() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        try state.setMusicHistoryPolicy(.humanReadable)
        let lifecycle = MobileMusicProviderLifecycle()
        let coordinator = MusicIntegrationCoordinator(rideMapState: state, lifecycle: lifecycle)
        let malformed = MobileMusicSnapshotDto(
            provider: .appleMusic,
            sessionId: "session",
            state: .playing,
            item: MobileMusicItemDto(
                identifier: "track-1",
                title: String(repeating: "é", count: 257),
                artist: "Artist"
            ),
            positionMilliseconds: nil,
            durationMilliseconds: nil,
            observedAtMs: 1_100,
            capabilities: .init(previous: true, play: false, pause: true, next: true, openProvider: true)
        )

        _ = try await coordinator.ingestAsync(
            snapshot: malformed,
            wallClockAtMs: 1_700_000_000_100,
            clockUncertaintyMs: 5
        )
        XCTAssertEqual(coordinator.nowPlaying?.item?.identifier, "track-1")
        XCTAssertEqual(coordinator.nowPlaying?.item?.title?.utf8.count, 512)
    }

    @MainActor
    func testCoordinatorRejectsImpossiblePlaybackPositionBeforeProjectingIt() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        try state.setMusicHistoryPolicy(.humanReadable)
        let coordinator = makeCoordinator(rideMapState: state)
        let invalid = MobileMusicSnapshotDto(
            provider: .appleMusic,
            sessionId: "session",
            state: .playing,
            item: MobileMusicItemDto(identifier: "track-1", title: "Song", artist: "Artist"),
            positionMilliseconds: 101,
            durationMilliseconds: 100,
            observedAtMs: 1_100,
            capabilities: .init(previous: true, play: false, pause: true, next: true, openProvider: true)
        )

        do {
            _ = try await coordinator.ingestAsync(
                snapshot: invalid,
                wallClockAtMs: 1_700_000_000_100,
                clockUncertaintyMs: 5
            )
            XCTFail("Expected impossible playback position to throw")
        } catch {}
        XCTAssertNil(coordinator.nowPlaying)
    }

    @MainActor
    func testCoordinatorBoundsOversizedProviderMetadataBeforeProjectingIt() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        try state.setMusicHistoryPolicy(.humanReadable)
        let coordinator = makeCoordinator(rideMapState: state)

        let valid = MobileMusicSnapshotDto(
            provider: .appleMusic,
            sessionId: "session",
            state: .playing,
            item: MobileMusicItemDto(identifier: "track-1", title: "Song", artist: "Artist"),
            positionMilliseconds: nil,
            durationMilliseconds: nil,
            observedAtMs: 1_100,
            capabilities: .init(previous: true, play: false, pause: true, next: true, openProvider: true)
        )
        let firstOutcome = try await coordinator.ingestAsync(
            snapshot: valid,
            wallClockAtMs: 1_700_000_000_100,
            clockUncertaintyMs: 5
        )
        XCTAssertEqual(firstOutcome, .recorded)

        let invalid = MobileMusicSnapshotDto(
            provider: .appleMusic,
            sessionId: "session",
            state: .playing,
            item: MobileMusicItemDto(
                identifier: "track-2",
                title: String(repeating: "é", count: 257),
                artist: "Artist"
            ),
            positionMilliseconds: nil,
            durationMilliseconds: nil,
            observedAtMs: 1_200,
            capabilities: valid.capabilities
        )
        let secondOutcome = try await coordinator.ingestAsync(
            snapshot: invalid,
            wallClockAtMs: 1_700_000_000_200,
            clockUncertaintyMs: 5
        )
        XCTAssertEqual(secondOutcome, .recorded)
        XCTAssertEqual(coordinator.nowPlaying?.item?.identifier, "track-2")
        XCTAssertEqual(coordinator.nowPlaying?.item?.title?.utf8.count, 512)
    }

    @MainActor
    func testCoordinatorNormalizesBlankOptionalMetadataLikeRust() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        try state.setMusicHistoryPolicy(.humanReadable)
        let coordinator = makeCoordinator(rideMapState: state)
        let snapshot = MobileMusicSnapshotDto(
            provider: .appleMusic,
            sessionId: "session",
            state: .playing,
            item: MobileMusicItemDto(identifier: "track-1", title: " ", artist: ""),
            positionMilliseconds: nil,
            durationMilliseconds: nil,
            observedAtMs: 1_100,
            capabilities: .init(previous: false, play: false, pause: true, next: true, openProvider: true)
        )

        let outcome = try await coordinator.ingestAsync(
            snapshot: snapshot,
            wallClockAtMs: 1_700_000_000_100,
            clockUncertaintyMs: 5
        )
        XCTAssertEqual(outcome, .recorded)
        XCTAssertNil(coordinator.nowPlaying?.item?.title)
        XCTAssertNil(coordinator.nowPlaying?.item?.artist)
        XCTAssertNil(state.currentMusicEvents().first?.title)
        XCTAssertNil(state.currentMusicEvents().first?.artist)
    }

    func testNowPlayingExposesOnlySupportedTransportCommands() {
        let nowPlaying = MusicNowPlaying(
            provider: .appleMusic,
            state: .playing,
            item: MobileMusicItemDto(
                identifier: "track-1",
                title: "Song",
                artist: "Artist"
            ),
            capabilities: MobileMusicCapabilitiesDto(
                previous: false,
                play: true,
                pause: true,
                next: false,
                openProvider: true
            )
        )

        XCTAssertEqual(nowPlaying.availableTransportCommands, [.pause])
        XCTAssertFalse(nowPlaying.isCommandAvailable(.play))
        XCTAssertTrue(nowPlaying.isCommandAvailable(.pause))
        XCTAssertTrue(nowPlaying.isCommandAvailable(.openProvider))
    }

    func testMusicTimeConversionRejectsInvalidProviderValues() {
        XCTAssertEqual(MusicTimeConversion.milliseconds(1.5), 1_500)
        XCTAssertNil(MusicTimeConversion.milliseconds(-1))
        XCTAssertNil(MusicTimeConversion.milliseconds(.nan))
        XCTAssertNil(MusicTimeConversion.milliseconds(.infinity))
        XCTAssertNil(MusicTimeConversion.milliseconds(.greatestFiniteMagnitude))
        XCTAssertNil(MusicTimeConversion.milliseconds(Double(UInt64.max) / 1_000))
    }

    func testMusicTimelineIDsUseTheRustEventSequence() {
        func event(sequence: UInt64) -> MobileMusicRideEventDto {
            MobileMusicRideEventDto(
                sequence: sequence,
                provider: .appleMusic,
                itemIdentifier: "track-1",
                title: "Song",
                artist: "Artist",
                kind: .play,
                observedAtMs: 1_000,
                monotonicAtMs: 1_000,
                wallClockAtMs: 1_700_000_000_000,
                clockUncertaintyMs: 5
            )
        }

        XCTAssertNotEqual(event(sequence: 0).timelineID, event(sequence: 1).timelineID)
    }

    func testListeningHistoryExcludesDisconnectsAndPreservesTrackMetadata() {
        let event = MobileMusicRideEventDto(
            sequence: 1,
            provider: .spotify,
            itemIdentifier: "track-1",
            title: "A long podcast title",
            artist: "Artist",
            kind: .providerDisconnected,
            observedAtMs: 1_000,
            monotonicAtMs: 1_000,
            wallClockAtMs: 1_700_000_000_000,
            clockUncertaintyMs: 5
        )

        let withoutMetadata = MobileMusicRideEventDto(
            sequence: 2,
            provider: .spotify,
            itemIdentifier: nil,
            title: nil,
            artist: nil,
            kind: .providerDisconnected,
            observedAtMs: 2_000,
            monotonicAtMs: 2_000,
            wallClockAtMs: 1_700_000_001_000,
            clockUncertaintyMs: 5
        )
        let track = MobileMusicRideEventDto(
            sequence: 3,
            provider: .spotify,
            itemIdentifier: "spotify:track:track-1",
            title: "Song",
            artist: "Artist",
            kind: .itemChanged,
            observedAtMs: 3_000,
            monotonicAtMs: 3_000,
            wallClockAtMs: 1_700_000_002_000,
            clockUncertaintyMs: 5
        )
        var itemlessStop = withoutMetadata
        itemlessStop.kind = .stopped
        var identifiedStop = track
        identifiedStop.kind = .stopped
        let stored = [event, track, withoutMetadata, itemlessStop]
        XCTAssertEqual(stored.listeningHistoryEvents, [track])
        XCTAssertTrue([event, withoutMetadata].listeningHistoryEvents.isEmpty)
        XCTAssertEqual(stored.count, 4)
        XCTAssertEqual([itemlessStop, identifiedStop].listeningHistoryEvents, [identifiedStop])
        XCTAssertEqual(stored.listeningHistoryEvents.first?.itemIdentifier, "spotify:track:track-1")
        XCTAssertEqual(stored.listeningHistoryEvents.first?.title, "Song")
        XCTAssertEqual(stored.listeningHistoryEvents.first?.artist, "Artist")
    }

    func testNowPlayingProvidesLocalizedArtworkAccessibilityLabel() {
        let nowPlaying = MusicNowPlaying(
            provider: .appleMusic,
            state: .playing,
            item: MobileMusicItemDto(
                identifier: "track-1",
                title: "Song",
                artist: "Artist"
            )
        )

        XCTAssertEqual(nowPlaying.artworkAccessibilityLabel, pevLocalizedText("music.artwork", "Song"))
    }

    func testArtworkAccessibilityLabelUsesProviderWhenTitleIsUnavailable() {
        let nowPlaying = MusicNowPlaying(
            provider: .spotify,
            state: .unavailable,
            item: MobileMusicItemDto(identifier: "track-1", title: nil, artist: nil)
        )

        XCTAssertEqual(nowPlaying.artworkAccessibilityLabel, pevLocalizedText("music.artwork", "Spotify"))
    }

    @MainActor
    func testCoordinatorClassifiesAcceptedItemSkipSeparatelyFromItemChange() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 1_000)
        try state.setMusicHistoryPolicy(.humanReadable)
        let lifecycle = MobileMusicProviderLifecycle()
        let provider = try XCTUnwrap(lifecycle.beginProviderSession())
        let coordinator = MusicIntegrationCoordinator(rideMapState: state, lifecycle: lifecycle)

        func observation(trackID: String, observedAtMs: UInt64) -> MusicProviderObservation {
            MusicProviderObservation(
                snapshot: MobileMusicSnapshotDto(
                    provider: .appleMusic,
                    sessionId: "session",
                    state: .playing,
                    item: MobileMusicItemDto(
                        identifier: trackID,
                        title: trackID,
                        artist: "Artist"
                    ),
                    positionMilliseconds: nil,
                    durationMilliseconds: nil,
                    observedAtMs: observedAtMs,
                    capabilities: MobileMusicCapabilitiesDto(
                        previous: true,
                        play: false,
                        pause: true,
                        next: true,
                        openProvider: true
                    )
                )
            )
        }

        let firstOutcome = try await coordinator.ingestAsync(
            observation: observation(trackID: "track-1", observedAtMs: 1_100),
            wallClockAtMs: 1_700_000_000_100,
            clockUncertaintyMs: 5
        )
        XCTAssertEqual(firstOutcome, .recorded)
        let transport = try XCTUnwrap(
            lifecycle.beginTransportEffect(
                owner: .provider(providerGeneration: provider),
                command: .next,
                nowMs: 1_150
            ))
        XCTAssertEqual(
            lifecycle.finishTransport(
                providerGeneration: provider,
                requestId: transport.id,
                outcome: .accepted
            ).state,
            .finished
        )
        let secondOutcome = try await coordinator.ingestAsync(
            observation: observation(trackID: "track-2", observedAtMs: 1_200),
            wallClockAtMs: 1_700_000_000_200,
            clockUncertaintyMs: 5
        )
        XCTAssertEqual(secondOutcome, .recorded)
        let events = try await coordinator.recordedEventsAsync()
        XCTAssertEqual(events.map(\.kind), [.itemChanged, .skip])
    }

    @MainActor
    func testStopWaitsForAcceptedObservationHeldBeforeRideContext() async throws {
        let state = MobileRideMapState()
        let ride = try await state.startGpsOnlyCommand(atMs: 1_000, musicHistoryPolicy: .humanReadable)
        let readHeld = expectation(description: "accepted observation is held before authoritative ride context")
        var releaseRead: CheckedContinuation<String?, Never>?
        defer { releaseRead?.resume(returning: nil) }
        let coordinator = MusicIntegrationCoordinator(
            rideMapState: state, lifecycle: MobileMusicProviderLifecycle(),
            correlationRideIDReader: {
                readHeld.fulfill()
                return await withCheckedContinuation { releaseRead = $0 }
            })
        let observation = Task { @MainActor in
            try await coordinator.ingestAsync(
                snapshot: musicOrderingSnapshot(trackID: "before-stop", observedAtMs: 1_100),
                wallClockAtMs: 1_700_000_000_100, clockUncertaintyMs: 5)
        }
        await fulfillment(of: [readHeld], timeout: 2)
        let stop = try state.beginLifecycleCommand(
            event: .stop, expected: XCTUnwrap(ride.commandToken), atMs: 1_200)
        if case .completed = try state.pollLifecycleCommand(stop) {
            XCTFail("Stop must not pass an accepted observation whose ride context is still held")
        }
        XCTAssertEqual(state.currentSnapshot()?.rideID, ride.rideID)
        releaseRead?.resume(returning: ride.rideID)
        releaseRead = nil
        let outcome = try await observation.value
        XCTAssertEqual(outcome, .recorded)
        let deadline = ContinuousClock.now + .seconds(3)
        var stopped: MobileRideMapSnapshotDto?
        while ContinuousClock.now < deadline {
            if case .completed(let snapshot) = try state.pollLifecycleCommand(stop) {
                stopped = snapshot
                break
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTAssertEqual(try XCTUnwrap(stopped).rideID, ride.rideID)
        XCTAssertEqual(stopped?.state, .stopped)
        let history = try await coordinator.recordedEventsAsync()
        XCTAssertEqual(history.map(\.itemIdentifier), ["before-stop"])
        XCTAssertEqual(history.map(\.monotonicAtMs), [1_100])
        XCTAssertEqual(history.map(\.wallClockAtMs), [1_700_000_000_100])
        XCTAssertEqual(history.map(\.clockUncertaintyMs), [5])
        _ = try state.discard()
    }

    @MainActor
    func testAsyncIdentityReadCannotReorderMaterialMusicObservations() async throws {
        let state = MobileRideMapState()
        let ride = try state.startGpsOnly(atMs: 1_000)
        try state.setMusicHistoryPolicy(.humanReadable)
        let firstReadStarted = expectation(description: "first identity read held")
        var heldRead: CheckedContinuation<String?, Never>?
        var reads = 0
        let coordinator = MusicIntegrationCoordinator(
            rideMapState: state,
            lifecycle: MobileMusicProviderLifecycle(),
            correlationRideIDReader: {
                reads += 1
                guard reads == 1 else { return ride.rideID }
                firstReadStarted.fulfill()
                return await withCheckedContinuation { heldRead = $0 }
            }
        )
        let first = Task { @MainActor in
            try await coordinator.ingestAsync(
                snapshot: musicOrderingSnapshot(trackID: "first", observedAtMs: 1_100),
                wallClockAtMs: 1_700_000_000_100,
                clockUncertaintyMs: 5
            )
        }
        await fulfillment(of: [firstReadStarted], timeout: 1)
        // Enter the second observation on this actor through its first suspension
        // while the first read is held. Its own identity lookup can wait for the lease.
        let second = Task.immediate { @MainActor in
            try await coordinator.ingestAsync(
                snapshot: musicOrderingSnapshot(trackID: "second", observedAtMs: 1_200),
                wallClockAtMs: 1_700_000_000_200,
                clockUncertaintyMs: 5
            )
        }
        heldRead?.resume(returning: ride.rideID)
        heldRead = nil
        let firstOutcome = try await first.value
        let secondOutcome = try await second.value
        XCTAssertEqual(firstOutcome, .recorded)
        XCTAssertEqual(secondOutcome, .recorded)
        let history = try await coordinator.recordedEventsAsync()
        XCTAssertEqual(history.map(\.itemIdentifier), ["first", "second"])
        XCTAssertEqual(history.map(\.monotonicAtMs), [1_100, 1_200])
        XCTAssertEqual(history.map(\.wallClockAtMs), [1_700_000_000_100, 1_700_000_000_200])
        XCTAssertEqual(history.map(\.kind), [.itemChanged, .itemChanged])
        XCTAssertEqual(coordinator.nowPlaying?.item?.identifier, "second")
        _ = try state.stop(atMs: 1_300)
        _ = try state.discard()
    }

    @MainActor
    func testFreshPlayerObservationBeforeRideIntervalDoesNotBecomeHistory() async throws {
        let state = MobileRideMapState()
        _ = try state.startGpsOnly(atMs: 3_000)
        try state.setMusicHistoryPolicy(.humanReadable)
        let coordinator = MusicIntegrationCoordinator(rideMapState: state, lifecycle: MobileMusicProviderLifecycle())
        let rejected = try await coordinator.ingestAsync(
            snapshot: musicOrderingSnapshot(trackID: "live-before-ride", observedAtMs: 2_999),
            wallClockAtMs: 29_990, clockUncertaintyMs: 5)
        XCTAssertEqual(rejected, .outOfOrder)
        XCTAssertEqual(coordinator.nowPlaying?.item?.identifier, "live-before-ride")
        let emptyHistory = try await coordinator.recordedEventsAsync()
        XCTAssertTrue(emptyHistory.isEmpty)
        let recorded = try await coordinator.ingestAsync(
            snapshot: musicOrderingSnapshot(trackID: "new-ride-song", observedAtMs: 3_100),
            wallClockAtMs: 31_000, clockUncertaintyMs: 7)
        XCTAssertEqual(recorded, .recorded)
        let older = try await coordinator.ingestAsync(
            snapshot: musicOrderingSnapshot(trackID: "old-source", observedAtMs: 3_099),
            wallClockAtMs: 30_990, clockUncertaintyMs: 9)
        XCTAssertNil(older)
        XCTAssertEqual(coordinator.nowPlaying?.item?.identifier, "new-ride-song")
        let history = try await coordinator.recordedEventsAsync()
        XCTAssertEqual(history.map(\.itemIdentifier), ["new-ride-song"])
        _ = try state.stop(atMs: 3_200)
        _ = try state.discard()
    }

    @MainActor
    func testFullPendingHistoryStillPublishesFreshPlayerWithoutAcknowledgement() async throws {
        let lifecycle = MobileMusicProviderLifecycle()
        var original: MobileMusicHistoryTransitionId?
        for index in 0..<512 {
            let accepted = try XCTUnwrap(
                lifecycle.observeMusic(
                    snapshot: musicOrderingSnapshot(trackID: "pending-\(index)", observedAtMs: UInt64(1_000 + index)),
                    wallClockAtMs: UInt64(10_000 + index), clockUncertaintyMs: 5))
            if original == nil { original = accepted.historyTransition?.id }
        }
        let coordinator = MusicIntegrationCoordinator(rideMapState: nil, lifecycle: lifecycle)
        let outcome = try await coordinator.ingestAsync(
            snapshot: musicOrderingSnapshot(trackID: "live-overflow", observedAtMs: 2_000),
            wallClockAtMs: 20_000, clockUncertaintyMs: 7)
        XCTAssertEqual(outcome, .full)
        XCTAssertEqual(coordinator.nowPlaying?.item?.identifier, "live-overflow")
        XCTAssertEqual(lifecycle.acknowledgeHistoryTransition(id: try XCTUnwrap(original)), .acknowledged)
    }

    func testRustHistoryTransitionRemainsPendingUntilSwiftAcknowledgesIt() throws {
        let lifecycle = MobileMusicProviderLifecycle()

        func snapshot(trackID: String, observedAtMs: UInt64) -> MobileMusicSnapshotDto {
            MobileMusicSnapshotDto(
                provider: .appleMusic,
                sessionId: "session",
                state: .playing,
                item: .init(identifier: trackID, title: trackID, artist: nil),
                positionMilliseconds: nil,
                durationMilliseconds: nil,
                observedAtMs: observedAtMs,
                capabilities: .init(
                    previous: true,
                    play: false,
                    pause: true,
                    next: true,
                    openProvider: true
                )
            )
        }

        let first = try XCTUnwrap(
            lifecycle.observeMusic(
                snapshot: snapshot(trackID: "first", observedAtMs: 100),
                wallClockAtMs: 1_000,
                clockUncertaintyMs: 5
            )?.historyTransition)
        XCTAssertEqual(lifecycle.acknowledgeHistoryTransition(id: first.id), .acknowledged)

        let pending = try XCTUnwrap(
            lifecycle.observeMusic(
                snapshot: snapshot(trackID: "second", observedAtMs: 200),
                wallClockAtMs: 2_000,
                clockUncertaintyMs: 5
            )?.historyTransition)
        let retry = try XCTUnwrap(
            lifecycle.observeMusic(
                snapshot: snapshot(trackID: "second", observedAtMs: 300),
                wallClockAtMs: 3_000,
                clockUncertaintyMs: 5
            )?.historyTransition)

        XCTAssertEqual(retry.id, pending.id)
        XCTAssertEqual(retry.snapshot.observedAtMs, 200)
        XCTAssertEqual(retry.wallClockAtMs, 2_000)
        XCTAssertEqual(lifecycle.acknowledgeHistoryTransition(id: retry.id), .acknowledged)
        XCTAssertNil(
            try lifecycle.observeMusic(
                snapshot: snapshot(trackID: "second", observedAtMs: 400),
                wallClockAtMs: 4_000,
                clockUncertaintyMs: 5
            )?.historyTransition)
    }

    @MainActor
    func testMusicPlayerHostViewNavigationStackOwnershipDefaultsToTrueAndAcceptsFalse() {
        let defaultHost = MusicPlayerHostView(
            selectedProvider: .appleMusic,
            nowPlaying: nil,
            onCommand: { _ in },
            soundCloudContent: { EmptyView() },
            settingsContent: { _ in EmptyView() }
        )
        XCTAssertTrue(defaultHost.usesOwnNavigationStack)
        XCTAssertNil(defaultHost.onDone)

        var doneCalled = false
        let pushedHost = MusicPlayerHostView(
            selectedProvider: .appleMusic,
            nowPlaying: nil,
            usesOwnNavigationStack: false,
            onCommand: { _ in },
            onDone: { doneCalled = true },
            soundCloudContent: { EmptyView() },
            settingsContent: { _ in EmptyView() }
        )
        XCTAssertFalse(pushedHost.usesOwnNavigationStack)
        pushedHost.onDone?()
        XCTAssertTrue(doneCalled)
    }
}

private func testArtwork(gray: CGFloat) -> MusicArtwork {
    MusicArtwork(image: testImage(gray: gray))!
}

private func testImage(width: Int = 1, gray: CGFloat) -> CGImage {
    let context = CGContext(
        data: nil,
        width: width,
        height: 1,
        bitsPerComponent: 8,
        bytesPerRow: width * 4,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    )!
    context.setFillColor(red: gray, green: gray, blue: gray, alpha: 1)
    context.fill(CGRect(x: 0, y: 0, width: width, height: 1))
    return context.makeImage()!
}

private func musicOrderingSnapshot(trackID: String, observedAtMs: UInt64) -> MobileMusicSnapshotDto {
    MobileMusicSnapshotDto(
        provider: .appleMusic,
        sessionId: "ordered-session",
        state: .playing,
        item: .init(identifier: trackID, title: trackID, artist: "Artist"),
        positionMilliseconds: nil,
        durationMilliseconds: nil,
        observedAtMs: observedAtMs,
        capabilities: .init(previous: true, play: false, pause: true, next: true, openProvider: true)
    )
}
