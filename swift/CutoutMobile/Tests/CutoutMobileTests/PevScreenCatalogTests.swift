import CutoutMobileFFI
import SwiftUI
import XCTest

@testable import CutoutMobile

final class PevScreenCatalogTests: XCTestCase {
    func testPickerKeepsAdvertisementNamesSeparateFromDetectionDiagnostics() {
        let identifiers = ["falcon-first", "falcon-second"]
        let names = ["GotWay_002441", "GotWay_009876"]
        let candidates = identifiers.map { identifier in
            DiscoveryCandidate(
                platformIdentifier: identifier, displayName: "Begode Falcon",
                productCategory: "Electric unicycle", evidence: "model=Falcon, code=GW1621003",
                detail: "Confirmed by reported model Falcon", isPickerCandidate: true,
                support: .supported, recommendedAction: .use, section: .supported,
                connectionRoute: .electricUnicycle, electricUnicycleModel: .falcon,
                protocolFamily: nil,
                disabledReason: nil
            )
        }
        let observations = zip(identifiers, names).map { identifier, name in
            DiscoveryObservationSnapshot(
                platformIdentifier: identifier, advertisedName: Data(name.utf8),
                advertisedNameText: name, advertisedServiceUuids: [], manufacturerData: [], rssiDbm: nil
            )
        }
        let state = DevicePickerScanState(
            status: .scanning,
            discoverySnapshot: DiscoverySnapshot(
                observations: Array(observations.reversed()), pickerCandidates: candidates,
                selectedPlatformIdentifier: nil
            ))

        XCTAssertEqual(state.rows.map(\.id), identifiers)
        XCTAssertEqual(state.rows.map(\.title), ["Begode Falcon", "Begode Falcon"])
        XCTAssertEqual(state.rows.map(\.advertisedName), names)
        XCTAssertEqual(state.rows.map(\.secondaryIdentity), names)
        XCTAssertTrue(state.rows[0].subtitle.contains("GW1621003"))
        XCTAssertTrue(state.rows[0].detail.contains("Confirmed"))
    }

    func testPickerDoesNotRepeatAnAdvertisementThatIsAlreadyTheTitle() {
        let row = DevicePickerRow(
            id: "device", title: "GotWay_002441", subtitle: "FFE0/FFE1 transport hint",
            detail: "Probe required", state: .probeRecommended(action: "Use"),
            symbolName: "circle", advertisedName: "GotWay_002441"
        )
        XCTAssertNil(row.secondaryIdentity)
    }

    func testAdaptiveDashboardGridWidensOnlyForAccessibilityTextSizes() {
        XCTAssertEqual(
            PevDashboardGrid<EmptyView>.adaptiveMinimumColumnWidth(
                for: .large,
                default: 150,
                accessibility: 240
            ),
            150
        )
        XCTAssertEqual(
            PevDashboardGrid<EmptyView>.adaptiveMinimumColumnWidth(
                for: .accessibility3,
                default: 150,
                accessibility: 240
            ),
            240
        )
    }

    func testDashboardMetricAccessibilityKeepsUnavailableTyped() {
        let unavailable = pevLocalizedText("metric.availability.unavailable")

        XCTAssertEqual(
            PevDashboardMetricValue.unavailable.accessibilityValue(unit: "V", detail: "stale"),
            unavailable
        )
        XCTAssertEqual(
            PevDashboardMetricValue.available(display: "84", accessibility: "84").accessibilityValue(
                unit: "V",
                detail: "fresh"
            ),
            "84, V, and fresh"
        )
    }

    func testLiveCatalogContainsOnlyProductionRouteMetadata() {
        let unavailable = pevLocalizedText("metric.availability.unavailable")

        XCTAssertEqual(
            PevScreenCatalog.live.screens.map(\.id),
            [
                .eucRide,
                .bmsOverview,
                .bmsCellMap,
                .bmsCellDetail,
                .bmsUnknownTopology,
                .bmsNoData,
                .vescRide,
                .vescDebug,
            ]
        )
        XCTAssertTrue(
            PevScreenCatalog.live.screens.allSatisfy { screen in
                screen.secondaryValue == unavailable
                    && screen.bmsContent == nil
            })
    }

