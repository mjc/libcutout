import UIKit
import XCTest

extension CutoutAppUITests {
    func testPickerSetupOpensGeneralSettingsWithoutConnectingMusic() throws {
        try verifySetupNavigation()
    }

    func testMusicSettingsDoneReturnsToMore() {
        tapWhenExists(navigationTab("more", title: "More"), app.debugDescription)
        tapWhenExists(app.buttons["more.music"], app.debugDescription)
        tapWhenExists(app.buttons["music.open-settings"], app.debugDescription)
        requireElement(app.buttons["music.provider-picker"], app.debugDescription)
        XCTAssertFalse(app.staticTexts["Music settings"].exists, app.debugDescription)
        tapWhenExists(app.buttons["music.done"], hittable: true, app.debugDescription)
        requireElement(app.buttons["more.music"], app.debugDescription)
    }

    func testSetupOffersManualCapturesWithoutAutomaticDiagnosticsSetting() {
        launchWithDatabase(app)
        let moreScreen = openMoreScreen(timeout: 10)
        XCTAssertFalse(app.switches["setup.diagnostics.automatic"].exists, app.debugDescription)
        XCTAssertFalse(app.staticTexts["setup.diagnostics.automatic"].exists, app.debugDescription)

        let captures = app.buttons["more.captures"]
        scrollElementFrameIntoViewport(captures, in: moreScreen, maxScrolls: 8)
        XCTAssertTrue(captures.exists && captures.isHittable, app.debugDescription)

        let help = app.buttons["more.help"]
        scrollElementFrameIntoViewport(help, in: moreScreen, maxScrolls: 8)
        tapWhenExists(help, app.debugDescription)
        let helpScreen = requireElement(app.any("more.help.screen"), app.debugDescription)

        for identifier in ["setup.privacy-policy", "setup.support"] {
            let link = app.any(identifier)
            scrollElementFrameIntoViewport(link, in: helpScreen, maxScrolls: 8)
            XCTAssertTrue(link.exists && link.isHittable, app.debugDescription)
        }
        attachScreenshot(of: app, named: "Manual captures and privacy-contact links")
    }

    func testRideMapShowsUnavailableStorageWithoutFalseEmptyStateOrStart() throws {
        tapWhenExists(app.tabBars.buttons["Map"], timeout: 10, app.debugDescription)

        let persistenceUnavailable = "Ride storage is unavailable."
        let status = requireElement(app.any("ride-map.recording-pill"), timeout: 10, app.debugDescription)
        waitFor(
            NSPredicate(format: "label == %@", persistenceUnavailable), on: status, timeout: 10, app.debugDescription)
        XCTAssertEqual(status.label, persistenceUnavailable, app.debugDescription)
        XCTAssertFalse(app.staticTexts["No active ride"].exists, app.debugDescription)
        XCTAssertFalse(app.buttons["ride-map.start"].exists, app.debugDescription)
        XCTAssertFalse(app.any("ride-map.map").exists, app.debugDescription)
        XCTAssertFalse(app.buttons["ride-map.recenter"].exists, app.debugDescription)
        XCTAssertFalse(app.any("ride-map.persistence-warning").exists, app.debugDescription)
        attachScreenshot(of: app, named: "ride-map-storage-unavailable")
    }

    func testPickerSurfaceMusicHistoryPreferenceSurvivesRelaunchWithoutRide() throws {
        func assertNoActiveRide() {
            tapWhenExists(app.tabBars.buttons["Map"], timeout: 10, app.debugDescription)
            requireElement(app.staticTexts["No active ride"], app.debugDescription)
            app.tabBars.buttons["Devices"].tap()
        }

        func openHistoryPicker() -> XCUIElement {
            tapWhenExists(app.tabBars.buttons["More"], timeout: 10, app.debugDescription)
            tapWhenExists(app.buttons["more.music"], app.debugDescription)
            tapWhenExists(app.buttons["music.open-settings"], app.debugDescription)
            let picker = app.buttons["music.history-picker"]
            scrollElementFrameIntoViewport(picker, in: app.collectionViews.firstMatch, maxScrolls: 8)
            return requireElement(picker, app.debugDescription)
        }

        assertNoActiveRide()
        let picker = openHistoryPicker()
        picker.tap()
        app.buttons["music.history-policy.opaque-item"].tap()
        XCTAssertEqual(picker.value as? String, "Save item IDs only")
        picker.tap()
        app.buttons["music.history-policy.human-readable"].tap()
        XCTAssertEqual(picker.value as? String, "Save IDs and titles")
        app.buttons["music.done"].tap()

        app.terminate()
        app.launch()

        assertNoActiveRide()
        XCTAssertEqual(openHistoryPicker().value as? String, "Save IDs and titles")
        XCTAssertFalse(app.buttons["dashboard.disconnect"].exists)
    }

