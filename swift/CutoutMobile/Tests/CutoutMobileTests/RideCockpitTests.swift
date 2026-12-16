import CutoutMobileFFI
import Foundation
import SwiftUI
import XCTest

@testable import CutoutMobile

@MainActor
final class RideCockpitTests: XCTestCase {
    func testHorizonCockpitScreenRendersPortraitLandscapeAndPreservesTripOnStale() throws {
        let telemetry = TelemetrySnapshot(
            at: MonotonicMilliseconds(5_000),
            speed: Speed(value: 12_700),
            voltage: Voltage(value: 84_000),
            power: Power(value: 1_420_000),
            controllerTemperature: Temperature(value: 41_000),
            pwm: DutyCycle(permille: 420),
            tripDistance: Distance(value: 27_198_000),
            batteryLevelReported: BatteryLevel(value: 78)
        )
        let staleSummary = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: telemetry,
            rideDistanceMillimetres: 27_198_000,
            isStale: true,
            useMetricUnits: false
        )
        XCTAssertEqual(staleSummary.trip.value, "16.9")
        XCTAssertEqual(staleSummary.trip.unit, "mi")
        XCTAssertEqual(staleSummary.power.value, "—")
        XCTAssertEqual(staleSummary.temperature.value, "—")

        let metricSummary = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: telemetry,
            rideDistanceMillimetres: 27_198_000,
            isStale: false,
            useMetricUnits: true
        )
        XCTAssertEqual(metricSummary.trip.value, "27.2")
        XCTAssertEqual(metricSummary.trip.unit, "km")
        XCTAssertTrue(
            metricSummary.trip.accessibilityValue.contains("27,2")
                || metricSummary.trip.accessibilityValue.contains("27.2"))

        XCTAssertEqual(
            RideHorizonStatusState.resolve(
                isStale: false,
                warningTitle: nil,
                headroomPermille: 580,
                trend: .steady,
                alarmThresholdPermille: 200
            ),
            .healthy
        )
        XCTAssertEqual(
            RideHorizonStatusState.resolve(
                isStale: false, warningTitle: nil, headroomPermille: 1_000,
                trend: .steady, alarmThresholdPermille: 200
            ),
            .healthy,
            "100% remaining headroom is healthy"
        )
        XCTAssertEqual(
            RideHorizonStatusState.resolve(
                isStale: false, warningTitle: nil, headroomPermille: nil,
                trend: .steady, alarmThresholdPermille: 200
            ),
            .unavailable,
            "Missing headroom is unavailable, not an alarm"
        )
        XCTAssertEqual(
            RideHorizonStatusState.resolve(
                isStale: false, warningTitle: "Low battery", headroomPermille: 1_000,
                trend: .steady, alarmThresholdPermille: 200
            ),
            .alarm(title: "Low battery"),
            "A separate real warning remains visible at 100% headroom"
        )
        XCTAssertEqual(
            RideHorizonStatusState.resolve(
                isStale: false,
                warningTitle: nil,
                headroomPermille: 300,
                trend: .steady,
                alarmThresholdPermille: 200
            ),
            .caution
        )
        XCTAssertEqual(
            RideHorizonStatusState.resolve(
                isStale: false,
                warningTitle: nil,
                headroomPermille: 200,
                trend: .nearLimit,
                alarmThresholdPermille: 200
            ),
            .alarm(title: "Headroom alarm")
        )
        XCTAssertEqual(
            RideHorizonStatusState.resolve(
                isStale: true,
                warningTitle: "Ignored",
                headroomPermille: 100,
                trend: .nearLimit,
                alarmThresholdPermille: 200
            ),
            .stale
        )

        let freshSummary = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: telemetry,
            rideDistanceMillimetres: 27_198_000,
            isStale: false,
            useMetricUnits: false
        )

        for size in [CGSize(width: 390, height: 814), CGSize(width: 814, height: 390)] {
            let screen = RideHorizonCockpitView(
                heroSpeed: RideCockpitHeroSpeed(
                    valueText: "28.4",
                    unitText: "mph",
                    captionText: "Speed",
                    accessibilityValue: "28.4 mph"
                ),
                projection: makeSampleProjection(permille: 580, trend: .steady, isStale: false),
                isStale: false,
                warningTitle: nil,
                headroomLabel: "PWM headroom",
                headroomAccessibilityValue: "58%",
                batteryPercent: 78,
                isBatteryEstimated: false,
                packVoltageText: "84.0",
                cellSpreadMillivolts: 12,
                tripMetric: freshSummary.trip,
                powerMetric: freshSummary.power,
                temperatureMetric: freshSummary.temperature,
                additionalTiles: [],
                showSessionStrip: true,
                rideDistanceMillimetres: 27_198_000,
                sessionPeaks: MobileRideSessionPeaksDto(
                    maxSpeedMmPerS: 14_500,
                    minHeadroomPermille: 320,
                    peakPwmPermille: 680,
                    startBatteryPercent: 90,
                    latestBatteryPercent: 78,
                    batteryUsedPercent: 12,
                    maxPowerMilliwatts: 2_400_000,
                    maxTemperatureMillicelsius: 45_000
                ),
                useMetricUnits: false,
                showsFootpads: true,
                onOpenReadings: {}
            ) {
                RideHorizonTopBar(
                    title: "NOSFET Aero",
                    statusText: "Riding",
                    onOpenDisplaySettings: {},
                    onDisconnect: {}
                )
            }
            .frame(width: size.width, height: size.height)

            let renderer = ImageRenderer(content: screen)
            renderer.scale = 2
            let image = try XCTUnwrap(renderer.cgImage)
            XCTAssertGreaterThan(image.width, 0)
            XCTAssertGreaterThan(image.height, 0)
        }
    }

    func testHorizonTemperatureFallbackRequiresFreshTemperatureSample() {
        let telemetry = TelemetrySnapshot(
            at: MonotonicMilliseconds(5_000),
            controllerTemperature: Temperature(value: 41_000),
            controllerTemperatureObservedAt: MonotonicMilliseconds(4_500),
            motorTemperature: Temperature(value: 45_000),
            motorTemperatureObservedAt: MonotonicMilliseconds(1_000)
        )
        let fresh = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: telemetry,
            isStale: false,
            now: MonotonicMilliseconds(5_000)
        )
        XCTAssertEqual(fresh.temperature.value, "41")
        XCTAssertEqual(fresh.temperature.unit, RideUnits.temperatureUnit)
        XCTAssertTrue(fresh.temperature.accessibilityValue.contains("41"))
        XCTAssertTrue(fresh.temperature.accessibilityValue.contains(RideUnits.temperatureUnit))

        let lost = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: telemetry,
            isStale: false,
            now: MonotonicMilliseconds(40_000)
        )
        XCTAssertEqual(lost.temperature.value, RideCockpitTelemetryFormatter.unavailablePlaceholder)
        XCTAssertEqual(lost.temperature.accessibilityValue, "unavailable")
    }

    func testHorizonRangeSlotUsesPreferenceAndPreservesThermalWarningPriority() {
        let range = RideHorizonSummaryMetric(
            label: "Est. range", value: "—", unit: "", accessibilityValue: "unavailable"
        )
        let temperature = RideHorizonSummaryMetric(
            label: "Temperature", value: "41", unit: "°C", accessibilityValue: "41 °C"
        )
        XCTAssertEqual(
            RideHorizonSummaryMetric.rangeSlot(
                range: range, temperature: temperature, showEstimatedRange: true, hasThermalWarning: false
            ),
            range,
            "Enabled but unsupported range stays explicitly unavailable"
        )
        XCTAssertEqual(
            RideHorizonSummaryMetric.rangeSlot(
                range: range, temperature: temperature, showEstimatedRange: false, hasThermalWarning: false
            ),
            temperature
        )
        XCTAssertEqual(
            RideHorizonSummaryMetric.rangeSlot(
                range: range, temperature: temperature, showEstimatedRange: true, hasThermalWarning: true
            ),
            temperature,
            "A thermal warning restores the temperature reading in the final slot"
        )
    }

    func testOnlyTypedVescTemperatureWarningsOverrideTheRangeSlot() {
        XCTAssertTrue(VescRideWarning.mosfetTemperature.isThermal)
        XCTAssertTrue(VescRideWarning.motorTemperature.isThermal)
        XCTAssertTrue(VescRideWarning.temperaturePushback.isThermal)
        XCTAssertFalse(VescRideWarning.lowVoltage.isThermal)
        XCTAssertFalse(VescRideWarning.dutyPushback.isThermal)
        XCTAssertFalse(VescRideWarning.unknown.isThermal)
    }

    func testHorizonBackdropGeometryIsDeterministic() throws {
        let geometry = HorizonArtworkGeometry.shared
        XCTAssertEqual(geometry.stars.count, 61)
        XCTAssertEqual(geometry.cloudStreaks.count, 13)
        XCTAssertEqual(geometry.ridgePaths.count, 5)
        XCTAssertEqual(geometry.foregroundDots.count, 55)
        XCTAssertFalse(geometry.trailGlowPath.isEmpty)
        XCTAssertFalse(geometry.trailFillPath.isEmpty)

        func renderBackdropBytes(isStale: Bool = false) throws -> Data {
            let renderer = ImageRenderer(
                content: RideHorizonBackdrop(isStale: isStale, animationPhase: isStale ? nil : 0).frame(
                    width: 390, height: 470
                )
            )
            renderer.scale = 1
            let cgImage = try XCTUnwrap(renderer.cgImage)
            let dataProvider = try XCTUnwrap(cgImage.dataProvider)
            let cfData = try XCTUnwrap(dataProvider.data)
            return cfData as Data
        }

        func assertFramesMatch(_ lhs: Data, _ rhs: Data, file: StaticString = #filePath, line: UInt = #line) {
            XCTAssertEqual(lhs.count, rhs.count, file: file, line: line)
            // CoreGraphics linear gradients on macOS can dither adjacent 8-bit steps by ±1 LSB;
            // any geometric or animation drift shifts pixels by far more than 1 channel unit.
            let maxChannelDelta = zip(lhs, rhs).reduce(into: 0) { maxDelta, pair in
                let delta = abs(Int(pair.0) - Int(pair.1))
                if delta > maxDelta { maxDelta = delta }
            }
            XCTAssertLessThanOrEqual(maxChannelDelta, 1, file: file, line: line)
        }

        assertFramesMatch(try renderBackdropBytes(), try renderBackdropBytes())
        assertFramesMatch(try renderBackdropBytes(isStale: true), try renderBackdropBytes(isStale: true))
    }

    func testHorizonPortraitLayoutUsesOfferedHeightAndReferenceAnchors() throws {
        let reference = HorizonPortraitLayout(visibleHeight: 722)
        XCTAssertFalse(reference.compact)
        XCTAssertEqual(reference.scale, 1, accuracy: 0.001)
        XCTAssertEqual(reference.scenicHeight, 470, accuracy: 0.001)
        XCTAssertEqual((reference.scenicHeight * 240 / 470).rounded(), 240)

        // The default cockpit, including its summary row, must retain a lower
        // metrics budget before it reaches the host-owned tab region.
        for height: CGFloat in [612, 560, 680, 740] {
            let layout = HorizonPortraitLayout(visibleHeight: height)
            XCTAssertGreaterThanOrEqual(height - layout.scenicHeight, 160, "height=\(height)")
            XCTAssertEqual(layout.compact, height < 680, "height=\(height)")
        }

        // The illustrated scene grows with the offered height on tall phones.
        let large = HorizonPortraitLayout(visibleHeight: 740)
        XCTAssertEqual(large.scenicHeight, 482, accuracy: 1)

        let tall = HorizonPortraitLayout(visibleHeight: 814)
        XCTAssertEqual(tall.scenicHeight, 530, accuracy: 1)

        let tallest = HorizonPortraitLayout(visibleHeight: 820)
        XCTAssertEqual(tallest.scenicHeight, 534, accuracy: 1)

        // Short portrait regions scale the scene while retaining a usable minimum.
        let compact = HorizonPortraitLayout(visibleHeight: 390)
        XCTAssertTrue(compact.compact)
        XCTAssertEqual(compact.scenicHeight, 259, accuracy: 1)
    }

    func testStaleTelemetryClearsHeadroomAndTilesTruthfully() throws {
        XCTAssertEqual(pevLocalizedText("ride.cockpit.telemetry_lost"), "Telemetry lost")
        XCTAssertEqual(pevLocalizedText("metric.availability.unavailable"), "unavailable")

        let staleProjection = RideCockpitTelemetryFormatter.singleSampleProjection(
            headroomPermille: 820,
            isStale: true,
            alarmThresholdPermille: 200
        )
        XCTAssertTrue(staleProjection.isStale)
        XCTAssertNil(staleProjection.latestHeadroomPermille)
        XCTAssertEqual(staleProjection.trend, .unavailable)

        let staleReadings = RideCockpitTelemetryFormatter.tileReadings(
            for: [.packVoltage, .batteryCurrent, .power, .controllerTemperature],
            telemetry: TelemetrySnapshot(
                voltage: Voltage(value: 100_000),
                power: Power(value: 2_500_000)
            ),
            bmsSnapshot: nil,
            phoneLocation: PhoneLocationReadback(
                snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)),
            now: MonotonicMilliseconds(5_000),
            isStale: true
        )
        XCTAssertEqual(staleReadings.count, 4)
        for reading in staleReadings {
            XCTAssertFalse(reading.isAvailable)
            XCTAssertEqual(reading.value, RideCockpitTelemetryFormatter.unavailablePlaceholder)
            XCTAssertEqual(reading.accessibilityValue, "unavailable")
        }
    }

    func testAllPaletteValuesResolveToHorizonTokensAcrossSchemesAndContrast() {
        let expectedCanvas = RideCockpitRgba(red: 0x12, green: 0x10, blue: 0x19)
        let expectedCard = RideCockpitRgba(red: 0x1C, green: 0x17, blue: 0x25)
        let expectedElevated = RideCockpitRgba(red: 0x24, green: 0x1D, blue: 0x2D)
        let expectedBorder = RideCockpitRgba(red: 0x24, green: 0x1D, blue: 0x2D)
        let expectedHighContrastBorder = RideCockpitRgba(red: 0xFF, green: 0xAD, blue: 0x83)
        let expectedInk = RideCockpitRgba(red: 0xFF, green: 0xF5, blue: 0xE8)
        let expectedMutedInk = RideCockpitRgba(red: 0x9C, green: 0x8F, blue: 0xA8)
        let expectedAccent = RideCockpitRgba(red: 0xFF, green: 0xAD, blue: 0x83)
        let expectedSafe = RideCockpitRgba(red: 0x7D, green: 0xE2, blue: 0xB8)
        let expectedCaution = RideCockpitRgba(red: 0xF5, green: 0xB7, blue: 0x31)
        let expectedAlert = RideCockpitRgba(red: 0xFF, green: 0x6B, blue: 0x6B)
        let expectedWarningFill = RideCockpitRgba(red: 0x2E, green: 0x1A, blue: 0x22)

        for paletteKind in [
            MobileRidePaletteDto.trailPine,
            .graphiteSignal,
            .systemAdaptive,
        ] {
            for scheme in [ColorScheme.dark, .light] {
                let standard = RideCockpitPaletteTokens.resolve(palette: paletteKind, colorScheme: scheme)
                let increased = RideCockpitPaletteTokens.resolve(
                    palette: paletteKind,
                    colorScheme: scheme,
                    contrast: .increased
                )

                XCTAssertEqual(standard.palette, paletteKind)
                XCTAssertEqual(standard.colorScheme, scheme)
                XCTAssertEqual(standard.contrast, .standard)
                XCTAssertEqual(standard.canvasRgba, expectedCanvas)
                XCTAssertEqual(standard.cardRgba, expectedCard)
                XCTAssertEqual(standard.elevatedCard, expectedElevated.color)
                XCTAssertEqual(standard.border, expectedBorder.color)
                XCTAssertEqual(standard.inkRgba, expectedInk)
                XCTAssertEqual(standard.mutedInk, expectedMutedInk.color)
                XCTAssertEqual(standard.accentRgba, expectedAccent)
                XCTAssertEqual(standard.accentInk, expectedCanvas.color)
                XCTAssertEqual(standard.safeRgba, expectedSafe)
                XCTAssertEqual(standard.cautionRgba, expectedCaution)
                XCTAssertEqual(standard.alertRgba, expectedAlert)
                XCTAssertEqual(standard.barTrack, expectedElevated.color)
                XCTAssertEqual(standard.staleFill, expectedCard.color)
                XCTAssertEqual(standard.warningFill, expectedWarningFill.color)
                XCTAssertEqual(standard.controlFill, expectedCard.color)
                XCTAssertEqual(standard.borderWidth, 1)

                XCTAssertEqual(increased.contrast, .increased)
                XCTAssertEqual(increased.canvasRgba, expectedCanvas)
                XCTAssertEqual(increased.cardRgba, expectedCard)
                XCTAssertEqual(increased.border, expectedHighContrastBorder.color)
                XCTAssertEqual(increased.borderWidth, 2)
            }
        }
    }

    func testRideDisplayPreferencesPersistenceAndTrackerRoundTrip() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)

        let deviceID = "device-cockpit-test-\(UUID().uuidString)"
        let eucDefaults = try database.rideDisplayPreferences(
            deviceIdentity: deviceID,
            vehicleKind: .electricUnicycle
        )
        XCTAssertEqual(eucDefaults, mobileDefaultRideDisplayPreferences(vehicleKind: .electricUnicycle))
        XCTAssertTrue(eucDefaults.showEstimatedRange)

        let vescDefaults = try database.rideDisplayPreferences(
            deviceIdentity: "vesc-device-test-\(UUID().uuidString)",
            vehicleKind: .onewheel
        )
        XCTAssertEqual(vescDefaults, mobileDefaultRideDisplayPreferences(vehicleKind: .onewheel))
        XCTAssertTrue(vescDefaults.showEstimatedRange)

        let custom = MobileRideDisplayPreferencesDto(
            faceStyle: .horizon,
            palette: .graphiteSignal,
            tiles: [.power, .packVoltage, .power, .controllerTemperature],
            showSessionStrip: false,
            showEstimatedRange: false,
            useMetricUnits: false,
            alarmHeadroomPermille: 900
        )
        let saved = try database.saveRideDisplayPreferences(
            deviceIdentity: deviceID,
            preferences: custom
        )
        XCTAssertEqual(saved.faceStyle, .horizon)
        XCTAssertEqual(saved.palette, .graphiteSignal)
        XCTAssertEqual(saved.tiles, [.power, .packVoltage, .controllerTemperature])
        XCTAssertFalse(saved.showSessionStrip)
        XCTAssertFalse(saved.showEstimatedRange)
        XCTAssertEqual(saved.alarmHeadroomPermille, 500)

        let reloaded = try database.rideDisplayPreferences(
            deviceIdentity: deviceID,
            vehicleKind: .electricUnicycle
        )
        XCTAssertEqual(reloaded, saved)

        let enabledDeviceID = "device-range-enabled-\(UUID().uuidString)"
        let enabledPreferences = MobileRideDisplayPreferencesDto(
            faceStyle: .horizon,
            palette: .trailPine,
            tiles: [],
            showSessionStrip: true,
            showEstimatedRange: true,
            useMetricUnits: true,
            alarmHeadroomPermille: 200
        )
        let enabledSaved = try database.saveRideDisplayPreferences(
            deviceIdentity: enabledDeviceID,
            preferences: enabledPreferences
        )
        XCTAssertTrue(enabledSaved.showEstimatedRange)
        XCTAssertTrue(enabledSaved.useMetricUnits)
        let enabledReloaded = try database.rideDisplayPreferences(
            deviceIdentity: enabledDeviceID,
            vehicleKind: .electricUnicycle
        )
        XCTAssertTrue(enabledReloaded.showEstimatedRange)
        XCTAssertTrue(enabledReloaded.useMetricUnits)
        XCTAssertEqual(
            try database.rideDisplayPreferences(deviceIdentity: deviceID, vehicleKind: .electricUnicycle),
            saved
        )

        let tracker = MobileRideCockpitTracker()
        tracker.observeValues(
            values: MobileRideCockpitValuesDto(
                speedMmPerS: 10_000,
                pwmPermille: 300,
                pwmObservedAtMs: 1_000,
                batteryPercent: 88,
                voltageMillivolts: 84_000,
                batteryCurrentMilliamps: 15_000,
                powerMilliwatts: 1_260_000,
                temperatureMillicelsius: 42_000
            ),
            observedAtMs: 1_000
        )
        tracker.observeValues(
            values: MobileRideCockpitValuesDto(
                speedMmPerS: 14_500,
                pwmPermille: 840,
                pwmObservedAtMs: 2_000,
                batteryPercent: 85,
                voltageMillivolts: 81_200,
                batteryCurrentMilliamps: 32_000,
                powerMilliwatts: 2_598_400,
                temperatureMillicelsius: 47_500
            ),
            observedAtMs: 2_000
        )

        let freshProjection = tracker.projectHeadroomTrace(
            nowMs: 2_200,
            staleAfterMs: 3_000,
            alarmThresholdPermille: 200
        )
        XCTAssertFalse(freshProjection.isStale)
        XCTAssertEqual(freshProjection.latestHeadroomPermille, 160)
        XCTAssertEqual(freshProjection.trend, .nearLimit)
        XCTAssertEqual(freshProjection.points.count, 2)

        let staleProjection = tracker.projectHeadroomTrace(
            nowMs: 8_000,
            staleAfterMs: 3_000,
            alarmThresholdPermille: 200
        )
        XCTAssertTrue(staleProjection.isStale)

        let peaks = tracker.sessionPeaks()
        XCTAssertEqual(peaks.maxSpeedMmPerS, 14_500)
        XCTAssertEqual(peaks.peakPwmPermille, 840)
        XCTAssertEqual(peaks.minHeadroomPermille, 160)
        XCTAssertEqual(peaks.batteryUsedPercent, 3)

        tracker.reset()
        let resetPeaks = tracker.sessionPeaks()
        XCTAssertNil(resetPeaks.maxSpeedMmPerS)
        XCTAssertNil(resetPeaks.peakPwmPermille)
    }

    func testCockpitLocalizationKeysResolveFromPackageCatalog() {
        XCTAssertEqual(RideDisplayPreferencesCatalog.allFaceStyles, [.horizon])
        XCTAssertEqual(pevLocalizedText("ride.display.title"), "Ride display")
        XCTAssertEqual(pevLocalizedText("ride.display.customize"), "Customize ride display")
        XCTAssertEqual(pevLocalizedText("ride.readings.open"), "Show all ride readings")
        XCTAssertEqual(
            RideDisplayPreferencesCatalog.title(for: MobileRideFaceStyleDto.horizon),
            "Horizon"
        )
        XCTAssertNotEqual(
            RideDisplayPreferencesCatalog.description(for: MobileRideFaceStyleDto.horizon),
            "ride.display.face.horizon.description"
        )
        XCTAssertEqual(
            pevLocalizedText("ride.cockpit.horizon.low_headroom"),
            "Low headroom"
        )
        XCTAssertEqual(
            pevLocalizedText("ride.cockpit.horizon.headroom_alarm"),
            "Headroom alarm"
        )
        XCTAssertEqual(
            pevLocalizedText("ride.horizon.more_readings"),
            "More readings"
        )
    }

    func testBatteryCurrentUnknownFormatsHonestlyInsteadOfNormalDischarge() {
        let now = MonotonicMilliseconds(10_000)
        let phoneLocation = PhoneLocationReadback(
            snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
        )

        let unknownTelemetry = TelemetrySnapshot(
            at: now,
            speed: Speed(value: 8_000),
            operatingState: .riding,
            batteryCurrent: .unknown(milliamps: 12_400)
        )
        let unknownReadings = RideCockpitTelemetryFormatter.tileReadings(
            for: [.batteryCurrent],
            telemetry: unknownTelemetry,
            bmsSnapshot: nil,
            phoneLocation: phoneLocation,
            now: now,
            isStale: false,
            useMetricUnits: true
        )
        XCTAssertEqual(unknownReadings.count, 1)
        XCTAssertEqual(unknownReadings[0].value, "?12.4")
        XCTAssertEqual(unknownReadings[0].unit, "A")
        XCTAssertEqual(unknownReadings[0].accessibilityValue, "12.4 A · direction unknown")

        let zeroUnknownTelemetry = TelemetrySnapshot(
            at: now,
            speed: Speed(value: 0),
            operatingState: .unknown,
            batteryCurrent: .unknown(milliamps: 0)
        )
        let zeroUnknownReadings = RideCockpitTelemetryFormatter.tileReadings(
            for: [.batteryCurrent],
            telemetry: zeroUnknownTelemetry,
            bmsSnapshot: nil,
            phoneLocation: phoneLocation,
            now: now,
            isStale: false,
            useMetricUnits: true
        )
        XCTAssertEqual(zeroUnknownReadings[0].value, "0.0")
        XCTAssertEqual(zeroUnknownReadings[0].accessibilityValue, "0.0 A")

        let dischargingTelemetry = TelemetrySnapshot(
            at: now,
            speed: Speed(value: 8_000),
            operatingState: .riding,
            batteryCurrent: .currentOut(milliamps: 12_400)
        )
        let dischargingReadings = RideCockpitTelemetryFormatter.tileReadings(
            for: [.batteryCurrent],
            telemetry: dischargingTelemetry,
            bmsSnapshot: nil,
            phoneLocation: phoneLocation,
            now: now,
            isStale: false,
            useMetricUnits: true
        )
        XCTAssertEqual(dischargingReadings[0].value, "12.4")
        XCTAssertEqual(dischargingReadings[0].accessibilityValue, "12.4 A out")
    }

    func testRideHistoryPeriodRollupCardUsesPrecomputedFullDatabaseRollups() throws {
        let rollups: [MobileRideHistoryPeriodDto: MobileRideHistoryRollupDto] = [
            .last7Days: MobileRideHistoryRollupDto(
                rideCount: 3,
                totalDistanceMm: 42_000_000,
                totalDurationMs: 5_400_000,
                longestRideMm: 20_000_000,
                peakSpeedMmPerS: 12_000,
                averageSpeedMmPerS: 7_800
            ),
            .last30Days: MobileRideHistoryRollupDto(
                rideCount: 12,
                totalDistanceMm: 180_000_000,
                totalDurationMs: 21_600_000,
                longestRideMm: 28_000_000,
                peakSpeedMmPerS: 13_500,
                averageSpeedMmPerS: 8_300
            ),
            .allTime: MobileRideHistoryRollupDto(
                rideCount: 84,
                totalDistanceMm: 1_240_000_000,
                totalDurationMs: 144_000_000,
                longestRideMm: 40_000_000,
                peakSpeedMmPerS: 15_000,
                averageSpeedMmPerS: 8_600
            ),
        ]
        for period in [MobileRideHistoryPeriodDto.last7Days, .last30Days, .allTime] {
            let view = RideHistoryPeriodRollupCard(
                rollups: rollups,
                period: .constant(period),
                speedUnit: "km/h"
            )
            .frame(width: 340)
            .padding(8)

            let renderer = ImageRenderer(content: view)
            renderer.scale = 2
            let cgImage = try XCTUnwrap(renderer.cgImage)
            XCTAssertGreaterThan(cgImage.width, 0)
            XCTAssertGreaterThan(cgImage.height, 0)
        }
    }

    private func makeSampleProjection(
        permille: UInt16 = 480,
        trend: MobileHeadroomTrendDto = .dipping,
        isStale: Bool
    ) -> MobileHeadroomTraceProjectionDto {
        MobileHeadroomTraceProjectionDto(
            windowMs: 10_000,
            points: [
                MobileHeadroomTracePointDto(offsetMs: 2_000, headroomPermille: 640, connectedToPrevious: false),
                MobileHeadroomTracePointDto(offsetMs: 6_000, headroomPermille: 520, connectedToPrevious: true),
                MobileHeadroomTracePointDto(offsetMs: 10_000, headroomPermille: permille, connectedToPrevious: true),
            ],
            latestHeadroomPermille: isStale ? nil : permille,
            trailingGapMs: isStale ? 5_000 : nil,
            isStale: isStale,
            trend: isStale ? .unavailable : trend,
            alarmThresholdPermille: 200
        )
    }
}
