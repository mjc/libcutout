import UIKit
import XCTest

// Simulator-only native phone-input observation acceptance.
// Canonical Rust phase receipts establish input feedback, never controller actuation.

@MainActor
final class PhoneDriveSimulatorUITests: XCTestCase {
    private var phoneApp: XCUIApplication!

    override func setUp() async throws {
        try await super.setUp()
        #if !targetEnvironment(simulator)
            throw XCTSkip("Phone-control presentation acceptance is restricted to Simulator")
        #endif
        continueAfterFailure = false
        executionTimeAllowance = 360
        phoneApp = XCUIApplication()
        XCUIDevice.shared.orientation = .portrait
    }

    override func tearDown() async throws {
        phoneApp?.terminate()
        phoneApp = nil
        #if targetEnvironment(simulator)
            XCUIDevice.shared.orientation = .portrait
        #endif
        try await super.tearDown()
    }

    func testStandardVescButtonsRequireActivationAndLayoutSurvivesRelaunch() throws {
        launchPhoneFixture(preview: false)
        try openPhoneRide()
        try selectPhoneMode("Buttons")
        let brake = phoneApp.buttons["phone-control.brake"]
        let throttle = phoneApp.buttons["phone-control.throttle"]
        XCTAssertTrue(brake.waitForExistence(timeout: 5), phoneApp.debugDescription)
        XCTAssertFalse(brake.isEnabled)
        XCTAssertFalse(throttle.isEnabled)
        XCTAssertFalse(phoneApp.buttons["ride.phone-control.activate"].exists)
        XCTAssertTrue(phoneApp.buttons["dashboard.nav.tune"].isHittable)
        XCTAssertFalse(phoneElement("phone-control.area").exists)
        XCTAssertFalse(phoneElement("phone-control.preview-receipts").exists)
        let speed = phoneElement("ride.hero.speed")
        XCTAssertTrue((speed.value as? String ?? "").localizedCaseInsensitiveContains("unavailable"))
        let drivetrain = phoneApp.buttons["vesc.drivetrain.open"]
        XCTAssertTrue(drivetrain.isHittable, "Buttons must preserve the missing-drivetrain recovery action")
        drivetrain.tap()
        XCTAssertTrue(phoneElement("vesc.drivetrain.editor").waitForExistence(timeout: 5))
        phoneApp.buttons["vesc.drivetrain.done"].tap()
        XCTAssertTrue(phoneElement("vesc.drivetrain.editor").waitForNonExistence(timeout: 5))
        throttle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        XCTAssertFalse(throttle.label.contains("Held"))
        try openPhoneReadings()
        try activatePhoneInput()
        XCTAssertTrue(throttle.isEnabled)
        throttle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 0.2)
        try openPhoneDriveSettings()
        phoneApp.buttons["ride.phone-control.done"].tap()
        XCTAssertTrue(phoneElement("ride.phone-control.settings-sheet").waitForNonExistence(timeout: 5))
        phoneApp.buttons["dashboard.nav.ride"].tap()
        XCTAssertFalse(throttle.isEnabled, "Opening Ride settings must retire the activation")
        keepPhoneScreenshot("inactive-standard-vesc-buttons")

