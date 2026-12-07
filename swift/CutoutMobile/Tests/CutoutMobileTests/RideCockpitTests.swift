import CutoutMobileFFI
import Foundation
import SwiftUI
import XCTest

@testable import CutoutMobile

@MainActor
final class RideCockpitTests: XCTestCase {
    func testAllFiveCockpitFacesRenderWithoutCrash() throws {
        let projection = makeSampleProjection(isStale: false)
        for style in RideDisplayPreferencesCatalog.allFaceStyles {
            for scheme in [ColorScheme.dark, ColorScheme.light] {
                let palette = RideCockpitPaletteTokens.resolve(
                    palette: .trailPine,
                    colorScheme: scheme
                )
                let instrument = RideCockpitHeadroomInstrument(
                    faceStyle: style,
                    palette: palette,
                    projection: projection,
                    showEnvelopeRibbon: true,
                    isStale: false
                )
                .frame(width: 320)
                .padding(8)
                .background(palette.canvas)
                .environment(\.colorScheme, scheme)

                let renderer = ImageRenderer(content: instrument)
                renderer.scale = 2
                let renderedImage = try XCTUnwrap(
                    renderer.cgImage,
                    "Expected rendered image for \(style) in \(scheme)"
                )
                XCTAssertGreaterThan(renderedImage.width, 0)
                XCTAssertGreaterThan(renderedImage.height, 0)
            }
        }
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

        let palette = RideCockpitPaletteTokens.resolve(palette: .graphiteSignal, colorScheme: .dark)
        let staleInstrument = RideCockpitHeadroomInstrument(
            faceStyle: .fused,
            palette: palette,
            projection: makeSampleProjection(isStale: false),
            isStale: true
        )
        .frame(width: 320)
        .background(palette.canvas)

        let renderer = ImageRenderer(content: staleInstrument)
        renderer.scale = 2
        let renderedImage = try XCTUnwrap(renderer.cgImage)
        XCTAssertGreaterThan(renderedImage.height, 0)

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

    func testPalettesResolveDistinctDarkDaylightAndHighContrastTokens() {
        for paletteKind in [
            MobileRidePaletteDto.trailPine,
            .graphiteSignal,
            .systemAdaptive,
        ] {
            let dark = RideCockpitPaletteTokens.resolve(palette: paletteKind, colorScheme: .dark)
            let light = RideCockpitPaletteTokens.resolve(palette: paletteKind, colorScheme: .light)
            let increased = RideCockpitPaletteTokens.resolve(
                palette: paletteKind,
                colorScheme: .dark,
                contrast: .increased
            )

            if paletteKind == .systemAdaptive {
                XCTAssertEqual(dark.borderWidth, 1.5)
                XCTAssertEqual(light.borderWidth, 1.5)
                XCTAssertEqual(increased.borderWidth, 2.5)
                XCTAssertNil(dark.canvasRgba)
                XCTAssertNil(light.canvasRgba)
                XCTAssertNil(dark.safeRgba)
            } else {
                XCTAssertEqual(dark.borderWidth, 1)
                XCTAssertEqual(light.borderWidth, 1)
                XCTAssertEqual(increased.borderWidth, 2)
                XCTAssertNotNil(dark.canvasRgba)
                XCTAssertNotNil(light.canvasRgba)
                XCTAssertNotEqual(dark.canvasRgba, light.canvasRgba)
                XCTAssertNotEqual(dark.inkRgba, light.inkRgba)
                XCTAssertNotEqual(dark.cardRgba, dark.canvasRgba)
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

        let vescDefaults = try database.rideDisplayPreferences(
            deviceIdentity: "vesc-device-test-\(UUID().uuidString)",
            vehicleKind: .onewheel
        )
        XCTAssertEqual(vescDefaults, mobileDefaultRideDisplayPreferences(vehicleKind: .onewheel))

        let custom = MobileRideDisplayPreferencesDto(
            faceStyle: .roadSign,
            palette: .graphiteSignal,
            tiles: [.power, .packVoltage, .power, .controllerTemperature],
            showSessionStrip: false,
            showEnvelopeRibbon: false,
            alarmHeadroomPermille: 900
        )
        let saved = try database.saveRideDisplayPreferences(
            deviceIdentity: deviceID,
            preferences: custom
        )
        XCTAssertEqual(saved.faceStyle, .roadSign)
        XCTAssertEqual(saved.palette, .graphiteSignal)
        XCTAssertEqual(saved.tiles, [.power, .packVoltage, .controllerTemperature])
        XCTAssertFalse(saved.showSessionStrip)
        XCTAssertFalse(saved.showEnvelopeRibbon)
        XCTAssertEqual(saved.alarmHeadroomPermille, 500)

        let reloaded = try database.rideDisplayPreferences(
            deviceIdentity: deviceID,
            vehicleKind: .electricUnicycle
        )
        XCTAssertEqual(reloaded, saved)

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
        XCTAssertEqual(pevLocalizedText("ride.display.title"), "Ride display")
        XCTAssertEqual(pevLocalizedText("ride.display.customize"), "Customize ride display")
        XCTAssertEqual(pevLocalizedText("ride.readings.open"), "Show all ride readings")
        XCTAssertEqual(
            RideDisplayPreferencesCatalog.title(for: MobileRideFaceStyleDto.fused),
            "Fused cockpit"
        )
        XCTAssertEqual(
            RideDisplayPreferencesCatalog.title(for: MobileRideFaceStyleDto.sweptArc),
            "Swept arc"
        )
        XCTAssertEqual(
            pevLocalizedText("ride.display.envelope_ribbon"),
            "Show load ribbon"
        )
        XCTAssertEqual(
            RideDisplayPreferencesCatalog.title(for: MobileRidePaletteDto.trailPine),
            "Trail pine"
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
            speedUnit: "km/h"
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
            speedUnit: "km/h"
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
            speedUnit: "km/h"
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

    private func makeSampleProjection(isStale: Bool) -> MobileHeadroomTraceProjectionDto {
        MobileHeadroomTraceProjectionDto(
            windowMs: 10_000,
            points: [
                MobileHeadroomTracePointDto(offsetMs: 2_000, headroomPermille: 640, connectedToPrevious: false),
                MobileHeadroomTracePointDto(offsetMs: 6_000, headroomPermille: 520, connectedToPrevious: true),
                MobileHeadroomTracePointDto(offsetMs: 10_000, headroomPermille: 480, connectedToPrevious: true),
            ],
            latestHeadroomPermille: isStale ? nil : 480,
            trailingGapMs: isStale ? 5_000 : nil,
            isStale: isStale,
            trend: isStale ? .unavailable : .dipping,
            alarmThresholdPermille: 200
        )
    }
}
