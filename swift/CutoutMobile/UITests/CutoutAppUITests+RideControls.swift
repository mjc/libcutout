import UIKit
import XCTest

extension CutoutAppUITests {
    func testDisconnectKeepsSavedDeviceUntilExplicitForget() throws {
        let remove = try disconnectAndRequireSavedDevice()
        remove.tap()
        let confirm = app.buttons["garage.remove.confirm"]
        XCTAssertTrue(confirm.waitForExistence(timeout: 5))
        confirm.tap()
        XCTAssertTrue(app.descendants(matching: .any)["garage.screen"].waitForExistence(timeout: 5))
        XCTAssertFalse(
            app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "garage.edit.")).firstMatch.exists
        )
    }

    func
        testDisconnectKeepsSavedDeviceAccessibleWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        let remove = try disconnectAndRequireSavedDevice()
        try performVisibleLayoutAccessibilityAudit()
        remove.tap()
        let confirm = app.buttons["garage.remove.confirm"]
        XCTAssertTrue(confirm.waitForExistence(timeout: 5))
        confirm.tap()
        XCTAssertTrue(app.descendants(matching: .any)["garage.screen"].waitForExistence(timeout: 5))
    }

    private func disconnectAndRequireSavedDevice() throws -> XCUIElement {
        XCTAssertTrue(pairAvailableDevice(.vesc))

        let disconnect = app.buttons["dashboard.disconnect"]
        XCTAssertTrue(disconnect.waitForExistence(timeout: 5))
        XCTAssertEqual(disconnect.elementType, .button)
        XCTAssertTrue(disconnect.isHittable)
        if name.contains("Pseudolocalized") {
            XCTAssertFalse(disconnect.label.isEmpty)
            XCTAssertNotEqual(disconnect.label, "Disconnect")
        } else {
            XCTAssertEqual(disconnect.label, "Disconnect")
        }
        disconnect.tap()

        let picker = app.descendants(matching: .any)["device-picker.screen"]
        XCTAssertTrue(
            picker.waitForExistence(timeout: 5),
            "Disconnect did not return to the picker:\n\(app.debugDescription)"
        )
        XCTAssertFalse(app.buttons["device-picker.forget-saved-device"].exists)
        let garageButton = app.buttons["picker.garage"]
        scrollElementFrameIntoViewport(garageButton, in: picker, maxScrolls: 8)
        XCTAssertTrue(garageButton.waitForExistence(timeout: 5))
        garageButton.tap()
        let garage = app.descendants(matching: .any)["garage.screen"]
        XCTAssertTrue(garage.waitForExistence(timeout: 5))
        let edit = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "garage.edit.")).firstMatch
        XCTAssertTrue(edit.waitForExistence(timeout: 5))
        edit.tap()
        let detail = app.descendants(matching: .any)["garage.detail.screen"]
        XCTAssertTrue(detail.waitForExistence(timeout: 5))
        let remove = app.buttons["garage.detail.remove"]
        scrollElementFrameIntoViewport(remove, in: detail, maxScrolls: 8)
        XCTAssertTrue(remove.waitForExistence(timeout: 5))
        XCTAssertTrue(remove.isHittable)

        let dashboard = app.descendants(matching: .any).matching(
            NSPredicate(format: "identifier BEGINSWITH %@", "dashboard.screen.")
        ).firstMatch
        let reconnect = expectation(
            for: NSPredicate(format: "exists == 1"),
            evaluatedWith: dashboard
        )
        reconnect.isInverted = true
        wait(for: [reconnect], timeout: 2)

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
        let picker = app.descendants(matching: .any)["device-picker.screen"]
        let connectionStatus = app.descendants(matching: .any)["device-picker.connection-status"]

        XCTAssertTrue(pairAvailableDevice(family))

        let connecting = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label BEGINSWITH %@", "Connecting"),
            object: connectionStatus
        )
        XCTAssertEqual(
            XCTWaiter.wait(for: [connecting], timeout: 3),
            .completed,
            "Use for \(family.name) did not expose the Connecting state"
        )

        let ride = app.descendants(matching: .any)[family.screenIdentifier]
        XCTAssertFalse(ride.exists, "\(family.name) opened Ride before showing Connecting")
        try performVisibleLayoutAccessibilityAudit()
        assertFirstRideRouteMatches(family, timeout: 20)

        app.buttons["dashboard.disconnect"].tap()
        XCTAssertTrue(picker.waitForExistence(timeout: 5))
    }

    private func assertUseDisconnectCycles(for family: ConnectedDeviceFamily) {
        let picker = app.descendants(matching: .any)["device-picker.screen"]
        let ride = app.descendants(matching: .any)[family.screenIdentifier]
        let disconnect = app.buttons["dashboard.disconnect"]

        for cycle in 1...3 {
            XCTAssertTrue(
                pairAvailableDevice(family), "Cycle \(cycle) did not start from the native \(family.name) Use button")
            assertFirstRideRouteMatches(family, timeout: 20)
            XCTAssertTrue(ride.exists, "Cycle \(cycle) did not open the \(family.name) Ride screen")
            XCTAssertTrue(disconnect.waitForExistence(timeout: 5))
            XCTAssertEqual(disconnect.elementType, .button)

            disconnect.tap()
            XCTAssertTrue(picker.waitForExistence(timeout: 5), "Cycle \(cycle) did not return to the picker")
            XCTAssertFalse(ride.exists, "Cycle \(cycle) left the previous Ride screen visible")
        }
    }

    private func assertFirstRideRouteMatches(
        _ family: ConnectedDeviceFamily,
        timeout: TimeInterval
    ) {
        let firstRide = app.descendants(matching: .any).matching(
            NSPredicate(format: "identifier BEGINSWITH %@", "dashboard.screen.")
        ).firstMatch
        XCTAssertTrue(
            firstRide.waitForExistence(timeout: timeout),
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
        XCTAssertTrue(pairAvailableDevice(.euc))
        XCTAssertNotNil(connectedScreen(timeout: 20))
        defer { disconnectIfConnected() }
        tapNavigationTab("tune", title: "Tune")
        let tune = app.descendants(matching: .any)["settings.screen.tune"]
        XCTAssertTrue(tune.waitForExistence(timeout: 5))
        let alarms = app.buttons["settings.open-alarms"]
        for _ in 0..<8 where !alarms.isHittable { tune.swipeUp() }
        XCTAssertTrue(alarms.isHittable)
        alarms.tap()
        XCTAssertTrue(app.descendants(matching: .any)["settings.screen.alarms"].waitForExistence(timeout: 5))
        let back = app.navigationBars.buttons.firstMatch
        XCTAssertTrue(back.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(back.isHittable)
        assertMinimumControlDimension(back.frame.height)
        back.tap()
        XCTAssertTrue(tune.waitForExistence(timeout: 5))
        XCTAssertFalse(app.descendants(matching: .any)["settings.screen.alarms"].exists)
        XCTAssertTrue(navigationTab("ride", title: "Ride").isHittable)
    }

    func testEucLightingPresetNameKeepsKeyboardFocusUntilSubmission() throws {
        XCTAssertTrue(pairAvailableDevice(.euc))
        XCTAssertNotNil(connectedScreen(timeout: 20))
        defer { disconnectIfConnected() }
        tapNavigationTab("lighting", title: "Lighting")
        let lighting = app.descendants(matching: .any)["dashboard.screen.lighting"]
        XCTAssertTrue(lighting.waitForExistence(timeout: 5))
        let field = lighting.textFields.firstMatch
        for _ in 0..<8 where !field.isHittable { lighting.swipeUp() }
        XCTAssertTrue(field.isHittable)
        field.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), app.debugDescription)
        field.typeText("Evening ride")
        XCTAssertEqual(field.value as? String, "Evening ride")
        XCTAssertTrue(app.keyboards.firstMatch.exists)
        field.typeText("\n")
        let dismissed = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in !self.app.keyboards.firstMatch.exists }, object: nil
        )
        XCTAssertEqual(XCTWaiter.wait(for: [dismissed], timeout: 5), .completed)
        XCTAssertEqual(field.value as? String, "Evening ride")
    }

    func testEucTuneUsesOrdinaryGenericControlsWithoutInventedValues() throws {
        try assertEucTuneSettings()
    }

    func testEucTuneUsesOrdinaryGenericControlsAtAccessibilityDynamicType() throws {
        try assertEucTuneSettings()
    }

    private func assertEucTuneSettings() throws {
        XCTAssertTrue(pairAvailableDevice(.euc))
        guard connectedScreen(timeout: 20) != nil else {
            XCTFail("The deterministic EUC fixture did not open its Ride screen")
            return
        }
        defer { disconnectIfConnected() }
        tapNavigationTab("tune", title: "Tune")
        let screen = app.descendants(matching: .any)["settings.screen.tune"]
        XCTAssertTrue(screen.waitForExistence(timeout: 5))

        let turnOn = app.buttons["settings.on.highBeam"]
        let turnOff = app.buttons["settings.off.highBeam"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 5))
        XCTAssertTrue(turnOff.exists)
        XCTAssertTrue(app.staticTexts["Headlight"].exists)
        assertMinimumControlDimension(turnOn.frame.height)
        assertMinimumControlDimension(turnOff.frame.height)
        XCTAssertFalse(app.buttons["settings.apply.highBeam"].exists)
        let currentHighBeam = app.descendants(matching: .any)["settings.current.highBeam"]
        XCTAssertFalse(currentHighBeam.exists)
        for button in [turnOn, turnOff] {
            button.tap()
            let selected = XCTNSPredicateExpectation(predicate: NSPredicate(format: "selected == true"), object: button)
            XCTAssertEqual(XCTWaiter.wait(for: [selected], timeout: 5), .completed)
            XCTAssertEqual(button.value as? String, "Requested")
            XCTAssertFalse(app.staticTexts["settings.requested.highBeam"].exists)
            XCTAssertFalse(app.staticTexts["settings.status.highBeam"].exists)
            XCTAssertFalse(currentHighBeam.exists)
            XCTAssertFalse(app.staticTexts["settings.error.highBeam"].exists)
        }

        let brightness = app.steppers["settings.stepper.displayBrightness"]
        XCTAssertTrue(brightness.waitForExistence(timeout: 5))
        if brightness.isEnabled {
            for _ in 0..<8 where !brightness.isHittable { screen.swipeUp() }
            XCTAssertTrue(brightness.isHittable)
            XCTAssertFalse(app.buttons["settings.apply.displayBrightness"].exists)
            brightness.buttons.element(boundBy: 1).tap()
            XCTAssertTrue(app.staticTexts["settings.draft.displayBrightness"].exists)
            let draftValue = app.staticTexts["settings.draft.displayBrightness"].label
            let apply = app.buttons["settings.apply.displayBrightness"]
            XCTAssertTrue(apply.exists)
            for _ in 0..<4 where !apply.isHittable { screen.swipeUp() }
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
        for _ in 0..<8 where !turnOn.isHittable { screen.swipeDown() }
        for id in controls {
            let label = app.staticTexts["settings.control.\(id)"]
            for _ in 0..<12 where !label.isHittable { screen.swipeUp() }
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
        XCTAssertFalse(app.descendants(matching: .any)["settings.validationDisclosure"].exists)
        XCTAssertFalse(app.descendants(matching: .any)["settings.validationAuthorization"].exists)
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
        XCTAssertTrue(pairAvailableDevice(family))
        guard connectedScreen(timeout: 20) != nil else {
            XCTFail("The dynamic \(family.name) fixture did not open its Ride screen")
            return
        }
        defer { disconnectIfConnected() }

        let speed = app.descendants(matching: .any)["ride.hero.speed"]
        XCTAssertTrue(speed.waitForExistence(timeout: 5))
        let initialValue = try XCTUnwrap(speed.value as? String)
        let waitStarted = ContinuousClock.now
        let changed = XCTNSPredicateExpectation(
            predicate: NSPredicate { object, _ in
                guard let element = object as? XCUIElement,
                    let value = element.value as? String
                else { return false }
                return element.exists && value != initialValue
            },
            object: speed
        )

        XCTAssertEqual(XCTWaiter.wait(for: [changed], timeout: 3), .completed)
        let latency = waitStarted.duration(to: .now)
        XCTAssertLessThanOrEqual(latency, .seconds(3))
        XCTContext.runActivity(named: "Mounted Ride telemetry latency: \(latency)") { _ in }
        XCTAssertFalse(app.descendants(matching: .any)["device-picker.screen"].exists)
        XCTAssertFalse(app.descendants(matching: .any)["device-picker.capture"].exists)
    }

    func testFakeRustDeviceDemoDrivesProductionTabsAndDropout() throws {
        let picker = app.descendants(matching: .any)["device-picker.screen"]
        XCTAssertTrue(picker.waitForExistence(timeout: 10), app.debugDescription)
        let demoSection = app.descendants(matching: .any)["demo.picker.section"]
        scrollElementFrameIntoViewport(demoSection, in: picker, maxScrolls: 12)
        XCTAssertTrue(demoSection.waitForExistence(timeout: 5), app.debugDescription)
        let openDemo = demoSection.buttons["Try a demo"]
        XCTAssertTrue(openDemo.waitForExistence(timeout: 5), app.debugDescription)
        openDemo.tap()

        let demoProfiles = app.descendants(matching: .any)["demo.picker.profiles"]
        XCTAssertTrue(demoProfiles.waitForExistence(timeout: 5), app.debugDescription)
        let eucDemo = app.buttons["demo.picker.profile.euc"]
        scrollElementFrameIntoViewport(eucDemo, in: demoProfiles, maxScrolls: 12)
        XCTAssertTrue(eucDemo.waitForExistence(timeout: 5), app.debugDescription)
        eucDemo.tap()

        let rideScreen = app.descendants(matching: .any)["dashboard.screen.eucRide"]
        XCTAssertTrue(rideScreen.waitForExistence(timeout: 10), app.debugDescription)
        XCTAssertTrue(app.descendants(matching: .any)["demo.strip"].waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(app.descendants(matching: .any)["demo.badge"].exists, app.debugDescription)

        let demoStrip = app.descendants(matching: .any)["demo.strip"]
        let topNavigation = app.descendants(matching: .any)["dashboard.top.navigation"]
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
        let rideTab = navigationTab("ride", title: "Ride")
        XCTAssertTrue(rideTab.waitForExistence(timeout: 5), app.debugDescription)
        for label in ["Trip", "Power", "Efficiency", "Est. range"] {
            let metric = app.descendants(matching: .any)
                .matching(NSPredicate(format: "label == %@", label)).firstMatch
            XCTAssertTrue(metric.exists, "Missing Horizon summary metric: \(label)\n\(app.debugDescription)")
            XCTAssertGreaterThan(metric.frame.width, 0, "Metric has no usable frame: \(label)")
            XCTAssertGreaterThan(metric.frame.height, 0, "Metric has no usable frame: \(label)")
            XCTAssertLessThanOrEqual(
                metric.frame.maxY, rideTab.frame.minY,
                "Horizon summary metric \(label) is not fully above the Ride tab button.\n\(app.debugDescription)"
            )
        }

        let dropout = app.buttons["demo.dropout"]
        XCTAssertTrue(dropout.waitForExistence(timeout: 5), app.debugDescription)
        let parked = app.buttons["demo.parked"]
        let exitDemo = app.buttons["demo.exit"]
        func assertDemoControlsShareCompactRow() {
            guard app.frame.width >= 393 else { return }
            let controls = [parked, dropout, exitDemo]
            XCTAssertTrue(controls.allSatisfy(\.isHittable), app.debugDescription)
            let strip = app.descendants(matching: .any)["demo.strip"]
            let stripFrame = strip.frame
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

        tapNavigationTab("tune", title: "Tune")
        XCTAssertTrue(app.descendants(matching: .any)["settings.screen.tune"].waitForExistence(timeout: 5))

        XCTAssertTrue(exitDemo.waitForExistence(timeout: 5), app.debugDescription)
        exitDemo.tap()
        XCTAssertTrue(picker.waitForExistence(timeout: 10), app.debugDescription)
        XCTAssertFalse(app.descendants(matching: .any)["demo.strip"].exists)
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
                let restoration = XCTNSPredicateExpectation(
                    predicate: NSPredicate(format: "value == %@", original), object: restored
                )
                XCTAssertEqual(XCTWaiter.wait(for: [restoration], timeout: 5), .completed, settings.debugDescription)
            } catch {
                XCTFail("Could not restore the original Simulator Reduce Motion setting: \(error)")
            }
            settings.terminate()
            app.activate()
        }
        if original == "0" { tapReduceMotionToggle(in: reduceMotion, settings: settings) }
        let enabled = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "value == %@", "1"), object: reduceMotion
        )
        XCTAssertEqual(XCTWaiter.wait(for: [enabled], timeout: 5), .completed, settings.debugDescription)
        app.activate()

        try assertEssentialRideControlsRemainVisibleWithoutScrolling(for: .euc) { screen in
            let preferences = XCTNSPredicateExpectation(
                predicate: NSPredicate(
                    format: "value CONTAINS %@ AND value CONTAINS %@ AND value CONTAINS %@ AND value CONTAINS %@",
                    "reduceMotion=true", "systemReduceMotion=true", "contrast=increased", "systemContrast=true"
                ), object: screen
            )
            XCTAssertEqual(XCTWaiter.wait(for: [preferences], timeout: 5), .completed, self.app.debugDescription)
            self.tapNavigationTab("map", title: "Map")
            XCTAssertTrue(self.app.descendants(matching: .any)["ride-map.screen"].waitForExistence(timeout: 5))
            self.tapNavigationTab("tune", title: "Tune")
            XCTAssertTrue(self.app.descendants(matching: .any)["settings.screen.tune"].waitForExistence(timeout: 5))
            self.tapNavigationTab("more", title: "More")
            XCTAssertTrue(self.app.descendants(matching: .any)["more.screen"].waitForExistence(timeout: 5))
            self.tapNavigationTab("camera", title: "Camera")
            XCTAssertTrue(self.app.descendants(matching: .any)["camera.screen"].waitForExistence(timeout: 5))
            let back = self.app.buttons["dashboard.back"]
            XCTAssertTrue(back.waitForExistence(timeout: 5), self.app.debugDescription)
            XCTAssertTrue(back.isHittable, self.app.debugDescription)
            self.assertMinimumControlDimension(back.frame.width)
            self.assertMinimumControlDimension(back.frame.height)
            back.tap()
            XCTAssertTrue(self.app.descendants(matching: .any)["more.screen"].waitForExistence(timeout: 5))
            self.tapNavigationTab("ride", title: "Ride")
            XCTAssertTrue(screen.waitForExistence(timeout: 5), self.app.debugDescription)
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
            let pwm = screen.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
            XCTAssertTrue(pwm.waitForExistence(timeout: 5), app.debugDescription)
            XCTAssertTrue(pwm.isHittable)
            XCTAssertEqual(screen.scrollViews.count, 0)
            let height = pwm.frame.height
            let attachment = XCTAttachment(screenshot: app.screenshot())
            attachment.name = "\(family.name)-pwm-\(category)"
            attachment.lifetime = .keepAlways
            add(attachment)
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
        let settled = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in
                let frame = window.frame
                return frame.width > 0 && frame.height > 0
                    && (frame.width > frame.height) == landscape
                    && XCUIDevice.shared.orientation == (landscape ? .landscapeLeft : .portrait)
                    && screen.exists
            }, object: app
        )
        XCTAssertEqual(XCTWaiter.wait(for: [settled], timeout: 5), .completed, app.debugDescription)
        let windowFrame = window.frame
        XCTAssertTrue(windowFrame.insetBy(dx: -2, dy: -2).contains(screen.frame), app.debugDescription)
        let screenshot = XCUIScreen.main.screenshot()
        let image = screenshot.image
        let displayedSize = image.size
        let orientationProof = XCTAttachment(
            string: "device=\(XCUIDevice.shared.orientation.rawValue); window=\(windowFrame); "
                + "imageOrientation=\(image.imageOrientation.rawValue); imageSize=\(image.size); "
                + "displayedSize=\(displayedSize)"
        )
        orientationProof.name = "settled Ride orientation metadata"
        orientationProof.lifetime = .keepAlways
        add(orientationProof)
        let screenshotProof = XCTAttachment(screenshot: screenshot)
        screenshotProof.name = "settled Ride native screenshot"
        screenshotProof.lifetime = .keepAlways
        add(screenshotProof)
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
        XCTAssertTrue(app.descendants(matching: .any)["dashboard.screen.eucRide"].waitForExistence(timeout: 20))
        defer { disconnectIfConnected() }
        tapNavigationTab("lighting", title: "Lighting")
        let screen = app.descendants(matching: .any)["dashboard.screen.lighting"]
        XCTAssertTrue(screen.waitForExistence(timeout: 5), app.debugDescription)
        let slider = app.sliders["lighting.brightness"]
        XCTAssertTrue(slider.waitForExistence(timeout: 5), app.debugDescription)
        let enabled = XCTNSPredicateExpectation(predicate: NSPredicate(format: "enabled == true"), object: slider)
        XCTAssertEqual(XCTWaiter.wait(for: [enabled], timeout: 5), .completed, app.debugDescription)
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
        let receipt = app.descendants(matching: .any)["lighting.header"]
        let expectedPayload = "7e0401" + String(format: "%02x", percentage) + "ff00ff00ef"
        let written = XCTNSPredicateExpectation(
            predicate: NSPredicate(
                format: "value CONTAINS %@ AND value CONTAINS %@ AND value CONTAINS %@ AND value CONTAINS %@",
                "requested=\(percentage);written=\(percentage);writes=1;", "payload=\(expectedPayload);",
                "channel=\((UInt64(0xfff3) << 32) | 0x0000_1000);", "mode=without-response"
            ), object: receipt
        )
        XCTAssertEqual(XCTWaiter.wait(for: [written], timeout: 5), .completed, app.debugDescription)
        XCTAssertFalse(app.descendants(matching: .any)["lighting.control-error"].exists)
        attachScreenshot(of: app, named: "connected Lighting native brightness and Rust write receipt")
    }

    func testEucLightingRouteUsesProductionControls() throws {
        XCTAssertTrue(pairAvailableDevice(.euc))
        guard connectedScreen(timeout: 20) != nil else {
            XCTFail("The deterministic EUC fixture did not open its Ride screen")
            return
        }
        defer { disconnectIfConnected() }

        tapNavigationTab("lighting", title: "Lighting")

        let lighting = app.descendants(matching: .any)["dashboard.screen.lighting"]
        XCTAssertTrue(lighting.waitForExistence(timeout: 5), app.debugDescription)
        for identifier in [
            "lighting.header",
            "lighting.control-page",
            "lighting.power",
            "lighting.custom-color",
            "lighting.brightness",
            "lighting.accessory-details",
        ] {
            let element = app.descendants(matching: .any)[identifier]
            XCTAssertTrue(element.waitForExistence(timeout: 5), "Missing live Lighting control: \(identifier)")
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
        XCTAssertTrue(pairAvailableDevice(family))
        guard let screen = connectedScreen(timeout: 20) else {
            XCTFail("The deterministic \(family.name) fixture did not open its Ride screen")
            return
        }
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
            let element = app.descendants(matching: .any)[identifier]
            XCTAssertTrue(element.waitForExistence(timeout: 5), "Missing essential Ride control: \(identifier)")
            XCTAssertTrue(element.isHittable, "Essential Ride control requires scrolling: \(identifier)")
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
            let metric = screen.descendants(matching: .any).matching(
                NSPredicate(format: "label == %@", label)
            ).firstMatch
            XCTAssertTrue(metric.waitForExistence(timeout: 5), "Missing Ride metric: \(label)")
            XCTAssertTrue(metric.isHittable, "Ride metric requires scrolling: \(label)")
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
        let screenshot = XCTAttachment(screenshot: app.screenshot())
        screenshot.name = "\(family.name) ride controls"
        screenshot.lifetime = .keepAlways
        add(screenshot)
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
        let screenshot = XCTAttachment(screenshot: app.screenshot())
        screenshot.name = "Standard e-skate without drivetrain geometry"
        screenshot.lifetime = .keepAlways
        add(screenshot)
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
        let player = app.descendants(matching: .any)["music.compact-player"]
        player.buttons["Play"].tap()
        XCTAssertTrue(player.buttons["Pause"].waitForExistence(timeout: 5), app.debugDescription)
        player.buttons["Pause"].tap()
        XCTAssertTrue(player.buttons["Play"].waitForExistence(timeout: 5), app.debugDescription)
        player.buttons["Next track"].tap()
        let nextTitle = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "value CONTAINS %@", "Everything In Its Right Place 2"),
            object: app.buttons["music.expand"]
        )
        XCTAssertEqual(XCTWaiter.wait(for: [nextTitle], timeout: 5), .completed, app.debugDescription)

        energy.tap()
        let readings = app.descendants(matching: .any)["ride.readings.detail"]
        XCTAssertTrue(readings.waitForExistence(timeout: 5), app.debugDescription)
        assertReachableSheetDone("ride.readings.done").tap()
        XCTAssertTrue(readings.waitForNonExistence(timeout: 5), app.debugDescription)
        app.buttons["vesc.drivetrain.open"].tap()
        let editor = app.descendants(matching: .any)["vesc.drivetrain.editor"]
        XCTAssertTrue(editor.waitForExistence(timeout: 5), app.debugDescription)
        assertReachableSheetDone("vesc.drivetrain.done").tap()
        XCTAssertTrue(editor.waitForNonExistence(timeout: 5), app.debugDescription)

        app.buttons["music.expand"].tap()
        XCTAssertTrue(app.buttons["music.done"].waitForExistence(timeout: 5), app.debugDescription)
        let hide = app.buttons["music.hide"]
        scrollElementFrameIntoViewport(hide, in: app, maxScrolls: 8)
        hide.tap()
        assertStandardEskateLandscapeGeometry(playerIsHidden: true)
        energy.tap()
        XCTAssertTrue(readings.waitForExistence(timeout: 5), app.debugDescription)
        assertReachableSheetDone("ride.readings.done").tap()
        XCTAssertTrue(readings.waitForNonExistence(timeout: 5), app.debugDescription)

        tapNavigationTab("more", title: "More")
        let restore = app.buttons["music.restore"]
        scrollElementFrameIntoViewport(
            restore, in: app.descendants(matching: .any)["more.screen"], maxScrolls: 8,
            occludedBy: app.tabBars.firstMatch
        )
        restore.tap()
        tapNavigationTab("ride", title: "Ride")
        assertStandardEskateLandscapeGeometry(playerIsHidden: false)
        app.buttons["dashboard.disconnect"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["device-picker.screen"].waitForExistence(timeout: 10))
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
        tapNavigationTab("more", title: "More")
        let more = app.descendants(matching: .any)["more.screen"]
        XCTAssertTrue(more.waitForExistence(timeout: 5))
        let phone = app.buttons["more.phone-settings"]
        scrollElementFrameIntoViewport(phone, in: more, maxScrolls: 8)
        phone.tap()
        let display = app.descendants(matching: .any)["setup.ride-display"]
        XCTAssertTrue(display.waitForExistence(timeout: 5))
        display.tap()
        let settings = app.descendants(matching: .any)["ride.display.settings"]
        XCTAssertTrue(settings.waitForExistence(timeout: 5))
        let preview = app.buttons["ride.display.preview-ride"]
        scrollElementFrameIntoViewport(preview, in: settings, maxScrolls: 8)
        preview.tap()
        let close = app.buttons["ride.display.close-preview"]
        XCTAssertTrue(close.waitForExistence(timeout: 5))
        close.tap()
        XCTAssertTrue(settings.waitForExistence(timeout: 5))
        XCTAssertTrue(preview.waitForExistence(timeout: 5))
    }

    func testTuneRideDisplayPreviewShowsSelectedLiveRideWithoutDriveBalanceMarker() throws {
        _ = try launchStandardEskateRide()
        tapNavigationTab("tune", title: "Tune")
        let tune = app.descendants(matching: .any)["settings.screen.tune"]
        XCTAssertTrue(tune.waitForExistence(timeout: 5), app.debugDescription)

        let rideDisplay = app.descendants(matching: .any)["tune.open-ride-display"]
        XCTAssertTrue(rideDisplay.waitForExistence(timeout: 5), app.debugDescription)
        scrollElementFrameIntoViewport(rideDisplay, in: tune, maxScrolls: 8)
        XCTAssertTrue(rideDisplay.label.contains("Horizon · Power flow"), rideDisplay.label)
        XCTAssertFalse(rideDisplay.label.lowercased().contains("marker"), rideDisplay.label)
        rideDisplay.tap()

        let settings = app.descendants(matching: .any)["ride.display.settings"]
        XCTAssertTrue(settings.waitForExistence(timeout: 5), app.debugDescription)
        let preview = app.buttons["ride.display.preview-ride"]
        XCTAssertTrue(preview.waitForExistence(timeout: 5), app.debugDescription)
        scrollElementFrameIntoViewport(preview, in: settings, maxScrolls: 8)
        preview.tap()

        XCTAssertTrue(
            app.descendants(matching: .any)["dashboard.screen.vescRide"].waitForExistence(timeout: 5),
            app.debugDescription
        )
        let closePreview = app.buttons["ride.display.close-preview"]
        XCTAssertTrue(closePreview.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(app.buttons["vesc.drivetrain.open"].exists, app.debugDescription)
        closePreview.tap()

        XCTAssertTrue(settings.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(preview.waitForExistence(timeout: 5), app.debugDescription)
    }

    func testStandardVescVehicleTypeRemainsEditableFromTuneAndRestoresItsNewChoice() throws {
        let (_, _, energy) = try launchStandardEskateRide()
        tapNavigationTab("tune", title: "Tune")
        let tune = app.descendants(matching: .any)["settings.screen.tune"]
        XCTAssertTrue(tune.waitForExistence(timeout: 5), app.debugDescription)
        let edit = app.buttons["device.type.edit"]
        XCTAssertTrue(edit.waitForExistence(timeout: 5), app.debugDescription)
        scrollElementFrameIntoViewport(edit, in: tune, maxScrolls: 6)
        edit.tap()
        let chooser = app.descendants(matching: .any)["device.type.selection"]
        XCTAssertTrue(chooser.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(app.buttons["device.type.choice.eskate"].isSelected)
        let ebike = app.buttons["device.type.choice.ebike"]
        scrollElementFrameIntoViewport(ebike, in: chooser, maxScrolls: 6)
        let ebikeLabel = ebike.label
        ebike.tap()
        XCTAssertTrue(chooser.waitForNonExistence(timeout: 5), app.debugDescription)
        let updated = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label CONTAINS %@", ebikeLabel), object: edit
        )
        XCTAssertEqual(XCTWaiter.wait(for: [updated], timeout: 5), .completed, app.debugDescription)
        edit.tap()
        XCTAssertTrue(chooser.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(ebike.isSelected)
        scrollElementFrameIntoViewport(ebike, in: chooser, maxScrolls: 6)
        ebike.tap()
        XCTAssertTrue(chooser.waitForNonExistence(timeout: 5), app.debugDescription)

        let drivetrain = app.buttons["vesc.drivetrain.open"]
        XCTAssertTrue(drivetrain.exists, "Changing the vehicle type must preserve drivetrain editing")
        scrollElementFrameIntoViewport(drivetrain, in: tune, maxScrolls: 6)
        drivetrain.tap()
        let drivetrainEditor = app.descendants(matching: .any)["vesc.drivetrain.editor"]
        XCTAssertTrue(drivetrainEditor.waitForExistence(timeout: 5), app.debugDescription)
        app.buttons["vesc.drivetrain.done"].tap()
        XCTAssertTrue(drivetrainEditor.waitForNonExistence(timeout: 5), app.debugDescription)
        tapNavigationTab("ride", title: "Ride")
        app.buttons["dashboard.disconnect"].tap()
        app.terminate()
        // Reuse the fixture database to read the edited association after relaunch.
        app.launch()
        XCTAssertTrue(energy.waitForExistence(timeout: 10), app.debugDescription)
        XCTAssertFalse(chooser.exists)
        tapNavigationTab("tune", title: "Tune")
        XCTAssertTrue(edit.waitForExistence(timeout: 5), app.debugDescription)
        scrollElementFrameIntoViewport(edit, in: tune, maxScrolls: 6)
        XCTAssertTrue(edit.label.contains(ebikeLabel), app.debugDescription)
        edit.tap()
        XCTAssertTrue(chooser.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(ebike.isSelected)
    }

    func testStandardEskateDrivetrainFormValidatesAndRestoresFractionalReduction() throws {
        executionTimeAllowance = 300
        let (_, choice, energy) = try launchStandardEskateRide()
        app.buttons["vesc.drivetrain.open"].tap()
        let editor = app.descendants(matching: .any)["vesc.drivetrain.editor"]
        XCTAssertTrue(editor.waitForExistence(timeout: 5), app.debugDescription)
        let save = app.buttons["vesc.drivetrain.save"]
        let editable = XCTNSPredicateExpectation(predicate: NSPredicate(format: "enabled == true"), object: save)
        XCTAssertEqual(XCTWaiter.wait(for: [editable], timeout: 5), .completed)
        save.tap()
        XCTAssertTrue(app.staticTexts["vesc.drivetrain.wheel-diameter.error"].waitForExistence(timeout: 5))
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
        XCTAssertTrue(editor.waitForNonExistence(timeout: 5), app.debugDescription)
        let speed = app.descendants(matching: .any)["ride.hero.speed"]
        let measured = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "value BEGINSWITH %@", "6.0, mph, available,"), object: speed
        )
        XCTAssertEqual(
            XCTWaiter.wait(for: [measured], timeout: 5), .completed,
            "Expected the speed calculated from 90 mm / 7 pole pairs / 2.5 reduction. \(String(describing: speed.value))"
        )
        let before = speed.value as? String
        let screenshot = XCTAttachment(screenshot: app.screenshot())
        screenshot.name = "Standard e-skate with saved fractional drivetrain"
        screenshot.lifetime = .keepAlways
        add(screenshot)
        app.buttons["dashboard.disconnect"].tap()
        app.terminate()
        app.launch()
        XCTAssertTrue(energy.waitForExistence(timeout: 10), app.debugDescription)
        XCTAssertFalse(choice.exists)
        let restored = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "value == %@", before ?? ""), object: speed
        )
        XCTAssertEqual(XCTWaiter.wait(for: [restored], timeout: 5), .completed, app.debugDescription)
        XCTAssertFalse(app.buttons["vesc.drivetrain.open"].exists)

        tapNavigationTab("tune", title: "Tune")
        let edit = app.buttons["vesc.drivetrain.open"]
        guard edit.waitForExistence(timeout: 5) else {
            XCTFail("Configured geometry must remain editable after fresh speed arrives")
            return
        }
        edit.tap()
        XCTAssertTrue(editor.waitForExistence(timeout: 5), app.debugDescription)
        let loaded = XCTNSPredicateExpectation(predicate: NSPredicate(format: "enabled == true"), object: save)
        XCTAssertEqual(XCTWaiter.wait(for: [loaded], timeout: 5), .completed)
        let reduction = app.textFields["vesc.drivetrain.reduction"]
        XCTAssertEqual(reduction.value as? String, "2.5")
        reduction.tap()
        reduction.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 3) + "3")
        scrollElementFrameIntoViewport(
            save, in: editor, maxScrolls: 8,
            occludedBy: app.keyboards.firstMatch.exists ? app.keyboards.firstMatch : nil
        )
        save.tap()
        XCTAssertTrue(editor.waitForNonExistence(timeout: 5), app.debugDescription)
        tapNavigationTab("ride", title: "Ride")
        let corrected = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "value BEGINSWITH %@", "5.0, mph, available,"), object: speed
        )
        XCTAssertEqual(XCTWaiter.wait(for: [corrected], timeout: 5), .completed, app.debugDescription)
    }

    func testStandardEskateRidePreservesReadingsAtAccessibilityDynamicType() throws {
        let (_, _, energy) = try launchStandardEskateRide(textSize: "UICTContentSizeCategoryAccessibilityXXXL")
        let window = app.windows.firstMatch.frame
        for identifier in [
            "ride.hero.speed", "vesc.ride.tripDistance", "vesc.ride.rideDuration", "dashboard.disconnect",
        ] {
            let reading = app.descendants(matching: .any)[identifier]
            XCTAssertTrue(reading.exists)
            XCTAssertTrue(reading.isHittable, "Clipped Ride element: \(identifier)")
            XCTAssertTrue(window.insetBy(dx: -2, dy: -2).contains(reading.frame))
        }
        try performTextClippingAudit(named: "standard-eskate-ride-accessibility-text")
        let screenshot = XCTAttachment(screenshot: app.screenshot())
        screenshot.name = "Standard e-skate at largest accessibility text"
        screenshot.lifetime = .keepAlways
        add(screenshot)
        energy.tap()
        let detail = app.descendants(matching: .any)["ride.readings.detail"]
        XCTAssertTrue(detail.waitForExistence(timeout: 5))
        for label in ["Pack voltage", "battery current", "motor current", "Controller", "Motor", "Trip", "Ride time"] {
            XCTAssertTrue(
                detail.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
                    .exists,
                "Missing accessible reading: \(label)"
            )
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
        let use = app.buttons["device-picker.use.ui-test-standard-vesc-eskate"]
        XCTAssertTrue(use.waitForExistence(timeout: 10), app.debugDescription)
        use.tap()
        let choice = app.buttons["device.type.choice.eskate"]
        XCTAssertTrue(choice.waitForExistence(timeout: 10), app.debugDescription)
        choice.tap()
        let energy = app.buttons["ride.readings.open"]
        XCTAssertTrue(energy.waitForExistence(timeout: 10), app.debugDescription)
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
        XCTAssertTrue(pairAvailableDevice(family))
        guard let screen = connectedScreen(timeout: 20) else {
            XCTFail("The representative secondary-readings fixture did not open Ride")
            return
        }
        defer { disconnectIfConnected() }
        assertRideWindowHasSettled(screen, landscape: false)
        assertRideTextSizeReadback(screen, systemCategory: rideTextSizeCategory)
        XCTAssertEqual(screen.scrollViews.count, 0)
        let open = app.buttons["ride.readings.open"]
        XCTAssertTrue(open.waitForExistence(timeout: 5))
        XCTAssertTrue(open.isHittable)
        assertMinimumControlDimension(open.frame.height)
        open.tap()
        let detail = app.descendants(matching: .any)["ride.readings.detail"]
        XCTAssertTrue(detail.waitForExistence(timeout: 5))
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "ride.readings.detail").count, 1)
        let scroll = detail.scrollViews.firstMatch
        XCTAssertTrue(scroll.exists)
        for (label, spokenValue) in expected {
            let metric = detail.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label))
                .firstMatch
            XCTAssertTrue(metric.waitForExistence(timeout: 5), "Missing available reading: \(label)")
            scrollElementFrameIntoViewport(metric, in: scroll, maxScrolls: 10, requiresFullVisibility: true)
            XCTAssertTrue(metric.isHittable, "Reading is unreachable: \(label)")
            XCTAssertTrue(
                scroll.frame.insetBy(dx: -2, dy: -2).contains(metric.frame),
                "Reading is clipped: \(label) \(metric.frame) inside \(scroll.frame)"
            )
            XCTAssertEqual(
                metric.value as? String, spokenValue, "Reading lost its exact value, unit, or detail: \(label)")
            let attachment = XCTAttachment(screenshot: app.screenshot())
            attachment.name = "\(family.name) available Readings \(label)"
            attachment.lifetime = .keepAlways
            add(attachment)
        }
        if let footpad {
            let contact = detail.staticTexts[footpad]
            XCTAssertTrue(contact.waitForExistence(timeout: 5))
            scrollElementFrameIntoViewport(contact, in: scroll, maxScrolls: 10, requiresFullVisibility: true)
            XCTAssertTrue(contact.isHittable)
            XCTAssertTrue(scroll.frame.insetBy(dx: -2, dy: -2).contains(contact.frame))
            XCTAssertEqual(contact.label, footpad)
        }
        let hierarchy = XCTAttachment(string: detail.debugDescription)
        hierarchy.name = "\(family.name) available Readings accessibility hierarchy"
        hierarchy.lifetime = .keepAlways
        add(hierarchy)
        let done = app.buttons["ride.readings.done"]
        XCTAssertTrue(done.isHittable)
        assertMinimumControlDimension(done.frame.height)
        assertMinimumControlDimension(done.frame.width)
        done.tap()
        let dismissed = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in !detail.exists }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [dismissed], timeout: 5), .completed)
        assertRideWindowHasSettled(screen, landscape: false)
        XCTAssertEqual(screen.scrollViews.count, 0)
        XCTAssertTrue(open.isHittable)
        XCTAssertTrue(app.windows.firstMatch.frame.insetBy(dx: -2, dy: -2).contains(open.frame))
    }

    func assertAccessibleRideReadings(_ labels: [String]) {
        let open = app.buttons["ride.readings.open"]
        XCTAssertTrue(open.waitForExistence(timeout: 5))
        XCTAssertTrue(open.isHittable)
        assertMinimumControlDimension(open.frame.height)
        XCTAssertFalse((open.value as? String ?? "").isEmpty)
        open.tap()
        let detail = app.descendants(matching: .any)["ride.readings.detail"]
        XCTAssertTrue(detail.waitForExistence(timeout: 5))
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "ride.readings.detail").count, 1)
        let scroll = detail.scrollViews.firstMatch
        XCTAssertTrue(scroll.exists)
        for label in labels {
            let metric = detail.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label))
                .firstMatch
            XCTAssertTrue(metric.waitForExistence(timeout: 5), "Missing secondary Ride reading: \(label)")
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
        let dismissed = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in !detail.exists }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [dismissed], timeout: 5), .completed)
        XCTAssertTrue(open.isHittable)
    }
}
