import ImageIO
import UIKit
import Vision
import XCTest

extension CutoutAppUITests {
    func testVescLiveActivityLockScreenSecondarySpeechAcrossAccessibilityCategories() throws {
        // Two real ActivityKit states, native surface assertions and verified dismissal.
        executionTimeAllowance = 360
        try assertLiveActivitySecondarySpeechAtCurrentAccessibilityCategory(lockScreen: true)
    }

    func testVescLiveActivityAutoFixtureExpandedSecondarySpeechAcrossAccessibilityCategories() throws {
        // Two real ActivityKit states, native surface assertions and verified dismissal.
        executionTimeAllowance = 360
        try assertLiveActivitySecondarySpeechAtCurrentAccessibilityCategory(lockScreen: false)
    }

    private func assertLiveActivitySecondarySpeechAtCurrentAccessibilityCategory(lockScreen: Bool) throws {
        let category = UIApplication.shared.preferredContentSizeCategory.rawValue
        let accessibilityCategories = [
            UIContentSizeCategory.accessibilityMedium.rawValue,
            UIContentSizeCategory.accessibilityLarge.rawValue,
            UIContentSizeCategory.accessibilityExtraLarge.rawValue,
            UIContentSizeCategory.accessibilityExtraExtraLarge.rawValue,
            UIContentSizeCategory.accessibilityExtraExtraExtraLarge.rawValue,
        ]
        XCTAssertTrue(
            accessibilityCategories.contains(category),
            "Run this matrix cell with the supported runner's verified --content-size accessibility setting: \(category)"
        )
        // setUp uses an automatic fixture for these selectors. Retire that
        // initial activity before changing the requested state below.
        let initialScreen = app.descendants(matching: .any)["dashboard.screen.vescRide"]
        XCTAssertTrue(initialScreen.waitForExistence(timeout: 20), app.debugDescription)
        disconnectIfConnected()
        assertLiveActivityFixtureDismissed()
        let states: [(Fixture, LiveActivitySurfaceExpectation)] = [
            (.vescCriticalLiveActivityAuto, .critical),
            (.vescLiveActivityAuto, .nominal),
        ]
        for (stateFixture, expectation) in states {
            try XCTContext.runActivity(
                named: "\(category)-\(expectation.stateName)-\(lockScreen ? "LockScreen" : "Expanded")"
            ) { _ in
                app.terminate()
                app.launchEnvironment = stateFixture.launchEnvironment
                app.launchArguments =
                    stateFixture.launchArguments + [
                        "-UIPreferredContentSizeCategoryName", category,
                        "-CUTOUT_UI_TEST_ENVIRONMENT_READBACK", "YES",
                        "--ui-test-live-activity-readback",
                    ]
                app.launch()
                let screen = app.descendants(matching: .any)["dashboard.screen.vescRide"]
                XCTAssertTrue(screen.waitForExistence(timeout: 20), app.debugDescription)
                assertRideTextSizeReadback(screen, systemCategory: category)
                if lockScreen {
                    assertVescLiveActivityLockScreen(
                        speed: expectation.speed, headroom: expectation.headroom, stateName: expectation.stateName)
                } else {
                    try assertVescLiveActivityAutoFixture(expectation, assertsSecondarySpeech: true)
                }
                assertLiveActivityFixtureDismissed()
            }
        }
    }

    private func assertLiveActivityFixtureDismissed() {
        // A disconnected fixture ends its ActivityKit activity immediately.
        // Verify dismissal before another state can create an overlapping widget.
        XCUIDevice.shared.press(.home)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        openLockScreen(in: springboard)
        requireDisappears(springboard.any("CutOut ride"), timeout: 10, springboard.debugDescription)
        app.activate()
    }

    private func assertLiveActivitySafetySpeechOrder(
        in owner: XCUIElement, stateName: String, surfaceName: String
    ) {
        let readings = owner.descendants(matching: .any).matching(
            NSPredicate(format: "label == 'Speed' OR label == 'Headroom'")
        )
        XCTAssertEqual(readings.count, 2, owner.debugDescription)
        // XCTest's descendants query is breadth-first: a shallower Speed node
        // can precede Headroom even when the native speech tree orders Headroom first.
        let hierarchy = owner.debugDescription
        attachText(hierarchy, named: "\(stateName)-\(surfaceName)-safety-speech-order")
        guard let headroom = hierarchy.range(of: "label: 'Headroom'"),
            let speed = hierarchy.range(of: "label: 'Speed'")
        else {
            XCTFail("Missing native safety readings: \(hierarchy)")
            return
        }
        XCTAssertEqual(headroom.lowerBound < speed.lowerBound, stateName == "Critical", hierarchy)
        assertLiveActivityVisualGeometry(in: hierarchy, stateName: stateName, surfaceName: surfaceName)
    }