    func testScreenWithoutBmsContentUsesTheLocalizedUnavailableBmsPresentation() {
        let screen = PevScreen(
            id: .bmsUnknownTopology,
            title: "BMS",
            subtitle: "Unavailable",
            secondaryValue: "Unavailable"
        )

        let content = screen.bmsContentOrUnavailable

        XCTAssertEqual(content.kind, .noData)
        XCTAssertEqual(content.snapshot.availability, .unavailable)
        XCTAssertEqual(content.snapshot.topology.layoutLabel, "Live BMS readback unavailable")
    }

    func testBmsAndDashboardMetadataResolveFromThePackageCatalog() {
        let catalog = PevScreenCatalog.live

        XCTAssertEqual(catalog.screen(id: .eucRide)?.title, "EUC ride")
        XCTAssertEqual(catalog.screen(id: .eucRide)?.subtitle, "Live telemetry")
        XCTAssertEqual(catalog.screen(id: .bmsCellDetail)?.title, "Cell detail")
        XCTAssertEqual(catalog.screen(id: .bmsCellDetail)?.subtitle, "Live BMS readback")
        XCTAssertEqual(catalog.screen(id: .bmsUnknownTopology)?.subtitle, "Topology unavailable")
        XCTAssertEqual(catalog.screen(id: .vescDebug)?.title, "VESC state")
        XCTAssertEqual(pevLocalizedText("bms.chip.bms_online", Int64(2)), "2 BMS online")
        XCTAssertEqual(
            pevLocalizedText("bms.subtitle.controller_estimate", "6S pack"), "6S pack · estimated")
    }

    func testVescRideTabsExposeMapAndKeepLogsDisabled() {
        let tabs = PevRideTabs.vescRideTabs()

        XCTAssertEqual(tabs.map(\.title), ["Ride", "Lighting", "Map", "Tune", "Logs"])
        let tune = tabs.first(where: { $0.id == .tune })
        let map = tabs.first(where: { $0.id == .map })
        let logs = tabs.first(where: { $0.id == .logs })
        XCTAssertEqual(tune?.destinationTarget, .tune)
        XCTAssertNil(map?.disabledReason)
        XCTAssertEqual(logs?.disabledReason, "Logs are not available yet.")
        XCTAssertEqual(map?.isEnabled, true)
        XCTAssertEqual(logs?.isEnabled, false)
        XCTAssertEqual(map?.destinationTarget, .rideMap)
        XCTAssertNil(logs?.destinationTarget)
    }

    func testSharedPickerAndNavigationCopyResolvesFromThePackageCatalog() {
        let row = DevicePickerRow(
            id: "vesc-1234",
            title: "VESC",
            subtitle: "",
            detail: "",
            state: DevicePickerRowState(action: .probe),
            symbolName: "bolt"
        )

        XCTAssertEqual(row.captureActionTitle, "Use")
        XCTAssertEqual(row.useActionAccessibilityLabel, "Use VESC, device 1234")
        XCTAssertEqual(row.captureActionAccessibilityLabel, "Use for VESC, device 1234")
        XCTAssertEqual(DevicePickerRowState(action: .confirm).actionTitle, "Confirm")
        XCTAssertEqual(DevicePickerRowState(action: .review).actionTitle, "Review")
        XCTAssertEqual(DevicePickerRowState(action: .later).actionTitle, "Later")
        XCTAssertEqual(PevRideTabs.eucRideTabs().map(\.title), ["Ride", "Lighting", "Map", "Tune"])
        XCTAssertEqual(PevRideTabs.eucRideTabs().first(where: { $0.id == .tune })?.destinationTarget, .tune)
        XCTAssertEqual(PevRideTabs.vescRideTabs().first(where: { $0.id == .map })?.destinationTarget, .rideMap)
    }

    func testSharedPickerStatusCopyResolvesFromThePackageCatalog() {
        XCTAssertEqual(DevicePickerScanState.scanning.statusText, "Scanning Bluetooth")
        XCTAssertEqual(DevicePickerScanState(status: .idle, rows: []).statusText, "No rideable devices found")
        XCTAssertEqual(
            DevicePickerScanState(
                status: .idle,
                rows: [
                    DevicePickerRow(
                        title: "VESC",
                        subtitle: "",
                        detail: "",
                        state: DevicePickerRowState(action: .use),
                        symbolName: "bolt"
                    )
                ]
            ).statusText,
            "Bluetooth scan complete"
        )
        XCTAssertEqual(
            DevicePickerScanState(status: .bluetoothUnavailable, rows: []).statusText, "Bluetooth unavailable")
        XCTAssertEqual(
            DevicePickerScanState(status: .permissionDenied, rows: []).statusText, "Bluetooth permission denied")
    }