    func testMoreMusicAppleOpensWithoutSnapshotAfterRelaunch() throws {
        try verifyMusicOpensWithoutSnapshotAfterRelaunch()
    }

    func testMoreMusicSpotifyOpensWithoutSnapshotAfterRelaunch() throws {
        try verifyMusicOpensWithoutSnapshotAfterRelaunch()
    }

    @discardableResult
    func assertReachableSheetDone(_ identifier: String) -> XCUIElement {
        let done = requireHittable(app.buttons[identifier], app.debugDescription)
        XCTAssertEqual(done.elementType, .button)
        assertMinimumTouchTarget(done)
        XCTAssertTrue(app.windows.firstMatch.frame.insetBy(dx: -2, dy: -2).contains(done.frame), app.debugDescription)
        return done
    }

    private func verifyMusicOpensWithoutSnapshotAfterRelaunch() throws {
        for attempt in 0..<2 {
            if attempt > 0 {
                app.terminate()
                app.launch()
            }
            XCTAssertFalse(app.any("music.compact-player").exists)
            app.tabBars.buttons["More"].tap()
            let music = tapWhenExists(app.buttons["more.music"], hittable: true, app.debugDescription)
            requireElement(app.any("music.player.screen"))
            assertReachableSheetDone("music.done")
            if !name.contains("Spotify") {
                XCTAssertTrue(app.staticTexts["music.player.not-connected"].exists, app.debugDescription)
                XCTAssertTrue(app.buttons["music.open-provider"].isHittable)
            }
            let settings = requireElement(app.buttons["music.open-settings"], app.debugDescription)
            if !settings.isHittable { app.swipeUp() }
            settings.tap()
            requireElement(app.any("music.settings.screen"))
            XCTAssertTrue(app.buttons["music.connect-provider"].exists)
            let history = app.any("music.history-picker")
            scrollElementFrameIntoViewport(history, in: app.collectionViews.firstMatch, maxScrolls: 8)
            XCTAssertTrue(history.exists)
            XCTAssertTrue(history.isHittable)
            assertReachableSheetDone("music.done").tap()
            XCTAssertFalse(app.any("music.settings.screen").exists)
            requireHittable(music)
        }
    }

    func testMusicPlayerCanReopenFromMoreAfterHiding() throws {
        app.buttons["music.expand"].tap()
        let expandedPlayer = requireElement(app.any("music.player.screen"))
        assertReachableSheetDone("music.done")
        let hide = app.buttons["music.hide"]
        scrollElementFrameIntoViewport(hide, in: expandedPlayer.collectionViews.firstMatch, maxScrolls: 8)
        hide.tap()
        XCTAssertFalse(app.any("music.compact-player").exists)
        navigationTab("more", title: "More").tap()
        app.buttons["more.music"].tap()
        requireElement(expandedPlayer)
        assertReachableSheetDone("music.done")
        let pause = expandedPlayer.buttons["Pause"]
        scrollElementFrameIntoViewport(pause, in: app.collectionViews.firstMatch, maxScrolls: 8)
        waitFor(NSPredicate { _, _ in pause.isHittable }, on: pause, app.debugDescription)
        pause.tap()
        tapWhenExists(expandedPlayer.buttons["Play"], app.debugDescription)
        requireElement(pause, app.debugDescription)
        app.buttons["music.done"].tap()
        tapWhenExists(app.buttons["music.expand"], hittable: true)
        let settings = app.buttons["music.open-settings"]
        scrollElementFrameIntoViewport(settings, in: expandedPlayer.collectionViews.firstMatch, maxScrolls: 8)
        XCTAssertTrue(settings.isHittable, app.debugDescription)
        settings.tap()
        requireElement(app.any("music.settings.screen"))
        app.buttons["music.done"].tap()
        requireElement(app.buttons["music.expand"])
    }

