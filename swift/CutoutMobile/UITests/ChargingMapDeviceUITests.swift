import CoreLocation
import UIKit
import XCTest

@MainActor
final class ChargingMapDeviceUITests: XCTestCase {
    private let acceptanceDatabaseID = UUID().uuidString

    func testTwoClientsConvergeThroughService() async throws {
        continueAfterFailure = false
        executionTimeAllowance = 360
        #if !targetEnvironment(simulator)
            throw XCTSkip("Charging service acceptance requires Simulator")
        #endif
        guard let baseURLString = ProcessInfo.processInfo.environment["CUTOUT_UI_TEST_CHARGING_SERVICE_BASE_URL"] else {
            throw XCTSkip("Run scripts/run-charging-service-ui-tests.py")
        }
        let baseURL = try XCTUnwrap(URL(string: baseURLString), "Invalid charging service base URL")
        let runID = UUID().uuidString
        let owner = serviceSyncApp(baseURL: baseURL, clientID: runID + "-a")
        let voter = serviceSyncApp(baseURL: baseURL, clientID: runID + "-b")
        defer {
            owner.terminate()
            voter.terminate()
        }
        let originalNote = "Service sync outlet."
        let updatedNote = "Service sync outlet. Use the north entrance."

        openCharging(owner)
        XCTAssertTrue(owner.buttons["charging.empty.add"].waitForExistence(timeout: 20), owner.debugDescription)
        createFreeSpot(in: owner, note: originalNote)
        var serviceState = try await waitForServiceState(at: baseURL) { $0.spot?.access_note == originalNote }
        owner.terminate()

        openCharging(voter)
        let voterPin = servicePin(in: voter)
        XCTAssertTrue(voterPin.waitForExistence(timeout: 20), voter.debugDescription)
        voterPin.tap()
        XCTAssertTrue(voter.staticTexts["charging.selected.access-note"].label.contains(originalNote))
        for (buttonID, up, down) in [
            ("charging.vote.up", 1, 0), ("charging.vote.down", 0, 1),
            ("charging.vote.down", 0, 0),
        ] {
            let button = voter.buttons[buttonID]
            XCTAssertTrue(button.waitForExistence(timeout: 5), voter.debugDescription)
            button.tap()
            let previousSequence = serviceState.change_sequence
            serviceState = try await waitForServiceState(at: baseURL) {
                $0.change_sequence > previousSequence && $0.spot?.votes.up == up && $0.spot?.votes.down == down
            }
        }
        attachScreenshot(voter, name: "Independent client reads and votes on the service spot")
        voter.terminate()

        openCharging(owner)
        XCTAssertTrue(servicePin(in: owner).waitForExistence(timeout: 20), owner.debugDescription)
        try await setServiceOffline(true, at: baseURL)
        servicePin(in: owner).tap()
        openServiceDetails(in: owner, actionID: "charging.details.edit")
        owner.buttons["charging.details.edit"].tap()
        let access = owner.descendants(matching: .any)["charging.editor.access-note"].firstMatch
        revealChargingControl(access, in: owner, direction: .down)
        access.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.9)).tap()
        access.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: originalNote.count) + updatedNote)
        XCTAssertEqual(access.value as? String, updatedNote, owner.debugDescription)
        dismissChargingKeyboard(in: owner)
        owner.buttons["charging.editor.save"].tap()
        XCTAssertTrue(owner.buttons["charging.sync.retry"].waitForExistence(timeout: 20), owner.debugDescription)
        owner.terminate()

        openCharging(owner)
        XCTAssertTrue(servicePin(in: owner).waitForExistence(timeout: 20), owner.debugDescription)
        servicePin(in: owner).tap()
        XCTAssertTrue(
            owner.staticTexts["charging.selected.access-note"].label.contains(updatedNote), owner.debugDescription)
        let ownerRetry = owner.buttons["charging.sync.retry"]
        XCTAssertTrue(ownerRetry.waitForExistence(timeout: 20), owner.debugDescription)
        attachScreenshot(owner, name: "Queued offline edit survives app relaunch")
        try await setServiceOffline(false, at: baseURL)
        ownerRetry.tap()
        _ = try await waitForServiceState(at: baseURL) { $0.spot?.access_note == updatedNote }
        owner.terminate()

        try await setServiceOffline(true, at: baseURL)
        openCharging(voter)
        XCTAssertTrue(servicePin(in: voter).waitForExistence(timeout: 20), voter.debugDescription)
        servicePin(in: voter).tap()
        XCTAssertTrue(
            voter.staticTexts["charging.selected.access-note"].label.contains(originalNote), voter.debugDescription)
        let voterRetry = voter.buttons["charging.sync.retry"]
        XCTAssertTrue(voterRetry.waitForExistence(timeout: 20), voter.debugDescription)
        try await setServiceOffline(false, at: baseURL)
        voterRetry.tap()
        let updated = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label CONTAINS %@", updatedNote),
            object: voter.staticTexts["charging.selected.access-note"])
        XCTAssertEqual(XCTWaiter.wait(for: [updated], timeout: 20), .completed, voter.debugDescription)
        attachScreenshot(voter, name: "Cached client converges to the owner's edit after reconnecting")
        voter.terminate()

        openCharging(owner)
        XCTAssertTrue(servicePin(in: owner).waitForExistence(timeout: 20), owner.debugDescription)
        servicePin(in: owner).tap()
        openServiceDetails(in: owner, actionID: "charging.details.delete")
        owner.buttons["charging.details.delete"].tap()
        let confirm = owner.sheets.buttons["Delete spot"].firstMatch
        XCTAssertTrue(confirm.waitForExistence(timeout: 5), owner.debugDescription)
        confirm.tap()
        _ = try await waitForServiceState(at: baseURL) { $0.status == "withdrawn" }
        owner.terminate()

        openCharging(voter)
        XCTAssertTrue(voter.buttons["charging.empty.add"].waitForExistence(timeout: 20), voter.debugDescription)
        XCTAssertFalse(servicePin(in: voter).exists, voter.debugDescription)
        attachScreenshot(voter, name: "Withdrawal removes the other client's cached pin")
    }

    private struct ServiceSpot: Decodable {
        struct Votes: Decodable {
            let up: Int
            let down: Int
        }
        let access_note: String
        let votes: Votes
    }

    private struct ServiceState: Decodable {
        let status: String
        let change_sequence: UInt64
        let spot: ServiceSpot?
    }

    private struct ServicePage: Decodable { let items: [ServiceState] }

    private func serviceSyncApp(baseURL: URL, clientID: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--charging-acceptance", "--ui-test-charging-service-sync"]
        app.launchEnvironment["CUTOUT_CHARGING_ACCEPTANCE_DATABASE_ID"] = UUID().uuidString
        app.launchEnvironment["CUTOUT_UI_TEST_CHARGING_SERVICE_CLIENT_ID"] = clientID
        app.launchEnvironment["CUTOUT_UI_TEST_CHARGING_SERVICE_BASE_URL"] = baseURL.absoluteString
        return app
    }

    private func servicePin(in app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "charging.pin.")).firstMatch
    }

    private func openServiceDetails(in app: XCUIApplication, actionID: String) {
        let detailsButton = app.buttons["charging.details.open"]
        XCTAssertTrue(detailsButton.waitForExistence(timeout: 10), app.debugDescription)
        detailsButton.tap()

        let detailsScreen = app.descendants(matching: .any)["charging.spot.details-screen"]
        XCTAssertTrue(detailsScreen.waitForExistence(timeout: 10), app.debugDescription)

        let action = app.buttons[actionID]
        let actionReady = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in action.exists && action.isHittable },
            object: action)
        XCTAssertEqual(XCTWaiter.wait(for: [actionReady], timeout: 10), .completed, app.debugDescription)
    }

    private func waitForServiceState(
        at baseURL: URL, matching predicate: (ServiceState) -> Bool
    ) async throws -> ServiceState {
        let url = baseURL.appending(path: "v1/charging-spots/changes")
            .appending(queryItems: [URLQueryItem(name: "after", value: "0"), URLQueryItem(name: "limit", value: "100")])
        let deadline = Date().addingTimeInterval(25)
        repeat {
            let (data, response) = try await URLSession.shared.data(from: url)
            XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200)
            let page = try JSONDecoder().decode(ServicePage.self, from: data)
            if let state = page.items.first(where: predicate) { return state }
            try await Task.sleep(for: .milliseconds(200))
        } while Date() < deadline
        XCTFail("The service did not converge to the expected spot state")
        throw URLError(.timedOut)
    }

    private func setServiceOffline(_ offline: Bool, at baseURL: URL) async throws {
        var request = URLRequest(url: baseURL.appending(path: "__test/offline"))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: ["offline": offline])
        let (_, response) = try await URLSession.shared.data(for: request)
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200)
    }

    func testEmptyResultsDoNotResizeTheMapOrRestartLoading() throws {
        continueAfterFailure = false
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)
        XCTAssertTrue(libraryPin(in: app).waitForExistence(timeout: 20), app.debugDescription)
        let map = app.maps.firstMatch
        let initialFrame = map.frame

        app.buttons["charging.filters"].tap()
        app.buttons["Voltage"].firstMatch.tap()
        app.buttons["230 V"].firstMatch.tap()
        let empty = app.buttons["charging.empty.add"]
        XCTAssertTrue(empty.waitForExistence(timeout: 15), app.debugDescription)
        XCTAssertEqual(map.frame.height, initialFrame.height, accuracy: 1)
        XCTAssertEqual(map.frame.minY, initialFrame.minY, accuracy: 1)

        let reload = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "exists == true"),
            object: app.staticTexts["Loading charging spots…"]
        )
        reload.isInverted = true
        XCTAssertEqual(XCTWaiter.wait(for: [reload], timeout: 3), .completed)
        XCTAssertTrue(empty.exists)
        attachScreenshot(app, name: "Charging empty results with a stable map")
    }

    func testPinVotesToggleReplaceAndPersistWithoutOpeningDetails() throws {
        continueAfterFailure = false
        executionTimeAllowance = 180
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)
        let pin = libraryPin(in: app)
        XCTAssertTrue(pin.waitForExistence(timeout: 20), app.debugDescription)
        pin.tap()
        let up = app.buttons["charging.vote.up"]
        let down = app.buttons["charging.vote.down"]
        XCTAssertTrue(up.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(app.descendants(matching: .any)["charging.spot.details-screen"].exists)
        XCTAssertTrue(
            app.staticTexts["charging.selected.access-note"].label.contains("Outlet beside the entrance"),
            app.debugDescription)
        attachScreenshot(app, name: "Charging selected-pin access note and votes")
        // Screen-coordinate conversion can round an exact 44-point target down slightly.
        XCTAssertGreaterThanOrEqual(up.frame.width, 44 - 0.000001)
        XCTAssertGreaterThanOrEqual(up.frame.height, 44 - 0.000001)
        up.tap()
        waitForSelection(up, selected: true)
        XCTAssertTrue(app.staticTexts["charging.pending-vote"].exists, app.debugDescription)
        down.tap()
        waitForSelection(down, selected: true)
        waitForSelection(up, selected: false)
        down.tap()
        waitForSelection(down, selected: false)
        up.tap()
        waitForSelection(up, selected: true)
        attachScreenshot(app, name: "Charging selected-pin check and X")
        app.terminate()
        openCharging(app)
        libraryPin(in: app).tap()
        waitForSelection(app.buttons["charging.vote.up"], selected: true)
        XCTAssertTrue(app.staticTexts["charging.pending-vote"].exists)
        app.buttons["charging.details.open"].firstMatch.tap()
        XCTAssertTrue(app.descendants(matching: .any)["charging.spot.details-screen"].waitForExistence(timeout: 5))
        attachScreenshot(app, name: "Charging supply and access details")
        let access = app.descendants(matching: .any)["charging.details.access"].firstMatch
        XCTAssertTrue(access.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(
            (access.label + (access.value as? String ?? "")).contains("Outlet beside the entrance. Ask at the desk."),
            app.debugDescription)
        let power = app.staticTexts["120 V · US 3 Prong"]
        if !power.exists { app.swipeUp() }
        XCTAssertTrue(power.exists, app.debugDescription)
        attachScreenshot(app, name: "Charging supply details")
        app.buttons["charging.details.done"].tap()
        XCTAssertTrue(app.buttons["charging.vote.up"].waitForExistence(timeout: 5))
    }

    func testLongAccessNoteKeepsDetailActionsReachable() throws {
        continueAfterFailure = false
        executionTimeAllowance = 180
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)
        XCTAssertTrue(libraryPin(in: app).waitForExistence(timeout: 20), app.debugDescription)
        let existingPinIDs = pinIdentifiers(in: app)
        let note =
            String(repeating: "Follow the path around the building to the covered seating area. ", count: 24)
            + "The outlet is beside the last bench."
        createFreeSpot(in: app, note: note)
        let pinID = try XCTUnwrap(waitForNewPin(in: app, excluding: existingPinIDs), app.debugDescription)
        app.buttons[pinID].tap()
        app.buttons["charging.details.open"].tap()

        let close = app.buttons["charging.details.done"]
        XCTAssertTrue(close.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(close.isHittable, app.debugDescription)
        XCTAssertTrue(app.frame.contains(close.frame), app.debugDescription)
        attachScreenshot(app, name: "Long charging access note fits the presentation")
        let edit = app.buttons["charging.details.edit"]
        let details = app.descendants(matching: .any)["charging.spot.details-screen"].firstMatch
        let scroll = details.scrollViews.firstMatch
        XCTAssertTrue(scroll.exists, app.debugDescription)
        for _ in 0..<8 where !edit.isHittable { scroll.swipeUp() }
        XCTAssertTrue(edit.isHittable, app.debugDescription)
        XCTAssertTrue(app.frame.contains(edit.frame), app.debugDescription)
        XCTAssertTrue(app.buttons["charging.details.delete"].isHittable, app.debugDescription)
        attachScreenshot(app, name: "Long charging access note scrolls to its actions")
        edit.tap()
        XCTAssertTrue(app.buttons["charging.editor.save"].waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertEqual(
            app.descendants(matching: .any)["charging.editor.access-note"].firstMatch.value as? String,
            note, app.debugDescription)
    }

    func testSelectedPinCanCloseWithoutChangingMapOrFilters() throws {
        continueAfterFailure = false
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)
        let library = libraryPin(in: app)
        XCTAssertTrue(library.waitForExistence(timeout: 20), app.debugDescription)
        app.buttons["charging.filters"].tap()
        app.buttons["Cost"].firstMatch.tap()
        app.buttons["Free"].firstMatch.tap()
        XCTAssertTrue(library.waitForExistence(timeout: 10), app.debugDescription)
        let frame = library.frame
        library.tap()
        let close = app.buttons["charging.selected.close"]
        XCTAssertTrue(close.waitForExistence(timeout: 5), app.debugDescription)
        close.tap()

        XCTAssertTrue(app.buttons["charging.vote.up"].waitForNonExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(waitForFrame(library, near: frame, tolerance: 1), library.debugDescription)
        app.buttons["charging.view.list"].tap()
        XCTAssertTrue(app.staticTexts["Library"].firstMatch.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(app.staticTexts["Coffee shop"].firstMatch.exists, app.debugDescription)
        app.buttons["charging.view.map"].tap()
        libraryPin(in: app).tap()
        XCTAssertTrue(app.buttons["charging.vote.up"].waitForExistence(timeout: 5), app.debugDescription)
    }

    func testMapListAndFiltersUseTheSameSpots() throws {
        continueAfterFailure = false
        executionTimeAllowance = 180
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)
        XCTAssertTrue(libraryPin(in: app).waitForExistence(timeout: 20))
        app.buttons["charging.view.list"].tap()
        XCTAssertTrue(
            app.buttons.containing(.staticText, identifier: "Coffee shop").firstMatch.exists, app.debugDescription)
        app.buttons["charging.filters"].tap()
        app.buttons["Cost"].firstMatch.tap()
        app.buttons["Free"].firstMatch.tap()
        let coffee = app.staticTexts["Coffee shop"].firstMatch
        let noCoffee = XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == false"), object: coffee)
        XCTAssertEqual(XCTWaiter.wait(for: [noCoffee], timeout: 5), .completed, app.debugDescription)
        XCTAssertTrue(app.staticTexts["Library"].firstMatch.exists)
        attachScreenshot(app, name: "Charging filtered list")
        app.buttons.containing(.staticText, identifier: "Library").firstMatch.tap()
        XCTAssertTrue(app.buttons["charging.vote.up"].waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(
            app.buttons.matching(
                NSPredicate(format: "identifier BEGINSWITH %@ AND label BEGINSWITH %@", "charging.pin.", "Coffee shop")
            ).firstMatch.exists)
    }

    func testMapCameraPositionSurvivesListAndMapSwitch() throws {
        continueAfterFailure = false
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)

        let library = libraryPin(in: app)
        let coffee = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH %@ AND label BEGINSWITH %@", "charging.pin.", "Coffee shop")
        ).firstMatch
        XCTAssertTrue(library.waitForExistence(timeout: 20), app.debugDescription)
        XCTAssertTrue(coffee.waitForExistence(timeout: 10), app.debugDescription)

        let map = app.maps.firstMatch
        map.pinch(withScale: 1.25, velocity: 1)
        map.coordinate(withNormalizedOffset: CGVector(dx: 0.48, dy: 0.50)).press(
            forDuration: 0.1,
            thenDragTo: map.coordinate(withNormalizedOffset: CGVector(dx: 0.53, dy: 0.54))
        )
        let libraryFrame = library.frame
        let coffeeFrame = coffee.frame
        XCTAssertTrue(library.isHittable, library.debugDescription)
        XCTAssertTrue(coffee.isHittable, coffee.debugDescription)
        app.buttons["charging.view.list"].tap()
        XCTAssertTrue(
            app.buttons.containing(.staticText, identifier: "Coffee shop").firstMatch.waitForExistence(timeout: 5))
        app.buttons["charging.view.map"].tap()

        XCTAssertTrue(waitForFrame(library, near: libraryFrame, tolerance: 12), library.debugDescription)
        XCTAssertTrue(waitForFrame(coffee, near: coffeeFrame, tolerance: 12), coffee.debugDescription)
    }

    func testAddOpensPlacementThenUnselectedFormAfterMapPan() throws {
        continueAfterFailure = false
        let device = XCUIDevice.shared
        let previousLocation = device.location
        device.location = XCUILocation(location: CLLocation(latitude: 39.73925, longitude: -104.99025))
        defer { device.location = previousLocation }
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)

        let map = app.maps.firstMatch
        XCTAssertTrue(map.waitForExistence(timeout: 10), app.debugDescription)
        map.coordinate(withNormalizedOffset: CGVector(dx: 0.48, dy: 0.50)).press(
            forDuration: 0.1,
            thenDragTo: map.coordinate(withNormalizedOffset: CGVector(dx: 0.56, dy: 0.56))
        )
        let recenter = app.buttons["Center on my location"]
        let locationReady = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "exists == true AND enabled == true"), object: recenter)
        XCTAssertEqual(XCTWaiter.wait(for: [locationReady], timeout: 20), .completed, recenter.debugDescription)

        let add = app.buttons["charging.add"]
        XCTAssertTrue(add.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(add.isEnabled, app.debugDescription)
        add.tap()
        XCTAssertTrue(app.buttons["charging.placement.confirm"].waitForExistence(timeout: 5), app.debugDescription)
        app.buttons["charging.placement.confirm"].tap()
        XCTAssertTrue(app.buttons["charging.editor.save"].waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(app.buttons["charging.placement.confirm"].exists, app.debugDescription)
        attachScreenshot(app, name: "Charging Add opens placement before the unselected form")

        XCTAssertFalse(app.textFields["charging.editor.latitude"].exists)
        XCTAssertFalse(app.textFields["charging.editor.longitude"].exists)
        for key in ["charging", "food", "ev"] {
            let choice = app.buttons["charging.editor.kind.\(key)"]
            XCTAssertTrue(choice.exists, app.debugDescription)
            XCTAssertFalse(choice.isSelected, choice.debugDescription)
        }
        XCTAssertFalse(app.buttons["charging.editor.move-pin"].exists)

    }

    func testAccessNoteLabelAndRowWhitespaceFocusTheEditor() throws {
        continueAfterFailure = false
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)
        beginChargingPlacement(in: app)
        app.buttons["charging.placement.confirm"].tap()

        let note = app.descendants(matching: .any)["charging.editor.access-note"].firstMatch
        revealChargingControl(note, in: app, direction: .down)
        XCTAssertTrue(note.waitForExistence(timeout: 5), app.debugDescription)
        // Tap beside the Note label, above the text control's own bounds.
        note.coordinate(withNormalizedOffset: CGVector(dx: 0.85, dy: 0))
            .withOffset(CGVector(dx: 0, dy: -16)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), app.debugDescription)
        note.typeText("Outlet beside the gate.")
        XCTAssertEqual(note.value as? String, "Outlet beside the gate.", app.debugDescription)
        dismissChargingKeyboard(in: app)

        revealChargingControl(note, in: app, direction: .down)
        note.coordinate(withNormalizedOffset: CGVector(dx: 0.05, dy: 0))
            .withOffset(CGVector(dx: 0, dy: -16)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), app.debugDescription)
        note.typeText(" Ask at reception.")
        XCTAssertTrue((note.value as? String ?? "").contains("Outlet beside the gate."), app.debugDescription)
        XCTAssertTrue((note.value as? String ?? "").contains("Ask at reception."), app.debugDescription)
        dismissChargingKeyboard(in: app)
        app.buttons["charging.editor.cancel"].tap()
    }

    func testAccessNoteAcceptsTypingFromTheBlankAreaAndAfterRefocusing() throws {
        continueAfterFailure = false
        executionTimeAllowance = 120
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)
        beginChargingPlacement(in: app)
        app.buttons["charging.placement.confirm"].tap()

        let note = app.descendants(matching: .any)["charging.editor.access-note"].firstMatch
        revealChargingControl(note, in: app, direction: .down)
        XCTAssertTrue(note.waitForExistence(timeout: 5), app.debugDescription)
        note.coordinate(withNormalizedOffset: CGVector(dx: 0.85, dy: 0.85)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), app.debugDescription)
        note.typeText("Outside outlet beside the entrance.")
        XCTAssertEqual(note.value as? String, "Outside outlet beside the entrance.", app.debugDescription)
        dismissChargingKeyboard(in: app)

        let charging = app.buttons["charging.editor.kind.charging"]
        revealChargingControl(charging, in: app)
        charging.tap()
        revealChargingControl(note, in: app, direction: .down)
        note.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), app.debugDescription)
        note.typeText(" Ask staff first.")
        XCTAssertTrue(
            (note.value as? String ?? "").contains("Ask staff first."), app.debugDescription)
        XCTAssertTrue(
            (note.value as? String ?? "").contains("Outside outlet beside the entrance."), app.debugDescription)
        dismissChargingKeyboard(in: app)
        XCTAssertTrue(app.buttons["charging.editor.save"].isEnabled, app.debugDescription)
        app.buttons["charging.editor.cancel"].tap()
    }

    func testAccessNoteAcceptsTypingAfterChoosingEachChargingKind() throws {
        continueAfterFailure = false
        executionTimeAllowance = 180
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)

        for kind in ["charging", "food", "ev"] {
            beginChargingPlacement(in: app)
            app.buttons["charging.placement.confirm"].tap()
            let choice = app.buttons["charging.editor.kind.\(kind)"]
            XCTAssertTrue(choice.waitForExistence(timeout: 5), app.debugDescription)
            choice.tap()

            let note = app.descendants(matching: .any)["charging.editor.access-note"].firstMatch
            revealChargingControl(note, in: app, direction: .down)
            note.tap()
            XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), app.debugDescription)
            let text = "Access instructions for \(kind)."
            note.typeText(text)
            XCTAssertEqual(note.value as? String, text, app.debugDescription)
            dismissChargingKeyboard(in: app)
            app.buttons["charging.editor.cancel"].tap()
            XCTAssertTrue(note.waitForNonExistence(timeout: 5), app.debugDescription)
        }
    }

    func testSpotCreationPersistsAcrossRelaunchAndCanBeEditedAndDeleted() throws {
        continueAfterFailure = false
        executionTimeAllowance = 240
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)

        XCTAssertTrue(libraryPin(in: app).waitForExistence(timeout: 20), app.debugDescription)
        let existingPinIDs = pinIdentifiers(in: app)
        createFreeSpot(in: app, note: "Outlet beside the north entrance.")
        let newPinID = try XCTUnwrap(waitForNewPin(in: app, excluding: existingPinIDs), app.debugDescription)

        app.terminate()
        openCharging(app)
        var createdPin = app.buttons[newPinID]
        XCTAssertTrue(createdPin.waitForExistence(timeout: 20), app.debugDescription)
        createdPin.tap()
        app.buttons["charging.details.open"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["charging.spot.details-screen"].waitForExistence(timeout: 5))
        let savedAccess = app.descendants(matching: .any)["charging.details.access"].firstMatch
        XCTAssertTrue(savedAccess.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(
            (savedAccess.label + (savedAccess.value as? String ?? "")).contains("Outlet beside the north entrance."),
            app.debugDescription)
        app.buttons["charging.details.done"].tap()
        createdPin = app.buttons[newPinID]
        XCTAssertTrue(createdPin.waitForExistence(timeout: 5), app.debugDescription)
        createdPin.tap()
        app.buttons["charging.details.open"].tap()

        app.buttons["charging.details.edit"].tap()
        let paidCost = app.buttons["charging.editor.kind.food"]
        revealChargingControl(paidCost, in: app)
        XCTAssertTrue(paidCost.waitForExistence(timeout: 5), app.debugDescription)
        paidCost.tap()
        app.buttons["charging.editor.save"].tap()

        let updatedPin = app.buttons[newPinID]
        XCTAssertTrue(updatedPin.waitForExistence(timeout: 10), app.debugDescription)
        updatedPin.tap()
        app.buttons["charging.details.open"].tap()
        XCTAssertTrue(app.staticTexts["Paid"].waitForExistence(timeout: 5), app.debugDescription)
        app.buttons["charging.details.delete"].tap()
        let confirmDelete = app.sheets.buttons["Delete spot"].firstMatch
        XCTAssertTrue(confirmDelete.waitForExistence(timeout: 5), app.debugDescription)
        confirmDelete.tap()
        XCTAssertTrue(app.buttons[newPinID].waitForNonExistence(timeout: 10), app.debugDescription)
    }

    func testMapPressesDoNotStartPlacementUntilAddIsTapped() throws {
        continueAfterFailure = false
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)

        XCTAssertTrue(libraryPin(in: app).waitForExistence(timeout: 20), app.debugDescription)
        let map = app.maps.firstMatch
        let placementPoint = map.coordinate(withNormalizedOffset: CGVector(dx: 0.65, dy: 0.65))
        for duration in [0.1, 1.2] {
            placementPoint.press(forDuration: duration)
            let placement = XCTNSPredicateExpectation(
                predicate: NSPredicate(format: "exists == true"),
                object: app.buttons["charging.placement.confirm"]
            )
            placement.isInverted = true
            XCTAssertEqual(XCTWaiter.wait(for: [placement], timeout: 1), .completed, app.debugDescription)
        }
        XCTAssertTrue(app.buttons["charging.add"].exists, app.debugDescription)
        app.buttons["charging.add"].tap()
        XCTAssertTrue(app.buttons["charging.placement.confirm"].waitForExistence(timeout: 5), app.debugDescription)
    }

    func testSwipingAwayNewAndExistingEditorsCancelsWithoutPlacement() throws {
        continueAfterFailure = false
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)
        XCTAssertTrue(libraryPin(in: app).waitForExistence(timeout: 20), app.debugDescription)

        beginChargingPlacement(in: app)
        app.buttons["charging.placement.confirm"].tap()
        XCTAssertTrue(app.buttons["charging.editor.kind.charging"].waitForExistence(timeout: 5))
        dismissChargingEditor(in: app, title: "Add charging spot")
        XCTAssertTrue(app.buttons["charging.add"].waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(app.buttons["charging.placement.confirm"].exists, app.debugDescription)
        XCTAssertFalse(app.descendants(matching: .any)["charging.editor.screen"].exists)

        libraryPin(in: app).tap()
        app.buttons["charging.details.open"].tap()
        XCTAssertTrue(app.buttons["charging.details.edit"].waitForExistence(timeout: 5))
        app.buttons["charging.details.edit"].tap()
        XCTAssertTrue(app.buttons["charging.editor.save"].waitForExistence(timeout: 5))
        dismissChargingEditor(in: app, title: "Edit charging spot")
        XCTAssertTrue(app.buttons["charging.add"].waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(app.buttons["charging.placement.confirm"].exists, app.debugDescription)
        XCTAssertFalse(app.descendants(matching: .any)["charging.editor.screen"].exists)
    }

    func testOptionalDetailsSurvivePlacementAndSave() throws {
        continueAfterFailure = false
        executionTimeAllowance = 240
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)

        XCTAssertTrue(libraryPin(in: app).waitForExistence(timeout: 20), app.debugDescription)
        let existingPinIDs = pinIdentifiers(in: app)
        let map = app.maps.firstMatch
        let placementPoint = map.coordinate(withNormalizedOffset: CGVector(dx: 0.65, dy: 0.65))
        beginChargingPlacement(in: app)
        placementPoint.press(
            forDuration: 0.1,
            thenDragTo: map.coordinate(withNormalizedOffset: CGVector(dx: 0.68, dy: 0.67))
        )
        app.buttons["charging.placement.cancel"].tap()
        beginChargingPlacement(in: app)
        placementPoint.press(
            forDuration: 0.1,
            thenDragTo: map.coordinate(withNormalizedOffset: CGVector(dx: 0.68, dy: 0.67))
        )
        app.buttons["charging.placement.confirm"].tap()

        fillChargingRequiredFields(in: app, note: "Ask the front desk for access.")
        let optionalDetails = app.buttons["charging.editor.add-details"]
        revealChargingControl(optionalDetails, in: app)
        XCTAssertTrue(optionalDetails.waitForExistence(timeout: 5), app.debugDescription)
        optionalDetails.tap()

        let name = app.textFields["charging.editor.name"]
        revealChargingControl(name, in: app)
        XCTAssertTrue(name.waitForExistence(timeout: 5), app.debugDescription)
        name.tap()
        name.typeText("Garden entrance outlet")
        dismissChargingKeyboard(in: app)
        let hours = app.descendants(matching: .any)["charging.editor.hours"]
        revealChargingControl(hours, in: app)
        XCTAssertTrue(hours.waitForExistence(timeout: 5), app.debugDescription)
        hours.tap()
        hours.typeText("Daily, 08:00–18:00")
        dismissChargingKeyboard(in: app)
        XCTAssertFalse(app.descendants(matching: .any)["charging.editor.country"].exists)
        XCTAssertFalse(app.textFields["charging.editor.latitude"].exists)
        XCTAssertFalse(app.textFields["charging.editor.longitude"].exists)
        XCTAssertFalse(app.buttons["charging.editor.move-pin"].exists)
        app.buttons["charging.editor.save"].tap()

        XCTAssertTrue(
            app.descendants(matching: .any)["charging.editor.screen"].waitForNonExistence(timeout: 10),
            app.debugDescription)
        let spotID = try XCTUnwrap(waitForNewPin(in: app, excluding: existingPinIDs), app.debugDescription)
        let savedPin = app.buttons[spotID]
        XCTAssertTrue(savedPin.waitForExistence(timeout: 15), app.debugDescription)
        savedPin.tap()
        app.buttons["charging.details.open"].tap()
        XCTAssertTrue(app.staticTexts["Garden entrance outlet"].waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(
            app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Daily, 08:00–18:00"))
                .firstMatch.exists, app.debugDescription)
        let savedAccess = app.descendants(matching: .any)["charging.details.access"].firstMatch
        XCTAssertTrue((savedAccess.label + (savedAccess.value as? String ?? "")).contains("Ask the front desk"))
    }

    func testPlacementSurvivesChangingRideMapMode() throws {
        continueAfterFailure = false
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)

        let map = app.maps.firstMatch
        XCTAssertTrue(map.waitForExistence(timeout: 15), app.debugDescription)
        beginChargingPlacement(in: app)
        map.coordinate(withNormalizedOffset: CGVector(dx: 0.65, dy: 0.65)).press(
            forDuration: 0.1,
            thenDragTo: map.coordinate(withNormalizedOffset: CGVector(dx: 0.68, dy: 0.67))
        )
        let modePicker = app.descendants(matching: .any)["ride-map.mode-picker"].segmentedControls.firstMatch
        let live = modePicker.buttons["Live"]
        XCTAssertTrue(live.waitForExistence(timeout: 5), app.debugDescription)
        live.tap()
        modePicker.buttons["Charging"].tap()

        let confirm = app.buttons["charging.placement.confirm"]
        XCTAssertTrue(confirm.waitForExistence(timeout: 10), app.debugDescription)
        confirm.tap()
        XCTAssertTrue(app.buttons["charging.editor.kind.charging"].waitForExistence(timeout: 5), app.debugDescription)
        for kind in ["charging", "food", "ev"] {
            XCTAssertFalse(app.buttons["charging.editor.kind.\(kind)"].isSelected)
        }
        attachScreenshot(app, name: "Charging placement retained after changing map mode")
    }

    func testCollapsedOptionalPriceErrorCanReopenDetails() throws {
        continueAfterFailure = false
        let app = chargingApp()
        defer { app.terminate() }
        openCharging(app)

        let map = app.maps.firstMatch
        XCTAssertTrue(map.waitForExistence(timeout: 15), app.debugDescription)
        beginChargingPlacement(in: app)
        app.buttons["charging.placement.confirm"].tap()
        fillChargingRequiredFields(in: app, note: "Outlet beside the door.")
        let paid = app.buttons["charging.editor.kind.food"]
        let free = app.buttons["charging.editor.kind.charging"]
        paid.tap()
        XCTAssertTrue(paid.isSelected, app.debugDescription)
        XCTAssertFalse(free.isSelected, app.debugDescription)
        let addDetails = app.buttons["charging.editor.add-details"]
        revealChargingControl(addDetails, in: app)
        addDetails.tap()
        let amount = app.textFields["charging.editor.price.amount"]
        revealChargingControl(amount, in: app)
        amount.tap()
        amount.typeText("1.")
        dismissChargingKeyboard(in: app)
        revealChargingControl(addDetails, in: app, direction: .down)
        addDetails.tap()

        let summary = app.buttons["charging.editor.optional-details-error"]
        XCTAssertTrue(summary.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(summary.isHittable, app.debugDescription)
        XCTAssertFalse(app.buttons["charging.editor.save"].isEnabled)
        attachScreenshot(app, name: "Charging collapsed optional-details validation")
        summary.tap()
        let priceError = app.staticTexts["charging.editor.price.error"]
        revealChargingControl(priceError, in: app)
        XCTAssertTrue(priceError.isHittable, app.debugDescription)
        revealChargingControl(amount, in: app, direction: .down)
        XCTAssertEqual(amount.value as? String, "1.", app.debugDescription)
        amount.coordinate(withNormalizedOffset: CGVector(dx: 1, dy: 0.5))
            .withOffset(CGVector(dx: -1, dy: 0))
            .tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), app.debugDescription)
        amount.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 2))
        dismissChargingKeyboard(in: app)
        XCTAssertEqual(amount.value as? String, "", app.debugDescription)
        XCTAssertTrue(app.buttons["charging.editor.save"].isEnabled, app.debugDescription)
        app.buttons["charging.editor.save"].tap()
        XCTAssertTrue(
            app.descendants(matching: .any)["charging.editor.screen"].waitForNonExistence(timeout: 10),
            app.debugDescription
        )
    }

    func testChargingPlacementAndSaveAtLargestTextSize() throws {
        continueAfterFailure = false
        executionTimeAllowance = 180
        let device = XCUIDevice.shared
        let previousLocation = device.location
        device.location = XCUILocation(location: CLLocation(latitude: 39.73925, longitude: -104.99025))
        defer { device.location = previousLocation }
        let app = chargingApp(preferredContentSizeCategory: "UICTContentSizeCategoryAccessibilityXXXL")
        defer { app.terminate() }
        openCharging(app)

        let map = app.maps.firstMatch
        XCTAssertTrue(map.waitForExistence(timeout: 10), app.debugDescription)
        XCTAssertTrue(libraryPin(in: app).waitForExistence(timeout: 10), app.debugDescription)
        beginChargingPlacement(in: app)
        let placement = app.scrollViews["charging.placement.scroll"]
        let confirm = app.buttons["charging.placement.confirm"]
        let cancel = app.buttons["charging.placement.cancel"]
        let useLocation = app.buttons["charging.placement.use-my-location"]
        XCTAssertTrue(placement.waitForExistence(timeout: 5), app.debugDescription)
        let locationReady = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "exists == true AND enabled == true"), object: useLocation
        )
        XCTAssertEqual(XCTWaiter.wait(for: [locationReady], timeout: 20), .completed, useLocation.debugDescription)
        let tabBar = app.tabBars.firstMatch
        XCTAssertTrue(tabBar.exists, app.debugDescription)
        // The app-level frame extends beneath the tab bar; measure only the visible map/card area.
        let usableCombinedRect = CGRect(
            x: map.frame.minX,
            y: map.frame.minY,
            width: map.frame.width,
            height: max(0, tabBar.frame.minY - map.frame.minY)
        )
        let visiblePlacementRect = placement.frame.intersection(usableCombinedRect)
        let visibleMapRect = CGRect(
            x: map.frame.minX,
            y: map.frame.minY,
            width: map.frame.width,
            height: max(0, visiblePlacementRect.minY - map.frame.minY)
        ).intersection(usableCombinedRect)
        XCTAssertGreaterThan(usableCombinedRect.height, 0, app.debugDescription)
        XCTAssertGreaterThanOrEqual(visiblePlacementRect.height, 44, app.debugDescription)
        XCTAssertGreaterThanOrEqual(visibleMapRect.height, 108, app.debugDescription)
        let title = app.staticTexts["charging.placement.title"]
        let instructions = app.staticTexts["charging.placement.instructions"]
        XCTAssertTrue(title.isHittable, app.debugDescription)
        XCTAssertTrue(visiblePlacementRect.contains(title.frame), title.debugDescription)
        XCTAssertTrue(instructions.isHittable, app.debugDescription)
        XCTAssertTrue(visiblePlacementRect.contains(instructions.frame), instructions.debugDescription)
        XCTAssertEqual(
            app.staticTexts["charging.placement.instructions"].label,
            "Move the map to position the pin.", app.debugDescription)
        attachScreenshot(app, name: "Charging placement card at largest text size")
        for control in [cancel, useLocation, confirm] {
            revealPlacementAction(control, in: placement, visibleViewport: visiblePlacementRect)
            XCTAssertTrue(control.isHittable, control.debugDescription)
            XCTAssertTrue(visiblePlacementRect.contains(control.frame), control.debugDescription)
            XCTAssertGreaterThanOrEqual(control.frame.width, 44, control.debugDescription)
            XCTAssertGreaterThanOrEqual(control.frame.height, 44, control.debugDescription)
        }
        XCTAssertEqual(confirm.label, "Use location", app.debugDescription)
        XCTAssertEqual(cancel.label, "Cancel", app.debugDescription)
        XCTAssertEqual(useLocation.label, "Use my location", app.debugDescription)
        revealPlacementAction(confirm, in: placement, visibleViewport: visiblePlacementRect)
        XCTAssertTrue(confirm.isHittable, confirm.debugDescription)
        XCTAssertTrue(visiblePlacementRect.contains(confirm.frame), confirm.debugDescription)
        attachScreenshot(app, name: "Charging placement confirmation visible at largest text size")
        confirm.tap()
        XCTAssertTrue(
            app.descendants(matching: .any)["charging.editor.screen"].waitForExistence(timeout: 5), app.debugDescription
        )
        fillChargingRequiredFields(
            in: app,
            note: "Outlet near the main entrance.",
            keyboardScreenshot: "Charging access note keyboard at largest text size"
        )
        XCTAssertFalse(app.buttons["charging.editor.move-pin"].exists)
        let save = app.buttons["charging.editor.save"]
        XCTAssertTrue(save.isHittable, save.debugDescription)
        save.tap()
        XCTAssertTrue(
            app.descendants(matching: .any)["charging.editor.screen"].waitForNonExistence(timeout: 20),
            app.debugDescription
        )
        let savedAccessNote = "Outlet near the main entrance."
        let selectedAccessNote = app.staticTexts["charging.selected.access-note"]
        XCTAssertTrue(selectedAccessNote.waitForExistence(timeout: 10), app.debugDescription)
        XCTAssertTrue(selectedAccessNote.label.contains(savedAccessNote), app.debugDescription)
        app.buttons["charging.details.open"].tap()
        XCTAssertTrue(
            app.descendants(matching: .any)["charging.spot.details-screen"].waitForExistence(timeout: 5),
            app.debugDescription
        )
        let detailsAccess = app.descendants(matching: .any)["charging.details.access"].firstMatch
        XCTAssertTrue(detailsAccess.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(
            (detailsAccess.label + (detailsAccess.value as? String ?? "")).contains(savedAccessNote),
            app.debugDescription
        )
        app.buttons["charging.details.done"].tap()
        attachScreenshot(app, name: "Charging spot saved at largest text size")

        app.terminate()
        openCharging(app)
        let list = app.buttons["charging.view.list"]
        XCTAssertTrue(list.waitForExistence(timeout: 10), app.debugDescription)
        list.tap()
        let persistedAccessNote = app.staticTexts.matching(
            NSPredicate(format: "label CONTAINS %@", savedAccessNote)
        ).firstMatch
        let persistedSpotList = app.collectionViews.firstMatch
        XCTAssertTrue(persistedSpotList.waitForExistence(timeout: 10), app.debugDescription)
        for _ in 0..<8 where !persistedAccessNote.exists {
            persistedSpotList.swipeUp(velocity: .slow)
        }
        XCTAssertTrue(persistedAccessNote.waitForExistence(timeout: 20), app.debugDescription)
        XCTAssertTrue(persistedAccessNote.label.contains(savedAccessNote), app.debugDescription)
        attachScreenshot(app, name: "Charging spot persists in list after relaunch")
    }

    private func libraryPin(in app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH %@ AND label BEGINSWITH %@", "charging.pin.", "Library")
        ).firstMatch
    }

    private func chargingApp(preferredContentSizeCategory: String? = nil) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--charging-acceptance"]
        app.launchArguments += [
            "-UIPreferredContentSizeCategoryName",
            preferredContentSizeCategory ?? UIApplication.shared.preferredContentSizeCategory.rawValue,
        ]
        app.launchEnvironment["CUTOUT_CHARGING_ACCEPTANCE_DATABASE_ID"] = acceptanceDatabaseID
        return app
    }

    private func createFreeSpot(in app: XCUIApplication, note: String) {
        let map = app.maps.firstMatch
        XCTAssertTrue(map.waitForExistence(timeout: 10), app.debugDescription)
        beginChargingPlacement(in: app)
        // Keep the new spot separate from the seeded Library pin so taps select the intended annotation.
        map.coordinate(withNormalizedOffset: CGVector(dx: 0.4, dy: 0.25)).press(
            forDuration: 0.1,
            thenDragTo: map.coordinate(withNormalizedOffset: CGVector(dx: 0.57, dy: 0.25))
        )
        let confirmPlacement = app.buttons["charging.placement.confirm"]
        XCTAssertTrue(confirmPlacement.waitForExistence(timeout: 5), app.debugDescription)
        confirmPlacement.tap()
        XCTAssertTrue(app.buttons["charging.editor.kind.charging"].waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(app.buttons["charging.editor.kind.charging"].isHittable)
        XCTAssertTrue(app.buttons["charging.editor.kind.food"].isHittable)
        XCTAssertTrue(app.buttons["charging.editor.kind.ev"].isHittable)
        for kind in ["charging", "food", "ev"] {
            XCTAssertFalse(app.buttons["charging.editor.kind.\(kind)"].isSelected)
        }
        XCTAssertFalse(app.textFields["charging.editor.latitude"].exists)
        let editor = app.descendants(matching: .any)["charging.editor.screen"].firstMatch
        let compactEditor = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in editor.frame.minY > app.frame.height * 0.25 }, object: editor)
        XCTAssertEqual(XCTWaiter.wait(for: [compactEditor], timeout: 5), .completed, app.debugDescription)
        attachScreenshot(app, name: "Charging spot required fields")

        fillRequiredFieldsAndSave(in: app, note: note)
    }

    private func beginChargingPlacement(in app: XCUIApplication) {
        let add = app.buttons["charging.add"]
        XCTAssertTrue(add.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(add.isEnabled, app.debugDescription)
        add.tap()
        XCTAssertTrue(app.buttons["charging.placement.confirm"].waitForExistence(timeout: 5), app.debugDescription)
    }

    private func fillRequiredFieldsAndSave(in app: XCUIApplication, note: String) {
        fillChargingRequiredFields(in: app, note: note)
        app.buttons["charging.editor.save"].tap()
    }

    private func fillChargingRequiredFields(
        in app: XCUIApplication,
        note: String,
        keyboardScreenshot: String? = nil
    ) {
        let accessNote = app.descendants(matching: .any)["charging.editor.access-note"]
        revealChargingControl(accessNote, in: app, direction: .down)
        XCTAssertTrue(accessNote.waitForExistence(timeout: 5), app.debugDescription)
        accessNote.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), app.debugDescription)
        let noteHasFocus = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "hasKeyboardFocus == true"), object: accessNote
        )
        XCTAssertEqual(XCTWaiter.wait(for: [noteHasFocus], timeout: 5), .completed, app.debugDescription)
        accessNote.typeText(note)
        if let keyboardScreenshot {
            attachScreenshot(app, name: keyboardScreenshot)
        }
        dismissChargingKeyboard(in: app)
        let freeCost = app.buttons["charging.editor.kind.charging"]
        revealChargingControl(freeCost, in: app)
        XCTAssertTrue(freeCost.waitForExistence(timeout: 5), app.debugDescription)
        freeCost.tap()
    }

    private func dismissChargingEditor(in app: XCUIApplication, title: String) {
        let editor = app.descendants(matching: .any)["charging.editor.screen"].firstMatch
        for _ in 0..<2 where editor.exists {
            let bar = app.navigationBars[title].firstMatch
            XCTAssertTrue(bar.exists, app.debugDescription)
            bar.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(
                forDuration: 0.1,
                thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95))
            )
        }
    }

    private func dismissChargingKeyboard(in app: XCUIApplication) {
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5), app.debugDescription)
        let done = app.buttons["charging.editor.keyboard.done"]
        XCTAssertTrue(done.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(done.isHittable, done.debugDescription)
        XCTAssertGreaterThanOrEqual(done.frame.height, 44, done.debugDescription)
        XCTAssertLessThanOrEqual(
            done.frame.maxY,
            keyboard.frame.minY,
            "The Done button should remain visible above the keyboard.\n\(app.debugDescription)"
        )
        done.tap()
        let dismissed = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "exists == false"), object: keyboard)
        XCTAssertEqual(XCTWaiter.wait(for: [dismissed], timeout: 5), .completed, app.debugDescription)
    }

    private enum ChargingEditorScrollDirection {
        case up, down
    }

    private func revealChargingControl(
        _ element: XCUIElement,
        in app: XCUIApplication,
        direction: ChargingEditorScrollDirection = .up
    ) {
        for _ in 0..<6 {
            if element.isHittable { return }
            switch direction {
            case .up: app.swipeUp()
            case .down: app.swipeDown()
            }
        }
        XCTAssertTrue(element.isHittable, element.debugDescription)
    }

    private func revealPlacementAction(
        _ element: XCUIElement, in scrollView: XCUIElement, visibleViewport: CGRect
    ) {
        for _ in 0..<8 where !(element.isHittable && visibleViewport.contains(element.frame)) {
            let elementFrame = element.frame
            let scrollFrame = scrollView.frame
            guard scrollFrame.width > 0, scrollFrame.height > 0, !visibleViewport.isEmpty else { break }
            let swipeUp = elementFrame.isEmpty || elementFrame.maxY > visibleViewport.maxY
            let overflow =
                elementFrame.isEmpty
                ? 0
                : swipeUp
                    ? elementFrame.maxY - visibleViewport.maxY
                    : visibleViewport.minY - elementFrame.minY
            let distance = min(max(overflow + 16, 30), min(60, visibleViewport.height * 0.25))
            let startYInViewport = visibleViewport.midY + (swipeUp ? distance / 2 : -distance / 2)
            let endYInViewport = visibleViewport.midY - (swipeUp ? distance / 2 : -distance / 2)
            let x = (visibleViewport.midX - scrollFrame.minX) / scrollFrame.width
            let startY = (startYInViewport - scrollFrame.minY) / scrollFrame.height
            let endY = (endYInViewport - scrollFrame.minY) / scrollFrame.height
            let start = scrollView.coordinate(withNormalizedOffset: CGVector(dx: x, dy: startY))
            let end = scrollView.coordinate(withNormalizedOffset: CGVector(dx: x, dy: endY))
            start.press(forDuration: 0.01, thenDragTo: end, withVelocity: 100, thenHoldForDuration: 0)
        }
        XCTAssertTrue(element.isHittable, element.debugDescription)
        XCTAssertTrue(visibleViewport.contains(element.frame), element.debugDescription)
    }

    private func pinIdentifiers(in app: XCUIApplication) -> Set<String> {
        Set(
            app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "charging.pin."))
                .allElementsBoundByIndex.map(\.identifier)
        )
    }

    private func waitForNewPin(in app: XCUIApplication, excluding oldIdentifiers: Set<String>) -> String? {
        let deadline = Date().addingTimeInterval(20)
        while Date() < deadline {
            if let identifier = pinIdentifiers(in: app).subtracting(oldIdentifiers).first { return identifier }
            RunLoop.current.run(until: Date().addingTimeInterval(0.25))
        }
        return nil
    }

    private func waitForFrame(_ element: XCUIElement, near frame: CGRect, tolerance: CGFloat) -> Bool {
        let deadline = Date().addingTimeInterval(10)
        while Date() < deadline {
            let current = element.frame
            if element.exists,
                abs(current.minX - frame.minX) <= tolerance,
                abs(current.minY - frame.minY) <= tolerance,
                abs(current.width - frame.width) <= tolerance,
                abs(current.height - frame.height) <= tolerance
            {
                return true
            }
            RunLoop.current.run(until: Date().addingTimeInterval(0.1))
        }
        return false
    }

    private func openCharging(_ app: XCUIApplication) {
        app.launch()
        let map = app.tabBars.buttons["Map"].firstMatch
        XCTAssertTrue(map.waitForExistence(timeout: 20), app.debugDescription)
        map.tap()
    }

    private func waitForSelection(_ button: XCUIElement, selected: Bool) {
        let expectation = XCTNSPredicateExpectation(
            predicate: NSPredicate { object, _ in
                guard let button = object as? XCUIElement else { return false }
                return button.isSelected == selected && button.isEnabled
            },
            object: button
        )
        XCTAssertEqual(XCTWaiter.wait(for: [expectation], timeout: 10), .completed, button.debugDescription)
    }

    private func attachScreenshot(_ app: XCUIApplication, name: String) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