    func testRideTabsNavigateToTheirProductionSurfaces() {
        XCTAssertEqual(PevRideTabs.eucRideTabs().first?.destinationTarget, .screen(.eucRide))
        XCTAssertNil(PevRideTabs.eucRideTabs().first?.destinationScreenID)
        XCTAssertEqual(PevRideTabs.eucRideTabs().first(where: { $0.id == .tune })?.destinationTarget, .tune)
        XCTAssertEqual(PevRideTabs.vescRideTabs().first?.destinationTarget, .vescRide)
        XCTAssertEqual(PevRideTabs.vescRideTabs().first(where: { $0.id == .tune })?.destinationTarget, .tune)
    }

    func testSelectedTabSemanticsTrackExplicitRoutes() {
        XCTAssertTrue(
            PevRideTabs.eucRideTabs(selected: .eucRide).first(where: { $0.id == .ride })?.isSelected == true)
        XCTAssertTrue(
            PevRideTabs.vescRideTabs(selected: .vescRide).first(where: { $0.id == .ride })?.isSelected == true)

        let explicitTune = PevRideTabs.eucRideTabs(isTuneSelected: true)
        XCTAssertTrue(explicitTune.first(where: { $0.id == .tune })?.isSelected == true)
        XCTAssertEqual(explicitTune.first(where: { $0.id == .tune })?.destinationTarget, .tune)

        let explicitVescTune = PevRideTabs.vescRideTabs(isTuneSelected: true)
        XCTAssertFalse(explicitVescTune.first(where: { $0.id == .ride })?.isSelected == true)
        XCTAssertTrue(explicitVescTune.first(where: { $0.id == .tune })?.isSelected == true)
        XCTAssertEqual(explicitVescTune.first(where: { $0.id == .tune })?.destinationTarget, .tune)

        let explicitRide = PevRideTabs.eucRideTabs(selected: .eucRide, isTuneSelected: true)
        XCTAssertTrue(explicitRide.first(where: { $0.id == .ride })?.isSelected == true)
        XCTAssertFalse(explicitRide.first(where: { $0.id == .tune })?.isSelected == true)

        let lighting = PevRideTabs.eucRideTabs(lightingSelected: true, isTuneSelected: true)
        XCTAssertTrue(lighting.first(where: { $0.id == .lighting })?.isSelected == true)
        XCTAssertFalse(lighting.first(where: { $0.id == .ride })?.isSelected == true)
        XCTAssertFalse(lighting.first(where: { $0.id == .tune })?.isSelected == true)
    }

    func testTabIdentityDoesNotDependOnVisibleTitle() {
        let ride = PevScreenTab(id: .ride, title: "Ride", isSelected: true)
        let localizedRide = PevScreenTab(id: .ride, title: "Conduire", isSelected: true)
        let differentRoleWithSameTitle = PevScreenTab(id: .debug, title: "Ride", isSelected: false)

        XCTAssertEqual(ride.id, localizedRide.id)
        XCTAssertNotEqual(ride.id, differentRoleWithSameTitle.id)
        XCTAssertEqual(ride.accessibilityIdentifier, "dashboard.nav.ride")
        XCTAssertEqual(ride.accessibilityIdentifier, localizedRide.accessibilityIdentifier)
        XCTAssertNotEqual(ride.accessibilityIdentifier, differentRoleWithSameTitle.accessibilityIdentifier)
    }

    func testDashboardTileIdentityDoesNotDependOnVisibleLabel() {
        let battery = PevDashboardTile(
            kind: .batteryCurrent,
            label: "battery current",
            metricValue: .available(display: "12", accessibility: "12"),
            unit: "A",
            detail: "live telemetry",
            accent: .yellow
        )
        let localizedBattery = PevDashboardTile(
            kind: .batteryCurrent,
            label: "courant de batterie",
            metricValue: .available(display: "12", accessibility: "12"),
            unit: "A",
            detail: "télémétrie en direct",
            accent: .yellow
        )
        let motorWithSameLabel = PevDashboardTile(
            kind: .motorCurrent,
            label: "battery current",
            metricValue: .available(display: "12", accessibility: "12"),
            unit: "A",
            detail: "live telemetry",
            accent: .orange
        )

        XCTAssertEqual(battery.id, localizedBattery.id)
        XCTAssertNotEqual(battery.id, motorWithSameLabel.id)
    }