    func testMusicPlayerPlayingAcrossPickerMapMore() throws {
        try assertMusicPlayerAcrossRoutes(expectedTransport: "Pause")
        let player = app.any("music.compact-player")
        let pause = player.buttons["Pause"]
        pause.tap()
        tapWhenExists(player.buttons["Play"], app.debugDescription)
        requireElement(pause, app.debugDescription)
        player.buttons["Next track"].tap()
        waitFor(
            NSPredicate(format: "value CONTAINS %@", "Everything In Its Right Place 2"),
            on: app.buttons["music.expand"],
            app.debugDescription
        )
        app.buttons["music.expand"].tap()
        app.buttons["Previous track"].tap()
        requireElement(app.staticTexts["Everything In Its Right Place 1"])
        let hide = swipeUntilHittable(app.buttons["music.hide"], in: app, maxSwipes: 5)
        XCTAssertTrue(hide.isHittable, app.debugDescription)
        hide.tap()
        XCTAssertFalse(player.exists, app.debugDescription)
        let restore = swipeUntilHittable(app.buttons["music.restore"], in: app, maxSwipes: 5)
        XCTAssertTrue(restore.isHittable, app.debugDescription)
        restore.tap()
        requireElement(player)
        XCTAssertTrue(app.buttons["music.expand"].isHittable)
    }

    func testMusicPlayerPausedAcrossEucRideMapMore() throws {
        try assertPausedMusicAcrossEucRoutes()
    }

    func testMusicPlayerPausedAcrossEucRideMapMoreAtAccessibilityDynamicType() throws {
        try assertPausedMusicAcrossEucRoutes()
    }

    private func assertPausedMusicAcrossEucRoutes() throws {
        // Three routes, repeated Readings checks, and rotations exceed the default two minutes.
        executionTimeAllowance = 360
        XCTAssertTrue(pairAvailableDevice(.euc))
        XCTAssertTrue(app.descendants(matching: .any)["dashboard.screen.eucRide"].waitForExistence(timeout: 20))
        try assertMusicPlayerAcrossRoutes(expectedTransport: "Play")
        defer { XCUIDevice.shared.orientation = .portrait }

        tapNavigationTab("ride", title: "Ride")
        assertPausedMusicRideGeometry(isLandscape: false)
        XCUIDevice.shared.orientation = .landscapeLeft
        assertPausedMusicRideGeometry(isLandscape: true)
        XCUIDevice.shared.orientation = .portrait
        assertPausedMusicRideGeometry(isLandscape: false)

        app.buttons["music.expand"].tap()
        XCTAssertTrue(app.buttons["music.done"].waitForExistence(timeout: 5))
        let hide = app.buttons["music.hide"]
        scrollElementFrameIntoViewport(hide, in: app, maxScrolls: 8)
        hide.tap()
        assertPausedMusicRideGeometry(isLandscape: false, playerIsHidden: true)

        // Restore in a different orientation so a retained accessory frame cannot
        // accidentally satisfy the ride's viewport calculation.
        XCUIDevice.shared.orientation = .landscapeLeft
        assertPausedMusicRideGeometry(isLandscape: true, playerIsHidden: true)
        tapNavigationTab("more", title: "More")
        let restore = app.buttons["music.restore"]
        scrollElementFrameIntoViewport(
            restore, in: app.descendants(matching: .any)["more.screen"], maxScrolls: 8,
            occludedBy: app.tabBars.firstMatch
        )
        restore.tap()
        tapNavigationTab("ride", title: "Ride")
        assertPausedMusicRideGeometry(isLandscape: true)
    }

