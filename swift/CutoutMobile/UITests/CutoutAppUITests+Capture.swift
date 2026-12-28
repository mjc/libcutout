import UIKit
import XCTest

extension CutoutAppUITests {
    func testCaptureSettingsWorksheetRecordsSuccessiveValuesAndRetainsAfterRelaunch() throws {
        try assertCaptureSettingsWorksheetRecordsSuccessiveValuesAndRetainsAfterRelaunch()
    }

    func
        testCaptureSettingsWorksheetRecordsSuccessiveValuesAndRetainsAfterRelaunchInDarkAppearanceAtAccessibilityDynamicType()
        throws
    {
        try assertCaptureSettingsWorksheetRecordsSuccessiveValuesAndRetainsAfterRelaunch()
    }

    private func assertCaptureSettingsWorksheetRecordsSuccessiveValuesAndRetainsAfterRelaunch() throws {
        #if !targetEnvironment(simulator)
            throw XCTSkip("Capture research acceptance is restricted to Simulator")
        #endif
        executionTimeAllowance = 360
        app.terminate()
        app.launchEnvironment["CUTOUT_UI_TEST_RIDE_DATABASE_ID"] = UUID().uuidString
        app.launch()
        enterCapture()
        let recording = app.descendants(matching: .any)["capture.screen"]
        let stationary = app.buttons["capture.label.powered_on_stationary.action"]
        scrollElementFrameIntoViewport(
            stationary, in: recording, maxScrolls: 6, occludedBy: app.buttons["capture.stop"]
        )
        stationary.tap()
        XCTAssertEqual(stationary.label, "Stop Stationary")

        func openWorksheet() {
            let record = app.buttons["capture.settings.record"]
            scrollElementFrameIntoViewport(
                record, in: recording, maxScrolls: 8, occludedBy: app.buttons["capture.stop"]
            )
            record.tap()
            XCTAssertTrue(
                app.descendants(matching: .any)["capture.settings.worksheet"].waitForExistence(timeout: 5),
                app.debugDescription
            )
        }
        openWorksheet()
        let worksheet = app.descendants(matching: .any)["capture.settings.worksheet"]
        let saveValues = app.buttons["capture.settings.save"]
        scrollElementFrameIntoViewport(saveValues, in: app, maxScrolls: 4)
        saveValues.tap()
        let validationError = app.staticTexts["capture.settings.error"]
        scrollElementFrameIntoViewport(validationError, in: worksheet, maxScrolls: 8, occludedBy: saveValues)
        XCTAssertEqual(validationError.label, "Choose a device profile.")
        XCTAssertTrue(worksheet.exists, app.debugDescription)
        let cancelWorksheet = app.navigationBars.buttons["Cancel"].firstMatch
        XCTAssertTrue(cancelWorksheet.isHittable, app.debugDescription)
        cancelWorksheet.tap()
        XCTAssertTrue(worksheet.waitForNonExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(recording.waitForExistence(timeout: 5), app.debugDescription)
        for _ in 0..<6 where !stationary.isHittable { recording.swipeDown() }
        scrollElementFrameIntoViewport(
            stationary, in: recording, maxScrolls: 6, occludedBy: app.buttons["capture.stop"]
        )
        XCTAssertEqual(stationary.label, "Stop Stationary")
        XCTAssertTrue(app.buttons["capture.stop"].isEnabled)
        XCTAssertFalse(app.buttons["capture.settings.observations"].exists)
        openWorksheet()
        func findBrightness() -> XCUIElement {
            let search = app.searchFields.firstMatch
            for _ in 0..<4 where !search.isHittable { worksheet.swipeDown() }
            scrollElementFrameIntoViewport(search, in: app, maxScrolls: 4)
            search.tap()
            let currentText = search.value as? String ?? ""
            if currentText != "brightness" {
                let clear = search.buttons["Clear text"]
                if clear.exists && clear.isHittable {
                    clear.tap()
                } else {
                    search.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: currentText.count))
                }
                search.typeText("brightness")
            }
            let brightness = app.textFields["capture.settings.value.display_brightness"]
            scrollElementFrameIntoViewport(brightness, in: worksheet, maxScrolls: 8, occludedBy: saveValues)
            XCTAssertTrue(brightness.waitForExistence(timeout: 5), app.debugDescription)
            return brightness
        }
        let profile = app.buttons["capture.settings.profile"]
        scrollElementFrameIntoViewport(profile, in: worksheet, maxScrolls: 8, occludedBy: saveValues)
        profile.tap()
        let aeroProfile = app.buttons["NOSFET Aero"].firstMatch
        XCTAssertTrue(aeroProfile.waitForExistence(timeout: 5), app.debugDescription)
        aeroProfile.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3)).tap()
        let selectedProfile = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label CONTAINS %@", "NOSFET Aero"), object: profile
        )
        XCTAssertEqual(XCTWaiter.wait(for: [selectedProfile], timeout: 5), .completed, app.debugDescription)
        let earlierObservation = app.switches["Earlier observation"]
        scrollElementFrameIntoViewport(earlierObservation, in: worksheet, maxScrolls: 8, occludedBy: saveValues)
        earlierObservation.switches.firstMatch.tap()
        let earlierTime = app.textFields["capture.settings.time"]
        scrollElementFrameIntoViewport(earlierTime, in: worksheet, maxScrolls: 8, occludedBy: saveValues)
        earlierTime.tap()
        earlierTime.typeText("0")
        app.buttons["capture.settings.keyboard.done"].tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5))
        let brightness = findBrightness()
        brightness.tap()
        brightness.typeText("145")
        app.buttons["capture.settings.keyboard.done"].tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5))
        let note = app.descendants(matching: .any)["capture.settings.note"].firstMatch
        scrollElementFrameIntoViewport(
            note, in: worksheet, maxScrolls: 8, occludedBy: app.buttons["capture.settings.save"]
        )
        note.tap()
        note.typeText("Before brightness change")
        app.buttons["capture.settings.keyboard.done"].tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5))
        scrollElementFrameIntoViewport(saveValues, in: app, maxScrolls: 4, occludedBy: app.keyboards.firstMatch)
        saveValues.tap()
        XCTAssertTrue(worksheet.waitForNonExistence(timeout: 10), app.debugDescription)
        XCTAssertTrue(recording.waitForExistence(timeout: 10), app.debugDescription)
        for _ in 0..<6 where !stationary.isHittable { recording.swipeDown() }
        scrollElementFrameIntoViewport(
            stationary, in: recording, maxScrolls: 6, occludedBy: app.buttons["capture.stop"]
        )
        XCTAssertEqual(stationary.label, "Stop Stationary")

        openWorksheet()
        scrollElementFrameIntoViewport(earlierObservation, in: worksheet, maxScrolls: 8, occludedBy: saveValues)
        XCTAssertEqual(earlierObservation.value as? String, "1")
        earlierObservation.switches.firstMatch.tap()
        XCTAssertEqual(earlierObservation.value as? String, "0")
        let repeatedBrightness = findBrightness()
        XCTAssertEqual(repeatedBrightness.value as? String, "145")
        repeatedBrightness.tap()
        repeatedBrightness.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).doubleTap()
        repeatedBrightness.typeText("30")
        XCTAssertEqual(repeatedBrightness.value as? String, "30", app.debugDescription)
        scrollElementFrameIntoViewport(saveValues, in: app, maxScrolls: 4, occludedBy: app.keyboards.firstMatch)
        saveValues.tap()
        XCTAssertTrue(worksheet.waitForNonExistence(timeout: 10), app.debugDescription)
        let observations = app.buttons["capture.settings.observations"]
        scrollElementFrameIntoViewport(
            observations, in: recording, maxScrolls: 8, occludedBy: app.buttons["capture.stop"]
        )
        observations.tap()
        let review = app.descendants(matching: .any)["capture.settings.review"]
        XCTAssertTrue(review.waitForExistence(timeout: 5))
        scrollElementFrameIntoViewport(app.staticTexts["You recorded, 145 %"], in: review, maxScrolls: 12)
        XCTAssertTrue(app.staticTexts["You recorded, 145 %"].exists)
        let secondObservation = app.staticTexts.matching(
            NSPredicate(format: "label BEGINSWITH[c] %@", "Observation 2 · ")
        ).firstMatch
        scrollElementFrameIntoViewport(secondObservation, in: review, maxScrolls: 12)
        XCTAssertTrue(secondObservation.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertNotEqual(secondObservation.label.lowercased(), "observation 2 · 00:00")
        scrollElementFrameIntoViewport(app.staticTexts["You recorded, 30 %"], in: review, maxScrolls: 12)
        XCTAssertTrue(app.staticTexts["You recorded, 30 %"].exists)
        app.navigationBars.buttons.firstMatch.tap()
        app.buttons["capture.stop"].tap()
        let detail = app.descendants(matching: .any)["captures.detail"]
        XCTAssertTrue(detail.waitForExistence(timeout: 15), app.debugDescription)
        let saved = app.buttons["capture.settings.saved"]
        scrollElementFrameIntoViewport(saved, in: detail, maxScrolls: 12)
        XCTAssertTrue(saved.waitForExistence(timeout: 10), app.debugDescription)
        app.navigationBars.buttons.firstMatch.tap()
        let stored = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "captures.database."))
            .firstMatch
        XCTAssertTrue(stored.waitForExistence(timeout: 10), app.debugDescription)
        let captureID = stored.identifier
        app.terminate()
        app.launch()
        app.tabBars.buttons["More"].tap()
        let captures = app.buttons["more.captures"]
        scrollElementFrameIntoViewport(captures, in: app.descendants(matching: .any)["more.screen"], maxScrolls: 8)
        captures.tap()
        app.buttons[captureID].tap()
        let restoredSaved = app.buttons["capture.settings.saved"]
        scrollElementFrameIntoViewport(restoredSaved, in: app.collectionViews.firstMatch, maxScrolls: 12)
        restoredSaved.tap()
        let restoredReview = app.descendants(matching: .any)["capture.settings.review"]
        XCTAssertTrue(restoredReview.waitForExistence(timeout: 5))
        scrollElementFrameIntoViewport(app.staticTexts["You recorded, 145 %"], in: restoredReview, maxScrolls: 12)
        XCTAssertTrue(app.staticTexts["You recorded, 145 %"].waitForExistence(timeout: 10))
        scrollElementFrameIntoViewport(app.staticTexts["You recorded, 30 %"], in: restoredReview, maxScrolls: 12)
        XCTAssertTrue(app.staticTexts["You recorded, 30 %"].exists)
        retainCaptureScreenshot("Capture settings retained after relaunch")
    }

    func testCaptureAnnotationUsesOneStatefulAccessibleAction() {
        enterCapture()
        app.buttons["captures.labels"].tap()

        let rideActions = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH %@", "capture.label.ride.")
        )
        let action = app.buttons["capture.label.ride.action"]
        XCTAssertEqual(rideActions.count, 1)
        XCTAssertTrue(action.waitForExistence(timeout: 5))
        XCTAssertEqual(action.label, "Start Ride")

        action.tap()
        XCTAssertEqual(action.label, "Stop Ride")

        action.tap()
        XCTAssertEqual(action.label, "Start Ride")
    }

    func testCaptureNavigationPreservesRecordingAndLabels() {
        enterCapture()
        app.buttons["captures.labels"].tap()
        app.buttons["capture.label.ride.action"].tap()
        let back = app.navigationBars["Recording"].buttons["BackButton"]
        XCTAssertTrue(back.isHittable)
        back.tap()
        XCTAssertTrue(app.descendants(matching: .any)["captures.home"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["captures.new"].isEnabled)
        app.buttons["captures.active"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["capture.screen"].waitForExistence(timeout: 5))
        app.buttons["captures.labels"].tap()
        XCTAssertEqual(app.buttons["capture.label.ride.action"].label, "Stop Ride")
        XCTAssertTrue(app.buttons["capture.stop"].isEnabled)
    }

    func testCaptureLabelCapacityPreservesActiveLabelsAndCanSave() {
        enterCapture()
        app.buttons["captures.labels"].tap()
        let screen = app.descendants(matching: .any)["capture.screen"]
        let ride = app.buttons["capture.label.ride.action"]
        let balance = app.buttons["capture.label.balancing.action"]
        let charging = app.buttons["capture.label.charging.action"]
        scrollElementFrameIntoViewport(ride, in: screen, maxScrolls: 8)
        ride.tap()
        scrollElementFrameIntoViewport(balance, in: screen, maxScrolls: 8)
        balance.tap()
        scrollElementFrameIntoViewport(charging, in: screen, maxScrolls: 8)
        charging.tap()
        let rejection = app.alerts["Label wasn't recorded"]
        XCTAssertTrue(rejection.waitForExistence(timeout: 5))
        rejection.buttons["OK"].tap()
        XCTAssertEqual(ride.label, "Stop Ride")
        XCTAssertEqual(balance.label, "Stop Balance")
        XCTAssertEqual(charging.label, "Start Charge")
        app.buttons["capture.stop"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["captures.detail"].waitForExistence(timeout: 10))
        XCTAssertFalse(app.alerts["Label wasn't recorded"].exists)
    }

    func testCaptureLibraryDoneDismissesSetupWithoutEndingRecording() {
        enterCapture()
        let back = app.navigationBars["Recording"].buttons["BackButton"]
        XCTAssertTrue(back.isHittable)
        back.tap()
        app.tabBars.buttons["Devices"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["device-picker.screen"].waitForExistence(timeout: 5))
        app.tabBars.buttons["More"].tap()
        XCTAssertTrue(app.buttons["captures.active"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["captures.new"].isEnabled)
    }

    func testCaptureExposesTypedWriterHealthDetails() {
        enterCapture()
        app.buttons["captures.technical"].tap()

        for rowID in [
            "capture-elapsed",
            "capture-packets",
            "capture-file-size",
            "capture-queued-messages",
            "capture-writer-health",
        ] {
            let row = app.descendants(matching: .any)["dashboard.key-value.\(rowID)"]
            XCTAssertTrue(row.waitForExistence(timeout: 5), app.debugDescription)
            XCTAssertFalse(row.label.isEmpty)
            XCTAssertFalse((row.value as? String)?.isEmpty ?? true)
        }

        let writer = app.descendants(matching: .any)["dashboard.key-value.capture-writer-health"]
        let pendingWrites = app.descendants(matching: .any)["dashboard.key-value.capture-queued-messages"]

        XCTAssertEqual(pendingWrites.value as? String, "0")
        XCTAssertEqual(writer.value as? String, "Healthy")
    }

    func testFinishCaptureOpensSavedArtifactAndShareSheet() throws {
        _ = try finishCaptureAndOpenArtifact()
        let prepareShare = app.buttons["captures.share"]
        let prepareReady = XCTNSPredicateExpectation(
            predicate: NSPredicate {
                _, _ in prepareShare.exists && prepareShare.isEnabled && prepareShare.isHittable
            }, object: prepareShare
        )
        XCTAssertEqual(XCTWaiter.wait(for: [prepareReady], timeout: 10), .completed, app.debugDescription)
        prepareShare.tap()
        let share = app.buttons["captures.share.link"]
        let ready = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in share.exists && share.isEnabled && share.isHittable }, object: share
        )
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 10), .completed, app.debugDescription)
        share.tap()
        XCTAssertTrue(app.otherElements["ActivityListView"].waitForExistence(timeout: 5), app.debugDescription)
    }

    func testFinishCapturePrivateSendCanBeDeclinedAndCancelledWithoutLosingLocalShareAfterRelaunch() throws {
        #if !targetEnvironment(simulator)
            throw XCTSkip("Private capture Send regression is restricted to Simulator")
        #endif
        executionTimeAllowance = 180
        app.terminate()
        app.launchEnvironment["CUTOUT_UI_TEST_RIDE_DATABASE_ID"] = UUID().uuidString
        app.launch()

        func waitForReady(_ element: XCUIElement) {
            let ready = XCTNSPredicateExpectation(
                predicate: NSPredicate { _, _ in element.exists && element.isEnabled && element.isHittable },
                object: element
            )
            XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 10), .completed, app.debugDescription)
        }

        // Database captures finish durably before an explicit file export.
        enterCapture()
        let finish = app.buttons["capture.stop"]
        waitForReady(finish)
        finish.tap()
        let detail = app.descendants(matching: .any)["captures.detail"]
        XCTAssertTrue(detail.waitForExistence(timeout: 10), app.debugDescription)
        let review = app.buttons["captures.send.review"]
        scrollElementFrameIntoViewport(review, in: detail, maxScrolls: 12)
        waitForReady(review)
        XCTAssertFalse(app.descendants(matching: .any)["captures.send.receipt"].exists)
        review.tap()

        // Only review the locally prepared snapshot; this test never confirms Send.
        let confirmation = app.sheets["Send this capture privately?"]
        let confirm = confirmation.buttons.matching(identifier: "captures.send.confirm").firstMatch
        waitForReady(confirm)
        let disclosure = app.staticTexts.matching(
            NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", "Music is excluded.", "CutOut maintainer")
        ).firstMatch
        XCTAssertTrue(disclosure.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(disclosure.label.contains("raw Bluetooth evidence"), disclosure.label)
        XCTAssertTrue(disclosure.label.contains("event order and timing"), disclosure.label)
        XCTAssertTrue(disclosure.label.contains("device and platform identifiers"), disclosure.label)
        XCTAssertTrue(
            disclosure.label.contains("A matching receipt starts removal of the local capture payload."),
            disclosure.label)
        let decline = app.buttons["Not now"]
        if decline.waitForExistence(timeout: 2) {
            waitForReady(decline)
            decline.tap()
        } else {
            // Native popover presentation omits its cancel-role button.
            let dismiss = app.otherElements["PopoverDismissRegion"]
            guard dismiss.waitForExistence(timeout: 5), confirmation.exists else {
                XCTFail("Expected the native confirmation popover and its dismissal region")
                return
            }
            let outside = dismiss.coordinate(withNormalizedOffset: CGVector(dx: 0.05, dy: 0.5))
            guard dismiss.frame.contains(outside.screenPoint), !confirmation.frame.contains(outside.screenPoint) else {
                XCTFail("The dismissal coordinate must be outside the confirmation")
                return
            }
            outside.tap()
        }
        let dismissed = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in !confirmation.exists }, object: confirmation
        )
        XCTAssertEqual(XCTWaiter.wait(for: [dismissed], timeout: 5), .completed, app.debugDescription)
        XCTAssertTrue(detail.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(app.descendants(matching: .any)["captures.send.receipt"].exists)

        let cancel = app.buttons["captures.send.cancel"]
        scrollElementFrameIntoViewport(cancel, in: detail, maxScrolls: 8)
        waitForReady(cancel)
        cancel.tap()
        let cancelled = app.staticTexts["Send cancelled"]
        XCTAssertTrue(cancelled.waitForExistence(timeout: 10), app.debugDescription)
        XCTAssertFalse(app.descendants(matching: .any)["captures.send.receipt"].exists)
        XCTAssertFalse(app.descendants(matching: .any)["captures.send.error"].exists)
        retainCaptureScreenshot("Private Send declined and cancelled; local capture retained")

        app.navigationBars.buttons.firstMatch.tap()
        let home = app.descendants(matching: .any)["captures.home"]
        XCTAssertTrue(home.waitForExistence(timeout: 5), app.debugDescription)
        let storedCapture = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "captures.database."))
            .firstMatch
        XCTAssertTrue(storedCapture.waitForExistence(timeout: 10), app.debugDescription)
        let storedCaptureID = storedCapture.identifier
        app.terminate()
        app.launch()

        let moreButton = app.tabBars.buttons["More"]
        waitForReady(moreButton)
        moreButton.tap()
        let moreScreen = app.descendants(matching: .any)["more.screen"]
        XCTAssertTrue(moreScreen.waitForExistence(timeout: 5), app.debugDescription)
        let captures = app.buttons["more.captures"]
        scrollElementFrameIntoViewport(captures, in: moreScreen, maxScrolls: 8)
        waitForReady(captures)
        captures.tap()
        XCTAssertTrue(home.waitForExistence(timeout: 5), app.debugDescription)
        let restoredCapture = app.buttons[storedCaptureID]
        waitForReady(restoredCapture)
        restoredCapture.tap()
        assertStoredCaptureDetail()
        let restoredDetail = app.collectionViews.firstMatch
        let restoredCancelled = app.staticTexts["Send cancelled"]
        scrollElementFrameIntoViewport(restoredCancelled, in: restoredDetail, maxScrolls: 12)
        XCTAssertFalse(app.descendants(matching: .any)["captures.send.receipt"].exists)
        let sendAgain = app.buttons["captures.send"]
        scrollElementFrameIntoViewport(sendAgain, in: restoredDetail, maxScrolls: 12)
        XCTAssertTrue(sendAgain.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(app.buttons["captures.send.review"].exists)

        let export = app.buttons["Export recording"]
        scrollElementFrameIntoViewport(export, in: restoredDetail, maxScrolls: 12)
        waitForReady(export)
        export.tap()
        let restoredShare = app.buttons["Share recording"]
        waitForReady(restoredShare)
        restoredShare.tap()
        XCTAssertTrue(app.otherElements["ActivityListView"].waitForExistence(timeout: 5), app.debugDescription)
    }

    func testFinishCapturePrivateSendLiveUnsupportedFixturePersistsReceiptAndDeletesOnlySentCopy() throws {
        try assertLivePrivateCaptureSend(fixture: .unknownDevice, caseName: "unsupported")
    }

    func testFinishCapturePrivateSendLiveUnverifiedFixturePersistsReceiptAndDeletesOnlySentCopy() throws {
        try assertLivePrivateCaptureSend(fixture: .probeDevice, caseName: "unverified")
    }

    private func assertLivePrivateCaptureSend(fixture: Fixture, caseName: String) throws {
        #if !targetEnvironment(simulator)
            throw XCTSkip("Live private Send acceptance is restricted to Simulator")
        #endif
        guard ProcessInfo.processInfo.environment["CUTOUT_UI_TEST_PRIVATE_SEND_LIVE"] == "1" else {
            throw XCTSkip("Set CUTOUT_UI_TEST_PRIVATE_SEND_LIVE=1 to send synthetic captures to the production service")
        }
        executionTimeAllowance = 240
        app.terminate()
        app.launchArguments =
            fixture.launchArguments + [
                "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryL",
                "-CUTOUT_UI_TEST_MUSIC", "silent", "-io.cutout.music.monitoring.enabled", "NO",
            ]
        app.launchEnvironment = fixture.launchEnvironment
        let databaseID = UUID().uuidString
        app.launchEnvironment["CUTOUT_UI_TEST_RIDE_DATABASE_ID"] = databaseID
        app.launch()

        func waitForReady(_ element: XCUIElement) {
            let ready = XCTNSPredicateExpectation(
                predicate: NSPredicate { _, _ in element.exists && element.isEnabled && element.isHittable },
                object: element
            )
            XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 10), .completed, app.debugDescription)
        }

        func receiptOperationID(in container: XCUIElement) throws -> String {
            let receipt = app.descendants(matching: .any)["captures.send.receipt"]
            scrollElementFrameIntoViewport(
                receipt, in: container, maxScrolls: 12
            )
            XCTAssertTrue(receipt.waitForExistence(timeout: 60), app.debugDescription)
            let values =
                [receipt.label, receipt.value as? String ?? ""]
                + receipt.staticTexts.allElementsBoundByIndex.map(\.label)
            let components = values.flatMap { $0.components(separatedBy: CharacterSet(charactersIn: " ,\n")) }
            return try XCTUnwrap(components.first(where: { UUID(uuidString: $0) != nil }), "Expected a receipt UUID")
        }

        // These existing scan fixtures exercise native entry and the real service,
        // not Bluetooth hardware or raw notification delivery.
        let captureSetup = openCaptureSetup()
        let description = app.textFields["captures.description"]
        waitForReady(description)
        description.tap()
        description.typeText("Synthetic \(caseName) fixture; no hardware measurement; acceptance \(databaseID).")
        let start = app.buttons["captures.start"]
        scrollElementFrameIntoViewport(start, in: captureSetup, maxScrolls: 8)
        waitForReady(start)
        start.tap()
        let recording = app.descendants(matching: .any)["capture.screen"]
        XCTAssertTrue(recording.waitForExistence(timeout: 10), app.debugDescription)
        let annotation = reachableCaptureAnnotation("ride", in: recording)
        waitForReady(annotation)
        annotation.tap()
        let finish = app.buttons["capture.stop"]
        scrollElementFrameIntoViewport(finish, in: recording, maxScrolls: 8)
        waitForReady(finish)
        finish.tap()
        let detail = app.descendants(matching: .any)["captures.detail"]
        XCTAssertTrue(detail.waitForExistence(timeout: 10), app.debugDescription)
        XCTAssertFalse(app.descendants(matching: .any)["captures.send.receipt"].exists)

        let review = app.buttons["captures.send.review"]
        scrollElementFrameIntoViewport(review, in: detail, maxScrolls: 12)
        waitForReady(review)
        review.tap()
        let confirmation = app.sheets["Send this capture privately?"]
        let confirm = confirmation.buttons.matching(identifier: "captures.send.confirm").firstMatch
        waitForReady(confirm)
        let disclosure = app.staticTexts.matching(
            NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", "Music is excluded.", "CutOut maintainer")
        ).firstMatch
        XCTAssertTrue(disclosure.waitForExistence(timeout: 5), app.debugDescription)
        let identity = XCTAttachment(string: "Synthetic \(caseName) fixture; isolated database \(databaseID)")
        identity.name = "Live private Send cleanup identity"
        identity.lifetime = .keepAlways
        add(identity)
        var operationIDForCleanup: String?
        livePrivateSendCleanup = { [weak self] in
            self?.bestEffortDeleteLivePrivateCapture(
                databaseID: databaseID, caseName: caseName, operationID: operationIDForCleanup
            )
        }
        confirm.tap()
        let operationID = try receiptOperationID(in: detail)
        operationIDForCleanup = operationID
        let receipt = XCTAttachment(string: "Synthetic \(caseName) fixture; production operation \(operationID)")
        receipt.name = "Live private Send receipt"
        receipt.lifetime = .keepAlways
        add(receipt)
        XCTAssertTrue(app.staticTexts["Received privately"].exists, app.debugDescription)
        XCTAssertFalse(app.descendants(matching: .any)["captures.send.error"].exists)

        app.navigationBars.buttons.firstMatch.tap()
        let home = app.descendants(matching: .any)["captures.home"]
        XCTAssertTrue(home.waitForExistence(timeout: 5), app.debugDescription)
        let storedCapture = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "captures.database."))
            .firstMatch
        XCTAssertTrue(storedCapture.waitForExistence(timeout: 10), app.debugDescription)
        let storedCaptureID = storedCapture.identifier
        app.terminate()
        app.launch()
        let moreButton = app.tabBars.buttons["More"]
        waitForReady(moreButton)
        moreButton.tap()
        let moreScreen = app.descendants(matching: .any)["more.screen"]
        XCTAssertTrue(moreScreen.waitForExistence(timeout: 5), app.debugDescription)
        let captures = app.buttons["more.captures"]
        scrollElementFrameIntoViewport(captures, in: moreScreen, maxScrolls: 8)
        waitForReady(captures)
        captures.tap()
        XCTAssertTrue(home.waitForExistence(timeout: 5), app.debugDescription)
        let restoredCapture = app.buttons[storedCaptureID]
        waitForReady(restoredCapture)
        restoredCapture.tap()
        assertStoredCaptureDetail()
        let restoredDetail = app.collectionViews.firstMatch
        XCTAssertEqual(try receiptOperationID(in: restoredDetail), operationID)
        XCTAssertFalse(app.buttons["captures.send.delete"].exists)
        livePrivateSendCleanup = nil
        XCTAssertFalse(app.descendants(matching: .any)["captures.send.error"].exists)
        retainCaptureScreenshot("Synthetic \(caseName) sent; server copy kept")
    }

    /// Failure cleanup never invokes assertion helpers: the original test failure
    /// must not prevent an attempt to remove its synthetic production submission.
    private func bestEffortDeleteLivePrivateCapture(databaseID: String, caseName: String, operationID: String?) {
        let deadline = Date().addingTimeInterval(60)
        var recoveredOperationID = operationID
        var removed = false
        defer {
            let evidence = XCTAttachment(
                string:
                    "Synthetic \(caseName); database \(databaseID); operation \(recoveredOperationID ?? "not recovered"); "
                    + (removed ? "cleanup confirmed" : "cleanup unconfirmed; retain this database for operator cleanup")
            )
            evidence.name = "Live private Send failure cleanup"
            evidence.lifetime = .keepAlways
            add(evidence)
        }

        func tapIfReachable(_ element: XCUIElement, in container: XCUIElement, maxScrolls: Int = 8) -> Bool {
            for attempt in 0...maxScrolls {
                guard Date() < deadline else { return false }
                if element.exists, element.isEnabled, element.isHittable {
                    element.tap()
                    return true
                }
                guard attempt < maxScrolls, container.exists else { return false }
                if element.exists, element.frame.maxY < container.frame.minY {
                    container.swipeDown()
                } else {
                    container.swipeUp()
                }
            }
            return false
        }

        app.terminate()
        app.launch()
        let moreButton = app.tabBars.buttons["More"]
        guard moreButton.waitForExistence(timeout: 5), tapIfReachable(moreButton, in: app) else { return }
        guard tapIfReachable(app.buttons["more.captures"], in: app.collectionViews.firstMatch) else { return }
        let stored = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "captures.database."))
            .firstMatch
        guard stored.waitForExistence(timeout: 5), tapIfReachable(stored, in: app.collectionViews.firstMatch) else {
            return
        }
        let receipt = app.descendants(matching: .any)["captures.send.receipt"]
        if receipt.waitForExistence(timeout: 5) {
            let values =
                [receipt.label, receipt.value as? String ?? ""]
                + receipt.staticTexts.allElementsBoundByIndex.map(\.label)
            recoveredOperationID = values.first(where: { UUID(uuidString: $0) != nil }) ?? recoveredOperationID
        }
        let detail = app.collectionViews.firstMatch
        if tapIfReachable(app.buttons["captures.send.cancel"], in: detail) {
            removed = app.staticTexts["Send cancelled"].waitForExistence(timeout: max(0, deadline.timeIntervalSinceNow))
        }
    }

    func testFinishCaptureOpensAccessibleSavedArtifactInLightAppearanceAtAccessibilityDynamicType() throws {
        _ = try finishCaptureAndOpenArtifact()
        try performVisibleLayoutAccessibilityAudit()
    }

    func testFinishCaptureOpensAccessibleSavedArtifactInDarkAppearanceAtAccessibilityDynamicType() throws {
        _ = try finishCaptureAndOpenArtifact()
        try performVisibleLayoutAccessibilityAudit()
    }

    func
        testFinishCaptureOpensAccessibleSavedArtifactWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        _ = try finishCaptureAndOpenArtifact(usesLocalizedText: true)
        try performVisibleLayoutAccessibilityAudit()
    }

    private func finishCaptureAndOpenArtifact(usesLocalizedText: Bool = false) throws -> XCUIElement {
        enterCapture()
        let finish = app.buttons["capture.stop"]
        XCTAssertTrue(finish.waitForExistence(timeout: 5))
        assertMinimumControlDimension(finish.frame.height)
        finish.tap()
        let detail = app.descendants(matching: .any)["captures.detail"]
        XCTAssertTrue(detail.waitForExistence(timeout: 10), app.debugDescription)
        let share = app.buttons["captures.share"]
        scrollElementFrameIntoViewport(share, in: detail, maxScrolls: 8)
        XCTAssertFalse(app.descendants(matching: .any)["capture.screen"].exists)
        retainCaptureScreenshot("Saved capture")
        XCTAssertFalse(app.buttons["device-picker.capture-status"].exists)
        if usesLocalizedText { XCTAssertFalse(share.label.isEmpty) }
        return detail
    }

    func testFinishCaptureFailureKeepsCaptureScreenVisible() throws {
        try assertFinishCaptureFailureKeepsCaptureScreenAccessible(
            auditExclusions: .dynamicType
        )
    }

    func testBackgroundFlushFailureRemainsVisibleAfterReactivatingCaptureAtAccessibilityDynamicType() throws {
        enterCapture()
        XCUIDevice.shared.press(.home)
        app.activate()
        let status = app.descendants(matching: .any)["capture.status"]
        XCTAssertTrue(status.waitForExistence(timeout: 5))
        let failure = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label CONTAINS %@", "Couldn’t save"), object: status
        )
        XCTAssertEqual(XCTWaiter.wait(for: [failure], timeout: 5), .completed)
        XCTAssertTrue(app.buttons["capture.stop"].isEnabled)
        XCTAssertFalse(app.buttons["captures.share"].exists)
        try performVisibleLayoutAccessibilityAudit()
    }

    func testBackgroundFlushRealWriterRemainsUsableAfterReactivatingCaptureAtAccessibilityDynamicType() throws {
        enterCapture()
        XCUIDevice.shared.press(.home)
        app.activate()
        let capture = app.descendants(matching: .any)["capture.screen"]
        XCTAssertTrue(capture.waitForExistence(timeout: 5))
        let finish = app.buttons["capture.stop"]
        XCTAssertTrue(finish.isHittable)
        finish.tap()
        XCTAssertTrue(app.descendants(matching: .any)["captures.detail"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["captures.share"].exists)
        try performVisibleLayoutAccessibilityAudit()
    }

    func testFinishCaptureFailureKeepsCaptureScreenAccessibleAtAccessibilityDynamicType() throws {
        try assertFinishCaptureFailureKeepsCaptureScreenAccessible()
    }

    func testFinishCaptureFailureKeepsCaptureScreenAccessibleInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertFinishCaptureFailureKeepsCaptureScreenAccessible()
    }

    func testFinishCaptureFailureKeepsCaptureScreenAccessibleInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertFinishCaptureFailureKeepsCaptureScreenAccessible()
    }

    func testFinishCaptureFailureKeepsCaptureScreenAccessibleWithPseudolocalizedTextAtAccessibilityDynamicType() throws
    {
        try assertFinishCaptureFailureKeepsCaptureScreenAccessible(usesLocalizedText: true)
    }

    func
        testFinishCaptureFailureKeepsCaptureScreenAccessibleWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertFinishCaptureFailureKeepsCaptureScreenAccessible(usesLocalizedText: true)
    }

    func testFinishCaptureFailureKeepsCaptureScreenAccessibleInRightToLeftLayout() throws {
        try assertFinishCaptureFailureKeepsCaptureScreenAccessible()
    }

    private func assertFinishCaptureFailureKeepsCaptureScreenAccessible(
        usesLocalizedText: Bool = false,
        auditExclusions: XCUIAccessibilityAuditType = []
    ) throws {
        enterCapture()
        let finish = app.buttons["capture.stop"]
        let status = app.descendants(matching: .any)["capture.status"]
        let previous = status.label
        XCTAssertTrue(finish.isHittable)
        finish.tap()
        let changed = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label != %@ AND label != %@", previous, ""), object: status
        )
        XCTAssertEqual(XCTWaiter.wait(for: [changed], timeout: 5), .completed)
        XCTAssertTrue(app.descendants(matching: .any)["capture.screen"].exists)
        XCTAssertFalse(app.buttons["captures.share"].exists)
        XCTAssertTrue(finish.isEnabled, "A failed flush must permit retry")
        XCTAssertTrue(finish.isHittable)
        if !usesLocalizedText { XCTAssertTrue(status.label.contains("Couldn’t save")) }
        try performVisibleLayoutAccessibilityAudit(excluding: auditExclusions)
    }

    func testCaptureExclusivePedalModeLeavesOneActiveAccessibleAction() {
        enterCapture()
        app.buttons["captures.labels"].tap()

        let screen = app.descendants(matching: .any)["capture.screen"]
        let hardPedals = app.buttons["capture.label.pedals_hard.action"]
        let softPedals = app.buttons["capture.label.pedals_soft.action"]
        let finish = app.buttons["capture.stop"]

        scrollElementFrameIntoViewport(hardPedals, in: screen, maxScrolls: 8, occludedBy: finish)
        hardPedals.tap()
        XCTAssertEqual(hardPedals.label, "Stop Pedals hard")

        scrollElementFrameIntoViewport(softPedals, in: screen, maxScrolls: 8, occludedBy: finish)
        softPedals.tap()
        XCTAssertEqual(hardPedals.label, "Start Pedals hard")
        XCTAssertEqual(softPedals.label, "Stop Pedals soft")
    }

    func testCapturePassesAccessibilityAuditAtAccessibilityDynamicType() throws {
        try assertCaptureAccessibility()
    }

    func testCapturePassesAccessibilityAuditInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertCaptureAccessibility()
    }

    func testCapturePassesAccessibilityAuditInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertCaptureAccessibility(ignoringNilElementContrastWarning: true)
    }

    func testCapturePassesAccessibilityAuditWithPseudolocalizedTextAtAccessibilityDynamicType() throws {
        try assertCaptureAccessibility()

        let stopCapture = app.buttons["capture.stop"]
        XCTAssertFalse(stopCapture.label.isEmpty)
        XCTAssertNotEqual(
            stopCapture.label,
            "Finish capture",
            "The pseudolocalized launch did not expand catalog-backed Capture copy"
        )
    }

    func testCapturePassesAccessibilityAuditInRightToLeftLayout() throws {
        try assertCaptureAccessibility()
    }

    func testCapturePassesAccessibilityAuditInLandscapeAtAccessibilityDynamicType() throws {
        try assertCaptureAccessibility()
    }

    func
        testCapturePassesAccessibilityAuditWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertCaptureAccessibility(exercisesLabels: false)
    }

    func testProductionPickerPassesAccessibilityAudit() throws {
        try assertProductionPickerAccessibility()
    }

    func testProductionPickerPassesAccessibilityAuditInLightAppearance() throws {
        try assertProductionPickerAccessibility()
    }

    func testProductionPickerPassesAccessibilityAuditInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertProductionPickerAccessibility()
    }

    func testProductionPickerPassesAccessibilityAuditInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertProductionPickerAccessibility()
    }

    func testProductionPickerPassesAccessibilityAuditInRightToLeftLayout() throws {
        try assertProductionPickerAccessibility()
    }

    func testProductionPickerPassesAccessibilityAuditInLandscapeAtAccessibilityDynamicType() throws {
        try assertProductionPickerAccessibility()
    }

    func testProductionPickerPassesAccessibilityAuditWithPseudolocalizedTextAtAccessibilityDynamicType() throws {
        try assertProductionPickerAccessibility(assertsPseudolocalizedCopy: true)
    }

    func
        testProductionPickerPassesAccessibilityAuditWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertProductionPickerAccessibility(assertsPseudolocalizedCopy: true)
    }

    func testProductionSurfacesPassAccessibilityAudit() throws {
        let picker = app.descendants(matching: .any)["device-picker.screen"]
        XCTAssertTrue(picker.waitForExistence(timeout: 5))
        try performVisibleLayoutAccessibilityAudit()

        XCTAssertTrue(pairAvailableDevice(.vesc))
        guard connectedScreen(timeout: 20) != nil else {
            XCTFail("The deterministic VESC fixture did not open its Ride screen")
            return
        }
        defer { disconnectIfConnected() }

        let speed = app.descendants(matching: .any)["ride.hero.speed"]
        XCTAssertTrue(speed.exists)
        XCTAssertFalse((speed.value as? String)?.isEmpty ?? true)
        try performVisibleLayoutAccessibilityAudit(
            // This default-size route owns semantics and clipping. The
            // Accessibility-XXXL VESC route owns rendered Dynamic Type.
            excluding: .dynamicType,
            ignoringUnavailableMetricPlaceholderContrastWarning: true
        )
    }

    func testPickerSurfaceRemainsReachableAtAccessibilityDynamicType() throws {
        let screen = app.descendants(matching: .any)["device-picker.screen"]
        XCTAssertTrue(screen.waitForExistence(timeout: 5))
        XCTAssertTrue(app.tabBars.buttons["More"].isHittable)
        XCTAssertFalse(app.buttons["device-picker.capture-status"].exists)
        try performVisibleLayoutAccessibilityAudit()
    }

    func testCaptureSetupControlsRemainReachableAtAccessibilityDynamicType() throws {
        try assertCaptureSetupAccessible()
    }

    func testCaptureSetupControlsRemainReachableInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertCaptureSetupAccessible()
    }

    func testCaptureSetupControlsRemainReachableInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertCaptureSetupAccessible()
    }

    func testCaptureSetupKeyboardWorkflowRemainsReachableAtAccessibilityDynamicType() throws {
        let setup = openCaptureSetup()
        let description = app.textFields["captures.description"]
        XCTAssertTrue(description.waitForExistence(timeout: 5))
        description.tap()
        description.typeText("Testing Bluetooth reception")
        XCTAssertTrue(app.buttons["captures.start"].isEnabled)
        setup.swipeUp()
        XCTAssertTrue(app.buttons["captures.start"].isHittable)
    }

    func testCaptureSetupCancelReturnsToLibraryAtAccessibilityDynamicType() {
        _ = openCaptureSetup()
        // Dismiss the new-capture sheet without touching the writer or transport.
        let cancel = app.buttons["captures.cancel"]
        XCTAssertTrue(cancel.isHittable)
        cancel.tap()
        XCTAssertTrue(app.descendants(matching: .any)["captures.home"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["captures.new"].isEnabled)
    }

    func testCaptureSetupControlsRemainReachableInRightToLeftLayout() throws {
        try assertCaptureSetupAccessible(exercisesKeyboard: true)
    }

    func testCaptureSetupControlsRemainReachableInLandscapeAtAccessibilityDynamicType() throws {
        try assertCaptureSetupAccessible(exercisesKeyboard: true)
    }

    private func assertCaptureSetupAccessible(
        exercisesKeyboard: Bool = false
    ) throws {
        let setup = openCaptureSetup()
        let description = app.textFields["captures.description"]
        XCTAssertTrue(description.waitForExistence(timeout: 5))
        if exercisesKeyboard {
            description.tap()
            description.typeText("Capture note")
            setup.swipeUp()
        }
        let start = app.buttons["captures.start"]
        for _ in 0..<6 where !start.isHittable { setup.swipeUp() }
        XCTAssertTrue(start.isHittable)
        XCTAssertTrue(start.isEnabled)
        try performVisibleLayoutAccessibilityAudit()
    }

    func
        testCaptureSetupPassesAccessibilityAuditWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertCaptureSetupAccessible()
    }
}
