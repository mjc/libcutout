import CutoutMobile
import CutoutMobileFFI
import SwiftUI
import XCTest

@testable import CutoutApp

func aeroAdvertisementPickerRow(platformIdentifier: String) -> DevicePickerRow {
    let candidate = mobileDiscoveryCandidateFromAdvertisement(
        platformIdentifier: platformIdentifier, localName: "NF2557",
        advertisedServiceUuids: [.eucSerialFfe0])
    return DevicePickerDiscoveryCandidate(candidate: candidate, advertisedName: "NF2557").pickerRow
}

final class DevicePickerAppearanceTests: XCTestCase {
    func testAeroAdvertisementIsVisuallyEnabledWhileAwaitingIdentification() {
        let row = aeroAdvertisementPickerRow(platformIdentifier: "aero")

        XCTAssertTrue(row.isProbeRecommended)
        XCTAssertNil(row.electricUnicycleModel)
        XCTAssertTrue(row.state.isSupported || row.isProbeRecommended)
        XCTAssertEqual(row.titleColor, RideHorizonTheme.ink)
        XCTAssertEqual(row.secondaryTextColor, RideHorizonTheme.mutedInk)
    }

    func testUnavailableAndManualRowsRetainDisabledColors() {
        for state in [DevicePickerRowState.unsupported(action: "Record"), .manual(action: "Later")] {
            let row = DevicePickerRow(
                title: "Device", subtitle: "", detail: "", state: state, symbolName: "circle")
            XCTAssertEqual(row.titleColor, RideHorizonTheme.mutedInk)
            XCTAssertEqual(row.secondaryTextColor, RideHorizonTheme.mutedInk)
        }
    }

    @MainActor
    func testDevicePickerDeduplicatesGarageVehiclesFromNearbyRows() {
        let savedRow = DevicePickerRow(
            id: "11111111-2222-3333-4444-555555555555",
            title: "VESC BLE UART",
            subtitle: "Float board",
            detail: "Supported",
            state: .supported(action: "Connect"),
            symbolName: "bolt"
        )
        let otherRow = DevicePickerRow(
            id: "AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE",
            title: "Other Wheel",
            subtitle: "Electric unicycle",
            detail: "Supported",
            state: .supported(action: "Connect"),
            symbolName: "circle"
        )
        let savedGarage = MobileGarageVehicleDto(
            platformIdentifier: "11111111-2222-3333-4444-555555555555",
            displayName: "VESC BLE UART",
            nickname: "Trail Board",
            vehicleKind: .onewheel,
            lastConnectedAtMs: 1_800_000_000_000,
            lastBatteryPercent: 80,
            lastVoltageMv: 60_300,
            lastOdometerMm: 145_230_000,
            batteryObservedAtMs: 1_800_000_000_000
        )
        let view = DevicePickerView(
            scanState: DevicePickerScanState(status: .idle, rows: [savedRow, otherRow]),
            pair: { _ in },
            garageVehicles: [savedGarage]
        )

        XCTAssertEqual(view.visibleNearbyRows.map(\.id), [otherRow.id])
    }

    @MainActor
    func testGarageActionStateProjectsOnlyConnectionState() {
        let vehicle = MobileGarageVehicleDto(
            platformIdentifier: "11111111-2222-3333-4444-555555555555",
            displayName: "Lynx",
            nickname: "Daily Wheel",
            vehicleKind: .electricUnicycle,
            lastConnectedAtMs: 1_800_000_000_000,
            lastBatteryPercent: 80,
            lastVoltageMv: 148_000,
            lastOdometerMm: nil,
            batteryObservedAtMs: 1_800_000_000_000
        )
        let upperSelection = ConnectionSelection(
            platformIdentifier: vehicle.platformIdentifier.uppercased(),
            title: "Lynx",
            route: .electricUnicycle,
            protocolFamily: .veteranLeaperkimNosfet
        )

        XCTAssertEqual(
            GarageRouteView.actionState(
                for: vehicle,
                connectionState: .connecting(upperSelection, phase: .discoveringServices),
                scanStatus: .idle
            ),
            .connecting
        )
        XCTAssertEqual(
            GarageRouteView.actionState(
                for: vehicle,
                connectionState: .connected(upperSelection),
                scanStatus: .idle
            ),
            .connected
        )
        XCTAssertEqual(
            GarageRouteView.actionState(
                for: vehicle,
                connectionState: .failed(upperSelection, .connectFailed("Out of reach")),
                scanStatus: .idle,
                lastAttemptedPlatformID: nil
            ),
            .retry
        )
        XCTAssertEqual(
            GarageRouteView.actionState(
                for: vehicle,
                connectionState: .failed(
                    ConnectionSelection(
                        platformIdentifier: "other-vehicle",
                        title: "Other",
                        route: .electricUnicycle
                    ),
                    .connectFailed("Out of reach")
                ),
                scanStatus: .failed("Out of reach"),
                lastAttemptedPlatformID: vehicle.platformIdentifier,
                connectionPhase: .failed(.connectFailed("Out of reach"))
            ),
            .connect
        )
        XCTAssertEqual(
            GarageRouteView.actionState(
                for: vehicle,
                connectionState: .picker,
                scanStatus: .failed("Out of reach"),
                lastAttemptedPlatformID: vehicle.platformIdentifier,
                connectionPhase: .failed(.connectFailed("Out of reach"))
            ),
            .connect
        )
    }

    func testGarageNicknameNormalizationTrimsWhitespaceAndClearsDefaultName() {
        XCTAssertNil(GarageVehicleDetailView.normalizedNickname(draft: "   ", displayName: "Lynx"))
        XCTAssertNil(GarageVehicleDetailView.normalizedNickname(draft: " Lynx ", displayName: "Lynx"))
        XCTAssertEqual(
            GarageVehicleDetailView.normalizedNickname(draft: "  Trail Wheel  ", displayName: "Lynx"),
            "Trail Wheel"
        )
    }
}