    func testSafetyBarIdentityDoesNotDependOnVisibleLabel() {
        let headroom = PevSafetyBar(
            id: .pwmHeadroom,
            label: "PWM headroom",
            metricValue: .available(display: "75%", accessibility: "75%"),
            progress: 0.75,
            accent: .yellow
        )
        let localizedHeadroom = PevSafetyBar(
            id: .pwmHeadroom,
            label: "marge PWM",
            metricValue: .available(display: "75 %", accessibility: "75 %"),
            progress: 0.75,
            accent: .yellow
        )
        let energyWithSameLabel = PevSafetyBar(
            id: .sagAdjustedEnergy,
            label: "PWM headroom",
            metricValue: .available(display: "75%", accessibility: "75%"),
            progress: 0.75,
            accent: .cyan
        )

        XCTAssertEqual(headroom.id, localizedHeadroom.id)
        XCTAssertNotEqual(headroom.id, energyWithSameLabel.id)
    }

    func testDevicePickerScanningHasNoInventedRows() {
        let state = DevicePickerScanState.scanning

        XCTAssertEqual(state.status, .scanning)
        XCTAssertTrue(state.rows.isEmpty)
        XCTAssertTrue(state.sections.supported.isEmpty)
        XCTAssertTrue(state.sections.unsupported.isEmpty)
        XCTAssertNil(state.sections.manual)
    }

    func testDevicePickerActionsHaveUniqueSpokenNamesForDuplicateModels() {
        let first = DevicePickerRow(
            id: "0000-00A1",
            title: "Twin Board",
            subtitle: "VESC",
            detail: "first nearby board",
            state: .supported(action: "Use"),
            symbolName: "circle.hexagongrid.circle"
        )
        let second = DevicePickerRow(
            id: "0000-00B2",
            title: "Twin Board",
            subtitle: "VESC",
            detail: "second nearby board",
            state: .supported(action: "Use"),
            symbolName: "circle.hexagongrid.circle"
        )

        XCTAssertEqual(first.useActionAccessibilityLabel, "Use Twin Board, device 00A1")
        XCTAssertEqual(first.captureActionAccessibilityLabel, "Start capture for Twin Board, device 00A1")
        XCTAssertNotEqual(first.useActionAccessibilityLabel, second.useActionAccessibilityLabel)
        XCTAssertNotEqual(first.captureActionAccessibilityLabel, second.captureActionAccessibilityLabel)
    }

    func testDevicePickerRowsDeriveFromDiscoveryCandidates() {
        let supported = DevicePickerDiscoveryCandidate(
            platformIdentifier: "live-euc",
            displayName: "EUC",
            productCategory: "Electric unicycle",
            evidence: "advertised service",
            detail: "supported route",
            support: .supported(connectionRoute: .electricUnicycle, electricUnicycleModel: .aero),
            symbolName: "circle.hexagongrid.circle"
        )
        let unsupported = DevicePickerDiscoveryCandidate(
            platformIdentifier: "unknown-board",
            displayName: "Unknown board",
            productCategory: "unknown",
            evidence: "advertised service",
            detail: "record only",
            support: .unknownRecordable(disabledReason: "unsupported device"),
            symbolName: "questionmark.circle"
        )

        let state = DevicePickerScanState(status: .idle, rows: [supported.pickerRow, unsupported.pickerRow])

        XCTAssertEqual(state.sections.supported.map(\.id), ["live-euc"])
        XCTAssertEqual(state.sections.unsupported.map(\.id), ["unknown-board"])
        XCTAssertEqual(supported.pickerRow.connectionRoute, .electricUnicycle)
        XCTAssertTrue(supported.pickerRow.isSupported)
        XCTAssertTrue(unsupported.pickerRow.isUnsupported)
    }

