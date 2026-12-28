import XCTest

/// Runs against the installed app and its real preferences/provider session.
@MainActor
final class MusicPreferencesDeviceUITests: XCTestCase {
    func testSoundCloudUnavailableControlsMissingAppAndColdSelectionRestoration() throws {
        continueAfterFailure = false
        executionTimeAllowance = 360
        #if !targetEnvironment(simulator)
            throw XCTSkip("SoundCloud acceptance is restricted to Simulator")
        #endif
        let app = XCUIApplication()
        app.terminate()
        app.launch()
        app.activate()
        openMusicSettings(in: app)
        let picker = app.buttons["music.provider-picker"]
        let originalProvider = try XCTUnwrap(picker.value as? String)
        defer {
            app.activate()
            if !picker.exists { openMusicSettings(in: app) }
            picker.tap()
            let original = app.buttons[originalProvider].firstMatch
            if original.exists { original.tap() }
            app.buttons["music.done"].tap()
        }
        picker.tap()
        app.buttons["SoundCloud"].firstMatch.tap()
        XCTAssertEqual(picker.value as? String, "SoundCloud")
        XCTAssertFalse(app.buttons["music.connect-provider"].exists)
        XCTAssertFalse(app.buttons["music.authorize-spotify"].exists)
        XCTAssertFalse(app.buttons["music.history-picker"].isEnabled)
        let status = app.staticTexts["music.connection-status"]
        XCTAssertTrue(status.label.contains("Choose music in CutOut"), app.debugDescription)
        XCTAssertTrue(status.label.contains("listening history is unavailable"), app.debugDescription)
        app.buttons["music.open-provider"].tap()
        let failure = app.alerts.staticTexts["The music command failed."]
        XCTAssertTrue(failure.waitForExistence(timeout: 10), app.debugDescription)
        XCTAssertEqual(app.state, .runningForeground)
        app.alerts.buttons["OK"].tap()
        XCUIDevice.shared.press(.home)
        app.activate()
        if !picker.waitForExistence(timeout: 2) { openMusicSettings(in: app) }
        XCTAssertEqual(picker.value as? String, "SoundCloud")
        XCTAssertTrue(status.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(status.label.contains("unavailable"))
        app.terminate()
        app.launch()
        app.activate()
        openMusicSettings(in: app)
        XCTAssertEqual(picker.value as? String, "SoundCloud")
        XCTAssertFalse(app.buttons["music.connect-provider"].exists)
        XCTAssertTrue(status.label.contains("unavailable"))
    }

    func testSoundCloudLiveStreamTransport() throws {
        continueAfterFailure = false
        executionTimeAllowance = 360
        #if !targetEnvironment(simulator)
            throw XCTSkip("Live SoundCloud acceptance is restricted to Simulator")
        #endif
        let app = XCUIApplication()
        app.launchArguments = ["-CUTOUT_UI_TEST_FIXTURE", "bluetooth-unavailable"]
        app.terminate()
        app.launch()
        openMusicSettings(in: app)
        let provider = app.buttons["music.provider-picker"]
        let originalProvider = try XCTUnwrap(provider.value as? String)
        defer {
            if app.buttons["music.soundcloud.done"].exists { app.buttons["music.soundcloud.done"].tap() }
            if provider.exists {
                provider.tap()
                app.buttons[originalProvider].firstMatch.tap()
            }
            app.terminate()
        }
        provider.tap()
        app.buttons["SoundCloud"].firstMatch.tap()
        app.buttons["music.soundcloud.choose-music"].tap()
        let search = app.textFields["music.soundcloud.search-field"]
        XCTAssertTrue(search.waitForExistence(timeout: 10), app.debugDescription)
        search.tap()
        search.typeText("house")
        app.buttons["music.soundcloud.search-button"].tap()
        let rows = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "music.soundcloud.track."))
        let catalogue = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in rows.count >= 2 }, object: app)
        XCTAssertEqual(XCTWaiter.wait(for: [catalogue], timeout: 60), .completed, app.debugDescription)
        rows.element(boundBy: 0).tap()
        let title = app.staticTexts["music.soundcloud.current-title"]
        XCTAssertTrue(title.waitForExistence(timeout: 10), app.debugDescription)
        let firstTitle = title.label
        let elapsed = app.staticTexts["music.soundcloud.elapsed"]
        func waitForPlayback(after seconds: Int) {
            let advanced = XCTNSPredicateExpectation(
                predicate: NSPredicate { _, _ in
                    guard elapsed.exists, let value = elapsed.value as? String, let current = Int(value) else {
                        return false
                    }
                    return current > seconds
                }, object: elapsed)
            XCTAssertEqual(XCTWaiter.wait(for: [advanced], timeout: 60), .completed, app.debugDescription)
            XCTAssertFalse(app.staticTexts["music.soundcloud.error"].exists, app.debugDescription)
        }
        waitForPlayback(after: 2)
        let backgroundAt = try XCTUnwrap(Int(try XCTUnwrap(elapsed.value as? String)))
        XCUIDevice.shared.press(.home)
        let enteredBackground = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in
                app.state == .runningBackground || app.state == .runningBackgroundSuspended
            }, object: app)
        XCTAssertEqual(XCTWaiter.wait(for: [enteredBackground], timeout: 10), .completed)
        let returnedEarly = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in app.state == .runningForeground }, object: app)
        XCTAssertEqual(XCTWaiter.wait(for: [returnedEarly], timeout: 12), .timedOut)
        let foregroundStartedAt = ProcessInfo.processInfo.systemUptime
        app.activate()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10))
        let foregroundAt = try XCTUnwrap(Int(try XCTUnwrap(elapsed.value as? String)))
        let foregroundSeconds = Int(ProcessInfo.processInfo.systemUptime - foregroundStartedAt)
        XCTAssertGreaterThanOrEqual(
            foregroundAt, backgroundAt + foregroundSeconds + 10,
            "Playback did not advance while CutOut was backgrounded")
        XCTAssertEqual(title.label, firstTitle)
        let backgroundClock = XCTAttachment(
            string:
                "Before background: \(backgroundAt)s; after foreground: \(foregroundAt)s; foreground handling: \(foregroundSeconds)s"
        )
        backgroundClock.name = "SoundCloud background playback clock"
        backgroundClock.lifetime = .keepAlways
        add(backgroundClock)
        app.buttons["music.soundcloud.music.pause"].tap()
        XCTAssertTrue(app.buttons["music.soundcloud.music.play"].waitForExistence(timeout: 5))
        let pausedAt = try XCTUnwrap(Int(try XCTUnwrap(elapsed.value as? String)))
        let remainedPaused = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in
                guard let value = elapsed.value as? String, let current = Int(value) else { return false }
                return current > pausedAt + 1
            }, object: elapsed)
        XCTAssertEqual(
            XCTWaiter.wait(for: [remainedPaused], timeout: 3), .timedOut, "Paused audio clock kept advancing")
        app.buttons["music.soundcloud.music.play"].tap()
        waitForPlayback(after: pausedAt + 2)
        app.buttons["music.soundcloud.music.next"].tap()
        let changed = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label != %@", firstTitle), object: title)
        XCTAssertEqual(XCTWaiter.wait(for: [changed], timeout: 10), .completed, app.debugDescription)
        waitForPlayback(after: 2)
        app.buttons["music.soundcloud.music.previous"].tap()
        let restored = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label == %@", firstTitle), object: title)
        XCTAssertEqual(XCTWaiter.wait(for: [restored], timeout: 10), .completed, app.debugDescription)
        waitForPlayback(after: 2)
        let screenshot = XCTAttachment(screenshot: app.screenshot())
        screenshot.name = "SoundCloud native playback controls"
        screenshot.lifetime = .keepAlways
        add(screenshot)
        app.buttons["music.soundcloud.done"].tap()
        provider.tap()
        app.buttons["Apple Music"].firstMatch.tap()
        provider.tap()
        app.buttons["SoundCloud"].firstMatch.tap()
        app.buttons["music.soundcloud.choose-music"].tap()
        XCTAssertTrue(search.waitForExistence(timeout: 10), app.debugDescription)
        XCTAssertEqual(rows.count, 0, "A retired SoundCloud session retained its catalogue")
        XCTAssertFalse(title.exists, "A retired SoundCloud session retained its current track")
    }

    func testReadableHistorySelectionSurvivesSheetReopen() throws {
        continueAfterFailure = false
        executionTimeAllowance = 360
        #if !targetEnvironment(simulator)
            throw XCTSkip("Music preference regression is restricted to Simulator")
        #endif
        let app = XCUIApplication()
        app.launchArguments = ["-CUTOUT_UI_TEST_FIXTURE", "bluetooth-unavailable"]
        app.terminate()
        app.launch()
        app.activate()
        openMusicSettings(in: app)
        let providerPicker = app.buttons["music.provider-picker"]
        let originalProvider = try XCTUnwrap(providerPicker.value as? String)
        providerPicker.tap()
        app.buttons["Apple Music"].firstMatch.tap()
        let picker = app.buttons["music.history-picker"]
        XCTAssertTrue(picker.waitForExistence(timeout: 5), app.debugDescription)
        let originalPolicy = try XCTUnwrap(picker.value as? String)
        func choosePolicy(_ identifier: String, expected: String) {
            picker.tap()
            app.buttons["music.history-policy.\(identifier)"].tap()
            let saved = XCTNSPredicateExpectation(
                predicate: NSPredicate(format: "value == %@", expected), object: picker
            )
            XCTAssertEqual(XCTWaiter.wait(for: [saved], timeout: 5), .completed, app.debugDescription)
            XCTAssertFalse(app.staticTexts["music.history-error"].exists, app.debugDescription)
        }
        defer {
            app.activate()
            if !picker.exists { openMusicSettings(in: app) }
            let originalIdentifier =
                switch originalPolicy {
                case "Save IDs and titles": "human-readable"
                case "Save item IDs only": "opaque-item"
                default: "disabled"
                }
            choosePolicy(originalIdentifier, expected: originalPolicy)
            providerPicker.tap()
            app.buttons[originalProvider].firstMatch.tap()
            app.buttons["music.done"].tap()
        }
        choosePolicy("human-readable", expected: "Save IDs and titles")
        choosePolicy("opaque-item", expected: "Save item IDs only")
        app.buttons["music.done"].tap()
        openMusicSettings(in: app)
        XCTAssertEqual(picker.value as? String, "Save item IDs only")
        choosePolicy("human-readable", expected: "Save IDs and titles")
        app.buttons["music.done"].tap()
        openMusicSettings(in: app)
        XCTAssertEqual(picker.value as? String, "Save IDs and titles")
        app.buttons["music.done"].tap()
        app.terminate()
        app.launch()
        app.activate()
        openMusicSettings(in: app)
        XCTAssertEqual(picker.value as? String, "Save IDs and titles")
        XCTAssertFalse(app.staticTexts["music.history-error"].exists, app.debugDescription)
    }

    func testSpotifyMapPlayingWithoutRide() throws {
        continueAfterFailure = false
        guard ProcessInfo.processInfo.environment["CUTOUT_RUN_DEVICE_MUSIC_UI_TESTS"] == "1" else {
            throw XCTSkip("Requires Spotify playing on the physical iPhone with a cached authorization")
        }
        let app = XCUIApplication()
        // No fixtures, provider commands, preference writes, or ride creation.
        app.launch()
        app.activate()
        let more = app.tabBars.buttons["More"]
        XCTAssertTrue(more.waitForExistence(timeout: 30), app.debugDescription)
        more.tap()
        let music = app.buttons["more.music"]
        XCTAssertTrue(music.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(app.buttons["music.connect-provider"].exists)
        music.tap()
        let settings = app.buttons["music.open-settings"]
        XCTAssertTrue(settings.waitForExistence(timeout: 5), app.debugDescription)
        settings.tap()
        XCTAssertTrue(app.buttons["music.connect-provider"].waitForExistence(timeout: 5))
        XCTAssertTrue(
            app.buttons["music.connect-provider"].label.contains("Spotify"), "Spotify must already be selected")
        XCTAssertFalse(
            app.buttons["music.authorize-spotify"].exists, "Cached authorization must not offer a credential reset")
        XCTAssertEqual(app.state, .runningForeground)
        app.buttons["music.done"].tap()
        XCTAssertTrue(more.waitForExistence(timeout: 5))

        app.tabBars.buttons["Map"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["ride-map.screen"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["No active ride"].exists, app.debugDescription)
        XCTAssertFalse(app.buttons["Set up music"].exists)
        requirePlayingTitle(in: app)

        XCUIDevice.shared.press(.home)
        app.activate()
        requirePlayingTitle(in: app)
        XCTAssertEqual(app.state, .runningForeground, "Recovery must not open Spotify authorization")
        XCTAssertTrue(app.staticTexts["No active ride"].exists)
    }

    func testSpotifyMapPlaybackRegardlessOfRideState() throws {
        continueAfterFailure = false
        guard ProcessInfo.processInfo.environment["CUTOUT_RUN_DEVICE_MUSIC_UI_TESTS"] == "1" else {
            throw XCTSkip("Requires Spotify playing on the physical iPhone; ride autostart is allowed")
        }
        let app = XCUIApplication()
        app.activate()
        let done = app.buttons["music.done"]
        if done.exists {
            done.tap()
        }
        let openMap = app.tabBars.buttons["Map"]
        if openMap.exists {
            openMap.tap()
        } else if !app.descendants(matching: .any)["ride-map.screen"].exists,
            app.buttons["Map"].exists
        {
            app.buttons["Map"].tap()
        }
        XCTAssertTrue(app.descendants(matching: .any)["ride-map.screen"].waitForExistence(timeout: 5))
        if app.buttons["music.open-settings"].exists {
            app.buttons["music.open-settings"].tap()
            let status = app.staticTexts["music.connection-status"]
            XCTAssertTrue(status.waitForExistence(timeout: 5), app.debugDescription)
            XCTFail(
                "Expected Spotify playback, but Map has no player. Status: \(status.label); reauthorize visible: \(app.buttons["music.authorize-spotify"].exists)"
            )
            return
        }
        requirePlayingTitle(in: app)
    }

    func testSpotifyExplicitConnectionThenMapRecovery() throws {
        continueAfterFailure = false
        guard ProcessInfo.processInfo.environment["CUTOUT_RUN_DEVICE_MUSIC_UI_TESTS"] == "1" else {
            throw XCTSkip("Requires Spotify playing on the physical iPhone; exercises explicit Connect Spotify")
        }
        let app = XCUIApplication()
        let spotify = XCUIApplication(bundleIdentifier: "com.spotify.client")
        app.launch()
        app.activate()
        openMusicSettings(in: app)
        XCTAssertTrue(
            app.buttons["music.connect-provider"].label.contains("Spotify"), "Spotify must already be selected")
        app.buttons["music.connect-provider"].tap()

        // Existing consent may hand straight back. Never guess at Spotify's
        // authorization controls or start playback to make this test pass.
        if spotify.wait(for: .runningForeground, timeout: 5) {
            XCTAssertTrue(
                app.wait(for: .runningForeground, timeout: 45),
                "Spotify authorization did not return to CutOut:\n\(spotify.debugDescription)"
            )
        }
        XCTAssertEqual(app.state, .runningForeground, spotify.debugDescription)
        let done = app.buttons["music.done"]
        XCTAssertTrue(done.waitForExistence(timeout: 10), app.debugDescription)
        done.tap()
        app.tabBars.buttons["Map"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["ride-map.screen"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["No active ride"].exists, app.debugDescription)
        requirePlayingTitle(in: app)

        app.terminate()
        app.launch()
        openMusicSettings(in: app)
        XCTAssertFalse(app.buttons["music.authorize-spotify"].exists, "Cold launch must retain authorization")
        app.buttons["music.done"].tap()
        let map = app.tabBars.buttons["Map"]
        XCTAssertTrue(map.waitForExistence(timeout: 30), app.debugDescription)
        map.tap()
        XCTAssertTrue(app.staticTexts["No active ride"].waitForExistence(timeout: 5))
        requirePlayingTitle(in: app)
        XCTAssertEqual(app.state, .runningForeground, "Cached recovery must not reopen Spotify authorization")
    }

    private func openMusicSettings(in app: XCUIApplication) {
        let more = app.tabBars.buttons["More"]
        XCTAssertTrue(more.waitForExistence(timeout: 30), app.debugDescription)
        more.tap()
        let music = app.buttons["more.music"]
        XCTAssertTrue(music.waitForExistence(timeout: 5), app.debugDescription)
        music.tap()
        let settings = app.buttons["music.open-settings"]
        XCTAssertTrue(settings.waitForExistence(timeout: 5), app.debugDescription)
        settings.tap()
        XCTAssertTrue(app.buttons["music.history-picker"].waitForExistence(timeout: 5), app.debugDescription)
    }

    private func requirePlayingTitle(in app: XCUIApplication) {
        let restore = app.buttons["music.restore"]
        if restore.exists {
            restore.tap()
        }
        let title = app.buttons["music.expand"]
        let playing = NSPredicate { object, _ in
            guard let title = object as? XCUIElement, title.exists,
                let summary = title.value as? String
            else { return false }
            let components = summary.components(separatedBy: ", ")
            return components.count >= 3 && components.last == "Playing"
                && !["Playing", "Not playing", "Spotify", ""].contains(components[1])
        }
        let result = XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: playing, object: title)], timeout: 30)
        XCTAssertEqual(
            result, .completed, "Spotify must deliver an actual title without a ride:\n\(app.debugDescription)")
    }
}
