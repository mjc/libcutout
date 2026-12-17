import CoreBluetooth
import CutoutMobileFFI
import XCTest

@testable import CutoutMobile

final class MelkLightingSessionTests: XCTestCase {
    func testMELKGattUuidPreservesTheBluetoothBaseUuidAcrossTheFFIBoundary() throws {
        let coreBluetoothUuid = CBUUID(data: Data([0xff, 0xf3]))
        let mobileUuid = try XCTUnwrap(MobileBluetoothUuid(coreBluetoothUuid: coreBluetoothUuid))

        XCTAssertEqual(mobileUuid.mostSignificantBits, 0x0000_fff3_0000_1000)
        XCTAssertEqual(mobileUuid.leastSignificantBits, 0x8000_0080_5f9b_34fb)
        XCTAssertEqual(mobileUuid.coreBluetoothUuid, coreBluetoothUuid)
    }

    func testMELKCommandStatusAndMusicEffectsCrossTheFFIBoundary() {
        XCTAssertEqual(mobileMelkCommandStatus(raw: 0), .idle)
        XCTAssertEqual(mobileMelkCommandStatus(raw: 1), .requested)
        XCTAssertEqual(mobileMelkCommandStatus(raw: 2), .confirmed)
        XCTAssertEqual(mobileMelkCommandStatus(raw: 3), .unconfirmed)
        XCTAssertEqual(mobileMelkCommandStatus(raw: 99), .unconfirmed)

        let effects = mobileMelkMusicEffects()
        XCTAssertEqual(effects.count, 8)
        XCTAssertTrue(effects.allSatisfy { $0.key.hasPrefix("lighting.music.effect.") })
    }
}
