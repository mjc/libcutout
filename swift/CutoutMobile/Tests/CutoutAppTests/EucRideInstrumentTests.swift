import CutoutMobile
import CutoutMobileFFI
import Foundation
import SwiftUI
import XCTest

@testable import CutoutApp

#if os(macOS)
    import AppKit
#endif

@MainActor
final class EucRideInstrumentTests: XCTestCase {
    func testTimerUpdatesCachedVehicleChoiceThroughRegistrarWithoutTelemetry() async throws {
        let suiteName = "EucRideInstrumentTests-device-type-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = DevicePickerSelectionStore(defaults: defaults)
        let identifier = "controller-\(UUID().uuidString)"
        let candidate = DevicePickerDiscoveryCandidate(
            platformIdentifier: identifier, displayName: "Controller", productCategory: "VESC",
            evidence: "fixture", detail: "fixture",
            support: .supported(connectionRoute: nil, electricUnicycleModel: nil),
            symbolName: "circle.hexagongrid.circle",
            protocolFamily: .vesc
        )
        let core = CutoutSessionCore(
            testScript: CutoutSessionTestScript(
                candidate: candidate, telemetry: nil,
                protocolNotifications: [
                    Data([
                        2, 20, 157, 7, 1, 2, 97, 98, 99, 49, 50, 51, 0, 117, 115, 101,
                        114, 104, 97, 115, 104, 0, 38, 208, 3,
                    ])
                ], appliesProtocolNotificationSteps: true, connectionDelayMilliseconds: 0
            ), suppressNativeLocation: true, selectedDeviceStore: store
        )
        let manager = CutoutUITestSessionFixture.euc.makeLiveActivityManager()
        XCTAssertTrue(manager is CutoutUITestLiveActivityManager)
        let model = CutoutAppModel(core: core, selectedDeviceStore: store, liveActivityManager: manager)
        defer { core.disconnectAndScan() }
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: identifier))
        let deadline = ContinuousClock.now + .seconds(5)
        var sawPending = false
        while ContinuousClock.now < deadline {
            let requirement = model.device.deviceSessionSnapshot?.identity?.classificationRequirement
            if requirement == .pending { sawPending = true }
            if requirement == .userSelectionRequired { break }
            try await Task.sleep(for: .milliseconds(10))
        }
        let snapshot = try XCTUnwrap(model.device.deviceSessionSnapshot)
        let identity = try XCTUnwrap(snapshot.identity)
        XCTAssertTrue(sawPending)
        XCTAssertEqual(snapshot.connection.token?.platformIdentifier, identifier)
        XCTAssertEqual(identity.classificationRequirement, .userSelectionRequired)
        XCTAssertEqual(identity.vescApplication, .absent)
        XCTAssertEqual(identity.vehicleKind, .unknown)
        XCTAssertNil(identity.model)
        XCTAssertNil(model.displayState.telemetry?.speed)
        XCTAssertNil(model.displayState.telemetry?.voltage)
    }

    func testOrdinaryRideFixturesDoNotCreateSystemLiveActivities() {
        for fixture in [
            CutoutUITestSessionFixture.euc, .dynamicEuc, .staleEuc, .vesc, .unknownDevice, .bluetoothUnavailable,
        ] {
            XCTAssertTrue(fixture.makeLiveActivityManager() is CutoutUITestLiveActivityManager)
        }
        for fixture in [
            CutoutUITestSessionFixture.autoVescLiveActivity, .autoDynamicVescLiveActivity,
            .autoCriticalVescLiveActivity, .autoUnavailableVescLiveActivity, .autoStaleVescLiveActivity,
        ] {
            XCTAssertTrue(fixture.makeLiveActivityManager() is LiveActivityRideActivityKitManager)
        }
    }

    func testRefloatFixtureResolvesApplicationThroughSubmittedQueryWithoutUserClassification() async throws {
        let fixture = CutoutUITestSessionFixture.vesc
        let suiteName = "EucRideInstrumentTests-refloat-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = DevicePickerSelectionStore(defaults: defaults)
        let core = CutoutSessionCore(
            testScript: fixture.testScript, suppressNativeLocation: true, selectedDeviceStore: store
        )
        let model = CutoutAppModel(
            core: core, selectedDeviceStore: store, liveActivityManager: fixture.makeLiveActivityManager()
        )
        defer { core.disconnectAndScan() }
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        let deadline = ContinuousClock.now + .seconds(5)
        while ContinuousClock.now < deadline {
            if model.device.deviceSessionSnapshot?.identity?.vescApplication == .refloat,
                model.displayState.telemetry?.voltage != nil
            {
                break
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        let identity = try XCTUnwrap(model.device.deviceSessionSnapshot?.identity)
        XCTAssertEqual(identity.protocol, .vesc)
        XCTAssertEqual(identity.vescApplication, .refloat)
        XCTAssertEqual(identity.vescApplicationQuery, .resolved)
        XCTAssertEqual(identity.classificationRequirement, .resolved)
        XCTAssertEqual(identity.classificationProvenance, .protocol)
        XCTAssertEqual(identity.vehicleKind, .onewheel)
        let ride = try XCTUnwrap(model.vescRideSnapshot)
        XCTAssertEqual(ride.application, .refloat)
        XCTAssertEqual(ride.vehicleKind, .onewheel)
    }

    func testEskateFixtureRequiresUserClassificationAndLeavesUnsupportedReadingsUnavailable() async throws {
        let fixture = CutoutUITestSessionFixture.eskate
        XCTAssertNil(fixture.testScript.telemetry, "Measured values must enter through the real protocol owner")
        XCTAssertTrue(fixture.testScript.appliesProtocolNotificationSteps)
        XCTAssertEqual(fixture.testScript.protocolDetectionNotifications?.count, 1)
        XCTAssertEqual(fixture.testScript.protocolNotificationIntervalMilliseconds, 500)
        let suiteName = "EucRideInstrumentTests-eskate-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = DevicePickerSelectionStore(defaults: defaults)
        let core = CutoutSessionCore(
            testScript: fixture.testScript, suppressNativeLocation: true, selectedDeviceStore: store
        )
        let model = CutoutAppModel(
            core: core, selectedDeviceStore: store, liveActivityManager: fixture.makeLiveActivityManager()
        )
        defer { core.disconnectAndScan() }
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        let deadline = ContinuousClock.now + .seconds(5)
        while ContinuousClock.now < deadline {
            if model.device.deviceSessionSnapshot?.identity?.vescApplication == .absent,
                model.displayState.telemetry?.voltage != nil
            {
                break
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        let identity = try XCTUnwrap(model.device.deviceSessionSnapshot?.identity)
        XCTAssertEqual(identity.protocol, .vesc)
        XCTAssertEqual(identity.vescApplication, .absent)
        XCTAssertEqual(identity.classificationRequirement, .userSelectionRequired)
        XCTAssertEqual(identity.vehicleKind, .unknown)
        XCTAssertTrue(fixture.makeLiveActivityManager() is CutoutUITestLiveActivityManager)
        let ride = try XCTUnwrap(model.vescRideSnapshot)
        XCTAssertEqual(ride.batteryVoltage, Voltage(value: 49_800))
        XCTAssertEqual(ride.batteryCurrent, BatteryCurrent.currentOut(milliamps: 12_400))
        XCTAssertEqual(ride.powerFlow, .discharge)
        XCTAssertEqual(ride.motorCurrent, PhaseCurrent(value: 21_000))
        XCTAssertEqual(ride.controllerTemperature, Temperature(value: 44_000))
        XCTAssertEqual(ride.motorTemperature, Temperature(value: 39_000))
        XCTAssertNil(ride.boardSpeed)
        XCTAssertNil(ride.batteryLevelReported)
        XCTAssertNil(ride.batteryLevelEstimated)
        XCTAssertNil(ride.footpad)
        XCTAssertNil(ride.dutyCycle)
        XCTAssertNil(ride.dutyHeadroom)
        XCTAssertNil(ride.boardAngle)
    }

    func testPopulatedEskateFixtureDerivesInstrumentsWithoutClassifyingOrInventingReportedValues() async throws {
        let fixture = CutoutUITestSessionFixture.populatedEskate
        XCTAssertNil(fixture.testScript.telemetry)
        XCTAssertTrue(fixture.testScript.appliesProtocolNotificationSteps)
        XCTAssertEqual(
            fixture.testScript.protocolNotifications, CutoutUITestSessionFixture.eskate.testScript.protocolNotifications
        )
        let suiteName = "EucRideInstrumentTests-populated-eskate-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = DevicePickerSelectionStore(defaults: defaults)
        let core = CutoutSessionCore(
            testScript: fixture.testScript, suppressNativeLocation: true, selectedDeviceStore: store
        )
        if let profile = fixture.vescBoardProfile { core.configureVescBoard(profile: profile) }
        let model = CutoutAppModel(
            core: core, selectedDeviceStore: store, liveActivityManager: fixture.makeLiveActivityManager()
        )
        defer { core.disconnectAndScan() }
        model.start()
        XCTAssertTrue(model.pair(platformIdentifier: fixture.candidate.platformIdentifier))
        let deadline = ContinuousClock.now + .seconds(5)
        while ContinuousClock.now < deadline {
            if model.device.deviceSessionSnapshot?.identity?.vescApplication == .absent,
                model.displayState.telemetry?.voltage != nil
            {
                break
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        let snapshot = try XCTUnwrap(model.device.deviceSessionSnapshot)
        let identity = try XCTUnwrap(snapshot.identity)
        XCTAssertEqual(identity.protocol, .vesc)
        XCTAssertEqual(identity.vescApplication, .absent)
        XCTAssertEqual(identity.classificationRequirement, .userSelectionRequired)
        XCTAssertEqual(identity.vehicleKind, .unknown)
        XCTAssertNil(identity.model)
        XCTAssertNotNil(model.vescRideSnapshot?.boardSpeed)
        XCTAssertNotNil(model.vescRideSnapshot?.batteryLevelEstimated)

        let ride = try XCTUnwrap(model.vescRideSnapshot)
        XCTAssertEqual(ride.vehicleKind, .unknown)
        XCTAssertEqual(ride.application, .absent)
        XCTAssertGreaterThan(try XCTUnwrap(ride.boardSpeed).value, 0)
        let level = try XCTUnwrap(ride.batteryLevelEstimated).value
        XCTAssertGreaterThan(level, 0)
        XCTAssertLessThan(level, 100)
        XCTAssertNil(ride.batteryLevelReported)
        XCTAssertNil(ride.footpad)
        XCTAssertNil(ride.dutyCycle)
        XCTAssertNil(ride.dutyHeadroom)
        XCTAssertNil(ride.boardAngle)
        let presentation = VescRideScreenPresentation(
            snapshot: ride, phase: .live, now: core.now(), connectionStatusText: nil
        )
        XCTAssertEqual(presentation.standardEnergyTile.kind, .batteryLevel)
        XCTAssertEqual(presentation.standardEnergyTile.detail, localizedAppText("ride.detail.estimated"))
    }

    func testIsolatedLiveActivityPreservesLifecycleReceiptsWithoutSystemEffects() async throws {
        let manager = CutoutUITestSessionFixture.euc.makeLiveActivityManager()
        let snapshot = LiveActivityRideSnapshot(
            identity: .model(.aero),
            rideState: EucRideScreenState(phase: .live, displayState: RideDisplayState())
        )
        let identity = LiveActivityRideSessionIdentity(platformIdentifier: "fixture", sessionID: "ride")
        let started = try await manager.start(
            snapshot: snapshot, rideSessionIdentity: identity, staleAfterMilliseconds: 1_000,
            freshnessExpiresAt: .distantFuture
        )
        XCTAssertEqual(started, .started(activityID: "ui-test-ride"))
        let adopted = try await manager.start(
            snapshot: snapshot, rideSessionIdentity: identity, staleAfterMilliseconds: 1_000,
            freshnessExpiresAt: .distantFuture
        )
        XCTAssertEqual(adopted, .adopted(activityID: "ui-test-ride"))
        let updated = try await manager.update(
            snapshot: snapshot, staleAfterMilliseconds: 1_000, freshnessExpiresAt: .distantFuture
        )
        XCTAssertEqual(updated.activityID, "ui-test-ride")
        let ended = try await manager.end(reason: .disconnected)
        XCTAssertEqual(ended.activityIDs, ["ui-test-ride"])
        let endedAgain = try await manager.end(reason: .disconnected)
        XCTAssertTrue(endedAgain.activityIDs.isEmpty)
        do {
            _ = try await manager.update(
                snapshot: snapshot, staleAfterMilliseconds: 1_000, freshnessExpiresAt: .distantFuture
            )
            XCTFail("An ended fixture must not acknowledge another activity update")
        } catch {
            XCTAssertEqual(error as? LiveActivityRideLifecycleError, .activityUnavailable)
        }
    }

    func testHeadroomClearsWhenTelemetryAgesWithoutAnotherSample() throws {
        let state = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(1_000), operatingState: .riding, pwm: DutyCycle(permille: 680)
                )
            )
        )
        let fresh = view(state: state, now: 1_000)
        XCTAssertEqual(try XCTUnwrap(fresh.safetyBars.first?.progress), 0.32, accuracy: 0.001)
        XCTAssertEqual(fresh.safetyBars.first?.metricValue.displayText, "32%")
        XCTAssertTrue(view(state: state, now: 100_000).safetyBars.isEmpty)
        XCTAssertTrue(view(state: nil, now: 1_000).safetyBars.isEmpty)
    }

    func testDisconnectedTelemetryDoesNotFillTheGauge() {
        let state = EucRideScreenState(
            phase: .scanning,
            displayState: RideDisplayState(
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(1_000), operatingState: .riding, pwm: DutyCycle(permille: 680)
                )
            )
        )
        XCTAssertTrue(view(state: state, now: 1_000).safetyBars.isEmpty)
    }

    func testUnavailableGaugeNeverFillsAndZeroRemainsAvailable() {
        for value in [PevDashboardMetricValue.unavailable, .status(display: "N/A", accessibility: "Not applicable")] {
            XCTAssertNil(gauge(value: value, progress: 0.5).displayedProgress)
        }
        XCTAssertEqual(gauge(value: .available(display: "0%", accessibility: "0%"), progress: 0).displayedProgress, 0)
        XCTAssertEqual(
            gauge(value: .available(display: "100%", accessibility: "100%"), progress: 1).displayedProgress, 1)
    }

    #if os(macOS)
        func testDashboardClusterUsesExtraHeightAndKeepsSummaryVisible() throws {
            var boundsByHeight: [[CGRect]] = []
            for height: CGFloat in [560, 600, 612, 650, 680, 700, 740] {
                let image = try XCTUnwrap(renderedDashboard(height: height, playerFrame: nil))
                let bounds = try instrumentBounds(in: image)
                let bottom = try foregroundBottom(in: image)
                XCTAssertLessThan(
                    bottom, Int((height - 30) * 2),
                    "Summary readings must fit at a \(Int(height))pt viewport")
                XCTAssertGreaterThan(bounds[0].minY, 20, "Speed stays inside the viewport")
                XCTAssertLessThan(bounds[1].maxY, CGFloat(image.height - 24), "Gauge stays inside the viewport")
                boundsByHeight.append(bounds)
                _ = pngArtifactPath(for: image, name: "cutout-ride-cluster-\(Int(height)).png")
            }
            XCTAssertGreaterThan(
                boundsByHeight.last![0].minY, boundsByHeight.first![0].minY,
                "The hero speed uses the extra room on taller screens")
            XCTAssertGreaterThan(
                boundsByHeight.last![0].height, boundsByHeight.first![0].height,
                "The hero speed scales with the available height")
        }

        func testDashboardPixelsAreStableForTheSameEffectiveViewport() throws {
            for height: CGFloat in [560, 600, 612, 650, 680, 700, 740] {
                let parked = try XCTUnwrap(renderedDashboard(height: height, playerFrame: nil))
                let playerBelow = try XCTUnwrap(
                    renderedDashboard(
                        height: height, playerFrame: CGRect(x: 0, y: height + 20, width: 393, height: 64)))
                let region = CGRect(x: 0, y: 0, width: parked.width, height: parked.height)
                XCTAssertTrue(
                    pixelsMatchWithinOneChannelStep(
                        try normalizedPixels(in: parked, region: region),
                        try normalizedPixels(in: playerBelow, region: region)))
            }
        }

        func testConstrainedDashboardKeepsReadingsAboveThePlayer() throws {
            let playerFrame = CGRect(x: 0, y: 510, width: 393, height: 74)
            let image = try XCTUnwrap(renderedDashboard(height: 600, playerFrame: playerFrame))
            let bounds = try instrumentBounds(in: image)
            XCTAssertLessThan(bounds[0].maxY, CGFloat(playerFrame.minY * 2))
            XCTAssertLessThan(bounds[1].maxY, CGFloat(playerFrame.minY * 2))
            let bottom = try foregroundBottom(in: image)
            XCTAssertLessThan(bottom, Int((playerFrame.minY - 12) * 2))
            XCTAssertGreaterThan(bottom, Int(120 * 2), "The scaled readings must remain on screen")
            _ = pngArtifactPath(for: image, name: "cutout-ride-filled-compact.png")
        }

        func testDashboardInstrumentLayoutIsStableAcrossPlayerFramesAndViewportHeights() throws {
            for height: CGFloat in [560, 600, 612, 650, 680, 700, 740] {
                let image = try XCTUnwrap(renderedDashboard(height: height, playerFrame: nil))
                let bounds = try instrumentBounds(in: image)
                XCTAssertGreaterThan(bounds[0].minY, 20)
                XCTAssertLessThan(bounds[0].maxY, CGFloat(image.height - 24))
                XCTAssertGreaterThan(bounds[1].minY, 20)
                XCTAssertLessThan(bounds[1].maxY, CGFloat(image.height - 24))
            }
            let shorter = try XCTUnwrap(renderedDashboard(height: 600, playerFrame: nil))
            let taller = try XCTUnwrap(renderedDashboard(height: 740, playerFrame: nil))
            let shorterBounds = try instrumentBounds(in: shorter)
            let tallerBounds = try instrumentBounds(in: taller)
            XCTAssertGreaterThan(
                tallerBounds[0].height, shorterBounds[0].height,
                "Speed uses the extra height on taller viewports")
        }

        func testRenderedPixelComparisonAllowsOnlySamePixelOneStepRounding() {
            let baseline = Data([100, 150, 200, 255, 20, 30, 40, 255])
            XCTAssertTrue(pixelsMatchWithinOneChannelStep(baseline, Data([101, 149, 201, 254, 20, 30, 40, 255])))
            XCTAssertFalse(pixelsMatchWithinOneChannelStep(baseline, Data([102, 150, 200, 255, 20, 30, 40, 255])))
            XCTAssertFalse(pixelsMatchWithinOneChannelStep(baseline, Data([20, 30, 40, 255, 100, 150, 200, 255])))
        }

        func testBatteryStripKeepsItsSizeWhenTelemetryBecomesUnavailable() {
            func size(progress: Double?) -> CGSize {
                let host = NSHostingView(
                    rootView: PevInstrumentReading(
                        label: "Battery", value: .available(display: "78", accessibility: "78"),
                        unit: "%", pointSize: 52, identifier: "battery", showsProgress: true, progress: progress
                    ).environment(\.dynamicTypeSize, .large).frame(width: 180))
                return host.fittingSize
            }
            XCTAssertEqual(size(progress: 0.78), size(progress: nil))
        }

        private func renderedDashboard(height: CGFloat, playerFrame: CGRect?) -> CGImage? {
            let dashboard = EucRideInstruments(
                title: "NOSFET Aero", subtitle: "Connected", statusTone: .eucRide,
                captureStatusText: nil,
                speed: .available(value: "0.0", unit: "mph", freshness: .fresh, severity: .nominal),
                headroom: PevSafetyBar(
                    id: .pwmHeadroom, label: "PWM headroom",
                    metricValue: .available(display: "32%", accessibility: "32%"), progress: 0.32,
                    accent: .yellow
                ),
                headroomNumber: "32", batteryProgress: 0.94,
                tiles: [
                    PevDashboardTile(
                        kind: .batteryLevel, label: "Battery",
                        metricValue: .available(display: "94", accessibility: "94"),
                        unit: "%", detail: "", accent: .yellow
                    ),
                    PevDashboardTile(
                        kind: .packVoltage, label: "Voltage",
                        metricValue: .available(display: "123.6", accessibility: "123.6"),
                        unit: "V", detail: "", accent: .cyan
                    ),
                    PevDashboardTile(
                        kind: .power, label: "Power",
                        metricValue: .available(display: "0.00", accessibility: "0.00"),
                        unit: "kW", detail: "", accent: .cyan
                    ),
                    PevDashboardTile(
                        kind: .thermal, label: "Temperature",
                        metricValue: .available(display: "33", accessibility: "33"),
                        unit: "°C", detail: "", accent: .yellow
                    ),
                ],
                gpsSpeed: PevDashboardTile(
                    kind: .gpsSpeed, label: "GPS speed",
                    metricValue: .available(display: "0.0", accessibility: "0.0"),
                    unit: "mph", detail: "", accent: .cyan
                ),
                disconnect: {}
            )
            let renderer = ImageRenderer(
                content:
                    dashboard
                    .environment(\.musicCompactPlayerFrame, playerFrame)
                    .environment(\.dynamicTypeSize, .large)
                    .environment(\.colorScheme, .dark)
                    .frame(width: 393, height: height)
            )
            renderer.scale = 2
            return renderer.cgImage
        }

        private func normalizedPixels(in image: CGImage, region: CGRect) throws -> Data {
            let cropped = try XCTUnwrap(image.cropping(to: region))
            let width = Int(region.width)
            let height = Int(region.height)
            let bytesPerRow = width * 4
            let context = try XCTUnwrap(
                CGContext(
                    data: nil, width: width, height: height, bitsPerComponent: 8,
                    bytesPerRow: bytesPerRow, space: CGColorSpaceCreateDeviceRGB(),
                    bitmapInfo: CGBitmapInfo.byteOrder32Big.rawValue
                        | CGImageAlphaInfo.premultipliedLast.rawValue
                )
            )
            context.draw(cropped, in: CGRect(x: 0, y: 0, width: width, height: height))
            return Data(bytes: try XCTUnwrap(context.data), count: bytesPerRow * height)
        }

        private func instrumentBounds(in image: CGImage) throws -> [CGRect] {
            let width = image.width
            let height = image.height
            let pixels = [UInt8](
                try normalizedPixels(in: image, region: CGRect(x: 0, y: 0, width: width, height: height)))
            var gauge = CGRect.null
            var whiteRun = CGRect.null
            var hero: CGRect?
            // Inset inside the screen-wide warning border so instrument geometry checks isolate the readings.
            let scanMinX = min(12, width / 4)
            let scanMaxX = max(scanMinX, width - scanMinX)
            let scanMinY = min(12, height / 4)
            let scanMaxY = max(scanMinY, height - scanMinY)
            for y in scanMinY..<scanMaxY {
                var whiteRow = CGRect.null
                let rowStart = y * width * 4
                for x in scanMinX..<scanMaxX {
                    let offset = rowStart + x * 4
                    // Neither the yellow gauge nor white speed text can match a dark red channel.
                    guard pixels[offset] > 120 else { continue }
                    let red = Int(pixels[offset])
                    let green = Int(pixels[offset + 1])
                    let blue = Int(pixels[offset + 2])
                    let point = CGRect(x: x, y: y, width: 1, height: 1)
                    // Horizon headroom peach (#ffad83) or amber (#ffc248) strictly below the sunset band.
                    if y > (width * 95) / 100 && red > 220 && green > 150 && blue < 160 {
                        gauge = gauge.union(point)
                    }
                    // Horizon warm-white hero speed (#fff5e8).
                    if red > 220 && green > 215 && blue > 200 {
                        whiteRow = whiteRow.union(point)
                    }
                }
                if whiteRow.isNull {
                    if hero == nil && !whiteRun.isNull && whiteRun.height > 60 { hero = whiteRun }
                    whiteRun = .null
                } else {
                    whiteRun = whiteRun.union(whiteRow)
                }
            }
            XCTAssertFalse(gauge.isNull, "The rendered gauge must be present")
            return [try XCTUnwrap(hero, "The rendered speed must be present"), gauge]
        }

        private func foregroundBottom(in image: CGImage) throws -> Int {
            let pixels = try normalizedPixels(
                in: image, region: CGRect(x: 0, y: 0, width: image.width, height: image.height))
            return try XCTUnwrap(lastForegroundRow(in: pixels, width: image.width, height: image.height))
        }

        private func lastForegroundRow(in pixels: Data, width: Int, height: Int) -> Int? {
            pixels.withUnsafeBytes { buffer in
                guard let bytes = buffer.bindMemory(to: UInt8.self).baseAddress else { return nil }
                let inset = min(12, min(width, height) / 4)
                let sampleY = max(0, height - 1 - inset)
                let compareOffsetY = min(4, max(1, sampleY - inset))
                let backgroundBlue = Int(bytes[(sampleY * width + inset) * 4 + 2])
                for y in stride(from: sampleY, through: inset, by: -1) {
                    let refY = min(sampleY, y + compareOffsetY)
                    for x in inset..<(width - inset) {
                        let offset = (y * width + x) * 4
                        let refOffset = (refY * width + x) * 4
                        let blueDelta = abs(Int(bytes[offset + 2]) - backgroundBlue)
                        let stepDelta = max(
                            abs(Int(bytes[offset]) - Int(bytes[refOffset])),
                            max(
                                abs(Int(bytes[offset + 1]) - Int(bytes[refOffset + 1])),
                                abs(Int(bytes[offset + 2]) - Int(bytes[refOffset + 2]))
                            )
                        )
                        if blueDelta > 20 || stepDelta > 16 {
                            return y
                        }
                    }
                }
                return nil
            }
        }

        private func pixelDifference(_ lhs: Data, _ rhs: Data, width: Int) -> String {
            let left = [UInt8](lhs)
            let right = [UInt8](rhs)
            guard left.count == right.count, width > 0 else {
                return "different byte lengths baseline=\(left.count) actual=\(right.count)"
            }
            var changedPixels = 0
            var minX = width
            var maxX = -1
            var minY = left.count / (width * 4)
            var maxY = -1
            var firstPixel: (x: Int, y: Int, delta: Int, baseline: [UInt8], actual: [UInt8])?
            for offset in stride(from: 0, to: left.count, by: 4) {
                let maximumDelta = (0..<4).map { abs(Int(left[offset + $0]) - Int(right[offset + $0])) }.max() ?? 0
                guard maximumDelta > 1 else { continue }
                let pixel = offset / 4
                let x = pixel % width
                let y = pixel / width
                changedPixels += 1
                minX = min(minX, x)
                maxX = max(maxX, x)
                minY = min(minY, y)
                maxY = max(maxY, y)
                if firstPixel == nil {
                    firstPixel = (
                        x, y, maximumDelta, Array(left[offset..<offset + 4]), Array(right[offset..<offset + 4])
                    )
                }
            }
            guard let firstPixel else { return "no differing RGBA pixels" }
            return "pixelsOverTolerance=\(changedPixels), bounds=(\(minX),\(minY))-(\(maxX),\(maxY)), "
                + "first=(\(firstPixel.x),\(firstPixel.y)) maxChannelDelta=\(firstPixel.delta) "
                + "baselineRGBA=\(firstPixel.baseline) actualRGBA=\(firstPixel.actual)"
        }

        private func pixelsMatchWithinOneChannelStep(_ lhs: Data, _ rhs: Data) -> Bool {
            guard lhs.count == rhs.count, lhs.count.isMultiple(of: 4) else { return false }
            if lhs == rhs { return true }
            let left = [UInt8](lhs)
            let right = [UInt8](rhs)
            for index in left.indices where abs(Int(left[index]) - Int(right[index])) > 1 {
                return false
            }
            return true
        }

        private func pngArtifactPath(for image: CGImage, name: String) -> String? {
            let bitmap = NSBitmapImageRep(cgImage: image)
            guard let png = bitmap.representation(using: .png, properties: [:]) else { return nil }
            let url = FileManager.default.temporaryDirectory.appendingPathComponent(name)
            do {
                try png.write(to: url)
                return url.path
            } catch {
                return nil
            }
        }
    #endif

    private func gauge(value: PevDashboardMetricValue, progress: Double) -> EucHeadroomGauge {
        EucHeadroomGauge(
            headroom: PevSafetyBar(
                id: .pwmHeadroom, label: "PWM headroom", metricValue: value, progress: progress, accent: .yellow)
        )
    }

    private func view(state: EucRideScreenState?, now: UInt64) -> EucRideScreenView {
        EucRideScreenView(
            rideState: state, rideTitle: "NOSFET Aero", now: MonotonicMilliseconds(now),
            captureStatusText: nil, connectionStatusText: "Connected",
            phoneLocationReadback: PhoneLocationReadback(
                snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
            )
        )
    }
}