    private struct LiveActivityNativeGeometryNode {
        let role: String
        let label: String?
        let frame: CGRect
        let indentation: Int
        let parentIndex: Int?
        let sourceLine: String
    }

    private func liveActivityNativeGeometryNodes(in hierarchy: String) -> [LiveActivityNativeGeometryNode] {
        guard let start = hierarchy.range(of: "Element subtree:\n"),
            let end = hierarchy.range(of: "Path to element:", range: start.upperBound..<hierarchy.endIndex)
        else {
            XCTFail("Missing coherent native Element subtree: \(hierarchy)")
            return []
        }
        do {
            let framePattern = try NSRegularExpression(
                pattern: #"^\s*(?:→)?(Other|StaticText),.*?\{\{([^,]+), ([^}]+)\}, \{([^,]+), ([^}]+)\}\}"#)
            let labelPattern = try NSRegularExpression(pattern: #"label: '([^']*)'"#)
            var nodes: [LiveActivityNativeGeometryNode] = []
            var ancestors: [Int] = []
            for line in hierarchy[start.upperBound..<end.lowerBound].split(separator: "\n") {
                let text = String(line)
                let range = NSRange(text.startIndex..<text.endIndex, in: text)
                guard let match = framePattern.firstMatch(in: text, range: range) else { continue }
                let captures = (1...5).compactMap { Range(match.range(at: $0), in: text).map { String(text[$0]) } }
                guard captures.count == 5 else {
                    XCTFail("Malformed native geometry: \(text)")
                    return []
                }
                let numbers = captures.dropFirst().compactMap { Double($0.trimmingCharacters(in: .whitespaces)) }
                guard numbers.count == 4, numbers.allSatisfy(\.isFinite) else {
                    XCTFail("Nonfinite or missing native frame: \(text)")
                    return []
                }
                let label = labelPattern.firstMatch(in: text, range: range)
                    .flatMap { Range($0.range(at: 1), in: text) }.map { String(text[$0]) }
                let indentation = text.prefix(while: \.isWhitespace).count
                while let last = ancestors.last, nodes[last].indentation >= indentation {
                    ancestors.removeLast()
                }
                nodes.append(
                    LiveActivityNativeGeometryNode(
                        role: captures[0], label: label,
                        frame: CGRect(x: numbers[0], y: numbers[1], width: numbers[2], height: numbers[3]),
                        indentation: indentation, parentIndex: ancestors.last,
                        sourceLine: text))
                ancestors.append(nodes.count - 1)
            }
            return nodes
        } catch {
            XCTFail("Native geometry parser failed: \(error)")
            return []
        }
    }

    private func assertLiveActivityVisualGeometry(
        in hierarchy: String, stateName: String, surfaceName: String
    ) {
        // Reuse one immutable native snapshot. Resolving indexed elements and then
        // reading each frame races ActivityKit refresh and can change the collection.
        let nodes = liveActivityNativeGeometryNodes(in: hierarchy)
        guard let root = nodes.first, root.role == "Other" else {
            XCTFail("Missing native owner frame: \(hierarchy)")
            return
        }
        let ownerFrame = root.frame
        // SpringBoard can expose the oversized composition as regular.view while
        // a same-origin, full-width native container clips it to the actual viewport.
        // Read that native geometry rather than assuming a fixed Island height.
        let alignedContainers = nodes.filter { $0.role == "Other" }.map(\.frame).filter {
            abs($0.minX - ownerFrame.minX) <= 1
                && abs($0.minY - ownerFrame.minY) <= 1
                && abs($0.width - ownerFrame.width) <= 1
                && $0.height > 0
        }
        let viewport = alignedContainers.min(by: { $0.height < $1.height }) ?? ownerFrame
        let context = "\(stateName) \(surfaceName): viewport=\(viewport), owner=\(ownerFrame)\n\(hierarchy)"
        XCTAssertGreaterThan(viewport.width, 0, context)
        XCTAssertGreaterThan(viewport.height, 0, context)
        if stateName == "Critical" {
            assertLiveActivityVisibleCriticalWarning(in: viewport, surfaceName: surfaceName)
        }

        let speed = nodes.indices.filter { nodes[$0].role == "Other" && nodes[$0].label == "Speed" }
        let headroom = nodes.indices.filter { nodes[$0].label == "Headroom" }
        XCTAssertEqual(speed.count, 1, context)
        XCTAssertEqual(headroom.count, 1, context)
        guard let speedIndex = speed.first, let headroomIndex = headroom.first else { return }
        assertLiveActivityFrame(nodes[speedIndex].frame, fitsIn: viewport, context: context)
        // The outer owner can include virtual Footer speech beyond its physical
        // body. Bound the lowest shared native body of Speed and Footer instead.
        // The retained cropped Grid still makes that body exceed the viewport.
        var footerAncestors: Set<Int> = []
        var current: Int? = headroomIndex
        while let index = current {
            footerAncestors.insert(index)
            current = nodes[index].parentIndex
        }
        current = speedIndex
        while let index = current, !footerAncestors.contains(index) {
            current = nodes[index].parentIndex
        }
        guard let bodyIndex = current, nodes[bodyIndex].role == "Other" else {
            XCTFail("Missing native shared Speed/Footer body: \(context)")
            return
        }
        assertLiveActivityFrame(nodes[bodyIndex].frame, fitsIn: viewport, context: context)

        // Footer speech is a virtual representation, including Headroom. Do not
        // infer visible chip bounds from those replacement accessibility nodes.
        if surfaceName == "LockScreen" {
            let header = nodes.filter { $0.role == "Other" && $0.label == "CutOut ride" }
            XCTAssertEqual(header.count, 1, context)
            if header.first?.sourceLine.localizedCaseInsensitiveContains("stale") == true {
                let status = nodes.filter { $0.role == "StaticText" && $0.label == "Stale" }
                let identity = nodes.filter { $0.role == "StaticText" && $0.label == "Refloat VESC" }
                XCTAssertEqual(status.count, 1, context)
                XCTAssertEqual(identity.count, 1, context)
                if let status = status.first, let identity = identity.first {
                    // Both use the same scaled identity font. A two-line status was
                    // twice the actual one-line vehicle height in the retained AX3 failure.
                    XCTAssertLessThanOrEqual(status.frame.height, identity.frame.height + 1, context)
                    assertLiveActivityFrame(status.frame, fitsIn: viewport, context: context)
                    assertLiveActivityFrame(identity.frame, fitsIn: viewport, context: context)
                }
            }
        }
    }

    private func assertLiveActivityVisibleCriticalWarning(in viewport: CGRect, surfaceName: String) {
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let canvas = springboard.frame
        let screenshot = springboard.screenshot()
        attachScreenshot(of: springboard, named: "Critical-\(surfaceName)-visible-warning-OCR", screenshot: screenshot)
        guard canvas.width > 0, canvas.height > 0, let image = screenshot.image.cgImage else {
            XCTFail("Missing native screenshot/canvas for warning recognition")
            return
        }
        guard let region = normalizedVisionRegion(for: viewport, in: canvas) else {
            XCTFail("Missing visible native widget region: \(viewport), canvas=\(canvas)")
            return
        }
        let request = makeTextRecognitionRequest(regionOfInterest: region)
        do {
            try VNImageRequestHandler(cgImage: image, options: [:]).perform([request])
            let lines = (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }
            let recognized = lines.joined(separator: " ").lowercased().filter { $0.isLetter || $0.isNumber }
            attachText(
                "viewport=\(viewport); canvas=\(canvas); region=\(region)\n" + lines.joined(separator: "\n"),
                named: "Critical-\(surfaceName)-visible-warning-recognition"
            )
            XCTAssertTrue(
                recognized.contains("reduceacceleration"),
                "Visible warning must retain its full words, including when wrapped: \(lines)")
        } catch {
            XCTFail("Native visible warning recognition failed: \(error)")
        }
    }

    func normalizedVisionRegion(for frame: CGRect, in canvas: CGRect) -> CGRect? {
        let visible = frame.intersection(canvas)
        guard canvas.width > 0, canvas.height > 0, !visible.isNull, !visible.isEmpty else { return nil }
        let region = CGRect(
            x: (visible.minX - canvas.minX) / canvas.width,
            y: 1 - (visible.maxY - canvas.minY) / canvas.height,
            width: visible.width / canvas.width,
            height: visible.height / canvas.height
        ).intersection(CGRect(x: 0, y: 0, width: 1, height: 1))
        return (region.isNull || region.isEmpty) ? nil : region
    }

    func makeTextRecognitionRequest(regionOfInterest: CGRect) -> VNRecognizeTextRequest {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.recognitionLanguages = ["en-US"]
        request.usesLanguageCorrection = false
        request.minimumTextHeight = 0
        request.regionOfInterest = regionOfInterest
        return request
    }

    @discardableResult
    func assertRouteMarkerCaption(
        _ expectedCaption: String,
        in mapFrame: CGRect,
        screenshot: XCUIScreenshot,
        attachmentName: String
    ) -> CGRect? {
        let screenshotImage = screenshot.image
        guard let image = screenshotImage.cgImage else {
            XCTFail("Missing simulator screenshot for route-marker caption recognition")
            return nil
        }
        guard let orientation = visionOrientation(for: screenshotImage.imageOrientation) else {
            XCTFail("Unsupported screenshot orientation: \(screenshotImage.imageOrientation)")
            return nil
        }
        let canvas = app.frame
        let recognitionFrame = mapFrame.intersection(canvas)
        guard let mapRegion = normalizedVisionRegion(for: mapFrame, in: canvas) else {
            XCTFail("Missing rendered map region for route-marker caption: map=\(mapFrame), canvas=\(canvas)")
            return nil
        }

        let request = makeTextRecognitionRequest(regionOfInterest: mapRegion)
        let expectedWords = Set(expectedCaption.lowercased().split(whereSeparator: \.isWhitespace).map(String.init))
        do {
            try VNImageRequestHandler(cgImage: image, orientation: orientation, options: [:]).perform([request])
            let lines = (request.results ?? []).compactMap { observation -> (String, CGRect)? in
                guard let text = observation.topCandidates(1).first?.string else { return nil }
                let normalized = text.lowercased().filter { $0.isLetter || $0.isNumber || $0.isWhitespace }
                let words = Set(normalized.split(whereSeparator: \.isWhitespace).map(String.init))
                guard !expectedWords.isDisjoint(with: words) else { return nil }
                let box = observation.boundingBox
                let frame = CGRect(
                    x: recognitionFrame.minX + box.minX * recognitionFrame.width,
                    y: recognitionFrame.minY + (1 - box.maxY) * recognitionFrame.height,
                    width: box.width * recognitionFrame.width,
                    height: box.height * recognitionFrame.height
                )
                return (text, frame)
            }
            let recognized = lines.map(\.0).joined(separator: " ").lowercased()
                .filter { $0.isLetter || $0.isNumber || $0.isWhitespace }
            let recognizedWords = Set(recognized.split(whereSeparator: \.isWhitespace).map(String.init))
            let captionFrames = lines.map(\.1)
            let captionFrame = captionFrames.dropFirst().reduce(captionFrames.first ?? .zero) { partial, next in
                partial.union(next)
            }
            let diagnostic =
                "caption=\(expectedCaption); recognized=\(lines.map(\.0)); captionFrame=\(captionFrame); "
                + "mapFrame=\(mapFrame); recognitionFrame=\(recognitionFrame); mapRegion=\(mapRegion); canvas=\(canvas); "
                + "imageOrientation=\(screenshotImage.imageOrientation); imageSize=\(screenshotImage.size); "
                + "imageScale=\(screenshotImage.scale); pixelSize=\(image.width)x\(image.height)"
            attachText(diagnostic, named: attachmentName + "-recognition")

            for word in expectedWords {
                XCTAssertTrue(recognizedWords.contains(word), "Caption text must be visibly rendered: \(diagnostic)")
            }
            XCTAssertFalse(captionFrame.isEmpty, "Caption must have rendered text bounds: \(diagnostic)")
            XCTAssertTrue(
                mapFrame.insetBy(dx: -2, dy: -2).contains(captionFrame),
                "Caption text must remain inside the rendered map: \(diagnostic)"
            )
            XCTAssertLessThanOrEqual(
                captionFrame.width, mapFrame.width * 0.8,
                "Caption should wrap within a readable fraction of the map width: \(diagnostic)"
            )
            guard !captionFrame.isEmpty else { return nil }
            return captionFrame
        } catch {
            XCTFail("Route-marker caption recognition failed: \(error)")
            return nil
        }
    }

    func visionOrientation(for orientation: UIImage.Orientation) -> CGImagePropertyOrientation? {
        switch orientation {
        case .up: return .up
        case .upMirrored: return .upMirrored
        case .down: return .down
        case .downMirrored: return .downMirrored
        case .left: return .left
        case .leftMirrored: return .leftMirrored
        case .right: return .right
        case .rightMirrored: return .rightMirrored
        @unknown default: return nil
        }
    }

    private func assertLiveActivityFrame(_ frame: CGRect, fitsIn viewport: CGRect, context: String) {
        // Native wrapper origins differ by a display pixel in retained SpringBoard
        // trees. One point tolerates that alignment, not clipped text or an oversized grid.
        let tolerance: CGFloat = 1
        XCTAssertGreaterThan(frame.width, 0, context)
        XCTAssertGreaterThan(frame.height, 0, context)
        XCTAssertGreaterThanOrEqual(frame.minX, viewport.minX - tolerance, context)
        XCTAssertGreaterThanOrEqual(frame.minY, viewport.minY - tolerance, context)
        XCTAssertLessThanOrEqual(frame.maxX, viewport.maxX + tolerance, context)
        XCTAssertLessThanOrEqual(frame.maxY, viewport.maxY + tolerance, context)
    }

    private func assertLiveActivitySecondarySpeech(in surface: XCUIApplication, stateName: String) {
        for (label, expected) in [("Beeps", "waiting for data"), ("Temp", "32, °C, vehicle telemetry")] {
            let matches = surface.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label))
            XCTAssertEqual(matches.count, 1, "\(stateName): \(surface.debugDescription)")
            let actual = matches.firstMatch.value as? String
            XCTAssertTrue(
                actual == expected || (label == "Temp" && actual == expected + ", stale"),
                matches.firstMatch.debugDescription)
        }
    }

