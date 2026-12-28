import XCTest

extension CutoutAppUITests {
    func testFailedVescConnectionReturnsToPickerInsteadOfLeavingRideRoute() throws {
        try assertFailedVescConnectionAccessibility()
    }

    func testFailedVescConnectionPassesAccessibilityAuditInLandscapeAtAccessibilityDynamicType() throws {
        try assertFailedVescConnectionAccessibility()
    }

    func testFailedVescConnectionPassesAccessibilityAuditInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertFailedVescConnectionAccessibility()
    }

    func testFailedVescConnectionPassesAccessibilityAuditInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertFailedVescConnectionAccessibility()
    }

    func testFailedVescConnectionPassesAccessibilityAuditWithPseudolocalizedTextAtAccessibilityDynamicType() throws {
        try assertFailedVescConnectionAccessibility(
            usesLocalizedText: true
        )
    }

    func
        testFailedVescConnectionPassesAccessibilityAuditWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertFailedVescConnectionAccessibility(
            usesLocalizedText: true
        )
    }

    func testFailedVescConnectionPassesAccessibilityAuditInRightToLeftLayout() throws {
        try assertFailedVescConnectionAccessibility()
    }

    func testVescReconnectKeepsRideAccessible() throws {
        try assertReconnectAccessibility(
            for: .vesc,
            auditExclusions: .dynamicType,
            ignoringUnavailableMetricPlaceholderContrastWarning: true
        )
    }

    func testVescReconnectKeepsRideAccessibleAtAccessibilityDynamicType() throws {
        try assertReconnectAccessibility(for: .vesc)
    }

    func testVescReconnectKeepsRideAccessibleInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertReconnectAccessibility(for: .vesc)
    }

    func testVescReconnectKeepsRideAccessibleInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertReconnectAccessibility(for: .vesc)
    }

    func testVescReconnectKeepsRideAccessibleWithIncreasedContrastAtAccessibilityDynamicType() throws {
        try assertReconnectAccessibility(for: .vesc, auditExclusions: [])
    }

    func testVescReconnectKeepsRideAccessibleInLandscapeAtAccessibilityDynamicType() throws {
        try assertReconnectAccessibility(for: .vesc)
    }

    func testVescReconnectKeepsRideAccessibleWithPseudolocalizedTextAtAccessibilityDynamicType() throws {
        try assertReconnectAccessibility(for: .vesc, usesLocalizedText: true)
    }

    func
        testVescReconnectKeepsRideAccessibleWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertReconnectAccessibility(
            for: .vesc,
            usesLocalizedText: true,
            auditExclusions: []
        )
    }

    func testVescReconnectKeepsRideAccessibleInRightToLeftLayout() throws {
        try assertReconnectAccessibility(
            for: .vesc,
            ignoringNilElementContrastWarning: true,
            auditScrolls: 1
        )
    }

    func testEucReconnectKeepsRideRoute() throws {
        try assertReconnectAccessibility(
            for: .euc,
            auditExclusions: [.dynamicType, .textClipped]
        )
    }

    func testEucReconnectKeepsRideAccessibleInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertReconnectAccessibility(for: .euc)
    }

    func testEucReconnectKeepsRideAccessibleInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertReconnectAccessibility(for: .euc)
    }

    func
        testEucReconnectKeepsRideAccessibleWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertReconnectAccessibility(
            for: .euc,
            usesLocalizedText: true,
            auditExclusions: []
        )
    }

    func testEucReconnectKeepsRideAccessibleInRightToLeftLayout() throws {
        try assertReconnectAccessibility(
            for: .euc,
            ignoringNilElementContrastWarning: true,
            auditScrolls: 2
        )
    }

    func testVescReconnectPrioritizesWarningForAccessibility() {
        assertReconnectWarningPrecedesSpeed(for: .vesc)
    }

    func testEucReconnectPrioritizesWarningForAccessibility() {
        assertReconnectWarningPrecedesSpeed(for: .euc)
    }

    private func assertReconnectWarningPrecedesSpeed(for family: ConnectedDeviceFamily) {
        XCTAssertTrue(pairAvailableDevice(family))
        guard let rideScreen = connectedScreen(timeout: 20) else {
            XCTFail("The deterministic \(family.name) fixture did not open its Ride screen")
            return
        }
        defer { disconnectIfConnected() }

        let status = app.descendants(matching: .any)["ride.hero.status"]
        let retrying = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label CONTAINS %@", "Retrying connection"),
            object: status
        )
        XCTAssertEqual(XCTWaiter.wait(for: [retrying], timeout: 5), .completed)

        let orderedTransitionValues = rideScreen.descendants(matching: .any).matching(
            NSPredicate(
                format: "identifier == 'ride.hero.status' OR identifier == 'ride.hero.speed'"
            )
        )
        XCTAssertEqual(orderedTransitionValues.count, 2, rideScreen.debugDescription)
        XCTAssertEqual(
            orderedTransitionValues.element(boundBy: 0).identifier,
            "ride.hero.status"
        )
    }

    private func assertReconnectAccessibility(
        for family: ConnectedDeviceFamily,
        usesLocalizedText: Bool = false,
        auditExclusions: XCUIAccessibilityAuditType = [],
        ignoringNilElementContrastWarning: Bool = false,
        ignoringUnavailableMetricPlaceholderContrastWarning: Bool = false,
        auditScrolls: Int = 0
    ) throws {
        XCTAssertTrue(pairAvailableDevice(family))
        guard let rideScreen = connectedScreen(timeout: 20) else {
            XCTFail("The deterministic \(family.name) fixture did not open its Ride screen")
            return
        }
        defer { disconnectIfConnected() }

        if usesLocalizedText {
            let status = app.descendants(matching: .any)["ride.hero.status"]
            XCTAssertTrue(status.waitForExistence(timeout: 5))
            let liveStatus = status.label
            let retrying = XCTNSPredicateExpectation(
                predicate: NSPredicate(format: "label != %@ AND label != %@", liveStatus, ""),
                object: status
            )
            XCTAssertEqual(XCTWaiter.wait(for: [retrying], timeout: 5), .completed)
            XCTAssertTrue(status.isHittable, "Retrying status must be visible when the transition occurs")
            XCTAssertNotEqual(status.label, "Retrying connection…")
            XCTAssertFalse((status.value as? String)?.isEmpty ?? true)
        } else {
            let retrying = app.descendants(matching: .any).matching(
                NSPredicate(format: "label CONTAINS %@", "Retrying connection")
            ).firstMatch
            XCTAssertTrue(retrying.waitForExistence(timeout: 5))
            XCTAssertTrue(retrying.isHittable, "Retrying warning must be visible when the transition occurs")
            XCTAssertEqual(retrying.value as? String, "warning")
        }
        XCTAssertEqual(rideScreen.identifier, family.screenIdentifier)
        XCTAssertTrue(app.descendants(matching: .any)["ride.hero.speed"].exists)
        for _ in 0..<auditScrolls {
            rideScreen.swipeUp()
        }
        let hierarchy = XCTAttachment(string: app.debugDescription)
        hierarchy.name = "Ride accessibility hierarchy before audit"
        hierarchy.lifetime = .keepAlways
        XCTContext.runActivity(named: "Capture Ride accessibility hierarchy") { activity in
            activity.add(hierarchy)
        }
        try performVisibleLayoutAccessibilityAudit(
            excluding: auditExclusions,
            ignoringNilElementContrastWarning: ignoringNilElementContrastWarning,
            ignoringUnavailableMetricPlaceholderContrastWarning: ignoringUnavailableMetricPlaceholderContrastWarning
        )
    }

    private func assertFailedVescConnectionAccessibility(
        usesLocalizedText: Bool = false
    ) throws {
        XCTAssertTrue(pairAvailableDevice(.vesc))

        let connectionStatus = app.descendants(matching: .any)["device-picker.connection-status"]
        let picker = app.descendants(matching: .any)["device-picker.screen"]
        let connecting = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label BEGINSWITH %@", "Connecting"),
            object: connectionStatus
        )
        XCTAssertEqual(XCTWaiter.wait(for: [connecting], timeout: 3), .completed)
        XCTAssertTrue(connectionStatus.isHittable, "Connecting status must be visible when the transition occurs")
        let connectingLabel = connectionStatus.label

        let failed = XCTNSPredicateExpectation(
            predicate: usesLocalizedText
                ? NSPredicate(format: "label != %@", connectingLabel)
                : NSPredicate(format: "label == %@", "Connect failed: deterministic fixture"),
            object: connectionStatus
        )
        XCTAssertEqual(XCTWaiter.wait(for: [failed], timeout: 5), .completed)
        XCTAssertTrue(picker.exists)
        XCTAssertTrue(
            connectionStatus.isHittable, "Connection failure must be visible without test-controlled scrolling")
        XCTAssertFalse(app.descendants(matching: .any)["dashboard.screen.vescRide"].exists)
        XCTAssertFalse(connectionStatus.label.isEmpty)
        restorePickerViewport(picker)
        try performVisibleLayoutAccessibilityAudit()

        let lateRide = app.descendants(matching: .any)["dashboard.screen.vescRide"]
        let resurrected = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "exists == true"),
            object: lateRide
        )
        XCTAssertEqual(XCTWaiter.wait(for: [resurrected], timeout: 1), .timedOut)
        XCTAssertFalse(connectionStatus.label.isEmpty)

        let retryLabel = connectionStatus.label
        XCTAssertTrue(pairAvailableDevice(.vesc))
        let retrying = XCTNSPredicateExpectation(
            predicate: usesLocalizedText
                ? NSPredicate(format: "label != %@", retryLabel)
                : NSPredicate(format: "label BEGINSWITH %@", "Connecting"),
            object: connectionStatus
        )
        XCTAssertEqual(XCTWaiter.wait(for: [retrying], timeout: 3), .completed)
        let retryingLabel = connectionStatus.label

        let failedAgain = XCTNSPredicateExpectation(
            predicate: usesLocalizedText
                ? NSPredicate(format: "label != %@", retryingLabel)
                : NSPredicate(format: "label == %@", "Connect failed: deterministic fixture"),
            object: connectionStatus
        )
        XCTAssertEqual(XCTWaiter.wait(for: [failedAgain], timeout: 5), .completed)
        XCTAssertTrue(picker.exists)
        restorePickerViewport(picker)
        try performVisibleLayoutAccessibilityAudit()

    }

    func testEucRideAndBmsPassAccessibilityAuditAtAccessibilityDynamicType() throws {
        try assertEucBmsAccessibility()
    }

    func testEucRideAndBmsPassAccessibilityAuditInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertEucBmsAccessibility()
    }

    func testEucRideAndBmsPassAccessibilityAuditInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertEucBmsAccessibility()
    }

    func testEucBmsShowsMeasurementsWithoutDeveloperDiagnostics() throws {
        _ = try XCTUnwrap(openEucBmsMap())
        defer { disconnectIfConnected() }
        XCTAssertTrue(app.buttons["bms.pack.lowest"].exists)
        XCTAssertTrue(app.buttons["bms.pack.highest"].exists)
        XCTAssertFalse(app.staticTexts["bms.diagnostics"].exists)
        XCTAssertFalse(app.staticTexts["Display modes"].exists)
    }

    func testEucBms252ReadingsCanFindLastReading() throws {
        try assertLargeBmsSearch(count: 252)
    }

    func testEucBms224ReadingsCanFindLastReading() throws {
        try assertLargeBmsSearch(count: 224)
    }

    private func assertLargeBmsSearch(count: Int) throws {
        let screen = try XCTUnwrap(openEucBmsScreen(identifier: "dashboard.screen.bmsCellMap"))
        XCTAssertTrue(app.buttons["bms.pack.highest"].isHittable)
        attachScreenshot(of: app, named: "Battery overview - \(count) readings")
        let disclosure = app.buttons["All cell voltages"]
        scrollElementFrameIntoViewport(disclosure, in: screen, maxScrolls: 8)
        disclosure.tap()
        let search = app.textFields["bms.pack.search"]
        scrollElementFrameIntoViewport(search, in: screen, maxScrolls: 8)
        search.tap()
        search.typeText("\(count)\n")
        let last = reachableBmsGroup(count, in: screen)
        last.tap()
        XCTAssertEqual(app.staticTexts["bms.detail.selected-group"].label, "Reading \(count)")
        XCTAssertTrue(app.staticTexts["bms.detail.voltage"].isHittable)
    }

    func testEucBmsSixtyReadingsOverviewAndDetail() throws {
        let screen = try XCTUnwrap(openEucBmsScreen(identifier: "dashboard.screen.bmsCellMap"))
        XCTAssertTrue(app.buttons["bms.pack.lowest"].isHittable)
        XCTAssertTrue(app.buttons["bms.pack.highest"].isHittable)
        XCTAssertFalse(app.staticTexts["Display modes"].exists)
        XCTAssertFalse(app.staticTexts["bms.diagnostics"].exists)
        attachScreenshot(of: app, named: "Battery overview - 60 readings")
        app.buttons["bms.pack.highest"].tap()
        XCTAssertTrue(app.staticTexts["bms.detail.selected-group"].waitForExistence(timeout: 5))
        XCTAssertEqual(app.staticTexts["bms.detail.selected-group"].label, "Reading 60")
        XCTAssertTrue(app.staticTexts["bms.detail.voltage"].isHittable)
        XCTAssertFalse(app.staticTexts["Resistance"].exists)
        attachScreenshot(of: app, named: "Battery reading 60")
        app.buttons["bms.detail.previous"].tap()
        XCTAssertEqual(app.staticTexts["bms.detail.selected-group"].label, "Reading 59")
        app.buttons["bms.detail.back"].tap()
        let disclosure = app.buttons["All cell voltages"]
        scrollElementFrameIntoViewport(disclosure, in: screen, maxScrolls: 8)
        XCTAssertTrue(disclosure.isHittable)
        disclosure.tap()
        let last = reachableBmsGroup(60, in: screen)
        attachScreenshot(of: app, named: "Battery all readings - last row")
        last.tap()
        XCTAssertEqual(app.staticTexts["bms.detail.selected-group"].label, "Reading 60")
    }

    func testEucBmsOverviewPassesAccessibilityAuditAtAccessibilityDynamicType() throws {
        try assertEucBmsOverviewAccessibility(assertsEnglishEnergy: true)
    }

    func testEucBmsOverviewPassesAccessibilityAuditInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertEucBmsOverviewAccessibility(assertsEnglishEnergy: true)
    }

    func testEucBmsOverviewPassesAccessibilityAuditInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertEucBmsOverviewAccessibility(assertsEnglishEnergy: true)
    }

    func
        testEucBmsOverviewPassesAccessibilityAuditWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertEucBmsOverviewAccessibility(scrollsBeforeAudit: true)
    }

    func testEucBmsOverviewPassesAccessibilityAuditInRightToLeftLayout() throws {
        try assertEucBmsOverviewAccessibility()
    }

    func testEucBmsPassesAccessibilityAuditWithPseudolocalizedTextAtAccessibilityDynamicType() throws {
        let bmsScreen = try XCTUnwrap(openEucBmsMap())
        defer { disconnectIfConnected() }

        XCTAssertTrue(bmsScreen.exists)
        XCTAssertTrue(app.tabBars.buttons["dashboard.nav.tune"].isSelected)
        XCTAssertTrue(reachableBmsGroup(7, in: bmsScreen).isHittable)
        restoreDashboardViewport(bmsScreen)
        revealBottomEdgeContent(in: bmsScreen)
        try performVisibleLayoutAccessibilityAudit()
    }

    func testEucBmsPassesAccessibilityAuditWithPseudolocalizedTextAtAccessibilityDynamicTypeAndIncreasedContrast()
        throws
    {
        try assertEucBmsAccessibility(
            excluding: [],
            assertsEnglishMetric: false,
            scrollsBeforeAudit: 1
        )
    }

    func
        testEucBmsPassesAccessibilityAuditWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertEucBmsAccessibility(
            excluding: [],
            assertsEnglishMetric: false,
            scrollsBeforeAudit: 1
        )
    }

    func testEucBmsDetailPassesAccessibilityAuditWithPseudolocalizedTextAtAccessibilityDynamicType() throws {
        try assertEucBmsDetailAccessibility()
    }

    func testEucBmsDetailPassesAccessibilityAuditInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertEucBmsDetailAccessibility(
            ignoringClippedBmsDetailBoundaryWarnings: true,
            auditTopTitle: "Battery"
        )
    }

    func testEucBmsDetailPassesAccessibilityAuditInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertEucBmsDetailAccessibility(
            ignoringClippedBmsDetailBoundaryWarnings: true,
            auditTopTitle: "Battery"
        )
    }

    func testEucBmsDetailPassesAccessibilityAuditWithPseudolocalizedTextAtAccessibilityDynamicTypeAndIncreasedContrast()
        throws
    {
        try assertEucBmsDetailAccessibility(excluding: [])
    }

    func
        testEucBmsDetailPassesAccessibilityAuditWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertEucBmsDetailAccessibility(
            excluding: [],
            ignoringClippedBmsDetailBoundaryWarnings: true
        )
    }

    func testEucBmsPassesAccessibilityAuditInRightToLeftLayout() throws {
        try assertEucBmsAccessibility()
    }

    func testEucBmsPassesAccessibilityAuditInLandscapeAtAccessibilityDynamicType() throws {
        try assertEucBmsAccessibility()
    }

    func testEucNoBmsSurfacePassesAccessibilityAuditAtAccessibilityDynamicType() throws {
        try assertEucNoBmsSurface()
    }

    func testEucNoBmsSurfacePassesAccessibilityAuditInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertEucNoBmsSurface()
    }

    func testEucNoBmsSurfacePassesAccessibilityAuditInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertEucNoBmsSurface()
    }

    func testEucNoBmsSurfaceDoesNotInventARidingRule() throws {
        let bmsScreen = try XCTUnwrap(openEucBmsScreen(identifier: "dashboard.screen.bmsNoData"))
        defer { disconnectIfConnected() }

        XCTAssertFalse(
            bmsScreen.staticTexts["RIDING RULE"].exists,
            "No-BMS telemetry does not provide a riding rule; do not relabel a capture action as safety guidance."
        )
    }

    func testEucNoBmsSurfacePassesAccessibilityAuditWithPseudolocalizedTextAtAccessibilityDynamicType() throws {
        try assertEucNoBmsSurface()
    }

    func
        testEucNoBmsSurfacePassesAccessibilityAuditWithPseudolocalizedTextAtAccessibilityDynamicTypeAndIncreasedContrast()
        throws
    {
        try assertEucNoBmsSurface(auditExclusions: [])
    }

    func testEucNoBmsSurfacePassesAccessibilityAuditInRightToLeftLayout() throws {
        try assertEucNoBmsSurface()
    }

    func testEucNoBmsSurfacePassesAccessibilityAuditWithIncreasedContrast() throws {
        // The real Accessibility XXXL + Increased Contrast route owns these
        // categories; Xcode's standard-size simulation misreports semantic fonts.
        try assertEucNoBmsSurface(auditExclusions: [.dynamicType, .textClipped])
    }

    func testEucNoBmsSurfacePassesAccessibilityAuditInLandscapeAtAccessibilityDynamicType() throws {
        try assertEucNoBmsSurface()
    }

    func testEucNoBmsSurfacePassesAccessibilityAuditWithIncreasedContrastInLandscapeAtAccessibilityDynamicType() throws
    {
        try assertEucNoBmsSurface(auditExclusions: [])
    }

    func
        testEucNoBmsSurfacePassesAccessibilityAuditWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertEucNoBmsSurface(auditExclusions: [])
    }

    func testEucUnknownTopologyPassesAccessibilityAuditAtAccessibilityDynamicType() throws {
        try assertEucUnknownTopologySurface()
    }

    func testEucUnknownTopologyPassesAccessibilityAuditInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertEucUnknownTopologySurface()
    }

    func testEucUnknownTopologyPassesAccessibilityAuditInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertEucUnknownTopologySurface()
    }

    func testEucUnknownTopologyPassesAccessibilityAuditWithIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertEucUnknownTopologySurface(auditExclusions: [])
    }

    func
        testEucUnknownTopologyPassesAccessibilityAuditWithPseudolocalizedTextAtAccessibilityDynamicTypeAndIncreasedContrast()
        throws
    {
        try assertEucUnknownTopologySurface(auditExclusions: [])
    }

    func
        testEucUnknownTopologyPassesAccessibilityAuditWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertEucUnknownTopologySurface(auditExclusions: [])
    }

    func testEucUnknownTopologyPassesAccessibilityAuditInRightToLeftLayout() throws {
        try assertEucUnknownTopologySurface()
    }

    func testEucRideAndBmsPassAccessibilityAuditWithIncreasedContrast() throws {
        // The corresponding real Accessibility XXXL route owns Dynamic Type.
        try assertEucBmsAccessibility(excluding: [.dynamicType])
    }

    func testEucRideAndBmsPassAccessibilityAuditWithIncreasedContrastAtAccessibilityDynamicType() throws {
        try assertEucBmsAccessibility(excluding: [])
    }

    func testEucBmsGroupOpensAccessibleDetailAndReturnsToMap() throws {
        let bmsScreen = try XCTUnwrap(openEucBmsMap())
        defer { disconnectIfConnected() }

        let group = reachableBmsGroup(7, in: bmsScreen)
        group.tap()

        let detailScreen = app.descendants(matching: .any)["dashboard.screen.bmsCellDetail"]
        XCTAssertTrue(detailScreen.waitForExistence(timeout: 5))
        assertSelectedBmsGroupDetailIsReachable(in: detailScreen)

        let backToMap = app.buttons["bms.detail.back"]
        XCTAssertTrue(backToMap.exists)
        XCTAssertTrue(backToMap.isHittable)
        backToMap.tap()
        XCTAssertTrue(bmsScreen.waitForExistence(timeout: 5))
        XCTAssertFalse(detailScreen.waitForExistence(timeout: 2))
    }

    func testEucBmsFormattedAccessibilityCopyResolvesWithoutPlaceholders() throws {
        let bmsScreen = try XCTUnwrap(openEucBmsMap())
        defer { disconnectIfConnected() }

        let group = reachableBmsGroup(7, in: bmsScreen)
        let accessibilityText = [group.label, group.value as? String]
            .compactMap { $0 }
            .joined(separator: " ")

        XCTAssertEqual(group.label, "Cell group 7, right pack group 7")
        XCTAssertFalse(accessibilityText.contains("$"))
        XCTAssertFalse(accessibilityText.split(separator: " ").contains("@"))
        XCTAssertTrue(accessibilityText.contains("7"))
        XCTAssertTrue(accessibilityText.contains("4.036"))
    }

    func testEucBmsDetailPassesAccessibilityAuditWithIncreasedContrast() throws {
        try assertEucBmsDetailAccessibility(excluding: .all.subtracting(.contrast))
    }

    func testEucBmsDetailPassesAccessibilityAuditWithIncreasedContrastAtAccessibilityDynamicType() throws {
        try assertEucBmsDetailAccessibility(
            excluding: [],
            ignoringClippedBmsDetailBoundaryWarnings: true
        )
    }

    func testEucBmsDetailPassesAccessibilityAuditInLandscapeAtAccessibilityDynamicType() throws {
        try assertEucBmsDetailAccessibility()
    }

    func testEucBmsDetailPassesAccessibilityAuditInRightToLeftLayout() throws {
        try assertEucBmsDetailAccessibility(
            ignoringVisibleBmsDetailBackControlContrastWarning: true
        )
    }

    func testVescRidePassesAccessibilityAuditAtAccessibilityDynamicType() throws {
        try assertConnectedSurface(
            for: .vesc,
            requiredMetricLabel: "voltage"
        )
    }

    func testVescRidePassesAccessibilityAuditInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertConnectedSurface(
            for: .vesc,
            requiredMetricLabel: "voltage"
        )
    }

    func testVescRidePassesAccessibilityAuditInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertConnectedSurface(
            for: .vesc,
            requiredMetricLabel: "voltage"
        )
    }

    func testEucRideTelemetryAgesWithoutAnotherSample() {
        assertMountedTelemetryAges(for: .euc)
    }

    func testEucRideTelemetryAgesWithoutAnotherSampleAtAccessibilityDynamicType() {
        assertMountedTelemetryAges(for: .euc)
    }

    func testVescRideTelemetryAgesWithoutAnotherSampleAtAccessibilityDynamicType() {
        assertMountedTelemetryAges(for: .vesc)
    }

    private func assertMountedTelemetryAges(for family: ConnectedDeviceFamily) {
        XCTAssertTrue(pairAvailableDevice(family))
        guard let screen = connectedScreen(timeout: 20) else {
            XCTFail("The deterministic fixture did not open its Ride screen")
            return
        }
        defer { disconnectIfConnected() }
        let status = screen.descendants(matching: .any)["ride.hero.status"]
        let speed = screen.descendants(matching: .any)["ride.hero.speed"]
        XCTAssertTrue(status.waitForExistence(timeout: 5))
        XCTAssertTrue(speed.waitForExistence(timeout: 5))
        let statusFrame = status.frame
        let speedFrame = speed.frame
        let aged = XCTNSPredicateExpectation(
            predicate: NSPredicate { object, _ in
                guard let speed = object as? XCUIElement else { return false }
                return (speed.value as? String ?? "").contains("stale")
            }, object: speed
        )
        XCTAssertEqual(XCTWaiter.wait(for: [aged], timeout: 5), .completed)
        XCTAssertFalse(status.label.contains("Telemetry stale"))
        XCTAssertEqual(status.frame, statusFrame)
        XCTAssertEqual(speed.frame, speedFrame)
        XCTAssertEqual(screen.scrollViews.count, 0)
        if family == .euc && rideTextSizeCategory == "UICTContentSizeCategoryL" {
            let gauge = app.descendants(matching: .any)["euc.ride.headroom"]
            XCTAssertTrue(gauge.exists)
            XCTAssertEqual(gauge.value as? String, "unavailable")
        }

    }

    func testVescStaleTelemetryKeepsRideLayoutFixedAtAccessibilityDynamicType() throws {
        try assertVescStaleTelemetryAccessibility()
    }

    func testVescWheelslipIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Wheel slip")
    }

    func testVescLowVoltageIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Low voltage")
    }

    func testVescHighVoltageIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "High voltage")
    }

    func testVescMosfetTemperatureIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Controller overheating")
    }

    func testVescMotorTemperatureIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Motor overheating")
    }

    func testVescCurrentLimitIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Current limit")
    }

    func testVescDutyPushbackIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Pushback soon")
    }

    func testVescTemperaturePushbackIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Temperature pushback")
    }

    func testVescSensorWarningIsAccessibleAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Sensor warning")
    }

    func testVescLowBatteryIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Low battery")
    }

    func testVescControllerErrorIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Controller error")
    }

    func testVescPitchStopIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Stopped: pitch")
    }

    func testVescRollStopIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Stopped: roll")
    }

    func testVescSwitchHalfStopIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Half-footpad stop")
    }

    func testVescSwitchFullStopIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Footpad stop")
    }

    func testVescReverseStopIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Reverse stop")
    }

    func testVescQuickStopIsAnAccessibleWarningAtAccessibilityDynamicType() {
        assertVescTypedWarning(label: "Quick stop")
    }

    func testVescHandtestModeIsVisibleAtAccessibilityDynamicType() {
        assertVescOperatingMode(label: "Hand test")
    }

    func testVescDarkrideModeIsVisibleAtAccessibilityDynamicType() {
        assertVescOperatingMode(label: "Darkride")
    }

    func testVescFlywheelModeIsVisibleAtAccessibilityDynamicType() {
        assertVescOperatingMode(label: "Flywheel test")
    }

    private func assertVescOperatingMode(label: String) {
        XCTAssertTrue(pairAvailableDevice(.vesc))
        guard connectedScreen(timeout: 20) != nil else {
            XCTFail("The deterministic Refloat mode fixture did not open its Ride screen")
            return
        }
        defer { disconnectIfConnected() }

        let status = app.descendants(matching: .any)["ride.hero.status"]
        XCTAssertTrue(status.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(status.label.contains(label), status.debugDescription)
        XCTAssertTrue(status.isHittable)
    }

    private func assertVescTypedWarning(label: String) {
        XCTAssertTrue(pairAvailableDevice(.vesc))
        guard let screen = connectedScreen(timeout: 20) else {
            XCTFail("The deterministic Refloat fixture did not open its Ride screen")
            return
        }
        defer { disconnectIfConnected() }
        let status = screen.descendants(matching: .any)["ride.hero.status"]
        let speed = screen.descendants(matching: .any)["ride.hero.speed"]
        XCTAssertTrue(status.waitForExistence(timeout: 5))
        XCTAssertTrue(status.label.contains(label), status.debugDescription)
        XCTAssertTrue(status.isHittable)
        XCTAssertTrue(speed.waitForExistence(timeout: 5))
        XCTAssertLessThan(status.frame.minY, speed.frame.minY)
        XCTAssertFalse(screen.descendants(matching: .any)["vesc.warning.active"].exists)
        XCTAssertEqual(screen.scrollViews.count, 0)

    }

    func testVescStaleTelemetryUsesStatusPillAtAccessibilityDynamicType() {
        assertStatusPillReplacesWarningBlock(
            for: .vesc,
            warningIdentifier: "vesc.warning.telemetry-stale"
        )
    }

    func testEucStaleTelemetryUsesStatusPillAtAccessibilityDynamicType() {
        assertStatusPillReplacesWarningBlock(for: .euc, warningIdentifier: "euc.warning")
    }

    func testVescPendingTelemetryUsesStatusPillAtAccessibilityDynamicType() {
        assertStatusPillReplacesWarningBlock(
            for: .vesc,
            warningIdentifier: "vesc.warning.telemetry-pending"
        )
    }

    private func assertStatusPillReplacesWarningBlock(
        for family: ConnectedDeviceFamily,
        warningIdentifier: String
    ) {
        XCTAssertTrue(pairAvailableDevice(family))
        let screen = app.descendants(matching: .any)[family.screenIdentifier]
        XCTAssertTrue(screen.waitForExistence(timeout: 20), app.debugDescription)
        let status = screen.descendants(matching: .any)["ride.hero.status"]
        let speed = screen.descendants(matching: .any)["ride.hero.speed"]
        XCTAssertTrue(status.waitForExistence(timeout: 5))
        XCTAssertTrue(speed.waitForExistence(timeout: 5))
        XCTAssertFalse(screen.descendants(matching: .any)[warningIdentifier].exists)
        XCTAssertLessThan(status.frame.minY, speed.frame.minY)
        XCTAssertEqual(screen.scrollViews.count, 0)

    }

    func testVescStaleTelemetryKeepsRideLayoutFixedInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertVescStaleTelemetryAccessibility()
    }

    func testVescStaleTelemetryKeepsRideLayoutFixedInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertVescStaleTelemetryAccessibility()
    }

    func testVescStaleTelemetryKeepsRideLayoutFixedInLandscapeAtAccessibilityDynamicType() throws {
        try assertVescStaleTelemetryAccessibility()
    }

    func testVescStaleTelemetryShowsMetricsWithoutScrollingInLandscapeAtAccessibilityDynamicType() {
        XCTAssertEqual(fixture, .vescStale)
        XCTAssertTrue(pairAvailableDevice(.vesc))
        guard let screen = connectedScreen(timeout: 20) else {
            XCTFail("The deterministic VESC fixture did not open its Ride screen")
            return
        }
        let status = screen.descendants(matching: .any)["ride.hero.status"]
        let voltage = screen.descendants(matching: .any).matching(
            NSPredicate(format: "label == %@", "voltage")
        ).firstMatch
        XCTAssertTrue(status.waitForExistence(timeout: 5))
        XCTAssertTrue(voltage.waitForExistence(timeout: 5))
        XCTAssertTrue(voltage.isHittable)
        XCTAssertEqual(screen.scrollViews.count, 0)
        XCTAssertFalse(screen.descendants(matching: .any)["vesc.warning.telemetry-stale"].exists)

    }

    func testVescStaleTelemetryKeepsRideLayoutFixedWithPseudolocalizedTextAtAccessibilityDynamicType() throws {
        try assertVescStaleTelemetryAccessibility(usesLocalizedText: true)
    }

    func
        testVescStaleTelemetryKeepsRideLayoutFixedWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertVescStaleTelemetryAccessibility(usesLocalizedText: true)
    }

    func testVescStaleTelemetryKeepsRideLayoutFixedInRightToLeftLayout() throws {
        try assertVescStaleTelemetryAccessibility()
    }

    func testEucStaleTelemetryKeepsRideLayoutFixedAtAccessibilityDynamicType() throws {
        try assertEucStaleTelemetryAccessibility()
    }

    func testEucStaleTelemetryKeepsRideLayoutFixedInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertEucStaleTelemetryAccessibility()
    }

    func testEucStaleTelemetryKeepsRideLayoutFixedInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertEucStaleTelemetryAccessibility()
    }

    func testEucStaleTelemetryKeepsRideLayoutFixedInLandscapeAtAccessibilityDynamicType() throws {
        try assertEucStaleTelemetryAccessibility()
    }

    func
        testEucStaleTelemetryKeepsRideLayoutFixedWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertEucStaleTelemetryAccessibility(usesLocalizedText: true)
    }

    func testEucStaleTelemetryKeepsRideLayoutFixedInRightToLeftLayout() throws {
        try assertEucStaleTelemetryAccessibility()
    }

    private func assertEucStaleTelemetryAccessibility(
        usesLocalizedText: Bool = false
    ) throws {
        XCTAssertTrue(pairAvailableDevice(.euc))
        guard let screen = connectedScreen(timeout: 20) else {
            XCTFail("The deterministic EUC fixture did not open its Ride screen")
            return
        }
        XCTAssertFalse(screen.descendants(matching: .any)["euc.warning"].exists)
        try assertFixedRideStatus(in: screen)

    }

    func testVescPendingTelemetryKeepsRideLayoutFixedAtAccessibilityDynamicType() throws {
        try assertVescPendingTelemetryAccessibility()
    }

    func testVescPendingTelemetryKeepsRideLayoutFixedInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertVescPendingTelemetryAccessibility()
    }

    func testVescPendingTelemetryKeepsRideLayoutFixedInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertVescPendingTelemetryAccessibility()
    }

    func
        testVescPendingTelemetryKeepsRideLayoutFixedWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertVescPendingTelemetryAccessibility(
            usesLocalizedText: true,
            ignoringVisibleRideStatusContrastWarning: true
        )
    }

    func testVescPendingTelemetryKeepsRideLayoutFixedInRightToLeftLayout() throws {
        try assertVescPendingTelemetryAccessibility()
    }

    private func assertVescPendingTelemetryAccessibility(
        usesLocalizedText: Bool = false,
        ignoringVisibleRideStatusContrastWarning: Bool = false
    ) throws {
        XCTAssertTrue(pairAvailableDevice(.vesc))
        guard let screen = connectedScreen(timeout: 20) else {
            XCTFail("The deterministic VESC fixture did not open its Ride screen")
            return
        }
        XCTAssertFalse(screen.descendants(matching: .any)["vesc.warning.telemetry-pending"].exists)
        try assertFixedRideStatus(in: screen)

    }

    private func assertVescStaleTelemetryAccessibility(
        usesLocalizedText: Bool = false
    ) throws {
        XCTAssertTrue(pairAvailableDevice(.vesc))
        guard let screen = connectedScreen(timeout: 20) else {
            XCTFail("The deterministic VESC fixture did not open its Ride screen")
            return
        }
        XCTAssertFalse(screen.descendants(matching: .any)["vesc.warning.telemetry-stale"].exists)
        try assertFixedRideStatus(in: screen)

    }

    private func assertFixedRideStatus(in screen: XCUIElement) throws {
        let status = screen.descendants(matching: .any)["ride.hero.status"]
        XCTAssertTrue(status.waitForExistence(timeout: 5))
        XCTAssertTrue(status.isHittable)
        XCTAssertFalse(status.label.isEmpty)
        XCTAssertFalse(status.label.contains("Telemetry stale"))
        XCTAssertFalse(status.label.contains("Telemetry pending"))
        XCTAssertEqual(screen.scrollViews.count, 0)
        try performVisibleLayoutAccessibilityAudit(ignoringNilElementContrastWarning: true)
    }

    private func scrollSafetyWarningAboveNavigation(
        _ warning: XCUIElement,
        in screen: XCUIElement
    ) {
        let tabBar = app.tabBars.firstMatch
        let viewport = unobscuredFrame(in: screen, above: tabBar)
        scrollElementFrameIntoViewport(
            warning,
            in: screen,
            maxScrolls: 12,
            occludedBy: tabBar,
            requiresFullVisibility: warning.frame.height <= viewport.height
        )
    }

    func testVescRidePassesAccessibilityAuditWithPseudolocalizedTextAtAccessibilityDynamicType() throws {
        XCTAssertTrue(pairAvailableDevice(.vesc))
        guard let screen = connectedScreen(timeout: 20) else {
            XCTFail("The deterministic VESC fixture did not open its Ride screen")
            return
        }
        defer { disconnectIfConnected() }

        XCTAssertTrue(screen.exists)
        XCTAssertTrue(app.tabBars.buttons["dashboard.nav.ride"].exists)
        XCTAssertTrue(app.tabBars.buttons["dashboard.nav.tune"].exists)
        XCTAssertFalse(app.tabBars.buttons["dashboard.nav.debug"].exists)

        let speed = app.descendants(matching: .any)["ride.hero.speed"]
        XCTAssertTrue(speed.waitForExistence(timeout: 5))
        XCTAssertFalse((speed.value as? String)?.isEmpty ?? true)
        try performVisibleLayoutAccessibilityAudit()
    }

    func testVescRidePassesAccessibilityAuditWithPseudolocalizedTextAndIncreasedContrastAtAccessibilityDynamicType()
        throws
    {
        try assertConnectedSurface(
            for: .vesc,
            requiredMetricLabel: nil,
            auditExclusions: []
        )
    }

    func
        testVescRidePassesAccessibilityAuditWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertConnectedSurface(
            for: .vesc,
            requiredMetricLabel: nil,
            auditExclusions: [],
            ignoringNilElementContrastWarning: true
        )
    }

    func testVescDutyHeadroomSpeaksPercentAtAccessibilityDynamicType() {
        assertVescDutyHeadroomAccessibility()
    }

    func testVescDutyHeadroomSpeaksPercentWithIncreasedContrastAtAccessibilityDynamicType() {
        assertVescDutyHeadroomAccessibility()
    }

    private func assertVescDutyHeadroomAccessibility() {
        XCTAssertTrue(pairAvailableDevice(.vesc))
        guard let screen = connectedScreen(timeout: 20) else {
            XCTFail("The deterministic VESC fixture did not open its Ride screen")
            return
        }
        defer { disconnectIfConnected() }

        let headroom = screen.descendants(matching: .any).matching(
            NSPredicate(format: "label == %@", "Duty headroom")
        ).firstMatch
        XCTAssertTrue(headroom.waitForExistence(timeout: 5))
        scrollElementFrameIntoViewport(
            headroom,
            in: screen,
            maxScrolls: 4,
            occludedBy: app.tabBars.firstMatch,
            requiresFullVisibility: false
        )
        XCTAssertTrue(headroom.isHittable)
        XCTAssertTrue(unobscuredFrame(in: screen, above: app.tabBars.firstMatch).intersects(headroom.frame))
        XCTAssertTrue(
            (headroom.value as? String)?.contains("28%") == true,
            "The VESC duty-headroom metric must speak its percent unit: \(String(describing: headroom.value))"
        )
    }

    func testVescRidePassesAccessibilityAuditAtExtraExtraExtraLargeType() throws {
        try assertConnectedSurface(
            for: .vesc,
            requiredMetricLabel: "voltage",
            ignoringNilElementDetectionWarning: true
        )
    }

    func testVescRidePassesAccessibilityAuditInLandscapeAtExtraExtraExtraLargeType() throws {
        try assertConnectedSurface(for: .vesc, requiredMetricLabel: "voltage")
    }

    func testEucRidePassesAccessibilityAuditAtExtraExtraExtraLargeType() throws {
        try assertConnectedSurface(for: .euc, requiredMetricLabel: "Voltage")
    }

    func testEucRidePassesAccessibilityAuditInLandscapeAtExtraExtraExtraLargeType() throws {
        try assertConnectedSurface(for: .euc, requiredMetricLabel: "Voltage")
    }

    func testVescRidePassesAccessibilityAuditWithIncreasedContrast() throws {
        try assertConnectedSurface(
            for: .vesc,
            requiredMetricLabel: "voltage",
            // The dedicated Accessibility-XXXL routes exercise rendered
            // Dynamic Type. This fixed-size scenario owns contrast.
            auditExclusions: .dynamicType
        )
    }

    func testVescRidePassesAccessibilityAuditInLandscapeAtAccessibilityDynamicType() throws {
        try assertConnectedSurface(for: .vesc, requiredMetricLabel: "voltage")
    }

    func testVescRideRecordsUnmirroredTabOrderInRightToLeftLayout() throws {
        try assertConnectedSurface(
            for: .vesc,
            requiredMetricLabel: "voltage",
            expectsMirroredTabOrder: false
        )
    }

    func testVescDebugPassesAccessibilityAuditAtAccessibilityDynamicType() throws {
        try assertVescDebugSurface()
    }

    func testVescDebugPassesAccessibilityAuditInLightAppearanceAtAccessibilityDynamicType() throws {
        try assertVescDebugSurface()
    }

    func testVescDebugPassesAccessibilityAuditInDarkAppearanceAtAccessibilityDynamicType() throws {
        try assertVescDebugSurface()
    }

    func testVescDebugPassesAccessibilityAuditWithPseudolocalizedTextAtAccessibilityDynamicType() throws {
        try assertVescDebugSurface(requiredMetricLabel: nil)
    }

    func testVescDebugPassesAccessibilityAuditWithIncreasedContrast() throws {
        try assertVescDebugSurface(auditExclusions: [])
    }

    func testVescDebugPassesAccessibilityAuditWithIncreasedContrastAtAccessibilityDynamicType() throws {
        try assertVescDebugSurface(auditExclusions: [])
    }

    func testVescDebugPassesAccessibilityAuditWithIncreasedContrastInLandscapeAtAccessibilityDynamicType() throws {
        try assertVescDebugSurface(auditExclusions: [])
    }

    func
        testVescDebugPassesAccessibilityAuditWithPseudolocalizedTextAndIncreasedContrastInLandscapeAtAccessibilityDynamicType()
        throws
    {
        try assertVescDebugSurface(
            auditExclusions: [],
            requiredMetricLabel: nil
        )
    }

    func testVescDebugPassesAccessibilityAuditInLandscapeAtAccessibilityDynamicType() throws {
        try assertVescDebugSurface()
    }

    func testVescDebugPassesAccessibilityAuditInRightToLeftLayout() throws {
        try assertVescDebugSurface()
    }
}