    private func assertPausedMusicRideGeometry(isLandscape: Bool, playerIsHidden: Bool = false) {
        let window = app.windows.firstMatch
        let ride = app.descendants(matching: .any)["dashboard.screen.eucRide"]
        let player = app.descendants(matching: .any)["music.compact-player"]
        let tabs = app.tabBars.firstMatch
        assertRideWindowHasSettled(ride, landscape: isLandscape)
        assertRideTextSizeReadback(ride, systemCategory: rideTextSizeCategory)
        let labels =
            eucRideMetricLabels
        let metrics = labels.map { label in
            ride.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
        }
        let essentialContent =
            metrics + [
                ride.descendants(matching: .any)["ride.hero.status"],
                ride.descendants(matching: .any)["ride.hero.speed"],
            ]
        let settled = NSPredicate { _, _ in
            let frame = window.frame
            guard XCUIDevice.shared.orientation == (isLandscape ? .landscapeLeft : .portrait),
                frame.width > 0, frame.height > 0,
                (frame.width > frame.height) == isLandscape,
                ride.exists, tabs.exists,
                playerIsHidden ? !player.exists : player.exists
            else { return false }
            if !playerIsHidden {
                guard frame.contains(player.frame), player.frame.maxY <= tabs.frame.minY + 2 else { return false }
            }
            let viewport = self.unobscuredFrame(in: ride, above: playerIsHidden ? tabs : player)
            return essentialContent.allSatisfy {
                $0.exists && $0.isHittable && viewport.insetBy(dx: -2, dy: -2).contains($0.frame)
            }
        }
        waitFor(settled, on: app, app.debugDescription)
        XCTAssertEqual(ride.scrollViews.count, 0, app.debugDescription)
        let viewport = unobscuredFrame(in: ride, above: playerIsHidden ? tabs : player)
        for metric in essentialContent {
            XCTAssertTrue(metric.isHittable, app.debugDescription)
            XCTAssertTrue(window.frame.insetBy(dx: -2, dy: -2).contains(metric.frame), app.debugDescription)
            XCTAssertTrue(viewport.insetBy(dx: -2, dy: -2).contains(metric.frame), app.debugDescription)
        }
        guard !playerIsHidden else {
            XCTAssertFalse(player.exists, app.debugDescription)
            retainMusicRideScreenshot(isLandscape: isLandscape, playerIsHidden: true)
            if rideTextSizeCategory == "UICTContentSizeCategoryAccessibilityXXXL" {
                assertAccessibleRideReadings(Self.eucDetailMetricLabels)
            }
            return
        }
        let controls = [app.buttons["music.expand"], player.buttons["Play"], player.buttons["Next track"]]
        for (index, control) in controls.enumerated() {
            XCTAssertTrue(control.isHittable, app.debugDescription)
            assertMinimumControlDimension(control.frame.width)
            assertMinimumControlDimension(control.frame.height)
            XCTAssertTrue(player.frame.insetBy(dx: -2, dy: -2).contains(control.frame), app.debugDescription)
            for other in controls.dropFirst(index + 1) {
                XCTAssertFalse(control.frame.intersects(other.frame), app.debugDescription)
            }
        }
        retainMusicRideScreenshot(isLandscape: isLandscape, playerIsHidden: false)
        if rideTextSizeCategory == "UICTContentSizeCategoryAccessibilityXXXL" {
            assertAccessibleRideReadings(Self.eucDetailMetricLabels)
        }
    }

    private func retainMusicRideScreenshot(isLandscape: Bool, playerIsHidden: Bool) {
        attachScreenshot(
            of: app,
            named: "music-ride-\(isLandscape ? "landscape" : "portrait")-\(playerIsHidden ? "hidden" : "shown")"
        )
    }

    func testMusicPlayerRecoveryAcrossPickerSurfaceMapMoreAtAccessibilityDynamicType() throws {
        try assertMusicPlayerAcrossRoutes(expectedTransport: nil)
        let summary = app.buttons["music.expand"].value as? String ?? ""
        XCTAssertTrue(summary.contains("Can’t get playback"), summary)
        let openProvider = app.descendants(matching: .any)["music.compact-player"].buttons["music.open-provider"]
        XCTAssertTrue(openProvider.isHittable, app.debugDescription)
        assertMinimumControlDimension(openProvider.frame.width)
        XCTAssertFalse(app.buttons["music.expand"].frame.intersects(openProvider.frame))
    }

