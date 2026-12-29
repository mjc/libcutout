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
            garageActionState: { _ in .connect },
            garageVehicles: [savedGarage]
        )

        XCTAssertEqual(view.visibleNearbyRows.map(\.id), [otherRow.id])
    }

    @MainActor
    func testGarageCardsUseRustActionAndEligibility() {
        let identifier = "abcdefff-2222-3333-4444-555555555555"
        func state(_ stage: MobileLinkStageDto, active: String?) -> GarageVehicleConnectionActionState {
            mobileGarageActionState(stage: stage, activeIdentifier: active, identifier: identifier)
        }
        let upper = identifier.uppercased()
        XCTAssertEqual(state(.connecting, active: upper), .connecting)
        XCTAssertEqual(state(.identified, active: upper), .connecting)
        XCTAssertEqual(state(.retrying, active: upper), .connecting)
        XCTAssertEqual(state(.live, active: upper), .connected)
        XCTAssertEqual(state(.live, active: "other"), .saved)
        XCTAssertEqual(state(.failed, active: upper), .retry)
        XCTAssertEqual(state(.failed, active: "other"), .connect)
        XCTAssertEqual(state(.scanning, active: nil), .connect)
        XCTAssertFalse(state(.live, active: upper).isActionable)
        XCTAssertTrue(state(.failed, active: upper).isActionable)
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