    func testPresentedPackScreenUsesLiveBmsState() throws {
        let snapshot = BmsSnapshot(
            topology: BmsTopology(
                layoutLabel: "6S1P pack",
                seriesGroupCount: 6,
                parallelCount: 1,
                packCount: 1,
                bmsCount: 1,
                confidence: .verified
            ),
            groups: (1...6).map { index in
                BmsGroupSnapshot(index: index, voltage: Voltage(value: 4_200 - Int32(index)))
            }
        )

        let presented = PevScreenCatalog.live.presentedBmsScreen(liveBmsSnapshot: snapshot)

        XCTAssertEqual(presented.id, .bmsOverview)
        XCTAssertEqual(presented.bmsContent?.snapshot, snapshot)
        XCTAssertEqual(presented.bmsContent?.highlightedGroupIndices, [])
    }

    func testUnknownTopologyUsesUnverifiedContentKind() {
        let snapshot = BmsSnapshot(
            topology: BmsTopology(
                layoutLabel: "topology unverified",
                seriesGroupCount: nil,
                parallelCount: nil,
                packCount: 1,
                bmsCount: 1,
                confidence: .unverified
            )
        )

        let presented = PevScreenCatalog.live.presentedBmsScreen(liveBmsSnapshot: snapshot)

        XCTAssertEqual(presented.id, .bmsUnknownTopology)
        XCTAssertEqual(presented.bmsContent?.kind, .unknownTopology)
    }

    func testCellMapScreenUsesUnifiedCellMapIdentity() throws {
        let cellMap = try XCTUnwrap(PevScreenCatalog.live.screen(id: .bmsCellMap))
        let snapshot = BmsSnapshot(
            topology: BmsTopology(
                layoutLabel: "6S1P pack",
                seriesGroupCount: 6,
                parallelCount: 1,
                packCount: 1,
                bmsCount: 1,
                confidence: .verified
            ),
            groups: (1...6).map { index in
                BmsGroupSnapshot(index: index, voltage: Voltage(value: 4_200 - Int32(index)))
            }
        )

        let presented = PevScreenCatalog.live.presentedScreen(for: cellMap, liveBmsSnapshot: snapshot)

        XCTAssertEqual(presented.id, .bmsCellMap)
        XCTAssertEqual(presented.bmsContent?.kind, .cellMap)
    }

    func testPresentedBmsScreenKeepsExplicitRouteIdentity() throws {
        let overview = try XCTUnwrap(PevScreenCatalog.live.screen(id: .bmsOverview))
        let snapshot = BmsSnapshot(
            topology: BmsTopology(
                layoutLabel: "observed pack",
                seriesGroupCount: nil,
                parallelCount: nil,
                packCount: 1,
                bmsCount: 1,
                confidence: .unverified
            ),
            voltage: Voltage(value: 95_800)
        )

        let presented = PevScreenCatalog.live.presentedScreen(for: overview, liveBmsSnapshot: snapshot)

        XCTAssertEqual(presented.id, .bmsOverview)
        XCTAssertEqual(presented.title, "Pack overview")
        XCTAssertEqual(presented.bmsContent?.kind, .overview)
        XCTAssertEqual(presented.bmsContent?.snapshot.voltage, Voltage(value: 95_800))
    }

    func testPresentedPackWithoutBmsUsesExplicitUnavailableState() throws {
        let presented = PevScreenCatalog.live.presentedBmsScreen(liveBmsSnapshot: nil)

        XCTAssertEqual(presented.id, .bmsNoData)
        XCTAssertEqual(presented.secondaryValue, "no live BMS")
        XCTAssertEqual(presented.bmsContent?.snapshot.availability, .unavailable)
        XCTAssertNil(presented.bmsContent?.snapshot.energyPercent)
        XCTAssertNil(presented.bmsContent?.snapshot.voltage)
        XCTAssertTrue(presented.bmsContent?.snapshot.groups.isEmpty ?? false)
    }

    func testOpensBoardRideShellHandlesCatalogProtocolAndElectricUnicycleRoute() {
        XCTAssertTrue(opensBoardRideShell(route: nil, protocolFamily: .catalog))
        XCTAssertTrue(opensBoardRideShell(route: .scooter, protocolFamily: .catalog))
        XCTAssertFalse(opensBoardRideShell(route: .electricUnicycle, protocolFamily: .catalog))
    }
}