    func testMusicPlayerPreviousOnlyShowsOpenProvider() throws {
        let player = app.descendants(matching: .any)["music.compact-player"]
        XCTAssertTrue(player.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(player.buttons["Previous track"].exists)
        XCTAssertFalse(player.buttons["Play"].exists)
        XCTAssertFalse(player.buttons["Pause"].exists)
        let openProvider = player.buttons["music.open-provider"]
        XCTAssertTrue(openProvider.isHittable, app.debugDescription)
        assertMinimumControlDimension(openProvider.frame.width)
        XCTAssertFalse(app.buttons["music.expand"].frame.intersects(openProvider.frame))
    }

    private func assertMusicPlayerAcrossRoutes(expectedTransport: String?) throws {
        for route in [nil, "map", "more"] as [String?] {
            if let route { tapNavigationTab(route, title: route.capitalized) }
            let player = app.descendants(matching: .any)["music.compact-player"]
            XCTAssertTrue(player.waitForExistence(timeout: 5), app.debugDescription)
            let expand = app.buttons["music.expand"]
            XCTAssertTrue(expand.isHittable, app.debugDescription)
            assertMinimumControlDimension(expand.frame.height)
            let summary = expand.value as? String ?? ""
            XCTAssertTrue(summary.contains("Everything In Its Right Place 1"), summary)
            XCTAssertTrue(summary.contains("Radiohead"), summary)
            let tabs = app.tabBars.firstMatch
            XCTAssertLessThanOrEqual(player.frame.maxY, tabs.frame.minY + 2, app.debugDescription)
            XCTAssertTrue(app.windows.firstMatch.frame.contains(player.frame), app.debugDescription)
            if route == "map" {
                let scroll = app.scrollViews["ride-map.live-viewport"]
                XCTAssertTrue(scroll.waitForExistence(timeout: 5), app.debugDescription)
                // The native scroll frame includes TabView's safe-area tail;
                // actions must scroll fully into the region above the player.
                var visibleActionCount = 0
                for action in ["pause", "resume", "save", "stop", "start", "discard"] {
                    let control = app.buttons["ride-map.\(action)"]
                    guard control.exists else { continue }
                    scrollElementFrameIntoViewport(control, in: scroll, maxScrolls: 10, occludedBy: player)
                    visibleActionCount += 1
                    let viewport = unobscuredFrame(in: scroll, above: player)
                    XCTAssertTrue(viewport.insetBy(dx: -2, dy: -2).contains(control.frame), app.debugDescription)
                    XCTAssertTrue(control.isHittable, app.debugDescription)
                    XCTAssertLessThanOrEqual(control.frame.maxY, player.frame.minY, app.debugDescription)
                    attachScreenshot(of: app, named: "music-map-\(action)-visible")
                }
                XCTAssertGreaterThan(visibleActionCount, 0, app.debugDescription)
            }
            let ride = app.any("dashboard.screen.eucRide")
            if route == nil, ride.exists {
                XCTAssertEqual(ride.scrollViews.count, 0)
                for label in eucRideMetricLabels {
                    let metric = ride.byLabel(label)
                    XCTAssertTrue(metric.isHittable, app.debugDescription)
                    XCTAssertLessThanOrEqual(metric.frame.maxY, player.frame.minY, app.debugDescription)
                }
            }
            if let expectedTransport {
                let transport = player.buttons[expectedTransport]
                XCTAssertTrue(transport.isHittable, app.debugDescription)
                assertMinimumTouchTarget(transport)
                XCTAssertFalse(expand.frame.intersects(transport.frame), app.debugDescription)
            } else {
                XCTAssertFalse(player.buttons["Play"].exists)
                XCTAssertFalse(player.buttons["Pause"].exists)
            }
            try performTextClippingAudit(
                named: "music-player-\(route ?? "initial")", allowingCompactMusicTitleTruncation: true
            )
            attachScreenshot(of: app, named: "music-player-\(route ?? "initial")")
        }
        app.buttons["music.expand"].tap()
        let done = assertReachableSheetDone("music.done")
        XCTAssertTrue(app.staticTexts["Everything In Its Right Place 1"].exists, app.debugDescription)
        XCTAssertTrue(app.staticTexts["Radiohead"].exists, app.debugDescription)
        try performTextClippingAudit(named: "music-details")
        done.tap()
        requireElement(app.buttons["music.expand"])
    }

    func testPickerSetupOpensGeneralSettingsInDarkAppearanceAtAccessibilityDynamicType() throws {
        try verifySetupNavigation()
    }

    func testPickerSetupOpensGeneralSettingsInLightAppearanceAtAccessibilityDynamicType() throws {
        try verifySetupNavigation()
    }

    private func verifySetupNavigation() throws {
        let more = tapWhenExists(navigationTab("more", title: "More"), hittable: true)
        tapWhenExists(app.buttons["more.music"], hittable: true)
        XCTAssertFalse(app.buttons["music.connect-provider"].exists)
        tapWhenExists(app.buttons["music.open-settings"])
        requireHittable(app.buttons["music.provider-picker"])
        XCTAssertFalse(app.staticTexts["Music settings"].exists, app.debugDescription)
        XCTAssertTrue(app.buttons["music.history-picker"].exists)
        XCTAssertEqual(app.state, .runningForeground)
        try performVisibleLayoutAccessibilityAudit()
        tapWhenExists(app.buttons["music.done"], hittable: true)
        requireElement(more)
        XCTAssertFalse(app.buttons["device-picker.open-advanced-capture"].exists)
    }

    func testPickerExposesAccessibleCaptureControls() {
        XCTAssertFalse(app.buttons["device-picker.capture-status"].exists)
        XCTAssertFalse(app.buttons["device-picker.open-advanced-capture"].exists)
        let setup = openCaptureSetup()
        let description = app.textFields["captures.description"]
        let start = app.buttons["captures.start"]
        XCTAssertTrue(description.waitForExistence(timeout: 5))
        XCTAssertTrue(start.isEnabled, "Description is optional")
        assertMinimumControlDimension(start.frame.height)
        XCTAssertTrue(setup.exists)
    }

    func testPickerKeepsDetectionEvidenceBehindDeviceDetails() throws {
        try assertPickerDeviceDetails()
    }

    func testPickerKeepsDetectionEvidenceBehindDeviceDetailsAtAccessibilityDynamicType() throws {
        try assertPickerDeviceDetails()
        try performVisibleLayoutAccessibilityAudit()
    }

    private func assertPickerDeviceDetails() throws {
        let connect = app.buttons["device-picker.use.ui-test-vesc"]
        XCTAssertTrue(connect.waitForExistence(timeout: 5))
        XCTAssertTrue(connect.isHittable)
        assertMinimumControlDimension(connect.frame.height)
        XCTAssertFalse(app.staticTexts["Deterministic accessibility test device"].exists)
        XCTAssertFalse(app.staticTexts["VESC Onewheel - UI test fixture"].exists)
        let details = app.buttons["device-picker.details.ui-test-vesc"]
        XCTAssertTrue(details.isHittable)
        assertMinimumControlDimension(details.frame.height)
        details.tap()
        XCTAssertTrue(app.staticTexts["Deterministic accessibility test device"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["VESC Onewheel - UI test fixture"].exists)
        app.buttons["device-picker.device-details.done"].tap()
        XCTAssertTrue(connect.waitForExistence(timeout: 5))
        XCTAssertTrue(connect.isHittable)
    }

    func testProbeActionDoesNotFallThroughToRecordOnly() {
        disconnectIfConnected()
        let useButton = app.buttons["device-picker.use.ui-test-probe"]

        XCTAssertTrue(useButton.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(useButton.isEnabled)
        XCTAssertTrue(useButton.isHittable)
        XCTAssertEqual(useButton.label, "Connect to Unknown EUC")
        XCTAssertEqual(useButton.value as? String, "ROBE")

        useButton.tap()

        XCTAssertNotNil(connectedScreen(timeout: 20))
        disconnectIfConnected()
    }

    func testProbeTimeoutRemainsOnPickerAndExposesAccessibleFailureAtAccessibilityDynamicType() throws {
        try assertProbeFailure("Device identification timed out")
    }

    func testProbeTimeoutRemainsOnPickerAndExposesAccessibleFailureInLightAppearanceAtAccessibilityDynamicType() throws
    {
        try assertProbeFailure("Device identification timed out")
    }

    func testProbeTimeoutRemainsOnPickerAndExposesAccessibleFailureInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertProbeFailure("Device identification timed out")
    }

    func testProbeMalformedResponseRemainsOnPickerAndExposesAccessibleFailureAtAccessibilityDynamicType() throws {
        try assertProbeFailure("Device returned an invalid identification response")
    }

    func
        testProbeMalformedResponseRemainsOnPickerAndExposesAccessibleFailureInLightAppearanceAtAccessibilityDynamicType()
        throws
    {
        try assertProbeFailure("Device returned an invalid identification response")
    }

    func
        testProbeMalformedResponseRemainsOnPickerAndExposesAccessibleFailureInDarkAppearanceAtAccessibilityDynamicType()
        throws
    {
        try assertProbeFailure("Device returned an invalid identification response")
    }

    func testProbeConflictingEvidenceRemainsOnPickerAndExposesAccessibleFailureAtAccessibilityDynamicType() throws {
        try assertProbeFailure("Device identification found conflicting evidence")
    }

    func
        testProbeConflictingEvidenceRemainsOnPickerAndExposesAccessibleFailureInLightAppearanceAtAccessibilityDynamicType()
        throws
    {
        try assertProbeFailure("Device identification found conflicting evidence")
    }

    func
        testProbeConflictingEvidenceRemainsOnPickerAndExposesAccessibleFailureInDarkAppearanceAtAccessibilityDynamicType()
        throws
    {
        try assertProbeFailure("Device identification found conflicting evidence")
    }

    func testProbeUnsupportedRemainsOnPickerAndExposesAccessibleFailureAtAccessibilityDynamicType() throws {
        try assertProbeFailure("Device does not support this identification probe")
    }

    func testProbeUnsupportedRemainsOnPickerAndExposesAccessibleFailureInLightAppearanceAtAccessibilityDynamicType()
        throws
    {
        try assertProbeFailure("Device does not support this identification probe")
    }

    func testProbeUnsupportedRemainsOnPickerAndExposesAccessibleFailureInDarkAppearanceAtAccessibilityDynamicType()
        throws
    {
        try assertProbeFailure("Device does not support this identification probe")
    }

    func testSupportedPickerRowUsesOneWholeRowAction() {
        let useButton = app.buttons["device-picker.use.ui-test-vesc"]

        XCTAssertTrue(useButton.waitForExistence(timeout: 5))
        XCTAssertEqual(useButton.label, "Connect to Refloat VESC")
        XCTAssertEqual(useButton.value as? String, "VESC")
        XCTAssertGreaterThanOrEqual(useButton.frame.height, 92)
    }

    func testCameraSurfaceReturnsToTheRideWithoutCameraNetwork() {
        assertCameraTabReturnsToRide(.vesc)
    }

    func testEucCameraTabReturnsToRideWithoutCameraNetwork() {
        assertCameraTabReturnsToRide(.euc)
    }

    func testEucMoreKeepsMapOnTabBar() {
        XCTAssertTrue(pairAvailableDevice(.euc))
        requireElement(app.any("dashboard.screen.eucRide"), timeout: 20)
        for id in ["ride", "map", "tune", "more"] {
            let title = id.capitalized
            let tab = navigationTab(id, title: title)
            XCTAssertTrue(tab.exists, app.debugDescription)
            XCTAssertEqual(tab.elementType, .button)
            XCTAssertTrue(tab.isHittable, app.debugDescription)
            assertMinimumTouchTarget(tab)
            XCTAssertEqual(app.tabBars.buttons.matching(NSPredicate(format: "label == %@", title)).count, 1)
        }
        for id in ["camera", "lighting", "pack"] {
            XCTAssertFalse(app.tabBars.buttons["dashboard.nav.\(id)"].exists)
            XCTAssertFalse(app.tabBars.buttons[id.capitalized].exists)
        }
        openAndRequireScreen(tab: "map", title: "Map", screenIdentifier: "ride-map.screen")
        openAndRequireScreen(tab: "more", title: "More", screenIdentifier: "more.screen")
        for id in ["camera", "lighting"] {
            XCTAssertTrue(app.any("dashboard.nav.\(id)").isHittable)
        }
        attachScreenshot(of: app, named: "More menu with Camera and Lighting")
        openAndRequireScreen(tab: "camera", title: "Camera", screenIdentifier: "camera.screen")
        let back = requireHittable(app.buttons["dashboard.back"], app.debugDescription)
        assertMinimumTouchTarget(back)
        back.tap()
        requireElement(app.any("more.screen"))
        openAndRequireScreen(tab: "ride", title: "Ride", screenIdentifier: "dashboard.screen.eucRide")
        disconnectIfConnected()
    }

    func testEucCameraKeepsTuneOnTabBar() {
        XCTAssertTrue(pairAvailableDevice(.euc))
        requireElement(app.any("dashboard.screen.eucRide"), timeout: 20)
        openAndRequireScreen(tab: "camera", title: "Camera", screenIdentifier: "camera.screen")
        XCTAssertTrue(navigationTab("tune", title: "Tune").isHittable, app.debugDescription)
        openAndRequireScreen(tab: "tune", title: "Tune", screenIdentifier: "settings.screen.tune")
        navigationTab("ride", title: "Ride").tap()
        requireElement(app.any("dashboard.screen.eucRide"))
        disconnectIfConnected()
    }

    func testPickerSurfaceCameraTabReturnsToDevicesWithoutConnecting() {
        let picker = requireElement(app.any("device-picker.screen"), timeout: 10, app.debugDescription)
        XCTAssertFalse(app.tabBars.buttons["dashboard.nav.camera"].exists)
        openAndRequireScreen(tab: "camera", title: "Camera", screenIdentifier: "camera.screen")
        tapWhenExists(app.tabBars.buttons["dashboard.nav.devices"], hittable: true, app.debugDescription)
        requireElement(picker, app.debugDescription)
        XCTAssertTrue(app.tabBars.buttons["dashboard.nav.more"].isHittable)
        XCTAssertFalse(app.buttons["dashboard.disconnect"].exists)
    }

    private func assertCameraTabReturnsToRide(_ family: ConnectedDeviceFamily) {
        XCTAssertTrue(pairAvailableDevice(family))
        let ride = requireElement(app.any(family.screenIdentifier), timeout: 20, app.debugDescription)

        openAndRequireScreen(tab: "camera", title: "Camera", screenIdentifier: "camera.screen")
        XCTAssertFalse(app.textFields["camera.origin.address"].exists)
        XCTAssertFalse(app.textFields["camera.origin.port"].exists)
        requireElement(app.buttons["camera.connect"], app.debugDescription)
        XCTAssertFalse(app.any("camera.truth.card").exists)
        attachScreenshot(of: app, named: "Camera connection without address setup")
        tapWhenExists(app.tabBars.buttons["dashboard.nav.ride"], hittable: true, app.debugDescription)

        requireElement(ride, app.debugDescription)
        XCTAssertTrue(app.buttons["dashboard.disconnect"].isHittable)
        disconnectIfConnected()
    }

    func testBluetoothUnavailablePickerDoesNotOfferUseOrRide() throws {
        try assertBluetoothBlockedPicker(status: "Bluetooth unavailable")
    }

    func testBluetoothUnavailablePickerDoesNotOfferUseOrRideInRightToLeftLayout() throws {
        try assertBluetoothBlockedPicker(status: "Bluetooth unavailable")
    }

    func testBluetoothUnavailablePickerDoesNotOfferUseOrRideInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertBluetoothBlockedPicker(status: "Bluetooth unavailable")
    }

    func testBluetoothUnavailablePickerDoesNotOfferUseOrRideInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertBluetoothBlockedPicker(status: "Bluetooth unavailable")
    }

