import UIKit
import Vision
import XCTest

extension CutoutAppUITests {
    private func openRideMap(timeout: TimeInterval = 8) -> XCUIElement {
        tapWhenExists(app.tabBars.buttons["Map"], timeout: max(timeout, 8), hittable: true, app.debugDescription)
        return requireElement(app.any("ride-map.screen"), timeout: timeout, app.debugDescription)
    }

    private func readSeededRideIDs(
        from screen: XCUIElement,
        file: StaticString = #filePath,
        line: UInt = #line
    ) throws -> (receipt: String, ids: [String]) {
        let readback = try XCTUnwrap(screen.value as? String, file: file, line: line)
        let receipt = try XCTUnwrap(readback.components(separatedBy: ";").first, file: file, line: line)
        XCTAssertTrue(receipt.hasPrefix("saved-rides:"), app.debugDescription, file: file, line: line)
        let ids = receipt.dropFirst("saved-rides:".count).split(separator: ",").map(String.init)
        XCTAssertEqual(ids.count, 2, "This scenario uses the persisted Rust history fixture", file: file, line: line)
        XCTAssertTrue(ids.allSatisfy { UUID(uuidString: $0) != nil }, app.debugDescription, file: file, line: line)
        return (receipt, ids)
    }

    private func openHistoryMode(in screen: XCUIElement) throws -> UInt64 {
        let picker = requireElement(app.any("ride-map.mode-picker").segmentedControls.firstMatch, app.debugDescription)
        picker.buttons["History"].tap()
        return try waitForSettledHistory(in: screen, afterQueryGeneration: 0)
    }