    func testVescLiveActivityAutoFixtureStartsAnAccessibleRide() throws {
        try assertVescLiveActivityAutoFixture(.nominal)
    }

    func testVescLiveActivityContinuesUpdatingWhileBackgrounded() {
        requireElement(app.any("dashboard.screen.vescRide"), timeout: 20, app.debugDescription)
        let foregroundSpeed = requireElement(app.any("ride.hero.speed"), app.debugDescription)
        XCTAssertTrue(
            (foregroundSpeed.value as? String)?.contains("17.9") == true,
            foregroundSpeed.debugDescription
        )
        defer {
            app.activate()
            disconnectIfConnected()
        }

        XCUIDevice.shared.press(.home)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        dismissLocationPromptIfNeeded(in: springboard)
        XCUIDevice.shared.press(.home)
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.01))
            .press(
                forDuration: 0.1,
                thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.8))
            )

        let speed = requireElement(springboard.any("Speed"), springboard.debugDescription)
        waitFor(NSPredicate(format: "value CONTAINS %@", "35.8"), on: speed, timeout: 12, speed.debugDescription)
    }

    func testVescLiveActivityAutoFixtureRemainsInspectableAfterAppProcessTerminates() {
        requireElement(app.any("dashboard.screen.vescRide"), timeout: 20, app.debugDescription)
        let foregroundSpeed = requireElement(app.any("ride.hero.speed"), app.debugDescription)
        waitFor(
            NSPredicate(format: "value CONTAINS %@", "17.9"),
            on: foregroundSpeed, timeout: 12, foregroundSpeed.debugDescription
        )
        defer {
            app.launch()
            disconnectIfConnected()
        }

        app.terminate()
        XCTAssertEqual(app.state, .notRunning)

        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        dismissLocationPromptIfNeeded(in: springboard)
        XCUIDevice.shared.press(.home)
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.04))
            .press(forDuration: 1)
        let device = requireElement(springboard.any("Device"), springboard.debugDescription)
        let deviceValue = device.value as? String
        XCTAssertTrue(deviceValue?.localizedCaseInsensitiveContains("stale") == true, device.debugDescription)
        XCTAssertFalse(deviceValue?.localizedCaseInsensitiveContains("disconnected") == true, device.debugDescription)
        attachScreenshot(of: springboard, named: "Terminated process Expanded Dynamic Island")

        XCUIDevice.shared.press(.home)
        openLockScreen(in: springboard)
        self.assertVescLiveActivityLockScreenSemantics(
            in: springboard,
            speed: "17.9",
            headroom: "good",
            connectionState: "stale",
            stateName: "Terminated process"
        )
    }

    func testVescLiveActivityAutoFixtureCleanupLaunchEndsRetainedActivity() {
        assertLiveActivityForegroundAcknowledged()
        waitFor(
            NSPredicate(format: "value CONTAINS 'nativeActivityCount=1;'"),
            on: app.staticTexts["dashboard.lifecycle-readback"], timeout: 15, app.debugDescription
        )

        app.terminate()
        XCTAssertEqual(app.state, .notRunning)
        launchLiveActivityCleanup()
        assertSystemLiveActivitiesEnded()
        let cleanupReadback = app.staticTexts["dashboard.lifecycle-readback"].value as? String ?? ""
        XCTAssertTrue(cleanupReadback.contains("cleanupEndedActivityCount=1;"), cleanupReadback)
        XCTAssertFalse(app.buttons["dashboard.disconnect"].exists, app.debugDescription)
        XCTAssertFalse(app.any("dashboard.screen.vescRide").exists, app.debugDescription)
    }

    func testVescCriticalLiveActivityAutoFixtureStartsAnAccessibleRide() throws {
        try assertVescLiveActivityAutoFixture(.critical, assertsLockScreen: true)
    }

    func testVescLiveActivityAutoFixtureStartsAnAccessibleRideInLandscape() throws {
        try assertVescLiveActivityAutoFixture(.nominal)
    }

    func testVescCriticalLiveActivityAutoFixtureStartsAnAccessibleRideInLandscape() throws {
        try assertVescLiveActivityAutoFixture(.critical)
    }

    func testVescUnavailableLiveActivityAutoFixturePreservesUnavailableSemantics() throws {
        try assertVescLiveActivityAutoFixture(.unavailable)
    }

    func testVescUnavailableLiveActivityAutoFixturePreservesUnavailableSemanticsInLandscape() throws {
        try assertVescLiveActivityAutoFixture(.unavailable)
    }

    func testVescStaleLiveActivityAutoFixturePreservesStaleSemantics() throws {
        try assertVescLiveActivityAutoFixture(.stale)
    }

    func testVescStaleLiveActivityAutoFixturePreservesStaleSemanticsInLandscape() throws {
        try assertVescLiveActivityAutoFixture(.stale)
    }

    func testVescCriticalLiveActivityLockScreenPreservesSafetySemantics() {
        assertVescLiveActivityLockScreen(
            speed: "17.9",
            headroom: "reduce acceleration",
            stateName: "Critical"
        )
    }

    func testVescCriticalLiveActivityLockScreenPreservesSafetySemanticsInLightAppearanceAtAccessibilityDynamicType() {
        assertVescLiveActivityLockScreen(
            speed: "17.9",
            headroom: "reduce acceleration",
            stateName: "Critical"
        )
    }

    func testVescCriticalLiveActivityLockScreenPreservesSafetySemanticsInDarkAppearanceAtAccessibilityDynamicType() {
        assertVescLiveActivityLockScreen(
            speed: "17.9",
            headroom: "reduce acceleration",
            stateName: "Critical"
        )
    }

    func testVescLiveActivityLockScreenPreservesNominalSemantics() {
        assertVescLiveActivityLockScreen(speed: "17.9", headroom: "good", stateName: "Nominal")
    }

    func testVescLiveActivityLockScreenPreservesNominalSemanticsInLightAppearanceAtAccessibilityDynamicType() {
        assertVescLiveActivityLockScreen(speed: "17.9", headroom: "good", stateName: "Nominal")
    }

    func testVescLiveActivityLockScreenPreservesNominalSemanticsInDarkAppearanceAtAccessibilityDynamicType() {
        assertVescLiveActivityLockScreen(speed: "17.9", headroom: "good", stateName: "Nominal")
    }

    func testVescUnavailableLiveActivityLockScreenPreservesUnavailableSemantics() {
        assertVescLiveActivityLockScreen(
            speed: "unavailable",
            headroom: "unavailable",
            stateName: "Unavailable"
        )
    }

    func
        testVescUnavailableLiveActivityLockScreenPreservesUnavailableSemanticsInLightAppearanceAtAccessibilityDynamicType()
    {
        assertVescLiveActivityLockScreen(
            speed: "unavailable",
            headroom: "unavailable",
            stateName: "Unavailable"
        )
    }

    func
        testVescUnavailableLiveActivityLockScreenPreservesUnavailableSemanticsInDarkAppearanceAtAccessibilityDynamicType()
    {
        assertVescLiveActivityLockScreen(
            speed: "unavailable",
            headroom: "unavailable",
            stateName: "Unavailable"
        )
    }

    func testVescStaleLiveActivityLockScreenPreservesStaleSemantics() {
        assertVescLiveActivityLockScreen(speed: "stale", headroom: "good", stateName: "Stale")
    }

    func testVescStaleLiveActivityLockScreenPreservesStaleSemanticsInLightAppearanceAtAccessibilityDynamicType() {
        assertVescLiveActivityLockScreen(speed: "stale", headroom: "good", stateName: "Stale")
    }

    func testVescStaleLiveActivityLockScreenPreservesStaleSemanticsInDarkAppearanceAtAccessibilityDynamicType() {
        assertVescLiveActivityLockScreen(speed: "stale", headroom: "good", stateName: "Stale")
    }

    private func assertLiveActivityForegroundAcknowledged() {
        let readback = requireElement(app.staticTexts["dashboard.lifecycle-readback"], app.debugDescription)
        waitFor(
            NSPredicate(format: "value CONTAINS 'activityAcknowledged=true'"),
            on: readback,
            timeout: 15,
            readback.value as? String ?? "No lifecycle readback value"
        )
        attachText(
            readback.value as? String ?? "No lifecycle readback value",
            named: "Actual foreground Live Activity lifecycle receipt"
        )
    }

    private func assertVescLiveActivityLockScreen(
        speed expectedSpeed: String,
        headroom expectedHeadroom: String,
        stateName: String
    ) {
        requireElement(app.any("dashboard.screen.vescRide"), timeout: 20, app.debugDescription)
        defer {
            app.activate()
            disconnectIfConnected()
        }

        let foregroundSpeed = requireElement(app.any("ride.hero.speed"), app.debugDescription)
        waitFor(
            NSPredicate(format: "value CONTAINS[c] %@", expectedSpeed),
            on: foregroundSpeed, timeout: 12, app.debugDescription
        )
        if name.contains("AcrossAccessibilityCategories") { assertLiveActivityForegroundAcknowledged() }
        XCUIDevice.shared.press(.home)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        dismissLocationPromptIfNeeded(in: springboard)
        XCUIDevice.shared.press(.home)
        let compactSpeed = requireElement(springboard.any("Speed"), springboard.debugDescription)
        waitFor(
            NSPredicate(format: "value CONTAINS[c] %@", expectedSpeed),
            on: compactSpeed, timeout: 12, springboard.debugDescription
        )
        openLockScreen(in: springboard)
        assertVescLiveActivityLockScreenSemantics(
            in: springboard,
            speed: expectedSpeed,
            headroom: expectedHeadroom,
            stateName: stateName
        )
    }

    private func openLockScreen(in springboard: XCUIApplication) {
        dismissLocationPromptIfNeeded(in: springboard)
        XCUIDevice.shared.press(.home)
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.01))
            .press(
                forDuration: 0.1,
                thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.8))
            )

        let allowLiveActivities = springboard.buttons["Allow"]
        if allowLiveActivities.waitForExistence(timeout: 1) {
            allowLiveActivities.tap()
        }
        XCTAssertFalse(
            allowLiveActivities.waitForExistence(timeout: 2),
            "The system Live Activity permission prompt still obscures rendered Lock Screen evidence"
        )
        let alwaysAllowLiveActivities = springboard.buttons.matching(
            NSPredicate(format: "label CONTAINS[c] 'Always'")
        ).firstMatch
        if alwaysAllowLiveActivities.waitForExistence(timeout: 1) {
            alwaysAllowLiveActivities.tap()
        }
        XCTAssertFalse(
            alwaysAllowLiveActivities.waitForExistence(timeout: 2),
            "The continuing Live Activity permission prompt still obscures rendered Lock Screen evidence"
        )
    }

    private func assertVescLiveActivityLockScreenSemantics(
        in springboard: XCUIApplication,
        speed expectedSpeed: String,
        headroom expectedHeadroom: String,
        connectionState expectedConnectionState: String? = nil,
        stateName: String
    ) {
        attachText(springboard.debugDescription, named: "\(stateName)-lock-screen-accessibility-hierarchy")
        requireElement(springboard.any("CutOut ride"), springboard.debugDescription)
        let speed = requireElement(springboard.any("Speed"), springboard.debugDescription)
        XCTAssertTrue(
            (speed.value as? String)?.localizedCaseInsensitiveContains(expectedSpeed) == true,
            speed.debugDescription
        )
        let headroom = requireElement(springboard.any("Headroom"), springboard.debugDescription)
        XCTAssertTrue(
            (headroom.value as? String)?.localizedCaseInsensitiveContains(expectedHeadroom) == true,
            headroom.debugDescription
        )
        if stateName == "Nominal" || stateName == "Critical" {
            assertLiveActivitySecondarySpeech(in: springboard, stateName: stateName)
            let owner = springboard.otherElements["activity-content-view"]
            XCTAssertTrue(owner.exists, springboard.debugDescription)
            assertLiveActivitySafetySpeechOrder(in: owner, stateName: stateName, surfaceName: "LockScreen")
        }
        if let expectedConnectionState {
            let device = requireElement(springboard.any("Device"), springboard.debugDescription)
            XCTAssertTrue(
                (device.value as? String)?.localizedCaseInsensitiveContains(expectedConnectionState) == true,
                device.debugDescription
            )
        }
        attachScreenshot(of: springboard, named: "\(stateName) Lock Screen Live Activity")
    }

    private struct LiveActivitySurfaceExpectation {
        let stateName: String
        let speed: String
        let headroom: String
        let compactPwm: String?
        let compactTrailingLabel: String
        let compactTrailingValue: String
        let connectionStates: [String]

        static let nominal = Self(
            stateName: "Nominal",
            speed: "17.9",
            headroom: "good",
            compactPwm: "23",
            compactTrailingLabel: "Battery",
            compactTrailingValue: "72",
            connectionStates: ["connected", "stale"]
        )
        static let critical = Self(
            stateName: "Critical",
            speed: "17.9",
            headroom: "reduce acceleration",
            compactPwm: "85",
            compactTrailingLabel: "Headroom",
            compactTrailingValue: "reduce acceleration",
            connectionStates: ["connected", "stale"]
        )
        static let unavailable = Self(
            stateName: "Unavailable",
            speed: "unavailable",
            headroom: "unavailable",
            compactPwm: nil,
            compactTrailingLabel: "Battery",
            compactTrailingValue: "unavailable",
            connectionStates: ["waiting for telemetry"]
        )
        static let stale = Self(
            stateName: "Stale",
            speed: "stale",
            headroom: "good",
            compactPwm: "23",
            compactTrailingLabel: "Battery",
            compactTrailingValue: "72",
            connectionStates: ["stale"]
        )
    }

    private func assertVescLiveActivityAutoFixture(
        _ expectation: LiveActivitySurfaceExpectation,
        assertsLockScreen: Bool = false,
        assertsSecondarySpeech: Bool = false
    ) throws {
        requireElement(app.any("dashboard.screen.vescRide"), timeout: 20, app.debugDescription)
        defer {
            app.activate()
            disconnectIfConnected()
        }
        let speed = requireElement(app.any("ride.hero.speed"))
        waitFor(
            NSPredicate { _, _ in
                (speed.value as? String)?.localizedCaseInsensitiveContains(expectation.speed) == true
            },
            on: speed, timeout: 10
        )

        if name.contains("AcrossAccessibilityCategories") { assertLiveActivityForegroundAcknowledged() }
        XCUIDevice.shared.press(.home)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        dismissLocationPromptIfNeeded(in: springboard)
        XCUIDevice.shared.press(.home)
        let stateName = expectation.stateName
        let compactSpeed = requireElement(springboard.any("Speed"), springboard.debugDescription)
        waitFor(
            NSPredicate(format: "value CONTAINS[c] %@", expectation.speed),
            on: compactSpeed, timeout: 12, compactSpeed.debugDescription
        )
        if let compactPwm = expectation.compactPwm {
            XCTAssertTrue(
                (compactSpeed.value as? String)?.localizedCaseInsensitiveContains(compactPwm) == true,
                compactSpeed.debugDescription
            )
        } else {
            XCTAssertFalse(
                (compactSpeed.value as? String)?.localizedCaseInsensitiveContains("PWM") == true,
                compactSpeed.debugDescription
            )
        }
        let compactTrailingValue = requireElement(
            springboard.any(expectation.compactTrailingLabel), springboard.debugDescription
        )
        XCTAssertTrue(
            (compactTrailingValue.value as? String)?.localizedCaseInsensitiveContains(expectation.compactTrailingValue)
                == true,
            compactTrailingValue.debugDescription
        )
        attachScreenshot(of: springboard, named: "\(stateName) Compact Dynamic Island")
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.04))
            .press(forDuration: 1)
        let islandSpeed = requireElement(springboard.any("Speed"), springboard.debugDescription)
        XCTAssertTrue(
            (islandSpeed.value as? String)?.localizedCaseInsensitiveContains(expectation.speed) == true,
            islandSpeed.debugDescription
        )
        let islandDevice = requireElement(springboard.any("Device"), springboard.debugDescription)
        XCTAssertTrue(
            (islandDevice.value as? String)?.localizedCaseInsensitiveContains("Refloat VESC") == true,
            islandDevice.debugDescription
        )
        let deviceValue = islandDevice.value as? String
        XCTAssertTrue(
            expectation.connectionStates.contains {
                deviceValue?.localizedCaseInsensitiveContains($0) == true
            },
            islandDevice.debugDescription
        )
        let islandHeadroom = requireElement(springboard.any("Headroom"), springboard.debugDescription)
        if stateName == "Nominal" {
            let islandBeeps = requireElement(springboard.any("Beeps"), springboard.debugDescription)
            XCTAssertGreaterThanOrEqual(
                islandHeadroom.frame.width,
                islandBeeps.frame.width + 4,
                "Expanded Dynamic Island must prioritize Headroom over secondary metrics: \(islandHeadroom.debugDescription)"
            )
        }
        XCTAssertTrue(
            (islandHeadroom.value as? String)?.localizedCaseInsensitiveContains(expectation.headroom) == true,
            islandHeadroom.debugDescription
        )
        if assertsSecondarySpeech {
            assertLiveActivitySecondarySpeech(in: springboard, stateName: stateName)
        }
        let expandedActivity = springboard.descendants(matching: .any).matching(
            NSPredicate(format: "label CONTAINS 'CutOut' AND label CONTAINS 'Speed' AND label CONTAINS 'Headroom'")
        ).firstMatch
        XCTAssertTrue(expandedActivity.exists, springboard.debugDescription)
        let orderedSafetyValues = expandedActivity.descendants(matching: .any).matching(
            NSPredicate(format: "label == 'Speed' OR label == 'Headroom'")
        )
        XCTAssertEqual(orderedSafetyValues.count, 2)
        assertLiveActivitySafetySpeechOrder(in: expandedActivity, stateName: stateName, surfaceName: "Expanded")
        attachScreenshot(of: springboard, named: "\(stateName) Expanded Dynamic Island")
        if assertsLockScreen {
            XCUIDevice.shared.press(.home)
            openLockScreen(in: springboard)
            assertVescLiveActivityLockScreenSemantics(
                in: springboard,
                speed: expectation.speed,
                headroom: expectation.headroom,
                stateName: stateName
            )
        }
    }
}
