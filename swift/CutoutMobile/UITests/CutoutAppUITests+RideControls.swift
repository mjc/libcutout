import UIKit
import XCTest

extension CutoutAppUITests {
    func testDisconnectKeepsSavedDeviceUntilExplicitForget() throws {
        let remove = try disconnectAndRequireSavedDevice()
        remove.tap()
        tapWhenExists(app.buttons["garage.remove.confirm"])
        requireElement(app.any("garage.screen"))
        XCTAssertFalse(app.buttonsWithPrefix("garage.edit.").firstMatch.exists)
    }

    func
        testDisconnectKeepsSavedDeviceAccessibleWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        let remove = try disconnectAndRequireSavedDevice()
        try performVisibleLayoutAccessibilityAudit()
        remove.tap()
        tapWhenExists(app.buttons["garage.remove.confirm"])
        requireElement(app.any("garage.screen"))
    }

    private func disconnectAndRequireSavedDevice() throws -> XCUIElement {
        XCTAssertTrue(pairAvailableDevice(.vesc))

        let disconnect = requireHittable(app.buttons["dashboard.disconnect"])
        XCTAssertEqual(disconnect.elementType, .button)
        if name.contains("Pseudolocalized") {
            XCTAssertFalse(disconnect.label.isEmpty)
            XCTAssertNotEqual(disconnect.label, "Disconnect")
        } else {
            XCTAssertEqual(disconnect.label, "Disconnect")
        }
        disconnect.tap()

        let picker = requireElement(
            app.any("device-picker.screen"),
            "Disconnect did not return to the picker:\n\(app.debugDescription)"
        )
        XCTAssertFalse(app.buttons["device-picker.forget-saved-device"].exists)
        let garageButton = app.buttons["picker.garage"]
        scrollElementFrameIntoViewport(garageButton, in: picker, maxScrolls: 8)
        tapWhenExists(garageButton)
        requireElement(app.any("garage.screen"))
        tapWhenExists(app.buttonsWithPrefix("garage.edit.").firstMatch)
        let detail = requireElement(app.any("garage.detail.screen"))
        let remove = app.buttons["garage.detail.remove"]
        scrollElementFrameIntoViewport(remove, in: detail, maxScrolls: 8)
        requireHittable(remove)

        waitFor(
            NSPredicate(format: "exists == 1"),
            on: app.identifierPrefix("dashboard.screen.").firstMatch,
            timeout: 2,
            inverted: true
        )

        return remove
    }

    func testVescUseDisconnectCycleKeepsOneNativeRideRoute() {
        assertUseDisconnectCycles(for: .vesc)
    }

    func testEucUseDisconnectCycleKeepsOneNativeRideRoute() {
        assertUseDisconnectCycles(for: .euc)
    }

    func testVescUseShowsConnectingBeforeRide() throws {
        try assertUseShowsConnectingBeforeRide(for: .vesc)
    }

    func testEucUseShowsConnectingBeforeRide() throws {
        try assertUseShowsConnectingBeforeRide(for: .euc)
    }

    func testVescUseShowsConnectingBeforeRideInRightToLeftLayout() throws {
        try assertUseShowsConnectingBeforeRide(for: .vesc)
    }

    func testEucUseShowsConnectingBeforeRideInRightToLeftLayout() throws {
        try assertUseShowsConnectingBeforeRide(for: .euc)
    }

    private func assertUseShowsConnectingBeforeRide(for family: ConnectedDeviceFamily) throws {
        let picker = app.any("device-picker.screen")
        let connectionStatus = app.any("device-picker.connection-status")

        XCTAssertTrue(pairAvailableDevice(family))
        waitFor(
            NSPredicate(format: "label BEGINSWITH %@", "Connecting"),
            on: connectionStatus,
            timeout: 3,
            "Use for \(family.name) did not expose the Connecting state"
        )

        XCTAssertFalse(app.any(family.screenIdentifier).exists, "\(family.name) opened Ride before showing Connecting")
        try performVisibleLayoutAccessibilityAudit()
        assertFirstRideRouteMatches(family, timeout: 20)

        app.buttons["dashboard.disconnect"].tap()
        requireElement(picker)
    }

    private func assertUseDisconnectCycles(for family: ConnectedDeviceFamily) {
        let picker = app.any("device-picker.screen")
        let ride = app.any(family.screenIdentifier)
        let disconnect = app.buttons["dashboard.disconnect"]

        for cycle in 1...3 {
            XCTAssertTrue(
                pairAvailableDevice(family), "Cycle \(cycle) did not start from the native \(family.name) Use button")
            assertFirstRideRouteMatches(family, timeout: 20)
            XCTAssertTrue(ride.exists, "Cycle \(cycle) did not open the \(family.name) Ride screen")
            requireElement(disconnect)
            XCTAssertEqual(disconnect.elementType, .button)

            disconnect.tap()
            requireElement(picker, "Cycle \(cycle) did not return to the picker")
            XCTAssertFalse(ride.exists, "Cycle \(cycle) left the previous Ride screen visible")
        }
    }

    private func assertFirstRideRouteMatches(
        _ family: ConnectedDeviceFamily,
        timeout: TimeInterval
    ) {
        let firstRide = requireElement(
            app.identifierPrefix("dashboard.screen.").firstMatch,
            timeout: timeout,
            "Use for \(family.name) did not open a Ride screen"
        )
        XCTAssertEqual(
            firstRide.identifier,
            family.screenIdentifier,
            "Use for \(family.name) opened the wrong Ride screen first"
        )
    }

    func testVescRidePublishesDynamicTelemetryAfterRouteMountsAtAccessibilityDynamicType() throws {
        try assertRidePublishesDynamicTelemetryAfterRouteMounts(.vesc)
    }

    func testEucRidePublishesDynamicTelemetryAfterRouteMountsAtAccessibilityDynamicType() throws {
        try assertRidePublishesDynamicTelemetryAfterRouteMounts(.euc)
    }

    func testEucTuneAlarmSettingsHasAReachableBackAction() throws {
        guard requireConnectedRide(for: .euc) != nil else { return }
        defer { disconnectIfConnected() }
        let tune = openAndRequireScreen(tab: "tune", title: "Tune", screenIdentifier: "settings.screen.tune")
        let alarms = swipeUntilHittable(app.buttons["settings.open-alarms"], in: tune)
        XCTAssertTrue(alarms.isHittable)
        alarms.tap()
        requireElement(app.any("settings.screen.alarms"))
        let back = requireHittable(app.navigationBars.buttons.firstMatch, app.debugDescription)
        assertMinimumControlDimension(back.frame.height)
        back.tap()
        requireElement(tune)
        XCTAssertFalse(app.any("settings.screen.alarms").exists)
        XCTAssertTrue(navigationTab("ride", title: "Ride").isHittable)
    }

    func testEucLightingPresetNameKeepsKeyboardFocusUntilSubmission() throws {
        guard requireConnectedRide(for: .euc) != nil else { return }
        defer { disconnectIfConnected() }
        let lighting = openAndRequireScreen(
            tab: "lighting", title: "Lighting", screenIdentifier: "dashboard.screen.lighting"
        )
        let field = swipeUntilHittable(lighting.textFields.firstMatch, in: lighting)
        XCTAssertTrue(field.isHittable)
        field.tap()
        requireElement(app.keyboards.firstMatch, app.debugDescription)
        field.typeText("Evening ride")
        XCTAssertEqual(field.value as? String, "Evening ride")
        XCTAssertTrue(app.keyboards.firstMatch.exists)
        field.typeText("\n")
        requireDisappears(app.keyboards.firstMatch)
        XCTAssertEqual(field.value as? String, "Evening ride")
    }

    func testEucTuneUsesOrdinaryGenericControlsWithoutInventedValues() throws {
        try assertEucTuneSettings()
    }

    func testEucTuneUsesOrdinaryGenericControlsAtAccessibilityDynamicType() throws {
        try assertEucTuneSettings()
    }

    private func assertEucTuneSettings() throws {
        guard requireConnectedRide(for: .euc) != nil else { return }
        defer { disconnectIfConnected() }
        let screen = openAndRequireScreen(tab: "tune", title: "Tune", screenIdentifier: "settings.screen.tune")

        let turnOn = requireElement(app.buttons["settings.on.highBeam"])
        let turnOff = app.buttons["settings.off.highBeam"]
        XCTAssertTrue(turnOff.exists)
        XCTAssertTrue(app.staticTexts["Headlight"].exists)
        assertMinimumControlDimension(turnOn.frame.height)
        assertMinimumControlDimension(turnOff.frame.height)
        XCTAssertFalse(app.buttons["settings.apply.highBeam"].exists)
        let currentHighBeam = app.any("settings.current.highBeam")
        XCTAssertFalse(currentHighBeam.exists)
        for button in [turnOn, turnOff] {
            button.tap()
            waitFor(NSPredicate(format: "selected == true"), on: button)
            XCTAssertEqual(button.value as? String, "Requested")
            XCTAssertFalse(app.staticTexts["settings.requested.highBeam"].exists)
            XCTAssertFalse(app.staticTexts["settings.status.highBeam"].exists)
            XCTAssertFalse(currentHighBeam.exists)
            XCTAssertFalse(app.staticTexts["settings.error.highBeam"].exists)
        }

        let brightness = requireElement(app.steppers["settings.stepper.displayBrightness"])
        if brightness.isEnabled {
            swipeUntilHittable(brightness, in: screen)
            XCTAssertTrue(brightness.isHittable)
            XCTAssertFalse(app.buttons["settings.apply.displayBrightness"].exists)
            brightness.buttons.element(boundBy: 1).tap()
            XCTAssertTrue(app.staticTexts["settings.draft.displayBrightness"].exists)
            let draftValue = app.staticTexts["settings.draft.displayBrightness"].label
            let apply = app.buttons["settings.apply.displayBrightness"]
            XCTAssertTrue(apply.exists)
            swipeUntilHittable(apply, in: screen, maxSwipes: 4)
            apply.tap()
            XCTAssertFalse(apply.exists, "Apply should disappear after submitting the local draft")
            XCTAssertEqual(
                app.staticTexts["settings.draft.displayBrightness"].label, draftValue,
                "A pending value must not snap back to old readback")
        } else {
            XCTAssertFalse(app.buttons["settings.apply.displayBrightness"].exists)
            XCTAssertFalse(app.staticTexts["settings.draft.displayBrightness"].exists)
        }

        let controls = [
            "highBeam", "displayBrightness", "displayUnits", "beeperVolumePercent",
            "tiltbackSpeed", "pwmTiltback", "lateralTiltLimit", "speedAlarmThreshold", "brakeOverpressureAlarm",
            "pedalHardness", "dynamicAssist", "pedalDipCompensation", "pedalAngle", "voltageCorrection",
        ]
        let booleans: Set<String> = ["highBeam"]
        let choices: Set<String> = ["displayUnits"]
        swipeUntilHittable(turnOn, in: screen, down: true)
        for id in controls {
            let label = swipeUntilHittable(app.staticTexts["settings.control.\(id)"], in: screen, maxSwipes: 12)
            XCTAssertTrue(label.isHittable, "Missing ordinary setting \(id)")
            XCTAssertEqual(app.staticTexts.matching(identifier: "settings.control.\(id)").count, 1)
            if booleans.contains(id) {
                XCTAssertTrue(app.buttons["settings.on.\(id)"].exists)
                XCTAssertTrue(app.buttons["settings.off.\(id)"].exists)
            } else if choices.contains(id) {
                XCTAssertTrue(app.buttons["settings.picker.\(id)"].exists)
            } else {
                XCTAssertTrue(app.sliders["settings.slider.\(id)"].exists)
                XCTAssertTrue(app.steppers["settings.stepper.\(id)"].exists)
            }
            if id != "displayBrightness" {
                XCTAssertFalse(app.buttons["settings.apply.\(id)"].exists)
            }
            XCTAssertFalse(app.staticTexts["settings.requested.\(id)"].exists)
        }
        for id in ["ridingPreset", "highSpeedMode", "lowBatteryMode", "transportMode"] {
            XCTAssertFalse(app.staticTexts["settings.control.\(id)"].exists)
        }
        XCTAssertFalse(app.staticTexts["settings.control.chargeLimitDiagnostic"].exists)
        XCTAssertFalse(app.any("settings.validationDisclosure").exists)
        XCTAssertFalse(app.any("settings.validationAuthorization").exists)
        for text in [
            "Details", "New value", "Choose a value", "Reported diagnostics",
            "Advanced · needs validation", "Advanced · validation enabled",
            "Writing this setting has not been verified.", "Wheel confirmation unavailable.",
            "Requested · no confirmation available", "Adjust while parked. Check changes on the wheel.",
        ] {
            XCTAssertFalse(app.staticTexts[text].exists)
        }
        attachScreenshot(of: app, named: "Tune — all 14 ordinary settings")
    }

    private func assertRidePublishesDynamicTelemetryAfterRouteMounts(_ family: ConnectedDeviceFamily) throws {
        guard requireConnectedRide(for: family) != nil else { return }
        defer { disconnectIfConnected() }

        let speed = requireElement(app.any("ride.hero.speed"))
        let initialValue = try XCTUnwrap(speed.value as? String)
        let waitStarted = ContinuousClock.now
        waitFor(
            NSPredicate { object, _ in
                guard let element = object as? XCUIElement,
                    let value = element.value as? String
                else { return false }
                return element.exists && value != initialValue
            },
            on: speed,
            timeout: 3
        )
        let latency = waitStarted.duration(to: .now)
        XCTAssertLessThanOrEqual(latency, .seconds(3))
        XCTContext.runActivity(named: "Mounted Ride telemetry latency: \(latency)") { _ in }
        XCTAssertFalse(app.any("device-picker.screen").exists)
        XCTAssertFalse(app.any("device-picker.capture").exists)
    }

    func testFakeRustDeviceDemoDrivesProductionTabsAndDropout() throws {
        let picker = requireElement(app.any("device-picker.screen"), timeout: 10, app.debugDescription)
        let demoSection = app.any("demo.picker.section")
        scrollElementFrameIntoViewport(demoSection, in: picker, maxScrolls: 12)
        tapWhenExists(requireElement(demoSection, app.debugDescription).buttons["Try a demo"], app.debugDescription)

        let demoProfiles = requireElement(app.any("demo.picker.profiles"), app.debugDescription)
        let eucDemo = app.buttons["demo.picker.profile.euc"]
        scrollElementFrameIntoViewport(eucDemo, in: demoProfiles, maxScrolls: 12)
        tapWhenExists(eucDemo, app.debugDescription)

        let rideScreen = requireElement(app.any("dashboard.screen.eucRide"), timeout: 10, app.debugDescription)
        let demoStrip = requireElement(app.any("demo.strip"), app.debugDescription)
        XCTAssertTrue(app.any("demo.badge").exists, app.debugDescription)

        let topNavigation = app.any("dashboard.top.navigation")
        XCTAssertTrue(topNavigation.exists, app.debugDescription)
        let topNavigationGap = topNavigation.frame.minY - demoStrip.frame.maxY
        XCTAssertGreaterThanOrEqual(topNavigationGap, -1, app.debugDescription)
        XCTAssertLessThanOrEqual(
            topNavigationGap,
            16,
            "Ride header is \(topNavigationGap)pt below the demo strip; \(String(describing: topNavigation.value)).\n\(app.debugDescription)"
        )

        // The Horizon summary row must remain visible above the fixed Ride
        // navigation button before dropout changes the telemetry state.
        let rideTab = requireElement(navigationTab("ride", title: "Ride"), app.debugDescription)
        for label in ["Trip", "Power", "Efficiency", "Est. range"] {
            let metric = app.byLabel(label)
            XCTAssertTrue(metric.exists, "Missing Horizon summary metric: \(label)\n\(app.debugDescription)")
            XCTAssertGreaterThan(metric.frame.width, 0, "Metric has no usable frame: \(label)")
            XCTAssertGreaterThan(metric.frame.height, 0, "Metric has no usable frame: \(label)")
            XCTAssertLessThanOrEqual(
                metric.frame.maxY, rideTab.frame.minY,
                "Horizon summary metric \(label) is not fully above the Ride tab button.\n\(app.debugDescription)"
            )
        }

        let dropout = requireElement(app.buttons["demo.dropout"], app.debugDescription)
        let parked = app.buttons["demo.parked"]
        let exitDemo = app.buttons["demo.exit"]
        func assertDemoControlsShareCompactRow() {
            guard app.frame.width >= 393 else { return }
            let controls = [parked, dropout, exitDemo]
            XCTAssertTrue(controls.allSatisfy(\.isHittable), app.debugDescription)
            let stripFrame = app.any("demo.strip").frame
            let frames = controls.map(\.frame)
            for frame in frames {
                XCTAssertGreaterThan(frame.width, 0, app.debugDescription)
                XCTAssertGreaterThan(frame.height, 0, app.debugDescription)
                XCTAssertGreaterThanOrEqual(frame.minX, stripFrame.minX, app.debugDescription)
                XCTAssertLessThanOrEqual(frame.maxX, stripFrame.maxX, app.debugDescription)
                XCTAssertGreaterThanOrEqual(frame.minY, stripFrame.minY, app.debugDescription)
                XCTAssertLessThanOrEqual(frame.maxY, stripFrame.maxY, app.debugDescription)
            }
            let midYs = frames.map(\.midY)
            XCTAssertLessThanOrEqual(midYs.max()! - midYs.min()!, 3, app.debugDescription)
            for first in 0..<frames.count {
                for second in (first + 1)..<frames.count {
                    XCTAssertFalse(frames[first].intersects(frames[second]), app.debugDescription)
                }
            }
        }
        assertDemoControlsShareCompactRow()
        parked.tap()
        XCTAssertTrue(parked.label.contains("Parked"), app.debugDescription)
        assertDemoControlsShareCompactRow()
        parked.tap()
        XCTAssertTrue(parked.label.contains("Riding"), app.debugDescription)
        dropout.tap()
        XCTAssertTrue(rideScreen.exists, app.debugDescription)

        openAndRequireScreen(tab: "tune", title: "Tune", screenIdentifier: "settings.screen.tune")
        tapWhenExists(exitDemo, app.debugDescription)
        requireElement(picker, timeout: 10, app.debugDescription)
        XCTAssertFalse(app.any("demo.strip").exists)
    }

    func testVescUseOpensAnAccessibleLiveRide() throws {
        try assertConnectedSurface(
            for: .vesc,
            auditExclusions: .dynamicType,
            ignoringUnavailableMetricPlaceholderContrastWarning: true
        )
    }

    func testVescEssentialRideControlsRemainVisibleWithoutScrolling() throws {
        try assertEssentialRideControlsRemainVisibleWithoutScrolling(for: .vesc)
    }

    func testEucPrimaryRoutesRemainUsableWithReduceMotionAndIncreasedContrastAtAccessibilityDynamicType() throws {
        // Include native Settings changes, route checks, Readings, and restoration in this bounded scenario.
        executionTimeAllowance = 360
        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        // Each preference audit starts a fresh Settings process. Failed setup
        // must not leave the next audit reusing a retained native navigation tree.
        settings.terminate()
        // Operate the real OS preference in Settings' process-local default text
        // size. CutOut must still prove its actual AX5 category and OS readbacks.
        settings.launchArguments = ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryL"]
        settings.launch()
        let reduceMotion = try openReduceMotionSetting(in: settings)
        let original = try XCTUnwrap(reduceMotion.value as? String)
        XCTAssertTrue(["0", "1"].contains(original), settings.debugDescription)
        defer {
            do {
                let restored = try openReduceMotionSetting(in: settings)
                if restored.value as? String != original { tapReduceMotionToggle(in: restored, settings: settings) }
                waitFor(NSPredicate(format: "value == %@", original), on: restored, settings.debugDescription)
            } catch {
                XCTFail("Could not restore the original Simulator Reduce Motion setting: \(error)")
            }
            settings.terminate()
            app.activate()
        }
        if original == "0" { tapReduceMotionToggle(in: reduceMotion, settings: settings) }
        waitFor(NSPredicate(format: "value == %@", "1"), on: reduceMotion, settings.debugDescription)
        app.activate()

        try assertEssentialRideControlsRemainVisibleWithoutScrolling(for: .euc) { screen in
            self.waitFor(
                NSPredicate(
                    format: "value CONTAINS %@ AND value CONTAINS %@ AND value CONTAINS %@ AND value CONTAINS %@",
                    "reduceMotion=true", "systemReduceMotion=true", "contrast=increased", "systemContrast=true"
                ),
                on: screen,
                self.app.debugDescription
            )
            self.openAndRequireScreen(tab: "map", title: "Map", screenIdentifier: "ride-map.screen")
            self.openAndRequireScreen(tab: "tune", title: "Tune", screenIdentifier: "settings.screen.tune")
            self.openAndRequireScreen(tab: "more", title: "More", screenIdentifier: "more.screen")
            self.openAndRequireScreen(tab: "camera", title: "Camera", screenIdentifier: "camera.screen")
            let back = self.requireHittable(self.app.buttons["dashboard.back"], self.app.debugDescription)
            self.assertMinimumTouchTarget(back)
            back.tap()
            self.requireElement(self.app.any("more.screen"))
            self.tapNavigationTab("ride", title: "Ride")
            self.requireElement(screen, self.app.debugDescription)
            XCTAssertEqual(screen.scrollViews.count, 0)
            self.attachScreenshot(of: self.app, named: "Ride after reduced-motion primary navigation")
        }
    }

    private func tapReduceMotionToggle(in row: XCUIElement, settings: XCUIApplication) {
        // The named Switch owns the whole Settings row. Its descendant Switch
        // is the rendered trailing toggle; tapping the row center does not change it.
        let controls = row.descendants(matching: .switch)
        XCTAssertEqual(controls.count, 1, settings.debugDescription)
        let control = controls.firstMatch
        XCTAssertEqual(control.elementType, .switch)
        XCTAssertTrue(control.isEnabled, settings.debugDescription)
        XCTAssertTrue(settings.windows.firstMatch.frame.contains(control.frame), settings.debugDescription)
        XCTAssertTrue(control.isHittable, settings.debugDescription)
        control.tap()
    }

    private func openReduceMotionSetting(in settings: XCUIApplication) throws -> XCUIElement {
        settings.activate()
        let reduceMotion = settings.switches["Reduce Motion"]
        if reduceMotion.waitForExistence(timeout: 2) { return reduceMotion }
        let accessibilityPage = settings.navigationBars["Accessibility"]
        if !accessibilityPage.exists {
            let accessibility = settings.buttons["Accessibility"]
            let list = settings.collectionViews.firstMatch
            XCTAssertTrue(list.waitForExistence(timeout: 5), settings.debugDescription)
            // Settings retains its scroll position. A prior bottom-of-list launch
            // must return toward the top before locating this lazily created button.
            for _ in 0..<8 where !accessibility.exists { list.swipeDown() }
            scrollElementFrameIntoViewport(accessibility, in: list, maxScrolls: 8)
            XCTAssertEqual(accessibility.elementType, .button)
            XCTAssertTrue(accessibility.isHittable, settings.debugDescription)
            accessibility.tap()
        }
        XCTAssertTrue(accessibilityPage.waitForExistence(timeout: 5), settings.debugDescription)
        // The table cell retains its offscreen geometry. Its native action
        // button acquires real bounds once the row scrolls into the viewport.
        let table = settings.tables.firstMatch
        XCTAssertTrue(table.waitForExistence(timeout: 5), settings.debugDescription)
        let motion = settings.cells["MOTION_TITLE"]
        scrollElementFrameIntoViewport(motion, in: table, maxScrolls: 8)
        XCTAssertEqual(motion.elementType, .cell)
        XCTAssertEqual(motion.label, "Motion")
        XCTAssertTrue(motion.isHittable, settings.debugDescription)
        let motionButton = settings.buttons["MOTION_TITLE"]
        scrollElementFrameIntoViewport(motionButton, in: table, maxScrolls: 8)
        XCTAssertEqual(motionButton.elementType, .button)
        XCTAssertEqual(motionButton.label, "Motion")
        XCTAssertTrue(motionButton.isHittable, settings.debugDescription)
        motionButton.tap()
        XCTAssertTrue(reduceMotion.waitForExistence(timeout: 5), settings.debugDescription)
        XCTAssertEqual(reduceMotion.elementType, .switch)
        XCTAssertTrue(reduceMotion.isHittable, settings.debugDescription)
        return reduceMotion
    }

    func testEucPwmReadoutHonorsRequestedAccessibilityTextSize() throws {
        try assertPwmReadoutGrowsWithAccessibilityText(for: .euc)
    }

    func testVescPwmReadoutHonorsRequestedAccessibilityTextSize() throws {
        try assertPwmReadoutGrowsWithAccessibilityText(for: .vesc)
    }

    private func assertPwmReadoutGrowsWithAccessibilityText(for family: ConnectedDeviceFamily) throws {
        let label = family == .euc ? "PWM headroom" : "Duty headroom"
        func readoutHeight(category: String) throws -> CGFloat {
            app.terminate()
            app.launchArguments =
                fixture.launchArguments + [
                    "-UIPreferredContentSizeCategoryName", category,
                    "-CUTOUT_UI_TEST_ENVIRONMENT_READBACK", "YES",
                ]
            app.launch()
            XCTAssertTrue(pairAvailableDevice(family))
            let screen = try XCTUnwrap(connectedScreen(timeout: 20))
            assertRideWindowHasSettled(screen, landscape: false)
            assertRideTextSizeReadback(screen, systemCategory: category)
            let pwm = requireHittable(screen.byLabel(label), app.debugDescription)
            XCTAssertEqual(screen.scrollViews.count, 0)
            let height = pwm.frame.height
            attachScreenshot(of: app, named: "\(family.name)-pwm-\(category)")
            disconnectIfConnected()
            return height
        }
        let normal = try readoutHeight(category: "UICTContentSizeCategoryL")
        let accessible = try readoutHeight(category: "UICTContentSizeCategoryAccessibilityXXXL")
        XCTAssertGreaterThan(accessible, normal, "PWM must grow instead of clamping the requested text size")
    }

    func assertRideTextSizeReadback(_ screen: XCUIElement, systemCategory: String) {
        let expectedSize: String
        switch systemCategory {
        case "UICTContentSizeCategoryL": expectedSize = "large"
        case "UICTContentSizeCategoryXXXL": expectedSize = "xxxLarge"
        case "UICTContentSizeCategoryAccessibilityM": expectedSize = "accessibility1"
        case "UICTContentSizeCategoryAccessibilityL": expectedSize = "accessibility2"
        case "UICTContentSizeCategoryAccessibilityXL": expectedSize = "accessibility3"
        case "UICTContentSizeCategoryAccessibilityXXL": expectedSize = "accessibility4"
        case "UICTContentSizeCategoryAccessibilityXXXL": expectedSize = "accessibility5"
        default:
            XCTFail("No explicit expected SwiftUI category for \(systemCategory)")
            return
        }
        let readback = screen.value as? String ?? ""
        XCTAssertTrue(readback.contains("swiftui=\(expectedSize)"), readback)
        XCTAssertTrue(readback.contains("system=\(systemCategory)"), readback)
    }

    func assertRideWindowHasSettled(_ screen: XCUIElement, landscape: Bool) {
        let window = app.windows.firstMatch
        waitFor(
            NSPredicate { _, _ in
                let frame = window.frame
                return frame.width > 0 && frame.height > 0
                    && (frame.width > frame.height) == landscape
                    && XCUIDevice.shared.orientation == (landscape ? .landscapeLeft : .portrait)
                    && screen.exists
            },
            on: app,
            app.debugDescription
        )
        let windowFrame = window.frame
        XCTAssertTrue(windowFrame.insetBy(dx: -2, dy: -2).contains(screen.frame), app.debugDescription)
        let screenshot = XCUIScreen.main.screenshot()
        let image = screenshot.image
        let displayedSize = image.size
        attachText(
            "device=\(XCUIDevice.shared.orientation.rawValue); window=\(windowFrame); "
                + "imageOrientation=\(image.imageOrientation.rawValue); imageSize=\(image.size); "
                + "displayedSize=\(displayedSize)",
            named: "settled Ride orientation metadata"
        )
        attachScreenshot(of: app, named: "settled Ride native screenshot", screenshot: screenshot)
        XCTAssertEqual(displayedSize.width > displayedSize.height, landscape)
    }

    func testVescEssentialRideControlsRemainVisibleWithoutScrollingAtAccessibilityDynamicType() throws {
        try assertEssentialRideControlsRemainVisibleWithoutScrolling(for: .vesc)
    }

    func testVescEssentialRideControlsRemainVisibleWithoutScrollingInLandscape() throws {
        try assertEssentialRideControlsRemainVisibleWithoutScrolling(for: .vesc)
    }

    func testVescEssentialRideControlsRemainVisibleWithoutScrollingInLandscapeAtExtraExtraExtraLargeType() throws {
        try assertEssentialRideControlsRemainVisibleWithoutScrolling(for: .vesc)
    }

    func testVescEssentialRideControlsRemainVisibleWithoutScrollingInLandscapeAtAccessibilityDynamicType() throws {
        try assertEssentialRideControlsRemainVisibleWithoutScrolling(for: .vesc)
    }

    func testEucEssentialRideControlsRemainVisibleWithoutScrolling() throws {
        try assertEssentialRideControlsRemainVisibleWithoutScrolling(for: .euc)
    }

    func testEucEssentialRideControlsRemainVisibleWithoutScrollingAtAccessibilityDynamicType() throws {
        try assertEssentialRideControlsRemainVisibleWithoutScrolling(for: .euc)
    }

    func testEucEssentialRideControlsRemainVisibleWithoutScrollingInLandscape() throws {
        try assertEssentialRideControlsRemainVisibleWithoutScrolling(for: .euc)
    }

    func testEucEssentialRideControlsRemainVisibleWithoutScrollingInLandscapeAtExtraExtraExtraLargeType() throws {
        try assertEssentialRideControlsRemainVisibleWithoutScrolling(for: .euc)
    }

    func testEucEssentialRideControlsRemainVisibleWithoutScrollingInLandscapeAtAccessibilityDynamicType() throws {
        try assertEssentialRideControlsRemainVisibleWithoutScrolling(for: .euc)
    }

    func testEucLightingBrightnessSliderCommitsTypedWriteAtAccessibilityDynamicType() throws {
        XCTAssertTrue(pairAvailableDevice(.euc))
        requireElement(app.any("dashboard.screen.eucRide"), timeout: 20)
        defer { disconnectIfConnected() }
        let screen = openAndRequireScreen(
            tab: "lighting", title: "Lighting", screenIdentifier: "dashboard.screen.lighting"
        )
        let slider = requireElement(app.sliders["lighting.brightness"], app.debugDescription)
        waitFor(NSPredicate(format: "enabled == true"), on: slider, app.debugDescription)
        // The enabled color wheel owns center drags. Scroll through the padded edge, outside its controls.
        scrollElementFrameIntoViewport(
            slider, in: screen, maxScrolls: 12, requiresFullVisibility: true, horizontalFraction: 0.08)
        XCTAssertEqual(slider.elementType, .slider)
        XCTAssertEqual(slider.label, "Brightness")
        XCTAssertTrue(slider.isEnabled)
        XCTAssertTrue(slider.isHittable)
        XCTAssertTrue(app.windows.firstMatch.frame.insetBy(dx: -2, dy: -2).contains(slider.frame))
        let before = slider.value as? String
        slider.adjust(toNormalizedSliderPosition: 0.25)
        let spoken = try XCTUnwrap(slider.value as? String)
        XCTAssertNotEqual(spoken, before)
        XCTAssertTrue(spoken.hasSuffix("percent"), spoken)
        let percentage = try XCTUnwrap(UInt8(spoken.split(separator: " ").first ?? ""))
        XCTAssertGreaterThan(percentage, 0)
        XCTAssertLessThan(percentage, 100)
        let expectedPayload = "7e0401" + String(format: "%02x", percentage) + "ff00ff00ef"
        waitFor(
            NSPredicate(
                format: "value CONTAINS %@ AND value CONTAINS %@ AND value CONTAINS %@ AND value CONTAINS %@",
                "requested=\(percentage);written=\(percentage);writes=1;", "payload=\(expectedPayload);",
                "channel=\((UInt64(0xfff3) << 32) | 0x0000_1000);", "mode=without-response"
            ),
            on: app.any("lighting.header"),
            app.debugDescription
        )
        XCTAssertFalse(app.any("lighting.control-error").exists)
        attachScreenshot(of: app, named: "connected Lighting native brightness and Rust write receipt")
    }

    func testEucLightingRouteUsesProductionControls() throws {
        guard requireConnectedRide(for: .euc) != nil else { return }
        defer { disconnectIfConnected() }

        openAndRequireScreen(tab: "lighting", title: "Lighting", screenIdentifier: "dashboard.screen.lighting")
        for identifier in [
            "lighting.header",
            "lighting.control-page",
            "lighting.power",
            "lighting.custom-color",
            "lighting.brightness",
            "lighting.accessory-details",
        ] {
            requireElement(app.any(identifier), "Missing live Lighting control: \(identifier)")
        }
        XCTAssertTrue(
            app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "MELK-OC21")).firstMatch.exists)
        XCTAssertFalse(app.buttons["lighting.choose-accessory"].exists)
        XCTAssertTrue(app.switches["lighting.power"].isEnabled)
        let power = app.switches["lighting.power"]
        let initialPower = power.value as? String
        power.tap()
        XCTAssertNotEqual(power.value as? String, initialPower)
        power.tap()
        XCTAssertEqual(power.value as? String, initialPower)
        XCTAssertEqual(app.sliders["lighting.brightness"].label, "Brightness")
        XCTAssertTrue(app.sliders["lighting.brightness"].isEnabled)
        let white = app.buttons["lighting.swatch.white"]
        XCTAssertTrue(white.waitForExistence(timeout: 5), app.debugDescription)
        white.tap()
        XCTAssertTrue(white.isSelected, "White must use the exact neutral swatch channels")
        let customColor = app.buttons["lighting.custom-color"]
        XCTAssertTrue(customColor.exists)
        customColor.tap()
        let colorWheel = app.descendants(matching: .any)["lighting.color-wheel"]
        XCTAssertTrue(colorWheel.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(app.descendants(matching: .any)["lighting.command-evidence"].exists)
        XCTAssertTrue(app.textFields["lighting.preset.name"].exists)
        XCTAssertTrue(app.buttons["lighting.preset.save"].exists)

        app.buttons["lighting.control-page"].tap()
        app.buttons["Effects"].tap()
        XCTAssertTrue(app.buttons["lighting.effect-family"].waitForExistence(timeout: 5))
        app.buttons["lighting.effect-family"].tap()
        app.buttons["Water"].tap()
        XCTAssertTrue(
            app.buttons["lighting.pattern"].label.contains("Choose pattern"),
            "Changing the pattern family must not send an effect command")
        app.buttons["lighting.pattern"].tap()
        let effect = app.buttons.matching(identifier: "lighting.effect.1").firstMatch
        if !effect.isHittable { app.swipeUp() }
        XCTAssertTrue(effect.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(effect.isEnabled)
        XCTAssertFalse(effect.isSelected, "Solid playback must not mark a pattern as selected")
        effect.tap()
        XCTAssertTrue(app.buttons["lighting.pattern"].label.contains("Magic Forward"))
        XCTAssertTrue(app.descendants(matching: .any)["lighting.effect-speed"].isEnabled)
        XCTAssertFalse(
            app.descendants(matching: .any)["lighting.illustrative-strip"].exists,
            "An effect must not show the previous solid color as its palette")
        app.buttons["lighting.control-page"].tap()
        app.buttons["Music"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["lighting.music-sensitivity"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.descendants(matching: .any)["lighting.music-sensitivity"].isEnabled)
        XCTAssertFalse(
            app.descendants(matching: .any)["lighting.illustrative-strip"].exists,
            "Music mode must not show the previous solid color as its palette")
        XCTAssertTrue(app.descendants(matching: .any)["lighting.schedule"].exists)
        XCTAssertFalse(app.descendants(matching: .any)["melk.validation"].exists)
    }

    private func assertEssentialRideControlsRemainVisibleWithoutScrolling(
        for family: ConnectedDeviceFamily,
        beforeDisconnect: ((XCUIElement) throws -> Void)? = nil
    ) throws {
        guard let screen = requireConnectedRide(for: family) else { return }
        defer { disconnectIfConnected() }

        if family == .euc {
            // A fresh Simulator can request location when the ride starts. The
            // system prompt belongs to SpringBoard and ignores CutOut's text-size override.
            let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
            dismissLocationPromptIfNeeded(in: springboard, timeout: 5)
            XCTAssertFalse(springboard.alerts.firstMatch.exists, "A system alert still obscures the Ride audit")
            app.activate()
            XCTAssertTrue(app.wait(for: .runningForeground, timeout: 5))
        }
        assertRideWindowHasSettled(screen, landscape: isLandscapeTest)
        assertRideTextSizeReadback(screen, systemCategory: rideTextSizeCategory)
        let windowFrame = app.windows.firstMatch.frame
        for identifier in ["ride.hero.speed", "ride.hero.status", "dashboard.disconnect"] {
            let element = requireHittable(app.any(identifier), "Missing essential Ride control: \(identifier)")
            XCTAssertTrue(
                windowFrame.insetBy(dx: -2, dy: -2).contains(element.frame),
                "Essential Ride control is clipped by the viewport: \(identifier) \(element.frame)"
            )
            if identifier == "dashboard.disconnect" {
                assertMinimumControlDimension(element.frame.height)
            }
        }
        XCTAssertTrue(screen.exists)
        XCTAssertEqual(screen.scrollViews.count, 0)
        let metricLabels =
            family == .euc
            ? eucRideMetricLabels
            : ["voltage", "motor current", "board angle", "controller"]
        let mainMetricLabels =
            rideTextSizeCategory == "UICTContentSizeCategoryAccessibilityXXXL"
            ? Array(metricLabels.prefix(1)) : metricLabels
        let viewport = unobscuredFrame(in: screen, above: app.tabBars.firstMatch)
        for label in mainMetricLabels {
            let metric = requireHittable(screen.byLabel(label), "Missing Ride metric: \(label)")
            XCTAssertLessThanOrEqual(
                metric.frame.height, 112,
                "Ride metric row should not consume unused instrument-panel height: \(label)"
            )
            XCTAssertTrue(
                viewport.insetBy(dx: -2, dy: -2).contains(metric.frame),
                "Ride metric is clipped: \(label) \(metric.frame)")
        }
        XCTAssertTrue(navigationTab("ride", title: "Ride").isHittable, app.debugDescription)
        for identifier in ["dashboard.nav.ride", "dashboard.nav.map", "dashboard.nav.more"] {
            let id = String(identifier.dropFirst("dashboard.nav.".count))
            let tab = navigationTab(id, title: id.capitalized)
            XCTAssertTrue(tab.isHittable)
            XCTAssertTrue(
                windowFrame.insetBy(dx: -2, dy: -2).contains(tab.frame),
                "Ride tab is clipped by the viewport: \(identifier) \(tab.frame)"
            )
        }
        try performTextClippingAudit(named: "\(family.name)-ride")
        attachScreenshot(of: app, named: "\(family.name) ride controls")
        if rideTextSizeCategory == "UICTContentSizeCategoryAccessibilityXXXL" {
            assertAccessibleRideReadings(family == .euc ? Self.eucDetailMetricLabels : metricLabels)
        }
        try beforeDisconnect?(screen)
    }

    func testStandardEskateFixtureKeepsUnknownGeometryAndRestoresUserType() throws {
        let (use, choice, energy) = try launchStandardEskateRide()
        XCTAssertEqual(energy.label, "Pack voltage")
        XCTAssertTrue((energy.value as? String ?? "").contains("49.8"))
        XCTAssertEqual(app.buttons.matching(identifier: "dashboard.disconnect").count, 1)
        let speed = app.descendants(matching: .any)["ride.hero.speed"]
        XCTAssertTrue(speed.exists)
        XCTAssertTrue((speed.value as? String ?? "").localizedCaseInsensitiveContains("unavailable"))
        XCTAssertFalse(app.descendants(matching: .any)["euc.ride.headroom"].exists)
        let window = app.windows.firstMatch.frame
        let trip = app.descendants(matching: .any)["vesc.ride.tripDistance"]
        let duration = app.descendants(matching: .any)["vesc.ride.rideDuration"]
        let motor = app.descendants(matching: .any)["vesc.ride.motorTemperature"]
        for reading in [trip, duration, motor] {
            XCTAssertTrue(reading.exists, "Missing approved Ride reading: \(reading.identifier)")
            XCTAssertTrue(reading.isHittable)
        }
        // The approved face puts speed and pack voltage above the divided summary,
        // rather than centering speed in a mostly empty screen.
        XCTAssertLessThan(speed.frame.midY, window.minY + window.height * 0.4)
        XCTAssertLessThan(energy.frame.midY, window.minY + window.height * 0.62)
        XCTAssertLessThan(speed.frame.maxY, energy.frame.minY)
        XCTAssertLessThan(energy.frame.maxY, trip.frame.minY)
        XCTAssertLessThan(trip.frame.maxY, motor.frame.minY)
        XCTAssertLessThan(motor.frame.maxY, app.tabBars.firstMatch.frame.minY)
        XCTAssertTrue(app.buttons["vesc.drivetrain.open"].isHittable)
        try performTextClippingAudit(named: "standard-eskate-ride")
        energy.tap()
        let detail = app.descendants(matching: .any)["ride.readings.detail"]
        XCTAssertTrue(detail.waitForExistence(timeout: 5))
        for label in ["Pack voltage", "battery current", "motor current", "Controller", "Motor", "Trip", "Ride time"] {
            XCTAssertTrue(
                detail.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label))
                    .firstMatch.exists, "Missing measured reading: \(label)")
        }
        XCTAssertFalse(detail.staticTexts["board angle"].exists)
        app.buttons["ride.readings.done"].tap()
        attachScreenshot(of: app, named: "Standard e-skate without drivetrain geometry")
        app.buttons["dashboard.disconnect"].tap()
        app.terminate()
        // Keep the same fixture database to verify that the Rust-owned user association restores.
        app.launch()
        // Existing selected-device restoration reconnects directly; no second manual pairing is needed.
        XCTAssertTrue(energy.waitForExistence(timeout: 10), app.debugDescription)
        XCTAssertFalse(use.exists)
        XCTAssertFalse(choice.exists)
        XCTAssertEqual(energy.label, "Pack voltage")
    }

    func testMusicPlayerPausedStandardEskateRideKeepsControlsReachableInLandscape() throws {
        executionTimeAllowance = 360
        XCUIDevice.shared.orientation = .portrait
        defer { XCUIDevice.shared.orientation = .portrait }
        let (_, _, energy) = try launchStandardEskateRide(pausedMusic: true)
        XCTAssertEqual(energy.label, "Pack voltage")
        let speed = app.descendants(matching: .any)["ride.hero.speed"]
        XCTAssertTrue((speed.value as? String ?? "").localizedCaseInsensitiveContains("unavailable"))
        XCTAssertFalse(app.descendants(matching: .any)["euc.ride.headroom"].exists)

        XCUIDevice.shared.orientation = .landscapeLeft
        assertStandardEskateLandscapeGeometry(playerIsHidden: false)
        let player = app.any("music.compact-player")
        player.buttons["Play"].tap()
        tapWhenExists(player.buttons["Pause"], app.debugDescription)
        requireElement(player.buttons["Play"], app.debugDescription)
        player.buttons["Next track"].tap()
        waitFor(
            NSPredicate(format: "value CONTAINS %@", "Everything In Its Right Place 2"),
            on: app.buttons["music.expand"],
            app.debugDescription
        )

        energy.tap()
        let readings = requireElement(app.any("ride.readings.detail"), app.debugDescription)
        assertReachableSheetDone("ride.readings.done").tap()
        requireDisappears(readings, app.debugDescription)
        app.buttons["vesc.drivetrain.open"].tap()
        let editor = requireElement(app.any("vesc.drivetrain.editor"), app.debugDescription)
        assertReachableSheetDone("vesc.drivetrain.done").tap()
        requireDisappears(editor, app.debugDescription)

        app.buttons["music.expand"].tap()
        requireElement(app.buttons["music.done"], app.debugDescription)
        let hide = app.buttons["music.hide"]
        scrollElementFrameIntoViewport(hide, in: app, maxScrolls: 8)
        hide.tap()
        assertStandardEskateLandscapeGeometry(playerIsHidden: true)
        energy.tap()
        requireElement(readings, app.debugDescription)
        assertReachableSheetDone("ride.readings.done").tap()
        requireDisappears(readings, app.debugDescription)

        openMoreItem("music.restore")
        tapNavigationTab("ride", title: "Ride")
        assertStandardEskateLandscapeGeometry(playerIsHidden: false)
        app.buttons["dashboard.disconnect"].tap()
        requireElement(app.any("device-picker.screen"), timeout: 10)
    }

    private func assertStandardEskateLandscapeGeometry(playerIsHidden: Bool) {
        let window = app.windows.firstMatch
        let ride = app.descendants(matching: .any)["dashboard.screen.vescRide"]
        let player = app.descendants(matching: .any)["music.compact-player"]
        let tabs = app.tabBars.firstMatch
        assertRideWindowHasSettled(ride, landscape: true)
        var readinessEvaluations: [String] = []
        let settled = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in
                let started = ProcessInfo.processInfo.systemUptime
                var condition = "route, tabs and player presence ready"
                defer {
                    let elapsed = ProcessInfo.processInfo.systemUptime - started
                    readinessEvaluations.append("elapsed=\(elapsed)s; \(condition)")
                }
                guard ride.exists else {
                    condition = "dashboard.screen.vescRide does not exist"
                    return false
                }
                guard tabs.exists else {
                    condition = "TabBar does not exist"
                    return false
                }
                let playerExists = player.exists
                guard playerIsHidden ? !playerExists : playerExists else {
                    condition = "player hidden=\(playerIsHidden), exists=\(playerExists)"
                    return false
                }
                return true
            }, object: app
        )
        let settledResult = XCTWaiter.wait(for: [settled], timeout: 5)
        let diagnostic = XCTAttachment(string: readinessEvaluations.joined(separator: "\n"))
        diagnostic.name = "standard-eskate-landscape-readiness-player-\(playerIsHidden ? "hidden" : "shown")"
        diagnostic.lifetime = .keepAlways
        add(diagnostic)
        XCTAssertEqual(
            settledResult, .completed,
            "Latest readiness evaluation: \(readinessEvaluations.last ?? "not evaluated"). \(app.debugDescription)"
        )

        let windowFrame = window.frame
        XCTAssertLessThanOrEqual(windowFrame.height, 500, "Use a short phone landscape viewport")
        let rideFrame = ride.frame
        let tabFrame = tabs.frame
        let playerFrame = playerIsHidden ? nil : player.frame
        if let playerFrame {
            XCTAssertTrue(windowFrame.contains(playerFrame), app.debugDescription)
            XCTAssertLessThanOrEqual(playerFrame.maxY, tabFrame.minY + 2, app.debugDescription)
        }
        let obstructionFrame = playerFrame ?? tabFrame
        let viewport = CGRect(
            x: rideFrame.minX, y: rideFrame.minY, width: rideFrame.width,
            height: max(0, min(rideFrame.maxY, obstructionFrame.minY) - rideFrame.minY)
        )
        let controls = [
            app.buttons["ride.readings.open"], app.buttons["vesc.drivetrain.open"], app.buttons["dashboard.disconnect"],
        ]
        let identifiers = [
            "ride.hero.speed", "ride.hero.status", "vesc.ride.tripDistance", "vesc.ride.rideDuration",
            "vesc.ride.batteryCurrent", "vesc.ride.controller", "vesc.ride.motorTemperature",
        ]
        let content = controls + identifiers.map { ride.descendants(matching: .any)[$0] }
        let contentIdentifiers = ["ride.readings.open", "vesc.drivetrain.open", "dashboard.disconnect"] + identifiers
        XCTAssertEqual(app.buttons.matching(identifier: "dashboard.disconnect").count, 1)
        XCTAssertEqual(ride.scrollViews.count, 0, app.debugDescription)
        for (index, entry) in zip(contentIdentifiers, content).enumerated() {
            let (identifier, element) = entry
            XCTAssertTrue(element.exists, "Missing \(identifier): \(app.debugDescription)")
            XCTAssertTrue(element.isHittable, "Unreachable \(identifier): \(app.debugDescription)")
            let frame = element.frame
            XCTAssertTrue(
                viewport.insetBy(dx: -2, dy: -2).contains(frame),
                "Clipped \(identifier): \(frame), viewport=\(viewport)"
            )
            if index < controls.count {
                assertMinimumControlDimension(frame.width)
                assertMinimumControlDimension(frame.height)
            }
        }
        if let playerFrame {
            let musicControls = [app.buttons["music.expand"], player.buttons["Play"], player.buttons["Next track"]]
            let musicFrames = musicControls.map { $0.frame }
            for (index, control) in musicControls.enumerated() {
                XCTAssertTrue(control.isHittable, app.debugDescription)
                let frame = musicFrames[index]
                assertMinimumControlDimension(frame.width)
                assertMinimumControlDimension(frame.height)
                XCTAssertTrue(playerFrame.insetBy(dx: -2, dy: -2).contains(frame), app.debugDescription)
                for otherFrame in musicFrames.dropFirst(index + 1) {
                    XCTAssertFalse(frame.intersects(otherFrame), app.debugDescription)
                }
            }
        }
        let screenshot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        screenshot.name = "standard-eskate-landscape-player-\(playerIsHidden ? "hidden" : "shown")"
        screenshot.lifetime = .keepAlways
        add(screenshot)
    }

    func testMorePhoneSettingsReturnsFromDrivePreviewToRideDisplay() throws {
        _ = try launchStandardEskateRide()
        let more = openAndRequireScreen(tab: "more", title: "More", screenIdentifier: "more.screen")
        let phone = app.buttons["more.phone-settings"]
        scrollElementFrameIntoViewport(phone, in: more, maxScrolls: 8)
        phone.tap()
        tapWhenExists(app.any("setup.ride-display"))
        let settings = requireElement(app.any("ride.display.settings"))
        let preview = app.buttons["ride.display.preview-ride"]
        scrollElementFrameIntoViewport(preview, in: settings, maxScrolls: 8)
        preview.tap()
        tapWhenExists(app.buttons["ride.display.close-preview"])
        requireElement(settings)
        requireElement(preview)
    }

    func testTuneRideDisplayPreviewShowsSelectedLiveRideWithoutDriveBalanceMarker() throws {
        _ = try launchStandardEskateRide()
        let tune = openAndRequireScreen(tab: "tune", title: "Tune", screenIdentifier: "settings.screen.tune")
        let rideDisplay = requireElement(app.any("tune.open-ride-display"), app.debugDescription)
        scrollElementFrameIntoViewport(rideDisplay, in: tune, maxScrolls: 8)
        XCTAssertTrue(rideDisplay.label.contains("Horizon · Power flow"), rideDisplay.label)
        XCTAssertFalse(rideDisplay.label.lowercased().contains("marker"), rideDisplay.label)
        rideDisplay.tap()

        let settings = requireElement(app.any("ride.display.settings"), app.debugDescription)
        let preview = requireElement(app.buttons["ride.display.preview-ride"], app.debugDescription)
        scrollElementFrameIntoViewport(preview, in: settings, maxScrolls: 8)
        preview.tap()

        requireElement(app.any("dashboard.screen.vescRide"), app.debugDescription)
        let closePreview = requireElement(app.buttons["ride.display.close-preview"], app.debugDescription)
        XCTAssertFalse(app.buttons["vesc.drivetrain.open"].exists, app.debugDescription)
        closePreview.tap()

        requireElement(settings, app.debugDescription)
        requireElement(preview, app.debugDescription)
    }

    func testStandardVescVehicleTypeRemainsEditableFromTuneAndRestoresItsNewChoice() throws {
        let (_, _, energy) = try launchStandardEskateRide()
        let tune = openAndRequireScreen(tab: "tune", title: "Tune", screenIdentifier: "settings.screen.tune")
        let edit = requireElement(app.buttons["device.type.edit"], app.debugDescription)
        scrollElementFrameIntoViewport(edit, in: tune, maxScrolls: 6)
        edit.tap()
        let chooser = requireElement(app.any("device.type.selection"), app.debugDescription)
        XCTAssertTrue(app.buttons["device.type.choice.eskate"].isSelected)
        let ebike = app.buttons["device.type.choice.ebike"]
        scrollElementFrameIntoViewport(ebike, in: chooser, maxScrolls: 6)
        let ebikeLabel = ebike.label
        ebike.tap()
        requireDisappears(chooser, app.debugDescription)
        waitFor(NSPredicate(format: "label CONTAINS %@", ebikeLabel), on: edit, app.debugDescription)
        edit.tap()
        requireElement(chooser, app.debugDescription)
        XCTAssertTrue(ebike.isSelected)
        scrollElementFrameIntoViewport(ebike, in: chooser, maxScrolls: 6)
        ebike.tap()
        requireDisappears(chooser, app.debugDescription)

        let drivetrain = app.buttons["vesc.drivetrain.open"]
        XCTAssertTrue(drivetrain.exists, "Changing the vehicle type must preserve drivetrain editing")
        scrollElementFrameIntoViewport(drivetrain, in: tune, maxScrolls: 6)
        drivetrain.tap()
        let drivetrainEditor = requireElement(app.any("vesc.drivetrain.editor"), app.debugDescription)
        app.buttons["vesc.drivetrain.done"].tap()
        requireDisappears(drivetrainEditor, app.debugDescription)
        tapNavigationTab("ride", title: "Ride")
        app.buttons["dashboard.disconnect"].tap()
        app.terminate()
        // Reuse the fixture database to read the edited association after relaunch.
        app.launch()
        requireElement(energy, timeout: 10, app.debugDescription)
        XCTAssertFalse(chooser.exists)
        tapNavigationTab("tune", title: "Tune")
        requireElement(edit, app.debugDescription)
        scrollElementFrameIntoViewport(edit, in: tune, maxScrolls: 6)
        XCTAssertTrue(edit.label.contains(ebikeLabel), app.debugDescription)
        edit.tap()
        requireElement(chooser, app.debugDescription)
        XCTAssertTrue(ebike.isSelected)
    }

    func testStandardEskateDrivetrainFormValidatesAndRestoresFractionalReduction() throws {
        executionTimeAllowance = 300
        let (_, choice, energy) = try launchStandardEskateRide()
        app.buttons["vesc.drivetrain.open"].tap()
        let editor = requireElement(app.any("vesc.drivetrain.editor"), app.debugDescription)
        let save = app.buttons["vesc.drivetrain.save"]
        waitFor(NSPredicate(format: "enabled == true"), on: save)
        save.tap()
        requireElement(app.staticTexts["vesc.drivetrain.wheel-diameter.error"])
        for (identifier, value) in [
            ("wheel-diameter", "90"), ("motor-pole-pairs", "7"), ("reduction", "2.5"),
        ] {
            let field = app.textFields["vesc.drivetrain.\(identifier)"]
            XCTAssertTrue(field.exists)
            field.tap()
            field.typeText(value)
        }
        scrollElementFrameIntoViewport(
            save, in: editor, maxScrolls: 8,
            occludedBy: app.keyboards.firstMatch.exists ? app.keyboards.firstMatch : nil
        )
        save.tap()
        requireDisappears(editor, app.debugDescription)
        let speed = app.any("ride.hero.speed")
        waitFor(
            NSPredicate(format: "value BEGINSWITH %@", "6.0, mph, available,"),
            on: speed,
            "Expected the speed calculated from 90 mm / 7 pole pairs / 2.5 reduction. \(String(describing: speed.value))"
        )
        let before = speed.value as? String
        attachScreenshot(of: app, named: "Standard e-skate with saved fractional drivetrain")
        app.buttons["dashboard.disconnect"].tap()
        app.terminate()
        app.launch()
        requireElement(energy, timeout: 10, app.debugDescription)
        XCTAssertFalse(choice.exists)
        waitFor(NSPredicate(format: "value == %@", before ?? ""), on: speed, app.debugDescription)
        XCTAssertFalse(app.buttons["vesc.drivetrain.open"].exists)

        tapNavigationTab("tune", title: "Tune")
        let edit = app.buttons["vesc.drivetrain.open"]
        guard edit.waitForExistence(timeout: 5) else {
            XCTFail("Configured geometry must remain editable after fresh speed arrives")
            return
        }
        edit.tap()
        requireElement(editor, app.debugDescription)
        waitFor(NSPredicate(format: "enabled == true"), on: save)
        let reduction = app.textFields["vesc.drivetrain.reduction"]
        XCTAssertEqual(reduction.value as? String, "2.5")
        reduction.tap()
        reduction.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 3) + "3")
        scrollElementFrameIntoViewport(
            save, in: editor, maxScrolls: 8,
            occludedBy: app.keyboards.firstMatch.exists ? app.keyboards.firstMatch : nil
        )
        save.tap()
        requireDisappears(editor, app.debugDescription)
        tapNavigationTab("ride", title: "Ride")
        waitFor(NSPredicate(format: "value BEGINSWITH %@", "5.0, mph, available,"), on: speed, app.debugDescription)
    }

    func testStandardEskateRidePreservesReadingsAtAccessibilityDynamicType() throws {
        let (_, _, energy) = try launchStandardEskateRide(textSize: "UICTContentSizeCategoryAccessibilityXXXL")
        let window = app.windows.firstMatch.frame
        for identifier in [
            "ride.hero.speed", "vesc.ride.tripDistance", "vesc.ride.rideDuration", "dashboard.disconnect",
        ] {
            let reading = app.any(identifier)
            XCTAssertTrue(reading.exists)
            XCTAssertTrue(reading.isHittable, "Clipped Ride element: \(identifier)")
            XCTAssertTrue(window.insetBy(dx: -2, dy: -2).contains(reading.frame))
        }
        try performTextClippingAudit(named: "standard-eskate-ride-accessibility-text")
        attachScreenshot(of: app, named: "Standard e-skate at largest accessibility text")
        energy.tap()
        let detail = requireElement(app.any("ride.readings.detail"))
        for label in ["Pack voltage", "battery current", "motor current", "Controller", "Motor", "Trip", "Ride time"] {
            XCTAssertTrue(detail.byLabel(label).exists, "Missing accessible reading: \(label)")
        }
    }

    private func launchStandardEskateRide(
        textSize: String = "UICTContentSizeCategoryL", pausedMusic: Bool = false
    ) throws -> (
        XCUIElement, XCUIElement, XCUIElement
    ) {
        #if !targetEnvironment(simulator)
            throw XCTSkip("The e-skate presentation fixture is restricted to Simulator")
        #endif
        app.terminate()
        app.launchArguments = [
            "-CUTOUT_UI_TEST_FIXTURE", "eskate",
            "-UIPreferredContentSizeCategoryName", textSize,
            "-io.cutout.music.monitoring.enabled", pausedMusic ? "YES" : "NO",
            "-CUTOUT_UI_TEST_MUSIC", pausedMusic ? "paused" : "silent",
        ]
        if pausedMusic {
            app.launchArguments += [
                "-io.cutout.music.provider.selected", "apple_music",
                "-io.cutout.music.compact-player.hidden", "NO",
            ]
        }
        app.launchEnvironment = [
            "CUTOUT_UI_TEST_FIXTURE": "eskate",
            "CUTOUT_UI_TEST_RIDE_DATABASE_ID": UUID().uuidString,
        ]
        app.launch()
        let use = tapWhenExists(
            app.buttons["device-picker.use.ui-test-standard-vesc-eskate"], timeout: 10, app.debugDescription
        )
        let choice = tapWhenExists(app.buttons["device.type.choice.eskate"], timeout: 10, app.debugDescription)
        let energy = requireElement(app.buttons["ride.readings.open"], timeout: 10, app.debugDescription)
        return (use, choice, energy)
    }

    func testEucAccessibleReadingsPreserveAvailableSecondaryValuesAtAccessibilityDynamicType() throws {
        try assertAvailableSecondaryRideReadings(
            for: .euc,
            expected: [
                ("Battery", "64 and %"),
                ("Time to full", "2 min and Estimated"),
                ("pack", "82.0 and V"),
                ("power", "0.16, kW, and charging input"),
                ("thermal", "31, °C, and ESC 31 °C"),
                ("limp-home", "14.2, mi, and Estimated"),
                ("GPS speed", "6.7, mph, and fresh GPS"),
            ]
        )
    }

    func testVescAccessibleReadingsPreserveAvailableSecondaryValuesAtAccessibilityDynamicType() throws {
        try assertAvailableSecondaryRideReadings(
            for: .vesc,
            expected: [
                ("voltage", "50.4, V, and battery 72% · current 12.0 A"),
                ("motor current", "5.0, A, and phase current"),
                ("board angle", "1.5, °, and nose up"),
                ("controller", "32.0, °C, and motor 28.0 °C"),
            ],
            footpad: "both pressed"
        )
    }

    private func assertAvailableSecondaryRideReadings(
        for family: ConnectedDeviceFamily,
        expected: [(String, String)],
        footpad: String? = nil
    ) throws {
        guard let screen = requireConnectedRide(for: family) else { return }
        defer { disconnectIfConnected() }
        assertRideWindowHasSettled(screen, landscape: false)
        assertRideTextSizeReadback(screen, systemCategory: rideTextSizeCategory)
        XCTAssertEqual(screen.scrollViews.count, 0)
        let open = requireHittable(app.buttons["ride.readings.open"])
        assertMinimumControlDimension(open.frame.height)
        open.tap()
        let detail = requireElement(app.any("ride.readings.detail"))
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "ride.readings.detail").count, 1)
        let scroll = detail.scrollViews.firstMatch
        XCTAssertTrue(scroll.exists)
        for (label, spokenValue) in expected {
            let metric = requireElement(detail.byLabel(label), "Missing available reading: \(label)")
            scrollElementFrameIntoViewport(metric, in: scroll, maxScrolls: 10, requiresFullVisibility: true)
            XCTAssertTrue(metric.isHittable, "Reading is unreachable: \(label)")
            XCTAssertTrue(
                scroll.frame.insetBy(dx: -2, dy: -2).contains(metric.frame),
                "Reading is clipped: \(label) \(metric.frame) inside \(scroll.frame)"
            )
            XCTAssertEqual(
                metric.value as? String, spokenValue, "Reading lost its exact value, unit, or detail: \(label)")
            attachScreenshot(of: app, named: "\(family.name) available Readings \(label)")
        }
        if let footpad {
            let contact = requireElement(detail.staticTexts[footpad])
            scrollElementFrameIntoViewport(contact, in: scroll, maxScrolls: 10, requiresFullVisibility: true)
            XCTAssertTrue(contact.isHittable)
            XCTAssertTrue(scroll.frame.insetBy(dx: -2, dy: -2).contains(contact.frame))
            XCTAssertEqual(contact.label, footpad)
        }
        attachText(detail.debugDescription, named: "\(family.name) available Readings accessibility hierarchy")
        let done = app.buttons["ride.readings.done"]
        XCTAssertTrue(done.isHittable)
        assertMinimumTouchTarget(done)
        done.tap()
        requireDisappears(detail)
        assertRideWindowHasSettled(screen, landscape: false)
        XCTAssertEqual(screen.scrollViews.count, 0)
        XCTAssertTrue(open.isHittable)
        XCTAssertTrue(app.windows.firstMatch.frame.insetBy(dx: -2, dy: -2).contains(open.frame))
    }

    func assertAccessibleRideReadings(_ labels: [String]) {
        let open = requireHittable(app.buttons["ride.readings.open"])
        assertMinimumControlDimension(open.frame.height)
        XCTAssertFalse((open.value as? String ?? "").isEmpty)
        open.tap()
        let detail = requireElement(app.any("ride.readings.detail"))
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "ride.readings.detail").count, 1)
        let scroll = detail.scrollViews.firstMatch
        XCTAssertTrue(scroll.exists)
        for label in labels {
            let metric = requireElement(detail.byLabel(label), "Missing secondary Ride reading: \(label)")
            scrollElementFrameIntoViewport(
                metric, in: scroll, maxScrolls: 8,
                requiresFullVisibility: metric.frame.height <= scroll.frame.height
            )
            XCTAssertFalse((metric.value as? String ?? "").isEmpty, "Reading must retain its spoken value: \(label)")
        }
        let done = app.buttons["ride.readings.done"]
        XCTAssertTrue(done.isHittable)
        assertMinimumControlDimension(done.frame.height)
        done.tap()
        requireDisappears(detail)
        XCTAssertTrue(open.isHittable)
    }
}