    func testPickerSurfaceHomeMapRouteKeepsMapAndLifecycleActionsReachable() throws {
        _ = openRideMap()
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "ride-map.screen").count, 1)
        let summary = requireElement(app.any("ride-map.summary"), app.debugDescription)
        XCTAssertTrue(summary.label.contains("Elapsed time"), app.debugDescription)
        XCTAssertTrue(summary.label.contains("Moving time"), app.debugDescription)
        XCTAssertFalse((summary.value as? String ?? "").isEmpty, app.debugDescription)
        XCTAssertFalse(summary.label.contains("Recording time"), app.debugDescription)
        requireElement(app.any("ride-map.mode-picker").segmentedControls.firstMatch, app.debugDescription)
        let pauseButton = app.buttons["ride-map.pause"]
        if pauseButton.waitForExistence(timeout: 2) {
            XCTAssertTrue(pauseButton.isEnabled)
            XCTAssertTrue(pauseButton.isHittable)
        } else {
            let restoredResumeButton = requireElement(app.buttons["ride-map.resume"], app.debugDescription)
            XCTAssertFalse(app.buttons["ride-map.start"].exists, app.debugDescription)
            restoredResumeButton.tap()
        }
        XCTAssertFalse(app.buttons["ride-map.start"].exists, app.debugDescription)
        requireElement(pauseButton, app.debugDescription)
        let routeMap = requireElement(app.any("ride-map.map"), app.debugDescription)
        let recenterButton = requireElement(app.buttons["ride-map.recenter"], app.debugDescription)
        XCTAssertTrue(recenterButton.isEnabled, app.debugDescription)
        let cameraControlFrame = recenterButton.frame
        let cameraControlDiagnostic =
            "cameraControlFrame=\(cameraControlFrame), mapFrame=\(routeMap.frame)\n\(app.debugDescription)"
        XCTAssertEqual(cameraControlFrame.width, 56, accuracy: 0.5, cameraControlDiagnostic)
        XCTAssertEqual(cameraControlFrame.height, 56, accuracy: 0.5, cameraControlDiagnostic)
        XCTAssertTrue(
            routeMap.frame.insetBy(dx: -2, dy: -2).contains(cameraControlFrame),
            "The recenter hit target must stay inside the rendered map. \(cameraControlDiagnostic)"
        )
        XCTAssertTrue(recenterButton.isHittable, app.debugDescription)
        let latestPointMarker = requireElement(app.any("ride-map.latest-point-marker"), app.debugDescription)
        XCTAssertEqual(latestPointMarker.label, "Latest recorded point")
        XCTAssertFalse(app.staticTexts["Current location"].exists, app.debugDescription)
        recenterButton.tap()
        attachScreenshot(of: app, named: "ride-map-rust-backed-point-route-before-marker-center-assertion")
        // The caption group includes overlay text; the native Map pin bounds are the coordinate anchor.
        let latestPointPin = requireElement(
            routeMap.otherElements
                .containing(.any, identifier: "ride-map.latest-point-marker")
                .matching(NSPredicate(format: "label == %@", "Map pin"))
                .firstMatch,
            app.debugDescription
        )
        let markerFrame = latestPointPin.frame
        let mapFrame = routeMap.frame
        let markerCenterDiagnostic =
            "nativeMapPinFrame=\(markerFrame), mapFrame=\(mapFrame)\n\(app.debugDescription)"
        XCTAssertEqual(markerFrame.width, 26, accuracy: 0.5, markerCenterDiagnostic)
        XCTAssertEqual(markerFrame.height, 26, accuracy: 0.5, markerCenterDiagnostic)
        XCTAssertEqual(
            markerFrame.midX, mapFrame.midX, accuracy: 12,
            "The latest recorded point marker stays centered on the single-point route after recentering. \(markerCenterDiagnostic)"
        )
        XCTAssertEqual(
            markerFrame.midY, mapFrame.midY, accuracy: 12,
            "The latest recorded point marker stays centered on the single-point route after recentering. \(markerCenterDiagnostic)"
        )
        let stopButton = app.buttons["ride-map.stop"]
        XCTAssertTrue(stopButton.exists, app.debugDescription)
        XCTAssertTrue(stopButton.isHittable, app.debugDescription)
        XCTAssertTrue(pauseButton.isHittable, app.debugDescription)
        pauseButton.tap()
        let resumeButton = requireHittable(app.buttons["ride-map.resume"], app.debugDescription)
        XCTAssertTrue(stopButton.isHittable, app.debugDescription)
        resumeButton.tap()
        requireElement(pauseButton, app.debugDescription)
        XCTAssertTrue(app.any("ride-map.map").exists, app.debugDescription)
        XCTAssertTrue(recenterButton.isEnabled, app.debugDescription)
    }

    func testPickerSurfaceHomeMapRouteKeepsMapAndLifecycleActionsReachableAtAccessibilityDynamicType() throws {
        _ = openRideMap()
        let summary = requireElement(app.any("ride-map.summary"), app.debugDescription)
        XCTAssertTrue(summary.label.contains("Elapsed time"), app.debugDescription)
        XCTAssertTrue(summary.label.contains("Moving time"), app.debugDescription)
        XCTAssertFalse((summary.value as? String ?? "").isEmpty, app.debugDescription)
        XCTAssertFalse(summary.label.contains("Recording time"), app.debugDescription)
        let routeMap = requireElement(app.any("ride-map.map"), timeout: 8, app.debugDescription)
        let recenterButton = requireElement(app.buttons["ride-map.recenter"], app.debugDescription)
        XCTAssertTrue(recenterButton.isEnabled, app.debugDescription)
        let cameraControlFrame = recenterButton.frame
        let cameraControlDiagnostic =
            "cameraControlFrame=\(cameraControlFrame), mapFrame=\(routeMap.frame)\n\(app.debugDescription)"
        XCTAssertEqual(cameraControlFrame.width, 56, accuracy: 0.5, cameraControlDiagnostic)
        XCTAssertEqual(cameraControlFrame.height, 56, accuracy: 0.5, cameraControlDiagnostic)
        XCTAssertTrue(
            routeMap.frame.insetBy(dx: -2, dy: -2).contains(cameraControlFrame),
            "The recenter hit target must stay inside the rendered map. \(cameraControlDiagnostic)"
        )

        let latestPointMarker = requireElement(app.any("ride-map.latest-point-marker"), app.debugDescription)
        XCTAssertEqual(latestPointMarker.label, "Latest recorded point")
        XCTAssertFalse(app.staticTexts["Current location"].exists, app.debugDescription)

        recenterButton.tap()
        let routeImage = XCUIScreen.main.screenshot()
        attachScreenshot(
            of: app,
            named: "ride-map-rust-backed-point-route-accessibility-dynamic-type-before-marker-center-assertion",
            screenshot: routeImage
        )
        assertRouteMarkerCaption(
            "Latest recorded point", in: routeMap.frame, screenshot: routeImage,
            attachmentName: "ride-map-latest-point-caption-accessibility-dynamic-type-OCR"
        )
        // The caption group includes overlay text; the native Map pin bounds are the coordinate anchor.
        let latestPointPin = requireElement(
            routeMap.otherElements
                .containing(.any, identifier: "ride-map.latest-point-marker")
                .matching(NSPredicate(format: "label == %@", "Map pin"))
                .firstMatch,
            app.debugDescription
        )
        let markerFrame = latestPointPin.frame
        let mapFrame = routeMap.frame
        let markerCenterDiagnostic =
            "nativeMapPinFrame=\(markerFrame), mapFrame=\(mapFrame)\n\(app.debugDescription)"
        XCTAssertEqual(markerFrame.width, 26, accuracy: 0.5, markerCenterDiagnostic)
        XCTAssertEqual(markerFrame.height, 26, accuracy: 0.5, markerCenterDiagnostic)
        XCTAssertEqual(
            markerFrame.midX, mapFrame.midX, accuracy: 12,
            "The latest recorded point marker stays centered on the single-point route at accessibility text size. \(markerCenterDiagnostic)"
        )
        XCTAssertEqual(
            markerFrame.midY, mapFrame.midY, accuracy: 12,
            "The latest recorded point marker stays centered on the single-point route at accessibility text size. \(markerCenterDiagnostic)"
        )

        let liveViewport = requireElement(app.scrollViews["ride-map.live-viewport"], app.debugDescription)
        let tabBar = app.tabBars.firstMatch
        XCTAssertTrue(tabBar.exists, app.debugDescription)
        let availabilityNotice = requireElement(app.any("ride-map.location-availability"), app.debugDescription)
        XCTAssertEqual(
            availabilityNotice.label,
            "Location access is denied. Enable it in Settings to record a route.",
            app.debugDescription
        )
        scrollElementFrameIntoViewport(availabilityNotice, in: liveViewport, maxScrolls: 8, occludedBy: tabBar)
        attachScreenshot(of: app, named: "ride-map-denied-location-notice-accessibility-dynamic-type")
        let noticeFrame = availabilityNotice.frame
        let viewportFrame = unobscuredFrame(in: liveViewport, above: tabBar)
        let noticeDiagnostic =
            "noticeFrame=\(noticeFrame), viewportFrame=\(viewportFrame), mapFrame=\(routeMap.frame)\n\(app.debugDescription)"
        XCTAssertTrue(
            viewportFrame.insetBy(dx: -2, dy: -2).contains(noticeFrame),
            "The location notice must fit inside the live scroll viewport. \(noticeDiagnostic)"
        )
        XCTAssertGreaterThanOrEqual(
            noticeFrame.minY, recenterButton.frame.maxY - 2,
            "The location notice must remain inside the bottom drawer below the thumb recenter control. \(noticeDiagnostic)"
        )
        XCTAssertLessThanOrEqual(
            noticeFrame.height, routeMap.frame.height * 0.30,
            "The visible denial notice must retain a compact footprint at accessibility text size while its full guidance remains available to VoiceOver. \(noticeDiagnostic)"
        )

        let locationSettingsButton = requireElement(app.buttons["ride-map.location-settings"], app.debugDescription)
        XCTAssertEqual(locationSettingsButton.label, "Open location settings", app.debugDescription)
        scrollElementFrameIntoViewport(locationSettingsButton, in: liveViewport, maxScrolls: 8, occludedBy: tabBar)
        XCTAssertTrue(locationSettingsButton.isEnabled, app.debugDescription)
        attachScreenshot(of: app, named: "ride-map-location-settings-accessibility-dynamic-type")

        let pauseButton = app.buttons["ride-map.pause"]
        let stopButton = app.buttons["ride-map.stop"]
        scrollElementFrameIntoViewport(pauseButton, in: liveViewport, maxScrolls: 10, occludedBy: tabBar)
        XCTAssertTrue(pauseButton.isEnabled, app.debugDescription)
        XCTAssertTrue(pauseButton.isHittable, app.debugDescription)
        scrollElementFrameIntoViewport(stopButton, in: liveViewport, maxScrolls: 10, occludedBy: tabBar)
        XCTAssertTrue(stopButton.isEnabled, app.debugDescription)
        XCTAssertTrue(stopButton.isHittable, app.debugDescription)
        attachScreenshot(of: app, named: "ride-map-lifecycle-controls-accessibility-dynamic-type")
    }

    func testHomeMapConfirmedIdleHidesRouteCanvasUntilRideStarts() throws {
        _ = openRideMap()
        requireElement(app.staticTexts["No active ride"], timeout: 8, app.debugDescription)
        XCTAssertFalse(app.any("ride-map.map").exists, app.debugDescription)
        XCTAssertFalse(app.buttons["ride-map.recenter"].exists, app.debugDescription)
        attachScreenshot(of: app, named: "ride-map-confirmed-idle")

        tapWhenExists(app.buttons["ride-map.start"], hittable: true, app.debugDescription)

        let pauseButton = requireElement(app.buttons["ride-map.pause"], timeout: 10, app.debugDescription)
        XCTAssertFalse(app.any("ride-map.map").exists, app.debugDescription)
        XCTAssertFalse(app.buttons["ride-map.recenter"].exists, app.debugDescription)
        XCTAssertTrue(app.any("ride-map.recording-pill").exists, app.debugDescription)
        XCTAssertTrue(app.any("ride-map.summary").exists, app.debugDescription)
        let stopButton = app.buttons["ride-map.stop"]
        XCTAssertTrue(stopButton.exists, app.debugDescription)
        XCTAssertTrue(stopButton.isHittable, app.debugDescription)
        XCTAssertTrue(pauseButton.isHittable, app.debugDescription)
        pauseButton.tap()
        let resumeButton = requireHittable(app.buttons["ride-map.resume"], app.debugDescription)
        XCTAssertTrue(stopButton.isHittable, app.debugDescription)
        resumeButton.tap()
        requireElement(pauseButton, app.debugDescription)
        XCTAssertFalse(app.any("ride-map.map").exists, app.debugDescription)
        attachScreenshot(of: app, named: "ride-map-after-start")
    }

    func testPickerSurfaceHomeMapRouteSavedHistoryPreservesSelectionAtAccessibilityDynamicTypeShowsEndpoints() throws {
        try assertSavedHistoryEndpointCaptionsAtAccessibilityDynamicType()
    }

    func
        testPickerSurfaceHomeMapRouteSavedHistoryPreservesSelectionAtAccessibilityDynamicTypeRetainsThroughRefreshFailureAndRetry()
        throws
    {
        try assertSavedHistorySelectionSurvivesRefreshFailureAndRetryAtAccessibilityDynamicType()
    }

    func
        testPickerSurfaceHomeMapRouteSavedHistoryPreservesSelectionAtAccessibilityDynamicTypeRetainsThroughRefreshFailureAndRetryInLandscape()
        throws
    {
        try assertSavedHistorySelectionSurvivesRefreshFailureAndRetryAtAccessibilityDynamicType()
    }

    func
        testPickerSurfaceHomeMapRouteSavedHistoryPreservesSelectionAtAccessibilityDynamicTypeShowsEndpointsInLandscape()
        throws
    {
        try assertSavedHistoryEndpointCaptionsAtAccessibilityDynamicType()
    }

    func
        testPickerSurfaceHomeMapRouteSavedHistoryPreservesSelectionAtAccessibilityDynamicTypeKeepsDateValueReadable()
        throws
    {
        try assertSavedHistoryDateFilterReadableAtAccessibilityDynamicType()
    }

    func
        testPickerSurfaceHomeMapRouteSavedHistoryPreservesSelectionAtAccessibilityDynamicTypeKeepsDateValueReadableInLandscape()
        throws
    {
        try assertSavedHistoryDateFilterReadableAtAccessibilityDynamicType()
    }

    private func assertSavedHistoryDateFilterReadableAtAccessibilityDynamicType() throws {
        let screen = openRideMap()
        _ = try readSeededRideIDs(from: screen)
        let initialGeneration = try openHistoryMode(in: screen)

        let date = app.buttons["ride-map.history-date-filter"]
        let clear = app.buttons["ride-map.history-clear-filters"]
        let filters = app.any("ride-map.history-filters")
        let viewport = requireElement(screen.scrollViews.firstMatch, app.debugDescription)
        let tabBar = app.tabBars.firstMatch
        scrollElementFrameIntoViewport(
            date, in: viewport, maxScrolls: 8, occludedBy: tabBar, requiresFullVisibility: true
        )
        assertMinimumTouchTarget(date)
        XCTAssertTrue(date.isHittable, app.debugDescription)

        assertVisibleHistoryDateText(
            "Last 30 days", in: date,
            attachmentName: "saved-history-date-last-30-days-accessibility-before-filter-changes"
        )

        date.tap()
        let shortRides = requireElement(app.any("ride-map.history-show-short-rides"), app.debugDescription)
        scrollHistoryDateMenuOptionIntoView(shortRides)
        assertMinimumControlDimension(shortRides.frame.height)
        XCTAssertTrue(shortRides.isHittable, app.debugDescription)
        shortRides.tap()
        let shortRideGeneration = try waitForSettledHistory(in: screen, afterQueryGeneration: initialGeneration)

        XCTAssertTrue(clear.exists, app.debugDescription)
        XCTAssertTrue(clear.isEnabled, app.debugDescription)
        let originalFiltersFrame = filters.frame
        let originalViewportFrame = viewport.frame
        let historyMap = requireElement(app.any("ride-map.map"), app.debugDescription)
        let originalMapFrame = historyMap.frame
        XCTAssertGreaterThan(originalMapFrame.height, 0, app.debugDescription)

        date.tap()
        let allTime = requireHittable(app.buttons["All time"], app.debugDescription)
        assertMinimumTouchTarget(allTime)
        allTime.tap()
        let allTimeGeneration = try waitForSettledHistory(in: screen, afterQueryGeneration: shortRideGeneration)
        assertVisibleHistoryDateText(
            "All time", in: date,
            attachmentName: "saved-history-date-all-time-accessibility"
        )
        XCTAssertEqual(date.label, "All time", app.debugDescription)
        XCTAssertTrue(clear.isEnabled, app.debugDescription)
        assertMinimumTouchTarget(clear)
        XCTAssertTrue(clear.isHittable, app.debugDescription)
        assertHistoryFrame(filters.frame, equals: originalFiltersFrame)
        assertHistoryFrame(viewport.frame, equals: originalViewportFrame)
        assertHistoryFrame(historyMap.frame, equals: originalMapFrame)

        date.tap()
        let last30Days = requireHittable(app.buttons["Last 30 days"], app.debugDescription)
        assertMinimumTouchTarget(last30Days)
        last30Days.tap()
        _ = try waitForSettledHistory(in: screen, afterQueryGeneration: allTimeGeneration)
        assertVisibleHistoryDateText(
            "Last 30 days", in: date,
            attachmentName: "saved-history-date-last-30-days-accessibility"
        )
        XCTAssertEqual(date.label, "Last 30 days", app.debugDescription)
        XCTAssertTrue(clear.isEnabled, app.debugDescription)
        XCTAssertTrue(clear.isHittable, app.debugDescription)
        assertHistoryFrame(filters.frame, equals: originalFiltersFrame)
        assertHistoryFrame(viewport.frame, equals: originalViewportFrame)
        assertHistoryFrame(historyMap.frame, equals: originalMapFrame)

        let last30Generation = try XCTUnwrap(
            Self.historyFixtureFields(from: try XCTUnwrap(screen.value as? String))["query"].flatMap(UInt64.init)
        )
        clear.tap()
        _ = try waitForSettledHistory(in: screen, afterQueryGeneration: last30Generation)
        assertVisibleHistoryDateText(
            "Last 30 days", in: date,
            attachmentName: "saved-history-date-after-clear-accessibility"
        )
        XCTAssertTrue(clear.exists, app.debugDescription)
        XCTAssertFalse(clear.isEnabled, app.debugDescription)
        assertMinimumTouchTarget(clear)
        XCTAssertTrue(filters.frame.contains(clear.frame), app.debugDescription)
        XCTAssertEqual(date.label, "Last 30 days", app.debugDescription)
        requireElement(app.any("ride-map.history-empty"), app.debugDescription)
        XCTAssertFalse(historyMap.exists, "Clearing also hides the Rust fixture's short routes")
        assertMinimumTouchTarget(date)
        XCTAssertTrue(date.isHittable, app.debugDescription)
        assertHistoryFrame(filters.frame, equals: originalFiltersFrame)
        assertHistoryFrame(viewport.frame, equals: originalViewportFrame)

        let vehicle = app.buttons["ride-map.history-vehicle-filter"]
        scrollElementFrameIntoViewport(
            vehicle, in: viewport, maxScrolls: 8, occludedBy: tabBar, requiresFullVisibility: true
        )
        assertMinimumTouchTarget(vehicle)
        XCTAssertTrue(vehicle.isHittable, app.debugDescription)
        attachScreenshot(
            of: app, named: "saved-history-vehicle-control-accessibility", screenshot: XCUIScreen.main.screenshot()
        )
    }

    private func scrollHistoryDateMenuOptionIntoView(_ option: XCUIElement) {
        let menu = requireElement(app.collectionViews.firstMatch, app.debugDescription)
        // The collection's AX frame can extend below the clipped system popup.
        // Use its smallest enclosing container and drag in the scroll-indicator gutter.
        let containers = app.otherElements.containing(.collectionView, identifier: nil)
            .allElementsBoundByIndex.map { (element: $0, frame: $0.frame) }
            .filter { $0.frame.width > 0 && $0.frame.height > 0 }
        guard
            let container = containers.min(by: {
                $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height
            })
        else {
            XCTFail("Missing native date-menu popup container. \(app.debugDescription)")
            return
        }
        let popup = container.element
        let optionFrame = option.exists ? String(describing: option.frame) : "absent"
        attachText(
            "Native menu=\(menu.frame); popup=\(container.frame); option=\(optionFrame)",
            named: "saved-history-native-date-menu-frames"
        )
        attachScreenshot(
            of: app, named: "saved-history-date-menu-before-scroll", screenshot: XCUIScreen.main.screenshot()
        )
        scrollElementFrameIntoViewport(option, in: popup, maxScrolls: 8, horizontalFraction: 0.96)
        XCTAssertTrue(menu.exists, "Scrolling must preserve the native date menu")
        attachScreenshot(
            of: app, named: "saved-history-date-menu-option-reachable", screenshot: XCUIScreen.main.screenshot()
        )
    }

    private func assertVisibleHistoryDateText(
        _ expectedText: String,
        in element: XCUIElement,
        attachmentName: String
    ) {
        let screenshot = XCUIScreen.main.screenshot()
        attachScreenshot(of: app, named: attachmentName, screenshot: screenshot)

        let screenshotImage = screenshot.image
        guard let image = screenshotImage.cgImage,
            let orientation = visionOrientation(for: screenshotImage.imageOrientation)
        else {
            XCTFail("Missing orientation-aware simulator screenshot for the selected History date")
            return
        }
        let canvas = app.frame
        let visibleFrame = element.frame.intersection(canvas)
        guard let region = normalizedVisionRegion(for: element.frame, in: canvas) else {
            XCTFail("Selected History date has no visible frame: element=\(element.frame), canvas=\(canvas)")
            return
        }
        let expectedWords = Set(expectedText.lowercased().split(whereSeparator: \.isWhitespace).map(String.init))
        let request = makeTextRecognitionRequest(regionOfInterest: region)

        do {
            try VNImageRequestHandler(cgImage: image, orientation: orientation, options: [:]).perform([request])
            let lines = (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }
            let recognized = lines.joined(separator: " ").lowercased()
                .filter { $0.isLetter || $0.isNumber || $0.isWhitespace }
            let recognizedWords = Set(recognized.split(whereSeparator: \.isWhitespace).map(String.init))
            let diagnostic =
                "expected=\(expectedText); recognized=\(lines); frame=\(visibleFrame); canvas=\(canvas); "
                + "region=\(region); orientation=\(screenshotImage.imageOrientation); "
                + "imageSize=\(screenshotImage.size); scale=\(screenshotImage.scale); pixels=\(image.width)x\(image.height)"
            attachText(diagnostic, named: attachmentName + "-recognition")
            for word in expectedWords {
                XCTAssertTrue(recognizedWords.contains(word), "Selected date must be fully visible: \(diagnostic)")
            }
        } catch {
            XCTFail("Selected History date recognition failed: \(error)")
        }
    }

    private func assertSavedHistoryEndpointCaptionsAtAccessibilityDynamicType() throws {
        let screen = openRideMap()
        let (_, seededIDs) = try readSeededRideIDs(from: screen)
        let newestSeededID = try XCTUnwrap(seededIDs.last)
        let initialGeneration = try openHistoryMode(in: screen)

        tapWhenExists(app.buttons["ride-map.history-date-filter"], app.debugDescription)
        tapWhenExists(app.any("ride-map.history-show-short-rides"), app.debugDescription)
        let shortRideGeneration = try waitForSettledHistory(in: screen, afterQueryGeneration: initialGeneration)
        let listedIDs = Set(
            Self.historyFixtureFields(from: try XCTUnwrap(screen.value as? String))["listed"]?
                .split(separator: ",").map(String.init) ?? []
        )
        XCTAssertTrue(listedIDs.contains(newestSeededID), "The newest fixture ride should be on the first page")

        let historyScroll = requireElement(screen.scrollViews.firstMatch, app.debugDescription)
        let newestRide = app.buttons["ride-map.history-\(newestSeededID)"]
        scrollElementFrameIntoViewport(
            newestRide, in: historyScroll, maxScrolls: 20, occludedBy: app.tabBars.firstMatch,
            requiresFullVisibility: false
        )
        XCTAssertTrue(newestRide.isHittable, app.debugDescription)
        XCTAssertTrue(newestRide.label.contains("Elapsed time:"), app.debugDescription)
        XCTAssertTrue(newestRide.label.contains("Moving time:"), app.debugDescription)
        attachScreenshot(
            of: app, named: "saved-history-newest-rust-ride-row-accessibility-dynamic-type",
            screenshot: XCUIScreen.main.screenshot()
        )
        newestRide.tap()

        let detailScreen = requireElement(app.any("ride-map.detail-screen"), timeout: 8, app.debugDescription)
        _ = try waitForSettledHistory(
            in: detailScreen, afterQueryGeneration: shortRideGeneration - 1, selecting: newestSeededID
        )
        requireElement(detailScreen.any("Elapsed time"), app.debugDescription)
        XCTAssertTrue(detailScreen.any("Moving time").exists, app.debugDescription)
        let detailMap = requireElement(detailScreen.any("ride-map.map"), timeout: 8, app.debugDescription)
        XCTAssertFalse(app.any("ride-map.detail-initial-loading").exists)
        XCTAssertFalse(app.any("ride-map.detail-no-points").exists)
        XCTAssertFalse(app.any("ride-map.detail-map-error").exists)

        let detailScreenshot = XCUIScreen.main.screenshot()
        attachScreenshot(
            of: app, named: "saved-history-rust-backed-endpoint-captions-accessibility-dynamic-type",
            screenshot: detailScreenshot
        )

        let startRole = detailMap.otherElements.matching(NSPredicate(format: "label == %@", "Start"))
        let endRole = detailMap.otherElements.matching(NSPredicate(format: "label == %@", "Ride end"))
        requireElement(startRole.firstMatch, app.debugDescription)
        requireElement(endRole.firstMatch, app.debugDescription)
        XCTAssertEqual(startRole.count, 1, app.debugDescription)
        XCTAssertEqual(endRole.count, 1, app.debugDescription)
        XCTAssertEqual(startRole.firstMatch.label, "Start", app.debugDescription)
        XCTAssertEqual(endRole.firstMatch.label, "Ride end", app.debugDescription)

        let startMapPin = requireElement(
            detailMap.otherElements
                .containing(NSPredicate(format: "label == %@", "Start"))
                .matching(NSPredicate(format: "label == %@", "Map pin"))
                .firstMatch,
            app.debugDescription
        )
        let endMapPin = requireElement(
            detailMap.otherElements
                .containing(NSPredicate(format: "label == %@", "Ride end"))
                .matching(NSPredicate(format: "label == %@", "Map pin"))
                .firstMatch,
            app.debugDescription
        )
        let mapFrame = detailMap.frame
        let pinFrames = [startMapPin.frame, endMapPin.frame]
        for pinFrame in pinFrames {
            XCTAssertEqual(pinFrame.width, 26, accuracy: 0.5, app.debugDescription)
            XCTAssertEqual(pinFrame.height, 26, accuracy: 0.5, app.debugDescription)
            XCTAssertTrue(mapFrame.insetBy(dx: -2, dy: -2).contains(pinFrame), app.debugDescription)
        }
        XCTAssertGreaterThan(
            hypot(pinFrames[0].midX - pinFrames[1].midX, pinFrames[0].midY - pinFrames[1].midY), 1,
            "The seeded Rust route endpoints should have distinct rendered pin positions. \(app.debugDescription)"
        )

        let startCaptionFrame = try XCTUnwrap(
            assertRouteMarkerCaption(
                "Start", in: mapFrame, screenshot: detailScreenshot,
                attachmentName: "saved-history-start-caption-accessibility-dynamic-type"
            )
        )
        let endCaptionFrame = try XCTUnwrap(
            assertRouteMarkerCaption(
                "Ride end", in: mapFrame, screenshot: detailScreenshot,
                attachmentName: "saved-history-end-caption-accessibility-dynamic-type"
            )
        )
        XCTAssertFalse(
            startCaptionFrame.intersects(endCaptionFrame),
            "Endpoint caption text should not overlap on the shared History canvas. "
                + "start=\(startCaptionFrame), end=\(endCaptionFrame), map=\(mapFrame)"
        )
    }

    private func assertSavedHistorySelectionSurvivesRefreshFailureAndRetryAtAccessibilityDynamicType() throws {
        let screen = openRideMap()
        let (_, seededIDs) = try readSeededRideIDs(from: screen)
        let newestSeededID = try XCTUnwrap(seededIDs.last)
        let initialGeneration = try openHistoryMode(in: screen)

        // The selected short ride is initially hidden. Show short rides while retaining Last 30 days,
        // then open its real Rust-projected detail before changing the date to All time.
        let dateFilter = app.buttons["ride-map.history-date-filter"]
        XCTAssertTrue(dateFilter.waitForExistence(timeout: 5), app.debugDescription)
        dateFilter.tap()
        let shortRidesToggle = app.descendants(matching: .any)["ride-map.history-show-short-rides"]
        XCTAssertTrue(shortRidesToggle.waitForExistence(timeout: 5), app.debugDescription)
        scrollHistoryDateMenuOptionIntoView(shortRidesToggle)
        shortRidesToggle.tap()
        let shortRideGeneration = try waitForSettledHistory(in: screen, afterQueryGeneration: initialGeneration)
        let newestRide = app.buttons["ride-map.history-\(newestSeededID)"]
        let historyScroll = screen.scrollViews.firstMatch
        let tabBar = app.tabBars.firstMatch
        XCTAssertTrue(historyScroll.waitForExistence(timeout: 5), app.debugDescription)
        scrollElementFrameIntoViewport(
            newestRide,
            in: historyScroll,
            maxScrolls: 20,
            occludedBy: tabBar,
            requiresFullVisibility: false,
            horizontalFraction: 0.5
        )
        XCTAssertTrue(newestRide.isHittable, app.debugDescription)
        newestRide.tap()

        let detailScreen = app.descendants(matching: .any)["ride-map.detail-screen"]
        XCTAssertTrue(detailScreen.waitForExistence(timeout: 8), app.debugDescription)
        _ = try waitForSettledHistory(
            in: detailScreen,
            afterQueryGeneration: shortRideGeneration - 1,
            selecting: newestSeededID
        )
        let detailHeader = detailScreen.descendants(matching: .any)["ride-map.detail-header"]
        let backButton = detailHeader.buttons.firstMatch
        XCTAssertTrue(backButton.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(backButton.isHittable, app.debugDescription)
        backButton.tap()

        XCTAssertTrue(dateFilter.waitForExistence(timeout: 5), app.debugDescription)
        let settledSelectionGeneration = try waitForSettledHistory(
            in: screen,
            afterQueryGeneration: shortRideGeneration - 1,
            selecting: newestSeededID
        )
        XCTAssertEqual(newestRide.value as? String, "Selected", app.debugDescription)
        scrollElementFrameIntoViewport(
            dateFilter,
            in: historyScroll,
            maxScrolls: 20,
            occludedBy: tabBar,
            requiresFullVisibility: true,
            horizontalFraction: 0.5
        )
        let filters = app.descendants(matching: .any)["ride-map.history-filters"]
        let viewport = historyScroll
        let historyMap = app.descendants(matching: .any)["ride-map.map"]
        XCTAssertTrue(filters.exists, app.debugDescription)
        XCTAssertTrue(viewport.exists, app.debugDescription)
        XCTAssertTrue(historyMap.exists, app.debugDescription)
        let originalFiltersFrame = filters.frame
        let originalViewportFrame = viewport.frame
        let originalMapFrame = historyMap.frame
        XCTAssertGreaterThan(originalViewportFrame.height, 0, app.debugDescription)
        XCTAssertGreaterThan(originalMapFrame.height, 0, app.debugDescription)
        let originalFields = Self.historyFixtureFields(from: try XCTUnwrap(screen.value as? String))
        let originalListedIDs = Set(originalFields["listed"]?.split(separator: ",").map(String.init) ?? [])
        XCTAssertTrue(originalListedIDs.contains(newestSeededID), app.debugDescription)

        attachHistoryRefreshEvidence(
            named: "saved-history-before-refresh-failure",
            screen: screen,
            viewport: viewport,
            filters: filters,
            map: historyMap,
            error: app.descendants(matching: .any)["ride-map.history-refresh-error"],
            retry: app.buttons["ride-map.history-refresh-retry"]
        )
        dateFilter.tap()
        let allTime = app.buttons["All time"]
        XCTAssertTrue(allTime.waitForExistence(timeout: 5), app.debugDescription)
        allTime.tap()
        let failedGeneration = try waitForSettledHistory(
            in: screen,
            afterQueryGeneration: settledSelectionGeneration,
            selecting: newestSeededID
        )

        let refreshError = app.descendants(matching: .any)["ride-map.history-refresh-error"]
        let mapError = app.descendants(matching: .any)["ride-map.history-map-error"]
        let retryButton = app.buttons["ride-map.history-refresh-retry"]
        let loadMoreButton = app.buttons["ride-map.history-load-more"]
        attachHistoryRefreshEvidence(
            named: "saved-history-all-time-refresh-failed",
            screen: screen,
            viewport: viewport,
            filters: filters,
            map: historyMap,
            error: refreshError,
            retry: retryButton
        )

        let failedReadback = try XCTUnwrap(screen.value as? String)
        let failedFields = Self.historyFixtureFields(from: failedReadback)
        let failedListedIDs = Set(failedFields["listed"]?.split(separator: ",").map(String.init) ?? [])
        XCTAssertEqual(dateFilter.label, "All time", app.debugDescription)
        XCTAssertEqual(failedFields["loading"], "false", app.debugDescription)
        XCTAssertEqual(failedFields["selected"], newestSeededID, app.debugDescription)
        XCTAssertEqual(failedFields["projection"], newestSeededID, app.debugDescription)
        XCTAssertEqual(failedListedIDs, originalListedIDs, app.debugDescription)
        XCTAssertGreaterThan(failedGeneration, settledSelectionGeneration)
        XCTAssertTrue(refreshError.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertFalse(
            mapError.exists,
            "A retained route with display points must not show the empty-map error. \(app.debugDescription)")
        XCTAssertTrue(retryButton.exists, app.debugDescription)
        XCTAssertEqual(retryButton.label, "Try again", app.debugDescription)
        assertHistoryFrame(filters.frame, equals: originalFiltersFrame)
        assertHistoryFrame(viewport.frame, equals: originalViewportFrame)
        assertHistoryFrame(historyMap.frame, equals: originalMapFrame)

        let retainedRow = app.buttons["ride-map.history-\(newestSeededID)"]
        scrollHistoryElement(
            retainedRow,
            in: historyScroll,
            above: tabBar,
            and: refreshError,
            minimumVisibleHeight: 44,
            requiresFullVisibility: false
        )
        attachHistoryRefreshEvidence(
            named: "saved-history-retained-row-reachable-after-refresh-error",
            screen: screen,
            viewport: viewport,
            filters: filters,
            map: historyMap,
            error: refreshError,
            retry: retryButton
        )
        let retainedRowVisibleFrame = retainedRow.frame.intersection(
            historyContentFrameAboveOverlays(in: historyScroll, tabBar: tabBar, error: refreshError)
        )
        XCTAssertGreaterThanOrEqual(retainedRowVisibleFrame.height, 44, app.debugDescription)
        XCTAssertTrue(retainedRow.isHittable, app.debugDescription)

        scrollHistoryElement(
            loadMoreButton,
            in: historyScroll,
            above: tabBar,
            and: refreshError,
            minimumVisibleHeight: 44,
            requiresFullVisibility: true
        )
        attachHistoryRefreshEvidence(
            named: "saved-history-load-more-and-refresh-error-accessibility-layout",
            screen: screen,
            viewport: viewport,
            filters: filters,
            map: historyMap,
            error: refreshError,
            retry: retryButton
        )
        XCTAssertTrue(loadMoreButton.waitForExistence(timeout: 5), app.debugDescription)
        assertMinimumControlDimension(loadMoreButton.frame.height)
        let loadMoreSafeFrame = historyContentFrameAboveOverlays(
            in: historyScroll, tabBar: tabBar, error: refreshError
        )
        XCTAssertTrue(
            loadMoreSafeFrame.contains(loadMoreButton.frame),
            "Load more must be fully visible above both overlays. \(app.debugDescription)")
        XCTAssertTrue(loadMoreButton.isHittable, app.debugDescription)

        scrollElementFrameIntoViewport(
            retryButton,
            in: historyScroll,
            maxScrolls: 1,
            occludedBy: tabBar,
            requiresFullVisibility: true,
            horizontalFraction: 0.5
        )
        assertMinimumControlDimension(retryButton.frame.width)
        assertMinimumControlDimension(retryButton.frame.height)
        XCTAssertTrue(retryButton.isEnabled, app.debugDescription)
        XCTAssertTrue(retryButton.isHittable, app.debugDescription)
        retryButton.tap()

        let retriedGeneration = try waitForSettledHistory(
            in: screen,
            afterQueryGeneration: failedGeneration,
            selecting: newestSeededID
        )
        attachHistoryRefreshEvidence(
            named: "saved-history-all-time-refresh-retried",
            screen: screen,
            viewport: viewport,
            filters: filters,
            map: historyMap,
            error: refreshError,
            retry: retryButton
        )
        let retriedFields = Self.historyFixtureFields(from: try XCTUnwrap(screen.value as? String))
        let retriedListedIDs = Set(retriedFields["listed"]?.split(separator: ",").map(String.init) ?? [])
        scrollElementFrameIntoViewport(
            dateFilter,
            in: historyScroll,
            maxScrolls: 30,
            occludedBy: tabBar,
            requiresFullVisibility: true,
            horizontalFraction: 0.5
        )
        XCTAssertGreaterThan(retriedGeneration, failedGeneration)
        XCTAssertEqual(retriedFields["loading"], "false", app.debugDescription)
        XCTAssertEqual(retriedFields["selected"], newestSeededID, app.debugDescription)
        XCTAssertEqual(retriedFields["projection"], newestSeededID, app.debugDescription)
        XCTAssertEqual(retriedListedIDs, originalListedIDs, app.debugDescription)
        XCTAssertEqual(dateFilter.label, "All time", app.debugDescription)
        XCTAssertFalse(refreshError.exists, app.debugDescription)
        XCTAssertFalse(mapError.exists, app.debugDescription)
        XCTAssertEqual(filters.frame.width, originalFiltersFrame.width, accuracy: 1)
        XCTAssertEqual(filters.frame.height, originalFiltersFrame.height, accuracy: 1)
        assertHistoryFrame(viewport.frame, equals: originalViewportFrame)
        XCTAssertEqual(historyMap.frame.width, originalMapFrame.width, accuracy: 1)
        XCTAssertEqual(historyMap.frame.height, originalMapFrame.height, accuracy: 1)
    }

    private func attachHistoryRefreshEvidence(
        named name: String,
        screen: XCUIElement,
        viewport: XCUIElement,
        filters: XCUIElement,
        map: XCUIElement,
        error: XCUIElement,
        retry: XCUIElement
    ) {
        attachScreenshot(of: app, named: name, screenshot: XCUIScreen.main.screenshot())
        attachText(
            """
            History readback: \(screen.value as? String ?? "<nil>")
            Viewport frame: \(viewport.frame)
            Filters frame: \(filters.frame)
            Map frame: \(map.frame)
            Error frame: \(error.exists ? String(describing: error.frame) : "absent"), exists: \(error.exists)
            Retry frame: \(retry.exists ? String(describing: retry.frame) : "absent"), exists: \(retry.exists), label: \(retry.exists ? retry.label : "absent")
            \(app.debugDescription)
            """,
            named: "\(name)-accessibility-diagnostics"
        )
    }

    private func scrollHistoryElement(
        _ element: XCUIElement,
        in historyScroll: XCUIElement,
        above tabBar: XCUIElement,
        and refreshError: XCUIElement,
        minimumVisibleHeight: CGFloat,
        requiresFullVisibility: Bool
    ) {
        var previousFrame: CGRect?
        var consecutiveStalls = 0
        for _ in 0..<40 {
            let safeFrame = historyContentFrameAboveOverlays(
                in: historyScroll, tabBar: tabBar, error: refreshError
            )
            if safeFrame.height < minimumVisibleHeight { break }
            let elementFrame = element.exists ? element.frame : .zero
            let visibleFrame = elementFrame.intersection(safeFrame)
            let isVisible =
                requiresFullVisibility
                ? safeFrame.contains(elementFrame)
                : visibleFrame.height >= minimumVisibleHeight
            if element.exists, isVisible, element.isHittable { break }

            let isAbove = element.exists && elementFrame.maxY < safeFrame.minY
            let travel = safeFrame.height * 0.25
            dragVertically(
                in: historyScroll,
                from: safeFrame.midY + (isAbove ? -travel : travel),
                to: safeFrame.midY + (isAbove ? travel : -travel),
                horizontalFraction: 0.5
            )

            if element.exists {
                if previousFrame == element.frame {
                    consecutiveStalls += 1
                } else {
                    consecutiveStalls = 0
                }
                previousFrame = element.frame
                if consecutiveStalls >= 3 { break }
            }
        }
    }

    private func historyContentFrameAboveOverlays(
        in historyScroll: XCUIElement, tabBar: XCUIElement, error: XCUIElement
    ) -> CGRect {
        let viewport = unobscuredFrame(in: historyScroll, above: tabBar)
        guard error.exists else { return viewport }
        let maxY = min(viewport.maxY, error.frame.minY)
        return CGRect(
            x: viewport.minX,
            y: viewport.minY,
            width: viewport.width,
            height: max(0, maxY - viewport.minY)
        )
    }

    func testPickerSurfaceHomeMapRouteAccountDeletionRetainsLocalData() async throws {
        try await assertAccountDeletionRetainsLocalData(createsCapture: true)
    }

    func testPickerSurfaceHomeMapRouteAccountDeletionAtAccessibilityDynamicTypeRetainsLocalData() async throws {
        try await assertAccountDeletionRetainsLocalData(createsCapture: false)
    }

    private func assertAccountDeletionRetainsLocalData(createsCapture: Bool) async throws {
        executionTimeAllowance = 360
        var captureID: String?
        if createsCapture {
            enterCapture()
            tapWhenExists(app.buttons["capture.stop"], app.debugDescription)
            requireElement(app.any("captures.detail"), timeout: 10, app.debugDescription)
            app.navigationBars.buttons.firstMatch.tap()
            let capture = requireElement(
                app.buttonsWithPrefix("captures.database.").firstMatch, timeout: 10, app.debugDescription
            )
            captureID = capture.identifier
            capture.tap()
            assertStoredCaptureDetail()
            app.navigationBars.buttons.firstMatch.tap()
        }
        let map = openRideMap(timeout: 10)
        let (rideReceipt, _) = try readSeededRideIDs(from: map)
        openAccountSetup()
        let delete = app.buttons["setup.account.delete"]
        let accountScreen = app.any("more.account.screen")
        scrollElementFrameIntoViewport(delete, in: accountScreen, maxScrolls: 12)
        tapWhenExists(delete, timeout: 10, hittable: true, app.debugDescription)
        let confirmation = requireElement(app.any("setup.account.confirmation"), app.debugDescription)
        XCTAssertTrue(
            confirmation.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Anonymous")).firstMatch
                .exists, app.debugDescription)
        let cancel = app.buttons["setup.account.cancel-delete"]
        XCTAssertTrue(cancel.isHittable, app.debugDescription)
        attachScreenshot(
            of: app, named: "account-deletion-anonymous-public-contributions-confirmation",
            screenshot: XCUIScreen.main.screenshot()
        )
        cancel.tap()
        try await assertAccountFixtureAuthorization(status: 403)
        requireElement(delete, app.debugDescription)
        XCTAssertFalse(app.any("setup.account.deleted").exists)
        delete.tap()
        let submit = app.buttons["setup.account.confirm-delete"]
        scrollElementFrameIntoViewport(submit, in: confirmation, maxScrolls: 12)
        XCTAssertTrue(submit.isHittable, app.debugDescription)
        submit.tap()
        let completed = app.staticTexts["setup.account.deleted"]
        scrollElementFrameIntoViewport(completed, in: accountScreen, maxScrolls: 12)
        requireElement(completed, timeout: 30, app.debugDescription)
        try await assertAccountFixtureAuthorization(status: 401)
        XCTAssertFalse(delete.exists, app.debugDescription)
        attachScreenshot(
            of: app, named: "account-deletion-confirmed-with-public-contributions-retained",
            screenshot: XCUIScreen.main.screenshot()
        )
        app.terminate()
        app.launch()
        openAccountSetup()
        scrollElementFrameIntoViewport(completed, in: accountScreen, maxScrolls: 12)
        requireElement(completed, timeout: 10, app.debugDescription)
        XCTAssertFalse(delete.exists, app.debugDescription)
        if let captureID {
            app.navigationBars.buttons.firstMatch.tap()
            let moreScreen = requireElement(app.any("more.screen"), app.debugDescription)
            let captures = app.buttons["more.captures"]
            scrollElementFrameIntoViewport(captures, in: moreScreen, maxScrolls: 12)
            captures.tap()
            tapWhenExists(app.buttons[captureID], timeout: 10, app.debugDescription)
            assertStoredCaptureDetail()
            app.navigationBars.buttons.firstMatch.tap()
        }
        app.tabBars.buttons["Map"].tap()
        requireElement(map, timeout: 10, app.debugDescription)
        let retainedRideReceipt = try XCTUnwrap((map.value as? String)?.components(separatedBy: ";").first)
        XCTAssertEqual(retainedRideReceipt, rideReceipt, "Deletion must not make the fixture reseed missing rides")
    }

    func assertStoredCaptureDetail() {
        requireElement(app.navigationBars["Recording"], timeout: 10, app.debugDescription)
        XCTAssertTrue(
            requireElement(app.buttons["Export recording"], app.debugDescription).isEnabled, app.debugDescription)
    }

    private func assertAccountFixtureAuthorization(status: Int) async throws {
        let origin = try XCTUnwrap(app.launchEnvironment["CUTOUT_UI_TEST_ACCOUNT_BASE_URL"])
        let url = try XCTUnwrap(URL(string: origin + "v1/moderation/audit"))
        let token = try XCTUnwrap(app.launchEnvironment["CUTOUT_UI_TEST_ACCOUNT_TOKEN"])
        var request = URLRequest(url: url, timeoutInterval: 10)
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        let (_, response) = try await URLSession.shared.data(for: request)
        // A contributor is authenticated but forbidden from moderation; after deletion it is unauthorized.
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, status)
    }

    private func openAccountSetup() {
        openMoreItem("more.account", expectingScreen: "more.account.screen")
    }

    func testPickerSurfaceSavedHistoryPreservesSelectionAndClearsFiltersWithoutReflow() throws {
        // Traverse both pages and verify selection, reentry, filters, and relaunch in one scenario.
        executionTimeAllowance = 360
        let mapTab = app.tabBars.buttons["Map"]
        let screen = openRideMap()
        let (receipt, seededIDs) = try readSeededRideIDs(from: screen)
        let selectedID = try XCTUnwrap(seededIDs.first)
        XCTAssertNotEqual(seededIDs.first, seededIDs.last)

        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "ride-map.screen").count, 1)
        let defaultGeneration = try openHistoryMode(in: screen)
        let viewport = requireElement(screen.scrollViews.firstMatch, app.debugDescription)
        let scroll = viewport
        let filters = app.descendants(matching: .any)["ride-map.history-filters"]
        let date = app.buttons["ride-map.history-date-filter"]
        let clear = app.buttons["ride-map.history-clear-filters"]
        XCTAssertTrue(date.isHittable, app.debugDescription)
        XCTAssertFalse(clear.isEnabled)
        let initialFilterFrame = filters.frame
        let initialViewportFrame = viewport.frame
        XCTAssertGreaterThan(initialViewportFrame.height, 0)

        let initiallyListedIDs = Set(
            Self.historyFixtureFields(from: try XCTUnwrap(screen.value as? String))["listed"]?
                .split(separator: ",").map(String.init) ?? []
        )
        XCTAssertTrue(initiallyListedIDs.isDisjoint(with: seededIDs), "Short rides are hidden by default")

        date.tap()
        let showShortRides = app.descendants(matching: .any)["ride-map.history-show-short-rides"]
        XCTAssertTrue(showShortRides.waitForExistence(timeout: 5), app.debugDescription)
        showShortRides.tap()
        let shortRidesGeneration = try waitForSettledHistory(in: screen, afterQueryGeneration: defaultGeneration)
        let shortRideListedIDs = Set(
            Self.historyFixtureFields(from: try XCTUnwrap(screen.value as? String))["listed"]?
                .split(separator: ",").map(String.init) ?? []
        )
        let newestSeededID = try XCTUnwrap(seededIDs.last)
        XCTAssertTrue(shortRideListedIDs.contains(newestSeededID), "The session override reveals short rides")
        assertHistoryFrame(filters.frame, equals: initialFilterFrame)
        assertHistoryFrame(viewport.frame, equals: initialViewportFrame)

        let allTime = app.buttons["All time"]
        if !allTime.exists {
            date.tap()
        }
        tapWhenExists(allTime, app.debugDescription)
        waitFor(NSPredicate(format: "label == %@", "All time"), on: date, app.debugDescription)
        let initialGeneration = try waitForSettledHistory(in: screen, afterQueryGeneration: shortRidesGeneration)
        XCTAssertTrue(clear.isEnabled)
        assertHistoryFrame(filters.frame, equals: initialFilterFrame)
        assertHistoryFrame(viewport.frame, equals: initialViewportFrame)
        let firstPage = Self.historyFixtureFields(from: try XCTUnwrap(screen.value as? String))["listed"] ?? ""
        XCTAssertFalse(firstPage.split(separator: ",").map(String.init).contains(selectedID))
        let loadMore = app.buttons["ride-map.history-load-more"]
        scrollElementFrameIntoViewport(loadMore, in: scroll, maxScrolls: 60)
        assertMinimumControlDimension(loadMore.frame.height)
        loadMore.tap()
        let selectedRow = app.buttons["ride-map.history-\(selectedID)"]
        scrollElementFrameIntoViewport(selectedRow, in: scroll, maxScrolls: 60)
        assertMinimumControlDimension(selectedRow.frame.height)
        selectedRow.tap()

        let detailScreen = requireElement(app.any("ride-map.detail-screen"), timeout: 8, app.debugDescription)
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "ride-map.detail-screen").count, 1)
        // The route root owns the native screen identity; its child wrapper does not add another AX element.
        let detail = detailScreen
        _ = try waitForSettledHistory(
            in: detailScreen, afterQueryGeneration: initialGeneration - 1, selecting: selectedID
        )
        requireElement(detail.any("ride-map.map"), timeout: 8)
        XCTAssertFalse(app.any("ride-map.detail-initial-loading").exists)
        XCTAssertFalse(app.any("ride-map.detail-no-points").exists)
        XCTAssertFalse(app.any("ride-map.detail-map-error").exists)
        attachScreenshot(of: app, named: "saved-history-selected-detail")
        let back = detail.any("ride-map.detail-header").buttons.firstMatch
        XCTAssertTrue(back.isHittable, app.debugDescription)
        assertMinimumControlDimension(back.frame.height)
        back.tap()
        requireElement(viewport, app.debugDescription)
        let beforeReentry = try waitForSettledHistory(
            in: screen, afterQueryGeneration: initialGeneration - 1, selecting: selectedID
        )
        scrollElementFrameIntoViewport(selectedRow, in: scroll, maxScrolls: 60)
        XCTAssertEqual(selectedRow.value as? String, "Selected", app.debugDescription)

        app.tabBars.buttons["More"].tap()
        XCTAssertTrue(app.tabBars.buttons["More"].isSelected)
        app.tabBars.buttons["Map"].tap()
        requireElement(viewport, app.debugDescription)
        _ = try waitForSettledHistory(in: screen, afterQueryGeneration: beforeReentry, selecting: selectedID)
        scrollElementFrameIntoViewport(selectedRow, in: scroll, maxScrolls: 60)
        XCTAssertEqual(selectedRow.value as? String, "Selected", app.debugDescription)
        let reenteredListedIDs = Set(
            Self.historyFixtureFields(from: try XCTUnwrap(screen.value as? String))["listed"]?
                .split(separator: ",").map(String.init) ?? []
        )
        XCTAssertTrue(reenteredListedIDs.contains(newestSeededID), "The override survives Map reentry")

        XCTAssertEqual(date.label, "All time", "Map reentry must preserve the selected history filter")
        XCTAssertTrue(date.isHittable, app.debugDescription)
        XCTAssertTrue(clear.isEnabled)
        XCTAssertTrue(clear.isHittable, app.debugDescription)
        date.tap()
        requireElement(showShortRides, app.debugDescription)
        date.tap()
        assertHistoryFrame(filters.frame, equals: initialFilterFrame)
        assertHistoryFrame(viewport.frame, equals: initialViewportFrame)
        assertMinimumTouchTarget(clear)
        clear.tap()
        waitFor(NSPredicate(format: "label == %@", "Last 30 days"), on: date, app.debugDescription)
        XCTAssertFalse(clear.isEnabled)
        _ = try waitForSettledHistory(in: screen, afterQueryGeneration: beforeReentry)
        let listedAfterClear = Set(
            Self.historyFixtureFields(from: try XCTUnwrap(screen.value as? String))["listed"]?
                .split(separator: ",").map(String.init) ?? []
        )
        XCTAssertTrue(listedAfterClear.isDisjoint(with: seededIDs), "Clear restores the short-ride default")
        let historyEmpty = requireElement(app.any("ride-map.history-empty"), app.debugDescription)
        let emptyStateCopy = historyEmpty.label
        XCTAssertTrue(emptyStateCopy.contains("No rides match these filters."), emptyStateCopy)
        XCTAssertTrue(
            emptyStateCopy.contains("To include shorter rides, turn on Show short rides in the date menu."),
            emptyStateCopy
        )
        XCTAssertFalse(emptyStateCopy.localizedCaseInsensitiveContains("unavailable"), emptyStateCopy)
        XCTAssertFalse(emptyStateCopy.localizedCaseInsensitiveContains("route map"), emptyStateCopy)
        assertHistoryFrame(filters.frame, equals: initialFilterFrame)
        assertHistoryFrame(viewport.frame, equals: initialViewportFrame)
        attachScreenshot(of: app, named: "saved-history-filters-cleared-without-reflow")

        app.terminate()
        app.launch()
        tapWhenExists(mapTab, timeout: 10, app.debugDescription)
        requireElement(screen, timeout: 8, app.debugDescription)
        XCTAssertEqual(
            (screen.value as? String)?.components(separatedBy: ";").first, receipt,
            "Relaunch must reuse the same validated Rust fixture IDs"
        )
        app.any("ride-map.mode-picker").segmentedControls.firstMatch.buttons["History"].tap()
        let relaunchedGeneration = try waitForSettledHistory(in: screen, afterQueryGeneration: 0)
        let relaunchedDate = app.buttons["ride-map.history-date-filter"]
        relaunchedDate.tap()
        requireElement(app.any("ride-map.history-show-short-rides"), app.debugDescription)
        relaunchedDate.tap()
        let relaunchedListedIDs = Set(
            Self.historyFixtureFields(from: try XCTUnwrap(screen.value as? String))["listed"]?
                .split(separator: ",").map(String.init) ?? []
        )
        XCTAssertTrue(relaunchedListedIDs.isDisjoint(with: seededIDs))
        XCTAssertGreaterThan(relaunchedGeneration, 0)
    }

    private func waitForSettledHistory(
        in screen: XCUIElement, afterQueryGeneration generation: UInt64, selecting rideID: String? = nil
    ) throws -> UInt64 {
        waitFor(
            NSPredicate { object, _ in
                guard let element = object as? XCUIElement, let value = element.value as? String else { return false }
                let fields = Self.historyFixtureFields(from: value)
                guard let current = fields["query"].flatMap(UInt64.init), current > generation,
                    fields["loading"] == "false"
                else { return false }
                guard let rideID else { return true }
                return fields["selected"] == rideID && fields["projection"] == rideID
            },
            on: screen, timeout: 10, app.debugDescription
        )
        let fields = Self.historyFixtureFields(from: try XCTUnwrap(screen.value as? String))
        return try XCTUnwrap(fields["query"].flatMap(UInt64.init))
    }

    nonisolated private static func historyFixtureFields(from value: String) -> [String: String] {
        Dictionary(
            uniqueKeysWithValues: value.split(separator: ";").compactMap { component in
                let pair = component.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
                guard pair.count == 2 else { return nil }
                return (String(pair[0]), String(pair[1]))
            }
        )
    }

    private func assertHistoryFrame(
        _ actual: CGRect, equals expected: CGRect, file: StaticString = #filePath, line: UInt = #line
    ) {
        XCTAssertEqual(actual.minX, expected.minX, accuracy: 2, file: file, line: line)
        XCTAssertEqual(actual.minY, expected.minY, accuracy: 2, file: file, line: line)
        XCTAssertEqual(actual.width, expected.width, accuracy: 2, file: file, line: line)
        XCTAssertEqual(actual.height, expected.height, accuracy: 2, file: file, line: line)
    }
}