        phoneApp.terminate()
        // Keep launch environment/database identity, then exercise existing reconnect/restoration.
        phoneApp.launch()
        try openPhoneRide()
        try openPhoneDriveSettings()
        let mode = phoneElement("ride.phone-control.mode")
        XCTAssertTrue(mode.waitForExistence(timeout: 5), phoneApp.debugDescription)
        XCTAssertTrue(mode.buttons["Buttons"].isSelected, phoneApp.debugDescription)
        XCTAssertTrue(phoneApp.textFields["ride.phone-control.throttle-current"].exists)
        XCTAssertTrue(phoneApp.textFields["ride.phone-control.brake-current"].exists)
        phoneApp.buttons["ride.phone-control.done"].tap()
        XCTAssertTrue(phoneElement("ride.phone-control.settings-sheet").waitForNonExistence(timeout: 5))
        phoneApp.buttons["dashboard.nav.ride"].tap()
        XCTAssertTrue(throttle.waitForExistence(timeout: 10), phoneApp.debugDescription)
        XCTAssertFalse(throttle.isEnabled, "The saved layout must not restore its activation")
        XCTAssertFalse(throttle.label.contains("Held"))
    }

    func testPreviewButtonsUseBottomRegionsAndReleaseBeforeReadingsOrNavigation() throws {
        launchPhoneFixture(preview: true)
        try openPhoneRide()
        try selectPhoneMode("Buttons")
        try activatePhoneInput()
        let brake = phoneApp.buttons["phone-control.brake"]
        let throttle = phoneApp.buttons["phone-control.throttle"]
        XCTAssertTrue(brake.waitForExistence(timeout: 5), phoneApp.debugDescription)
        for button in [brake, throttle] {
            XCTAssertTrue(button.isEnabled)
            XCTAssertGreaterThanOrEqual(button.frame.width, 44)
            XCTAssertGreaterThanOrEqual(button.frame.height, 100)
            XCTAssertLessThanOrEqual(button.frame.maxY, phoneApp.buttons["dashboard.nav.ride"].frame.minY)
        }
        XCTAssertLessThan(brake.frame.midX, throttle.frame.midX)
        XCTAssertGreaterThan(brake.frame.minY, phoneElement("ride.horizon.metric.0").frame.maxY)
        let beforeHold = try phoneReceiptBaseline()
        throttle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 0.4)
        let hold = try awaitPhoneReceipts(["pressed:throttle", "idle"], after: beforeHold)
        XCTAssertEqual(Set(hold.map(\.generation)).count, 1)
        XCTAssertFalse(throttle.label.contains("Held"), "A completed hold must be released")
        let beforeCrossing = try phoneReceiptBaseline()
        let start = throttle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let end = brake.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        start.press(forDuration: 0.1, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.1)
        let crossing = try awaitPhoneReceipts(
            ["pressed:throttle", "cancelled:region_left", "idle"], after: beforeCrossing
        )
        XCTAssertEqual(Set(crossing.map(\.generation)).count, 1)
        XCTAssertFalse(crossing.contains { $0.phase == "pressed:brake" })
        keepPhoneScreenshot("active-preview-buttons")
        let gear = phoneApp.buttons["ride.phone-control.settings"]
        XCTAssertTrue(gear.isHittable)
        XCTAssertFalse(throttle.frame.intersects(gear.frame))
        XCTAssertFalse(brake.frame.intersects(gear.frame))
        let tuneTab = phoneApp.buttons["dashboard.nav.tune"]
        XCTAssertTrue(tuneTab.isHittable, "Tune tab must remain reachable while armed")
        let beforeSettings = try phoneReceiptBaseline()
        try openPhoneDriveSettings()
        try awaitPhoneReceiptPhase("cancelled:navigation", after: beforeSettings)
        phoneApp.buttons["ride.phone-control.done"].tap()
        XCTAssertTrue(phoneElement("ride.phone-control.settings-sheet").waitForNonExistence(timeout: 5))
        phoneApp.buttons["dashboard.nav.ride"].tap()
        XCTAssertTrue(throttle.waitForExistence(timeout: 5))
        XCTAssertFalse(throttle.isEnabled, "Dismissing settings must not re-arm input")
        try openPhoneReadings()
        phoneApp.buttons["dashboard.nav.map"].tap()
        XCTAssertTrue(phoneElement("ride-map.screen").waitForExistence(timeout: 5))
        phoneApp.buttons["dashboard.nav.ride"].tap()
        XCTAssertTrue(throttle.waitForExistence(timeout: 5))
        XCTAssertFalse(throttle.label.contains("Held"))
        keepPhoneScreenshot("preview-buttons")
    }

    func testPreviewAreaCoversHeaderAndReadingsWhileTabsAndPlayerStayReachable() throws {
        launchPhoneFixture(preview: true, pausedMusic: true)
        try openPhoneRide()
        try selectPhoneMode("Area of screen")
        try activatePhoneInput()
        let area = phoneElement("phone-control.area")
        XCTAssertTrue(area.waitForExistence(timeout: 5), phoneApp.debugDescription)
        XCTAssertFalse(phoneApp.buttons["phone-control.brake"].exists)
        XCTAssertFalse(phoneApp.buttons["phone-control.throttle"].exists)
        let header = phoneElement("dashboard.top.navigation")
        XCTAssertLessThanOrEqual(area.frame.minY, header.frame.minY + 1)
        XCTAssertGreaterThanOrEqual(area.frame.maxY, phoneElement("ride.horizon.metric.0").frame.maxY)
        XCTAssertLessThanOrEqual(area.frame.maxY, phoneApp.buttons["dashboard.nav.ride"].frame.minY + 1)
        let gear = phoneApp.buttons["ride.phone-control.settings"]
        XCTAssertTrue(gear.isHittable)
        XCTAssertFalse(area.frame.intersects(gear.frame))
        let tuneTab = phoneApp.buttons["dashboard.nav.tune"]
        XCTAssertTrue(tuneTab.isHittable, "Tune tab must remain reachable while armed")
        XCTAssertFalse(
            area.frame.intersects(tuneTab.frame),
            "The Tune tab control must stay outside the full-area input surface")
        let player = phoneElement("music.compact-player")
        XCTAssertTrue(player.waitForExistence(timeout: 5), phoneApp.debugDescription)
        XCTAssertLessThanOrEqual(area.frame.maxY, player.frame.minY + 1)
        XCTAssertGreaterThanOrEqual(
            area.frame.maxY, player.frame.minY - 16,
            "Area must cover Ride down to the player, without reserving the native safe area twice")
        for x in [0.05, 0.95] {
            for y in [0.05, 0.5, 0.95] {
                let beforeSample = try phoneReceiptBaseline()
                area.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y)).press(forDuration: 0.1)
                let sample = try awaitPhoneReceipts(
                    [x < 0.5 ? "pressed:brake" : "pressed:throttle", "idle"], after: beforeSample
                )
                XCTAssertEqual(Set(sample.map(\.generation)).count, 1)
                XCTAssertFalse(phoneElement("ride.readings.detail").exists)
            }
        }
        let beforeCrossing = try phoneReceiptBaseline()
        let right = area.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.3))
        let left = area.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.3))
        right.press(forDuration: 0.1, thenDragTo: left, withVelocity: .slow, thenHoldForDuration: 0.1)
        let crossing = try awaitPhoneReceipts(
            ["pressed:throttle", "cancelled:region_left", "idle"], after: beforeCrossing
        )
        XCTAssertFalse(crossing.contains { $0.phase == "pressed:brake" })
        // Real returned Rust observations establish the sampled held/canceled states.
        // This one-segment drag does not prove reentry or controlled multitouch.
        phoneApp.buttons["dashboard.nav.map"].tap()
        XCTAssertTrue(phoneElement("ride-map.screen").waitForExistence(timeout: 5))
        phoneApp.buttons["dashboard.nav.ride"].tap()
        XCTAssertFalse(area.exists)
        try activatePhoneInput()
        XCTAssertTrue(area.waitForExistence(timeout: 5))
        XCTAssertFalse((area.value as? String ?? "").contains("Held"))
        keepPhoneScreenshot("preview-area-ride")
        XCTAssertGreaterThanOrEqual(
            area.frame.maxY, player.frame.minY - 16,
            "Area must still reach the player after navigation and the measured player frame updates")
        phoneApp.buttons["music.expand"].tap()
        XCTAssertTrue(phoneElement("music.player.screen").waitForExistence(timeout: 5))
        keepPhoneScreenshot("area-player-navigation")
    }

    func testPhoneButtonsRideSettingsAndActivationRemainReachableAtAccessibilityDynamicType() throws {
        launchPhoneFixture(preview: true, contentSize: "UICTContentSizeCategoryAccessibilityXXXL")
        try openPhoneRide()
        try selectPhoneMode("Buttons")
        let brake = phoneApp.buttons["phone-control.brake"]
        let throttle = phoneApp.buttons["phone-control.throttle"]
        XCTAssertTrue(brake.waitForExistence(timeout: 5), phoneApp.debugDescription)
        XCTAssertFalse(brake.isEnabled)
        XCTAssertFalse(throttle.isEnabled)
        XCTAssertTrue(phoneApp.buttons["dashboard.nav.tune"].isHittable)

        try activatePhoneInput()

        let header = phoneElement("dashboard.top.navigation")
        let tuneTab = phoneApp.buttons["dashboard.nav.tune"]
        XCTAssertTrue(header.exists)
        XCTAssertTrue(tuneTab.waitForExistence(timeout: 5), phoneApp.debugDescription)
        XCTAssertTrue(tuneTab.isHittable)
        XCTAssertFalse(tuneTab.frame.isEmpty)

        let dockItem = phoneApp.buttons["dashboard.nav.ride"]
        for button in [brake, throttle] {
            XCTAssertTrue(button.isEnabled)
            XCTAssertTrue(button.isHittable, phoneApp.debugDescription)
            XCTAssertGreaterThanOrEqual(button.frame.width, 44)
            XCTAssertGreaterThanOrEqual(button.frame.height, 44)
            XCTAssertLessThanOrEqual(button.frame.maxY, dockItem.frame.minY + 1)
        }
        XCTAssertFalse(brake.frame.intersects(throttle.frame))
        XCTAssertLessThan(brake.frame.maxX, throttle.frame.minX)
        let beforeHold = try phoneReceiptBaseline()
        throttle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 0.2)
        try awaitPhoneReceipts(["pressed:throttle", "idle"], after: beforeHold)
        keepPhoneScreenshot("phone-control-buttons-large")

        let map = phoneApp.buttons["dashboard.nav.map"]
        XCTAssertTrue(map.isHittable)
        map.tap()
        XCTAssertTrue(phoneElement("ride-map.screen").waitForExistence(timeout: 5))
        phoneApp.buttons["dashboard.nav.ride"].tap()
        XCTAssertTrue(throttle.waitForExistence(timeout: 5))
        XCTAssertFalse(throttle.isEnabled, "Leaving Ride must end the explicit activation")
        XCTAssertTrue(phoneApp.buttons["dashboard.nav.tune"].isHittable)
    }

    func testPhoneSettingsLimitFailureStaysVisibleAtAccessibilityDynamicType() throws {
        launchPhoneFixture(preview: true, contentSize: "UICTContentSizeCategoryAccessibilityXXXL")
        try openPhoneRide()
        try selectPhoneMode("Buttons")
        try openPhoneDriveSettings()
        let throttleLimit = phoneApp.textFields["ride.phone-control.throttle-current"]
        XCTAssertTrue(throttleLimit.waitForExistence(timeout: 5), phoneApp.debugDescription)
        throttleLimit.tap()
        throttleLimit.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 3) + "0")
        let keyboardReturn = phoneApp.keyboards.buttons["Return"]
        if keyboardReturn.waitForExistence(timeout: 2) { keyboardReturn.tap() }
        let save = scrollPhoneSettingsUntilHittable("ride.phone-control.save")
        XCTAssertTrue(save.isHittable, phoneApp.debugDescription)
        XCTAssertTrue(save.isEnabled, phoneApp.debugDescription)
        save.tap()
        let failure = phoneElement("ride.phone-control.limits-error")
        XCTAssertTrue(failure.waitForExistence(timeout: 5), phoneApp.debugDescription)
        XCTAssertTrue(failure.isHittable, phoneApp.debugDescription)
        let sheet = phoneElement("ride.phone-control.settings-sheet")
        XCTAssertGreaterThanOrEqual(failure.frame.minY, sheet.frame.minY - 1)
        XCTAssertLessThanOrEqual(failure.frame.maxY, sheet.frame.maxY + 1)
        XCTAssertLessThan(
            failure.frame.midY, sheet.frame.minY + sheet.frame.height * 0.55,
            "A rejected current limit stays in the first screen of the settings sheet")
        let saveAgain = phoneApp.buttons["ride.phone-control.save"]
        var repeatedSaveReady = false
        for _ in 0..<16 {
            if !failure.isHittable, saveAgain.isHittable {
                repeatedSaveReady = true
                break
            }
            // Drag the upper part of the sheet. A hold on the current fields
            // selects text instead of scrolling, and a long drag flings past Save.
            let saveAbove = !failure.isHittable && saveAgain.exists && !saveAgain.isHittable
            let start = sheet.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: saveAbove ? 0.40 : 0.50))
            let end = sheet.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: saveAbove ? 0.62 : 0.36))
            start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.05)
        }
        XCTAssertTrue(repeatedSaveReady, phoneApp.debugDescription)
        saveAgain.tap()
        let visibleAgain = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "isHittable == true"), object: failure)
        XCTAssertEqual(
            XCTWaiter.wait(for: [visibleAgain], timeout: 5), .completed, phoneApp.debugDescription)
        XCTAssertGreaterThanOrEqual(failure.frame.minY, sheet.frame.minY - 1)
        XCTAssertLessThanOrEqual(failure.frame.maxY, sheet.frame.maxY + 1)
        XCTAssertLessThan(
            failure.frame.midY, sheet.frame.minY + sheet.frame.height * 0.55,
            "A repeated rejected current limit returns to the first screen of the settings sheet")
    }

    func testPhoneAreaPreservesHeaderLowerBoundsTabsAndPlayerAtAccessibilityDynamicType() throws {
        launchPhoneFixture(
            preview: true, pausedMusic: true, contentSize: "UICTContentSizeCategoryAccessibilityXXXL")
        try openPhoneRide()
        try selectPhoneMode("Area of screen")
        try activatePhoneInput()
        let area = phoneElement("phone-control.area")
        XCTAssertTrue(area.waitForExistence(timeout: 5), phoneApp.debugDescription)
        let header = phoneElement("dashboard.top.navigation")
        let lowerReading = phoneElement("ride.horizon.metric.0")
        let player = phoneElement("music.compact-player")
        let dockItem = phoneApp.buttons["dashboard.nav.ride"]
        XCTAssertTrue(header.exists)
        XCTAssertTrue(lowerReading.exists)
        XCTAssertGreaterThan(lowerReading.frame.height, 0)
        XCTAssertTrue(player.waitForExistence(timeout: 5), phoneApp.debugDescription)
        keepPhoneScreenshot("phone-control-area-large-before-input")
        XCTAssertLessThanOrEqual(area.frame.minY, header.frame.minY + 1)
        XCTAssertGreaterThanOrEqual(area.frame.maxY, lowerReading.frame.maxY)
        XCTAssertLessThanOrEqual(area.frame.maxY, dockItem.frame.minY + 1)
        XCTAssertLessThanOrEqual(area.frame.maxY, player.frame.minY + 1)
        for point in [CGVector(dx: 0.05, dy: 0.05), CGVector(dx: 0.95, dy: 0.95)] {
            let beforeHold = try phoneReceiptBaseline()
            area.coordinate(withNormalizedOffset: point).press(forDuration: 0.2)
            try awaitPhoneReceipts(
                [point.dx < 0.5 ? "pressed:brake" : "pressed:throttle", "idle"], after: beforeHold)
        }
        keepPhoneScreenshot("phone-control-area-large")

        XCTAssertTrue(phoneApp.buttons["dashboard.nav.map"].isHittable)
        phoneApp.buttons["dashboard.nav.map"].tap()
        XCTAssertTrue(phoneElement("ride-map.screen").waitForExistence(timeout: 5))
        phoneApp.buttons["dashboard.nav.ride"].tap()
        XCTAssertFalse(area.exists, "Area interception must end when leaving Ride")
        XCTAssertTrue(phoneApp.buttons["dashboard.nav.tune"].isHittable)
        try activatePhoneInput()
        XCTAssertTrue(phoneApp.buttons["music.expand"].isHittable)
        phoneApp.buttons["music.expand"].tap()
        XCTAssertTrue(phoneElement("music.player.screen").waitForExistence(timeout: 5))
    }

    func testDisabledModeRemovesInputAndRestoresOrdinaryReadings() throws {
        launchPhoneFixture(preview: true)
        try openPhoneRide()
        try selectPhoneMode("Buttons")
        XCTAssertTrue(phoneApp.buttons["phone-control.throttle"].waitForExistence(timeout: 5))
        try selectPhoneMode("Disabled")
        try openPhoneDriveSettings()
        XCTAssertTrue(phoneElement("ride.phone-control.mode").buttons["Disabled"].isSelected)
        phoneApp.buttons["ride.phone-control.done"].tap()
        XCTAssertTrue(phoneElement("ride.phone-control.settings-sheet").waitForNonExistence(timeout: 5))
        phoneApp.buttons["dashboard.nav.ride"].tap()
        XCTAssertFalse(phoneElement("phone-control.buttons").exists)
        XCTAssertFalse(phoneElement("phone-control.area").exists)
        try openPhoneDriveSettings()
        XCTAssertFalse(phoneApp.buttons["ride.phone-control.activate"].exists)
        phoneApp.buttons["ride.phone-control.done"].tap()
        phoneApp.buttons["dashboard.nav.ride"].tap()
        try openPhoneReadings()
        keepPhoneScreenshot("phone-control-disabled")
    }

    func testRideSettingsShowsValidationFailureAndArmedGearCancelsInput() throws {
        launchPhoneFixture(preview: true)
        try openPhoneRide()
        try selectPhoneMode("Buttons")
        try activatePhoneInput()

        let tuneTab = phoneApp.buttons["dashboard.nav.tune"]
        XCTAssertTrue(tuneTab.isHittable, "Tune tab must stay reachable while control is armed")
        let throttle = phoneApp.buttons["phone-control.throttle"]
        XCTAssertTrue(throttle.isEnabled)
        try openPhoneDriveSettings()

        let throttleLimit = phoneApp.textFields["ride.phone-control.throttle-current"]
        XCTAssertTrue(throttleLimit.waitForExistence(timeout: 5), phoneApp.debugDescription)
        throttleLimit.tap()
        throttleLimit.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 3) + "0")
        let save = phoneApp.buttons["ride.phone-control.save"]
        if !save.isHittable { phoneElement("ride.phone-control.settings-sheet").swipeUp() }
        XCTAssertTrue(save.isHittable, phoneApp.debugDescription)
        save.tap()
        XCTAssertTrue(phoneElement("ride.phone-control.limits-error").waitForExistence(timeout: 5))
        phoneApp.buttons["ride.phone-control.done"].tap()
        XCTAssertTrue(phoneElement("ride.phone-control.settings-sheet").waitForNonExistence(timeout: 5))
        phoneApp.buttons["dashboard.nav.ride"].tap()
        XCTAssertTrue(throttle.waitForExistence(timeout: 5))
        XCTAssertFalse(throttle.isEnabled, "Dismissing the settings sheet must leave input disarmed")
    }

    func testPopulatedEskateButtonsInDarkAppearance() throws {
        try verifyPopulatedEskateInstruments(mode: "Buttons", appearance: .dark)
    }

    func testPopulatedEskateAreaInDarkAppearance() throws {
        try verifyPopulatedEskateInstruments(mode: "Area of screen", appearance: .dark)
    }

    func testPopulatedEskateDisabledInDarkAppearance() throws {
        try verifyPopulatedEskateInstruments(mode: "Disabled", appearance: .dark)
    }

    func testPopulatedEskateButtonsInLightAppearance() throws {
        try verifyPopulatedEskateInstruments(mode: "Buttons", appearance: .light)
    }

    func testPopulatedEskateAreaInLightAppearance() throws {
        try verifyPopulatedEskateInstruments(mode: "Area of screen", appearance: .light)
    }

    func testPopulatedEskateDisabledInLightAppearance() throws {
        try verifyPopulatedEskateInstruments(mode: "Disabled", appearance: .light)
    }

    func testPopulatedEskateButtonsInDarkAppearanceAtAccessibilityDynamicType() throws {
        try verifyPopulatedEskateInstruments(
            mode: "Buttons", appearance: .dark, contentSize: "UICTContentSizeCategoryAccessibilityXXXL")
    }

    func testPopulatedEskateAreaInDarkAppearanceAtAccessibilityDynamicType() throws {
        try verifyPopulatedEskateInstruments(
            mode: "Area of screen", appearance: .dark, contentSize: "UICTContentSizeCategoryAccessibilityXXXL")
    }

    func testPopulatedEskateDisabledInDarkAppearanceAtAccessibilityDynamicType() throws {
        try verifyPopulatedEskateInstruments(
            mode: "Disabled", appearance: .dark, contentSize: "UICTContentSizeCategoryAccessibilityXXXL")
    }

    private enum FixtureAppearance: String {
        case light, dark
    }

    private func verifyPopulatedEskateInstruments(
        mode: String, appearance: FixtureAppearance, contentSize: String = "UICTContentSizeCategoryL"
    ) throws {
        launchPhoneFixture(preview: true, pausedMusic: true, contentSize: contentSize, populated: true)
        try openPhoneRide(requiresTypeChoice: true)
        try selectPhoneMode(mode)
        let environment = phoneElement("dashboard.screen.vescRide").value as? String ?? ""
        XCTAssertTrue(environment.contains("colorScheme=\(appearance.rawValue)"), environment)
        let category = contentSize == "UICTContentSizeCategoryL" ? "large" : "accessibility5"
        XCTAssertTrue(environment.contains("swiftui=\(category)"), environment)
        XCTAssertTrue(environment.contains("system=\(contentSize)"), environment)
        let energy = phoneApp.buttons["ride.readings.open"]
        let estimated = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label == %@ AND value CONTAINS %@", "Battery", "Estimated"),
            object: energy)
        XCTAssertEqual(XCTWaiter.wait(for: [estimated], timeout: 5), .completed, phoneApp.debugDescription)
        let speed = phoneElement("ride.hero.speed")
        XCTAssertFalse(phoneApp.staticTexts["Phone control"].exists, phoneApp.debugDescription)
        XCTAssertFalse(phoneApp.staticTexts["Active"].exists, phoneApp.debugDescription)
        XCTAssertGreaterThan(
            energy.frame.midY, speed.frame.maxY - 8,
            "Board battery sits under speed on the e-skate Ride face")
        let speedValue = speed.value as? String ?? ""
        // Accessibility puts the localized numeric speed before comma-separated metadata.
        let primarySpeed = speedValue.split(separator: ",", maxSplits: 1).first?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard let numericSpeed = primarySpeed.flatMap(Double.init) else {
            XCTFail("Expected a parseable primary Ride speed before accessibility metadata; got: \(speedValue)")
            return
        }
        XCTAssertGreaterThanOrEqual(
            numericSpeed, 10, "Expected multi-digit populated Ride speed; got: \(speedValue)")
        XCTAssertFalse(phoneApp.buttons["vesc.drivetrain.open"].exists)
        XCTAssertFalse(energy.frame.isEmpty)
        let trip = phoneElement("ride.horizon.metric.0")
        XCTAssertTrue(trip.exists)
        XCTAssertLessThanOrEqual(energy.frame.maxY, trip.frame.minY + 1)

        let dockItem = phoneApp.buttons["dashboard.nav.ride"]
        let player = phoneElement("music.compact-player")
        XCTAssertTrue(player.waitForExistence(timeout: 5), phoneApp.debugDescription)
        XCTAssertLessThanOrEqual(player.frame.maxY, dockItem.frame.minY + 1)
        if mode == "Buttons" {
            try activatePhoneInput()
            for id in ["phone-control.brake", "phone-control.throttle"] {
                let button = phoneApp.buttons[id]
                XCTAssertTrue(button.isHittable, phoneApp.debugDescription)
                XCTAssertGreaterThanOrEqual(button.frame.width, 44)
                XCTAssertGreaterThanOrEqual(button.frame.height, 44)
                XCTAssertGreaterThanOrEqual(button.frame.minY, trip.frame.maxY)
                XCTAssertLessThanOrEqual(button.frame.maxY, player.frame.minY + 1)
            }
            XCTAssertFalse(phoneElement("phone-control.area").exists)
            keepPhoneScreenshot("populated-eskate-Buttons-active")
            try openPhoneReadings()
        } else if mode == "Area of screen" {
            try activatePhoneInput()
            let area = phoneElement("phone-control.area")
            XCTAssertTrue(area.waitForExistence(timeout: 5), phoneApp.debugDescription)
            XCTAssertLessThanOrEqual(area.frame.minY, phoneElement("dashboard.top.navigation").frame.minY + 1)
            XCTAssertGreaterThanOrEqual(area.frame.maxY, trip.frame.maxY)
            XCTAssertLessThanOrEqual(area.frame.maxY, player.frame.minY + 1)
            XCTAssertGreaterThanOrEqual(area.frame.maxY, player.frame.minY - 16)
            XCTAssertFalse(phoneApp.buttons["phone-control.brake"].exists)
            XCTAssertFalse(phoneApp.buttons["phone-control.throttle"].exists)
        } else {
            try openPhoneDriveSettings()
            XCTAssertTrue(phoneElement("ride.phone-control.mode").buttons["Disabled"].isSelected)
            XCTAssertFalse(phoneApp.buttons["ride.phone-control.activate"].exists)
            phoneApp.buttons["ride.phone-control.done"].tap()
            XCTAssertTrue(phoneElement("ride.phone-control.settings-sheet").waitForNonExistence(timeout: 5))
            phoneApp.buttons["dashboard.nav.ride"].tap()
            XCTAssertFalse(phoneElement("phone-control.buttons").exists)
            XCTAssertFalse(phoneElement("phone-control.area").exists)
            XCTAssertFalse(phoneApp.buttons["phone-control.brake"].exists)
            XCTAssertFalse(phoneApp.buttons["phone-control.throttle"].exists)
            try openPhoneReadings()
        }

        keepPhoneScreenshot("populated-eskate-\(mode)")
        XCTAssertTrue(phoneApp.buttons["dashboard.nav.map"].isHittable)
        phoneApp.buttons["dashboard.nav.map"].tap()
        XCTAssertTrue(phoneElement("ride-map.screen").waitForExistence(timeout: 5))
        phoneApp.buttons["dashboard.nav.ride"].tap()
        XCTAssertTrue(energy.waitForExistence(timeout: 5))
        XCTAssertFalse(phoneElement("phone-control.area").exists)
        XCTAssertTrue(phoneApp.buttons["dashboard.nav.tune"].isHittable)
        if mode == "Buttons" {
            XCTAssertFalse(phoneApp.buttons["phone-control.brake"].isEnabled)
            XCTAssertFalse(phoneApp.buttons["phone-control.throttle"].isEnabled)
        } else if mode == "Disabled" {
            XCTAssertFalse(phoneApp.buttons["phone-control.brake"].exists)
            XCTAssertFalse(phoneApp.buttons["phone-control.throttle"].exists)
        }
        XCTAssertTrue(phoneApp.buttons["music.expand"].isHittable)
        phoneApp.buttons["music.expand"].tap()
        XCTAssertTrue(phoneElement("music.player.screen").waitForExistence(timeout: 5))
        phoneApp.terminate()
    }

    private func launchPhoneFixture(
        preview: Bool, pausedMusic: Bool = false, contentSize: String = "UICTContentSizeCategoryL",
        populated: Bool = false
    ) {
        let fixture = populated ? "eskate-populated" : "eskate"
        phoneApp.launchArguments = [
            "-CUTOUT_UI_TEST_FIXTURE", fixture,
            "-UIPreferredContentSizeCategoryName", contentSize,
            "-io.cutout.music.monitoring.enabled", pausedMusic ? "YES" : "NO",
            "-CUTOUT_UI_TEST_MUSIC", pausedMusic ? "paused" : "silent",
        ]
        if preview { phoneApp.launchArguments.append("--ui-test-phone-drive-input") }
        if populated {
            phoneApp.launchArguments += [
                "-CUTOUT_UI_TEST_ENVIRONMENT_READBACK", "YES",
                "-AppleLanguages", "(en)",
                "-AppleLocale", "en_US",
            ]
        }
        if pausedMusic {
            phoneApp.launchArguments += [
                "-io.cutout.music.provider.selected", "apple_music",
                "-io.cutout.music.compact-player.hidden", "NO",
            ]
        }
        phoneApp.launchEnvironment = [
            "CUTOUT_UI_TEST_FIXTURE": fixture,
            "CUTOUT_UI_TEST_RIDE_DATABASE_ID": UUID().uuidString,
        ]
        phoneApp.launch()
    }

    private func selectPhoneMode(_ title: String) throws {
        try openPhoneDriveSettings()
        let mode = phoneElement("ride.phone-control.mode")
        XCTAssertTrue(mode.waitForExistence(timeout: 10), phoneApp.debugDescription)
        let option = mode.buttons[title].firstMatch
        XCTAssertTrue(option.waitForExistence(timeout: 5), phoneApp.debugDescription)
        option.tap()
        let selected = XCTNSPredicateExpectation(predicate: NSPredicate(format: "isSelected == true"), object: option)
        XCTAssertEqual(XCTWaiter.wait(for: [selected], timeout: 5), .completed, phoneApp.debugDescription)
        XCTAssertTrue(phoneApp.textFields["ride.phone-control.throttle-current"].exists)
        XCTAssertTrue(phoneApp.textFields["ride.phone-control.brake-current"].exists)
        let save = revealPhoneSettingsButton("ride.phone-control.save")
        XCTAssertTrue(save.isEnabled, phoneApp.debugDescription)
        save.tap()
        try waitForPhoneSettingsSave(save)
        XCTAssertFalse(phoneElement("ride.phone-control.error").exists)
        phoneApp.buttons["ride.phone-control.done"].tap()
        XCTAssertTrue(phoneElement("ride.phone-control.settings-sheet").waitForNonExistence(timeout: 5))
        phoneApp.buttons["dashboard.nav.ride"].tap()
        XCTAssertTrue(phoneApp.buttons["ride.readings.open"].waitForExistence(timeout: 5), phoneApp.debugDescription)
    }

    private func openPhoneRide(requiresTypeChoice: Bool = false) throws {
        let use = phoneApp.buttons["device-picker.use.ui-test-standard-vesc-eskate"]
        if use.waitForExistence(timeout: 2) { use.tap() }
        let choice = phoneApp.buttons["device.type.choice.eskate"]
        if requiresTypeChoice {
            XCTAssertTrue(choice.waitForExistence(timeout: 5), phoneApp.debugDescription)
            choice.tap()
        } else if choice.waitForExistence(timeout: 2) {
            choice.tap()
        }
        XCTAssertTrue(phoneApp.buttons["ride.readings.open"].waitForExistence(timeout: 10), phoneApp.debugDescription)
    }

    private func openPhoneReadings() throws {
        phoneApp.buttons["ride.readings.open"].tap()
        XCTAssertTrue(phoneElement("ride.readings.detail").waitForExistence(timeout: 5), phoneApp.debugDescription)
        phoneApp.buttons["ride.readings.done"].tap()
        XCTAssertTrue(phoneElement("ride.readings.detail").waitForNonExistence(timeout: 5))
    }

    private func activatePhoneInput() throws {
        try openPhoneDriveSettings()
        let activate = revealPhoneSettingsButton("ride.phone-control.activate")
        XCTAssertTrue(activate.waitForExistence(timeout: 5), phoneApp.debugDescription)
        XCTAssertTrue(activate.isEnabled, phoneApp.debugDescription)
        activate.tap()
        let sheet = phoneElement("ride.phone-control.settings-sheet")
        let failure = phoneElement("ride.phone-control.activation-error")
        if !sheet.waitForNonExistence(timeout: 5) {
            XCTFail(
                failure.exists ? "Activation refused: \(failure.value ?? failure.label)" : phoneApp.debugDescription)
            return
        }
        XCTAssertFalse(failure.exists)
        phoneApp.buttons["dashboard.nav.ride"].tap()
    }

    /// A short drag flings this form. Move slowly and stop when the control can
    /// take a tap, including when a keyboard covers the lower part of the sheet.
    private func scrollPhoneSettingsUntilHittable(_ identifier: String) -> XCUIElement {
        let button = phoneApp.buttons[identifier]
        let sheet = phoneElement("ride.phone-control.settings-sheet")
        if button.isHittable { return button }
        for _ in 0..<14 {
            let start = sheet.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.70))
            let end = sheet.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.55))
            start.press(forDuration: 0.2, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.15)
            if button.isHittable { return button }
        }
        return button
    }

    /// Form materializes rows near the viewport. At the largest text size, Save
    /// sits past that window until the sheet scrolls.
    private func revealPhoneSettingsButton(_ identifier: String) -> XCUIElement {
        let button = phoneApp.buttons[identifier]
        let sheet = phoneElement("ride.phone-control.settings-sheet")
        if button.waitForExistence(timeout: 1) { return button }
        for _ in 0..<6 {
            let start = sheet.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.78))
            let end = sheet.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.48))
            start.press(forDuration: 0.05, thenDragTo: end)
            if button.waitForExistence(timeout: 1) { return button }
        }
        return button
    }

    private func openPhoneDriveSettings() throws {
        let gear = phoneApp.buttons["ride.phone-control.settings"]
        XCTAssertTrue(gear.waitForExistence(timeout: 10), phoneApp.debugDescription)
        XCTAssertTrue(gear.isHittable, phoneApp.debugDescription)
        XCTAssertGreaterThanOrEqual(gear.frame.minX, phoneApp.buttons["dashboard.nav.more"].frame.maxX)
        gear.tap()
        XCTAssertTrue(
            phoneElement("ride.phone-control.settings-sheet").waitForExistence(timeout: 5),
            phoneApp.debugDescription)
        let mode = phoneElement("ride.phone-control.mode")
        XCTAssertTrue(mode.waitForExistence(timeout: 5), phoneApp.debugDescription)
        let loaded = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "isEnabled == true"), object: mode)
        XCTAssertEqual(XCTWaiter.wait(for: [loaded], timeout: 10), .completed, phoneApp.debugDescription)
    }

    private func waitForPhoneSettingsSave(_ save: XCUIElement) throws {
        let becameBusy = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "isEnabled == false"), object: save)
        if XCTWaiter.wait(for: [becameBusy], timeout: 1) == .completed {
            let completed = XCTNSPredicateExpectation(
                predicate: NSPredicate(format: "isEnabled == true"), object: save)
            XCTAssertEqual(XCTWaiter.wait(for: [completed], timeout: 10), .completed, phoneApp.debugDescription)
        }
        XCTAssertTrue(save.isEnabled, "Settings save must complete before the sheet is dismissed")
    }

    private struct PhoneReceipt {
        let ordinal: UInt64
        let generation: String
        let phase: String
    }

    private func phoneReceipts() -> [PhoneReceipt] {
        let value = phoneElement("phone-control.preview-receipts").value as? String ?? ""
        return value.split(separator: "|").dropFirst().compactMap { raw in
            let fields = Dictionary(
                uniqueKeysWithValues: raw.split(separator: ",").compactMap { field -> (String, String)? in
                    let pair = field.split(separator: "=", maxSplits: 1)
                    guard pair.count == 2 else { return nil }
                    return (String(pair[0]), String(pair[1]))
                })
            guard let rawOrdinal = fields["n"], let ordinal = UInt64(rawOrdinal),
                let generation = fields["g"], let phase = fields["p"]
            else { return nil }
            return PhoneReceipt(ordinal: ordinal, generation: generation, phase: phase)
        }
    }

    private func phoneReceiptBaseline() throws -> UInt64 {
        let readback = phoneElement("phone-control.preview-receipts")
        XCTAssertTrue(readback.waitForExistence(timeout: 5), phoneApp.debugDescription)
        let released = XCTNSPredicateExpectation(
            predicate: NSPredicate { [self] _, _ in
                phoneReceipts().last?.phase == "idle"
            }, object: readback)
        XCTAssertEqual(XCTWaiter.wait(for: [released], timeout: 5), .completed, phoneApp.debugDescription)
        return try XCTUnwrap(phoneReceipts().last?.ordinal)
    }

    private func awaitPhoneReceiptPhase(_ phase: String, after ordinal: UInt64) throws {
        let readback = phoneElement("phone-control.preview-receipts")
        let observed = XCTNSPredicateExpectation(
            predicate: NSPredicate { [self] _, _ in
                phoneReceipts().contains { $0.ordinal > ordinal && $0.phase == phase }
            }, object: readback)
        XCTAssertEqual(
            XCTWaiter.wait(for: [observed], timeout: 5), .completed,
            "Expected actual Rust input receipt \(phase): \(String(describing: readback.value))")
    }

    @discardableResult
    private func awaitPhoneReceipts(_ expected: [String], after ordinal: UInt64) throws -> [PhoneReceipt] {
        let readback = phoneElement("phone-control.preview-receipts")
        let observed = XCTNSPredicateExpectation(
            predicate: NSPredicate { [self] _, _ in
                phoneReceipts().filter { $0.ordinal > ordinal }.map(\.phase) == expected
            }, object: readback)
        XCTAssertEqual(
            XCTWaiter.wait(for: [observed], timeout: 5), .completed,
            "Expected actual Rust input receipts \(expected): \(String(describing: readback.value))")
        let receipts = phoneReceipts().filter { $0.ordinal > ordinal }
        XCTAssertEqual(receipts.map(\.phase), expected)
        XCTAssertTrue(receipts.allSatisfy { $0.generation != "none" })
        return receipts
    }

    private func phoneElement(_ identifier: String) -> XCUIElement {
        phoneApp.descendants(matching: .any)[identifier].firstMatch
    }

    private func keepPhoneScreenshot(_ title: String) {
        let hierarchy = XCTAttachment(string: phoneApp.debugDescription)
        hierarchy.name = title + "-hierarchy"
        hierarchy.lifetime = .keepAlways
        add(hierarchy)
        let attachment = XCTAttachment(screenshot: phoneApp.screenshot())
        attachment.name = title
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