    func testBluetoothUnavailableAfterLiveReturnsToAccessiblePickerAtAccessibilityDynamicType() throws {
        XCTAssertTrue(pairAvailableDevice(.vesc))
        let ride = requireElement(app.any("dashboard.screen.vescRide"))
        requireElement(app.any("device-picker.screen"), timeout: 8)
        let status = requireElement(app.any("device-picker.connection-status"), timeout: 2)
        XCTAssertEqual(status.label, "Bluetooth unavailable")
        XCTAssertTrue(status.isHittable)
        XCTAssertFalse(ride.exists)
    }

    func testBluetoothPermissionDeniedPickerDoesNotOfferUseOrRide() throws {
        try assertBluetoothBlockedPicker(status: "Bluetooth permission denied")
    }

    func testBluetoothPermissionDeniedPickerDoesNotOfferUseOrRideInRightToLeftLayout() throws {
        try assertBluetoothBlockedPicker(status: "Bluetooth permission denied")
    }

    func testBluetoothPermissionDeniedPickerDoesNotOfferUseOrRideInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertBluetoothBlockedPicker(status: "Bluetooth permission denied")
    }

    func testBluetoothPermissionDeniedPickerDoesNotOfferUseOrRideInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertBluetoothBlockedPicker(status: "Bluetooth permission denied")
    }

    private func assertBluetoothBlockedPicker(status expectedStatus: String) throws {
        requireElement(app.any("device-picker.screen"))
        let status = app.any("device-picker.connection-status")
        XCTAssertEqual(status.label, expectedStatus)
        XCTAssertTrue(status.isHittable, "The blocking Bluetooth status must be visible without scrolling")
        XCTAssertFalse(app.buttons["device-picker.use.ui-test-vesc"].exists)
        XCTAssertFalse(app.any("dashboard.screen.vescRide").exists)
        XCTAssertFalse(app.any("dashboard.screen.eucRide").exists)
        try performVisibleLayoutAccessibilityAudit()
    }

    func testEucFixtureSelectionIgnoresXCTestSelectorCase() {
        XCTAssertEqual(Fixture.testFixture(for: "testEUCBmsDetailPassesAccessibilityAudit"), .euc)
        XCTAssertEqual(Fixture.testFixture(for: "testEucBmsOverviewPassesAccessibilityAudit"), .eucOverview)
        XCTAssertEqual(Fixture.testFixture(for: "testEucStaleTelemetryKeepsRideLayoutFixed"), .eucStale)
        XCTAssertEqual(Fixture.testFixture(for: "testEUCNoBmsSurfacePassesAccessibilityAudit"), .eucNoBms)
        XCTAssertEqual(Fixture.testFixture(for: "testEUCReconnectKeepsRideRoute"), .eucReconnect)
    }
}
