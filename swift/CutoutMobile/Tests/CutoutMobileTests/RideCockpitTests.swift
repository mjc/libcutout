import CutoutMobileFFI
import Foundation
import ImageIO
import SQLite3
import SwiftUI
import UniformTypeIdentifiers
import XCTest

@testable import CutoutMobile

@MainActor
final class RideCockpitTests: XCTestCase {
    func testSharedRustRideLayoutProjectionControlsCockpitMode() {
        let peaks = MobileRideSessionPeaksDto(
            maxSpeedMmPerS: nil,
            minHeadroomPermille: nil,
            peakPwmPermille: nil,
            startBatteryPercent: nil,
            latestBatteryPercent: nil,
            batteryUsedPercent: nil,
            maxPowerMilliwatts: nil,
            maxTemperatureMillicelsius: nil
        )
        let trip = RideHorizonSummaryMetric(label: "Trip", value: "1.0", unit: "mi", accessibilityValue: "1.0 mi")
        let power = RideHorizonSummaryMetric(label: "Power", value: "500", unit: "W", accessibilityValue: "500 W")
        let temperature = RideHorizonSummaryMetric(
            label: "Temperature", value: "41", unit: "°C", accessibilityValue: "41 °C")
        func screen(_ layout: MobileHorizonRideLayoutProjectionDto) -> RideHorizonCockpitView<EmptyView, EmptyView> {
            RideHorizonCockpitView(
                heroSpeed: RideCockpitHeroSpeed(
                    valueText: "18.0",
                    unitText: "mph",
                    captionText: "Speed",
                    accessibilityValue: "18 mph"
                ),
                vehicleKind: layout.resolvedVehicleKind,
                rideLayoutProjection: layout,
                projection: makeSampleProjection(permille: 580, trend: .steady, isStale: false),
                isStale: false,
                warningTitle: nil,
                headroomLabel: "PWM headroom",
                headroomAccessibilityValue: "58%",
                batteryPercent: 78,
                isBatteryEstimated: false,
                packVoltageText: "84.0",
                cellSpreadMillivolts: nil,
                tripMetric: trip,
                powerMetric: power,
                temperatureMetric: temperature,
                additionalTiles: [],
                showSessionStrip: false,
                rideDistanceMillimetres: 1_609_344,
                sessionPeaks: peaks,
                topBar: { EmptyView() },
                footer: { EmptyView() }
            )
        }
        func layout(_ kind: MobileVehicleKindDto, refloat: Bool = false) -> MobileHorizonRideLayoutProjectionDto {
            mobileResolveHorizonRideLayout(
                input: MobileHorizonRideLayoutInputDto(
                    connectionGeneration: 7,
                    vehicleKind: kind,
                    isRefloatPackage: refloat,
                    speedAvailable: true,
                    batteryAvailable: true,
                    headroomAvailable: true,
                    powerAvailable: true,
                    footpadAvailable: true
                )
            )
        }

        let unknown = screen(layout(.unknown))
        XCTAssertEqual(unknown.rideMode, .unavailable)
        XCTAssertFalse(unknown.rideLayout.showsHeadroom)
        XCTAssertFalse(unknown.rideLayout.showsPowerFlow)
        XCTAssertTrue(unknown.rideLayout.showsTrip)
        XCTAssertEqual(unknown.rideLayout.connectionGeneration, 7)

        let refloat = screen(layout(.unknown, refloat: true))
        XCTAssertEqual(refloat.rideMode, .balance)
        XCTAssertEqual(refloat.rideLayout.resolvedVehicleKind, .onewheel)
        XCTAssertTrue(refloat.rideLayout.allowsHeadroomWarnings)

        let scooter = screen(layout(.scooter))
        XCTAssertEqual(scooter.rideMode, .drive)
        XCTAssertTrue(scooter.rideLayout.showsPowerFlow)
        XCTAssertFalse(scooter.rideLayout.allowsHeadroomWarnings)
    }

    func testRestoredBannerSurvivesLiveSamplesAndRejectsStaleDismissal() {
        var scheduledDelays: [Duration] = []
        var dismissals: [@MainActor () -> Void] = []
        var cancellationCount = 0
        let lifecycle = RideHorizonRestoredBannerLifecycle(scheduleDismissal: { delay, dismiss in
            scheduledDelays.append(delay)
            dismissals.append(dismiss)
            return { cancellationCount += 1 }
        })

        func projection(
            _ label: MobileHorizonOperatingLabelDto,
            text: String,
            isMissing: Bool = false,
            isRestoredTransition: Bool = false
        ) -> MobileHorizonOperatingProjectionDto {
            MobileHorizonOperatingProjectionDto(
                label: label,
                displayText: text,
                isMissing: isMissing,
                isOfflineDesaturated: isMissing,
                isRestoredTransition: isRestoredTransition,
                usesChargeHero: false,
                usesChargePanel: false,
                chargeSparkActive: false,
                isMoving: label == .riding,
                padGlowEngaged: false
            )
        }

        let firstLoss = projection(.signalLost, text: "Signal lost", isMissing: true)
        let firstRestoration = projection(.signalRestored, text: "Riding", isRestoredTransition: true)
        lifecycle.update(from: nil, to: firstLoss)
        XCTAssertFalse(lifecycle.isVisible)

        lifecycle.update(from: firstLoss, to: firstRestoration)
        XCTAssertTrue(lifecycle.isVisible)
        XCTAssertEqual(scheduledDelays, [.seconds(2.5)])

        var previous = firstRestoration
        for sample in 1...5 {
            let updated = projection(.riding, text: "Riding sample \(sample)")
            lifecycle.update(from: previous, to: updated)
            previous = updated
            XCTAssertTrue(lifecycle.isVisible)
            XCTAssertEqual(dismissals.count, 1, "Live samples must not reset the restore timeout")
            XCTAssertEqual(cancellationCount, 0, "Live samples must not cancel the restore timeout")
        }

        // Firing the scheduled callback represents the original 2.5 s expiry.
        dismissals[0]()
        XCTAssertFalse(lifecycle.isVisible)

        let secondLoss = projection(.signalLost, text: "Signal lost", isMissing: true)
        lifecycle.update(from: previous, to: secondLoss)
        XCTAssertFalse(lifecycle.isVisible)

        let secondRestoration = projection(.signalRestored, text: "Riding", isRestoredTransition: true)
        lifecycle.update(from: secondLoss, to: secondRestoration)
        XCTAssertTrue(lifecycle.isVisible)
        XCTAssertEqual(dismissals.count, 2)

        // A canceled older timer can still race to completion after a newer restoration.
        let thirdLoss = projection(.signalLost, text: "Signal lost", isMissing: true)
        lifecycle.update(from: secondRestoration, to: thirdLoss)
        XCTAssertEqual(cancellationCount, 1, "Signal loss must cancel the pending restore timeout")
        let thirdRestoration = projection(.signalRestored, text: "Riding", isRestoredTransition: true)
        lifecycle.update(from: thirdLoss, to: thirdRestoration)
        XCTAssertTrue(lifecycle.isVisible)
        XCTAssertEqual(dismissals.count, 3)
        dismissals[1]()
        XCTAssertTrue(lifecycle.isVisible, "A stale timer must not dismiss a newer restoration")
        dismissals[2]()
        XCTAssertFalse(lifecycle.isVisible)
    }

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
            controllerTemperatureSource: .reported,
            controllerTemperatureQuality: .known,
            motorTemperature: Temperature(value: 45_000),
            motorTemperatureObservedAt: MonotonicMilliseconds(1_000),
            motorTemperatureSource: .reported,
            motorTemperatureQuality: .known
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

    func testThermalWarningPromotesOnlyTheFreshReportedKnownComponent() {
        let now = MonotonicMilliseconds(5_000)
        let telemetry = TelemetrySnapshot(
            at: now,
            controllerTemperature: Temperature(value: 72_000),
            controllerTemperatureObservedAt: MonotonicMilliseconds(4_900),
            controllerTemperatureSource: .reported,
            controllerTemperatureQuality: .known,
            motorTemperature: Temperature(value: 89_000),
            motorTemperatureObservedAt: MonotonicMilliseconds(4_900),
            motorTemperatureSource: .reported,
            motorTemperatureQuality: .known,
            batteryTemperature: Temperature(value: 38_000),
            batteryTemperatureObservedAt: MonotonicMilliseconds(4_900),
            batteryTemperatureSource: .reported,
            batteryTemperatureQuality: .known
        )

        let motor = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: telemetry,
            isStale: false,
            warning: .motorTemperature,
            now: now
        ).temperature
        XCTAssertEqual(motor.label, RideCockpitTelemetryFormatter.shortTitle(for: .motorTemperature))
        XCTAssertEqual(motor.value, "89")

        let mosfet = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: telemetry,
            isStale: false,
            warning: .mosfetTemperature,
            now: now
        ).temperature
        XCTAssertEqual(mosfet.label, RideCockpitTelemetryFormatter.shortTitle(for: .controllerTemperature))
        XCTAssertEqual(mosfet.value, "72")

        let staleMotor = TelemetrySnapshot(
            at: now,
            controllerTemperature: Temperature(value: 72_000),
            controllerTemperatureObservedAt: now,
            controllerTemperatureSource: .reported,
            controllerTemperatureQuality: .known,
            motorTemperature: Temperature(value: 89_000),
            motorTemperatureObservedAt: MonotonicMilliseconds(1_000),
            motorTemperatureSource: .reported,
            motorTemperatureQuality: .known
        )
        let staleMotorSummary = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: staleMotor,
            isStale: false,
            warning: .motorTemperature,
            now: now
        ).temperature
        XCTAssertEqual(staleMotorSummary.value, RideCockpitTelemetryFormatter.unavailablePlaceholder)
        XCTAssertEqual(staleMotorSummary.accessibilityValue, "unavailable")

        let inferredMotor = TelemetrySnapshot(
            at: now,
            controllerTemperature: Temperature(value: 72_000),
            controllerTemperatureObservedAt: now,
            controllerTemperatureSource: .reported,
            controllerTemperatureQuality: .known,
            motorTemperature: Temperature(value: 89_000),
            motorTemperatureObservedAt: now,
            motorTemperatureSource: .reported,
            motorTemperatureQuality: .inferred
        )
        let inferredMotorSummary = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: inferredMotor,
            isStale: false,
            warning: .motorTemperature,
            now: now
        ).temperature
        XCTAssertEqual(inferredMotorSummary.value, RideCockpitTelemetryFormatter.unavailablePlaceholder)

        let missingMotor = TelemetrySnapshot(
            at: now,
            controllerTemperature: Temperature(value: 72_000),
            controllerTemperatureObservedAt: now,
            controllerTemperatureSource: .reported,
            controllerTemperatureQuality: .known
        )
        let missingMotorSummary = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
            telemetry: missingMotor,
            isStale: false,
            warning: .motorTemperature,
            now: now
        ).temperature
        XCTAssertEqual(missingMotorSummary.value, RideCockpitTelemetryFormatter.unavailablePlaceholder)

        let snapshotOnly = VescRideSnapshot(
            title: "E-moto",
            vehicleKind: .emoto,
            application: .absent,
            controllerState: .armed,
            controllerTemperature: Temperature(value: 72_000),
            motorTemperature: Temperature(value: 89_000),
            lastUpdate: now
        )
        for warning in [VescRideWarning.motorTemperature, .mosfetTemperature, .temperaturePushback] {
            let summary = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
                telemetry: nil,
                vescSnapshot: snapshotOnly,
                isStale: false,
                warning: warning,
                now: now
            )
            XCTAssertEqual(summary.temperature.value, RideCockpitTelemetryFormatter.unavailablePlaceholder)
        }
    }

    func testGenericTemperaturePushbackDoesNotPromoteAnUnassociatedSensor() {
        let now = MonotonicMilliseconds(5_000)
        let batteryOnly = TelemetrySnapshot(
            at: now,
            batteryTemperature: Temperature(value: 91_000),
            batteryTemperatureObservedAt: now,
            batteryTemperatureSource: .reported,
            batteryTemperatureQuality: .known
        )
        let estimatedController = TelemetrySnapshot(
            at: now,
            controllerTemperature: Temperature(value: 83_000),
            controllerTemperatureObservedAt: now,
            controllerTemperatureSource: .estimated,
            controllerTemperatureQuality: .known
        )
        let inferredMotor = TelemetrySnapshot(
            at: now,
            motorTemperature: Temperature(value: 88_000),
            motorTemperatureObservedAt: now,
            motorTemperatureSource: .reported,
            motorTemperatureQuality: .inferred
        )
        let conflictingSensors = TelemetrySnapshot(
            at: now,
            controllerTemperature: Temperature(value: 72_000),
            controllerTemperatureObservedAt: now,
            controllerTemperatureSource: .reported,
            controllerTemperatureQuality: .known,
            motorTemperature: Temperature(value: 89_000),
            motorTemperatureObservedAt: now,
            motorTemperatureSource: .reported,
            motorTemperatureQuality: .known,
            batteryTemperature: Temperature(value: 96_000),
            batteryTemperatureObservedAt: now,
            batteryTemperatureSource: .reported,
            batteryTemperatureQuality: .known
        )

        for (name, telemetry) in [
            ("battery-only", batteryOnly),
            ("estimated controller", estimatedController),
            ("inferred motor", inferredMotor),
            ("conflicting sensors", conflictingSensors),
        ] {
            let summary = RideCockpitTelemetryFormatter.horizonSummaryMetrics(
                telemetry: telemetry,
                isStale: false,
                warning: .temperaturePushback,
                now: now
            ).temperature

            XCTAssertEqual(summary.value, RideCockpitTelemetryFormatter.unavailablePlaceholder, name)
            XCTAssertEqual(summary.unit, "", name)
            XCTAssertEqual(summary.accessibilityValue, "unavailable", name)
        }
    }

    func testPowerAvailabilityRequiresFreshPowerSourceSamplesWhenSnapshotIsFresh() {
        let now = MonotonicMilliseconds(5_000)
        let staleReportedPower = TelemetrySnapshot(
            at: now,
            power: Power(value: 1_400_000),
            powerObservedAt: MonotonicMilliseconds(1_000)
        )
        XCTAssertFalse(RideCockpitTelemetryFormatter.powerIsFresh(telemetry: staleReportedPower, now: now))

        let staleCalculatedPower = TelemetrySnapshot(
            at: now,
            voltage: Voltage(value: 60_000),
            batteryCurrent: BatteryCurrent.currentOut(milliamps: 10_000),
            batteryCurrentObservedAt: MonotonicMilliseconds(1_000),
            voltageObservedAt: MonotonicMilliseconds(4_900)
        )
        guard case .calculatedPackCurrent(_) = staleCalculatedPower.powerPresentation else {
            return XCTFail("Pack-current power should use its voltage and current source timestamps")
        }
        XCTAssertFalse(RideCockpitTelemetryFormatter.powerIsFresh(telemetry: staleCalculatedPower, now: now))

        let freshCalculatedPower = TelemetrySnapshot(
            at: now,
            voltage: Voltage(value: 60_000),
            batteryCurrent: BatteryCurrent.currentOut(milliamps: 10_000),
            batteryCurrentObservedAt: MonotonicMilliseconds(4_900),
            voltageObservedAt: MonotonicMilliseconds(4_900)
        )
        XCTAssertTrue(RideCockpitTelemetryFormatter.powerIsFresh(telemetry: freshCalculatedPower, now: now))
    }

    func testHorizonBatteryReadingPrefersFreshReportedThenFreshEstimate() {
        let now = MonotonicMilliseconds(10_000)
        let bothFresh = TelemetrySnapshot(
            at: now,
            batteryLevelReported: BatteryLevel(value: 81),
            batteryLevelReportedObservedAt: MonotonicMilliseconds(9_900),
            batteryLevelEstimated: BatteryLevel(value: 74),
            batteryLevelEstimatedObservedAt: MonotonicMilliseconds(9_900)
        )

        let reported = RideCockpitTelemetryFormatter.horizonBatteryReading(telemetry: bothFresh, now: now)
        XCTAssertEqual(reported?.percent, 81)
        XCTAssertEqual(reported?.isEstimated, false)
        XCTAssertEqual(reported?.observedAtMs, 9_900)

        let staleReportedFreshEstimate = TelemetrySnapshot(
            at: now,
            batteryLevelReported: BatteryLevel(value: 81),
            batteryLevelReportedObservedAt: MonotonicMilliseconds(7_999),
            batteryLevelEstimated: BatteryLevel(value: 74),
            batteryLevelEstimatedObservedAt: MonotonicMilliseconds(9_900)
        )
        let estimated = RideCockpitTelemetryFormatter.horizonBatteryReading(
            telemetry: staleReportedFreshEstimate,
            now: now
        )
        XCTAssertEqual(estimated?.percent, 74)
        XCTAssertEqual(estimated?.isEstimated, true)
        XCTAssertEqual(estimated?.observedAtMs, 9_900)
    }

    func testHorizonBatterySelectionPreservesReportedZeroAndRejectsInvalidPercent() {
        let now = MonotonicMilliseconds(10_000)
        let zeroAndEstimate = TelemetrySnapshot(
            at: now,
            batteryLevelReported: BatteryLevel(value: 0),
            batteryLevelReportedObservedAt: MonotonicMilliseconds(9_950),
            batteryLevelEstimated: BatteryLevel(value: 74),
            batteryLevelEstimatedObservedAt: MonotonicMilliseconds(9_900)
        )
        let zero = RideCockpitTelemetryFormatter.horizonBatteryReading(telemetry: zeroAndEstimate, now: now)
        XCTAssertEqual(zero?.percent, 0)
        XCTAssertEqual(zero?.isEstimated, false)
        XCTAssertEqual(zero?.observedAtMs, 9_950)

        let invalidReported = TelemetrySnapshot(
            at: now,
            batteryLevelReported: BatteryLevel(value: 101),
            batteryLevelReportedObservedAt: MonotonicMilliseconds(9_950)
        )
        XCTAssertNil(
            RideCockpitTelemetryFormatter.horizonBatteryReading(telemetry: invalidReported, now: now),
            "Invalid percentages are rejected by Rust rather than clamped into a valid reading"
        )
    }

    func testHorizonBatteryReadingRejectsStaleFutureAndUnavailableSources() {
        let now = MonotonicMilliseconds(10_000)
        let staleAndFuture = TelemetrySnapshot(
            at: now,
            batteryLevelReported: BatteryLevel(value: 81),
            batteryLevelReportedObservedAt: MonotonicMilliseconds(10_001),
            batteryLevelEstimated: BatteryLevel(value: 74),
            batteryLevelEstimatedObservedAt: MonotonicMilliseconds(7_999)
        )
        XCTAssertNil(RideCockpitTelemetryFormatter.horizonBatteryReading(telemetry: staleAndFuture, now: now))

        let missingSourceClocks = TelemetrySnapshot(
            at: now,
            batteryLevelReported: BatteryLevel(value: 81),
            batteryLevelEstimated: BatteryLevel(value: 74)
        )
        XCTAssertNil(
            RideCockpitTelemetryFormatter.horizonBatteryReading(telemetry: missingSourceClocks, now: now),
            "Aggregate telemetry time does not qualify either battery source"
        )
        XCTAssertNil(RideCockpitTelemetryFormatter.horizonBatteryReading(telemetry: nil, now: now))
    }

    func testRangeLearningUsesFreshEstimatedBatteryWhenReportedSourceIsStale() {
        let now = MonotonicMilliseconds(10_000)
        let telemetry = TelemetrySnapshot(
            at: now,
            operatingState: .riding,
            packCapacityWh: 900,
            batteryLevelReported: BatteryLevel(value: 81),
            batteryLevelReportedObservedAt: MonotonicMilliseconds(7_999),
            batteryLevelEstimated: BatteryLevel(value: 74),
            batteryLevelEstimatedObservedAt: MonotonicMilliseconds(9_900),
            chargeMode: .notCharging
        )

        let input = RideCockpitTelemetryFormatter.horizonRangeLearningInput(
            telemetry: telemetry,
            isLive: true,
            isStale: false,
            now: now
        )

        // Preserve both source clocks at the boundary. Rust decides which sample qualifies.
        XCTAssertEqual(input.batteryReported?.percent, 81)
        XCTAssertEqual(input.batteryReported?.observedAtMs, 7_999)
        XCTAssertEqual(input.batteryEstimated?.percent, 74)
        XCTAssertEqual(input.batteryEstimated?.observedAtMs, 9_900)
        let selected = RideCockpitTelemetryFormatter.horizonBatteryReading(telemetry: telemetry, now: now)
        XCTAssertEqual(selected?.percent, 74)
        XCTAssertEqual(selected?.isEstimated, true)
        XCTAssertEqual(selected?.observedAtMs, 9_900)
        XCTAssertTrue(
            RideCockpitTelemetryFormatter.rangeLearningEligible(
                telemetry: telemetry,
                isLive: true,
                isStale: false,
                now: now
            )
        )
        XCTAssertFalse(
            RideCockpitTelemetryFormatter.rangeLearningEligible(
                telemetry: telemetry,
                isLive: true,
                isStale: false,
                now: MonotonicMilliseconds(11_901)
            )
        )
    }

    private func horizonPowerFlowInput(
        powerMilliwatts: Int64? = 900_000,
        powerSource: MobileRiderPowerSourceDto? = MobileRiderPowerSourceDto.reported,
        powerDomain: MobilePowerMeasurementDomainDto = .batteryPack,
        powerObservedAtMs: UInt64? = 9_000,
        batteryCurrent: BatteryCurrent? = BatteryCurrent.currentOut(milliamps: 100),
        batteryCurrentObservedAtMs: UInt64? = 9_000,
        voltageObservedAtMs: UInt64? = 9_000,
        operatingState: RideOperatingState = .riding,
        speedMmPerS: UInt32? = 5_000,
        speedObservedAtMs: UInt64? = 9_000,
        nowMs: UInt64 = 10_000
    ) -> MobileHorizonPowerFlowInputDto {
        MobileHorizonPowerFlowInputDto(
            powerMilliwatts: powerMilliwatts,
            powerSource: powerSource,
            powerDomain: powerDomain,
            powerObservedAtMs: powerObservedAtMs,
            batteryCurrent: batteryCurrent,
            batteryCurrentObservedAtMs: batteryCurrentObservedAtMs,
            voltageObservedAtMs: voltageObservedAtMs,
            operatingState: operatingState,
            speedMmPerS: speedMmPerS,
            speedObservedAtMs: speedObservedAtMs,
            nowMs: nowMs
        )
    }

    func testHorizonPowerFlowRequiresTypedCurrentAndSignedWattageToAgree() {
        // Outgoing battery current with positive battery power is a draw.
        let draw = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerMilliwatts: 1_250_000,
                batteryCurrent: .currentOut(milliamps: 12_500)
            )
        )
        XCTAssertEqual(draw.state, .draw)
        XCTAssertEqual(draw.powerSource, MobileRiderPowerSourceDto.reported)
        XCTAssertEqual(draw.powerMilliwatts, 1_250_000)
        XCTAssertEqual(draw.powerFreshness, .fresh)
        XCTAssertEqual(draw.currentFreshness, .fresh)
        XCTAssertEqual(draw.batteryCurrent, BatteryCurrent.currentOut(milliamps: 12_500))
        XCTAssertEqual(draw.normalizedMagnitudePermille, 500)
        XCTAssertEqual(draw.scaleBasisMilliwatts, 5_000_000)

        // Incoming battery current while riding with negative power is regeneration.
        let regen = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerMilliwatts: -1_250_000,
                batteryCurrent: .currentIn(milliamps: 6_400)
            )
        )
        XCTAssertEqual(regen.state, .regen)
        XCTAssertEqual(regen.powerSource, MobileRiderPowerSourceDto.reported)
        XCTAssertEqual(regen.powerMilliwatts, -1_250_000)
        XCTAssertEqual(regen.powerFreshness, .fresh)
        XCTAssertEqual(regen.currentFreshness, .fresh)
        XCTAssertEqual(regen.normalizedMagnitudePermille, 500)

        let contradictoryDraw = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerMilliwatts: -1_250_000,
                batteryCurrent: .currentOut(milliamps: 12_500)
            )
        )
        XCTAssertEqual(contradictoryDraw.state, .unknownDirection)
        XCTAssertEqual(contradictoryDraw.powerMilliwatts, -1_250_000)
        XCTAssertEqual(contradictoryDraw.normalizedMagnitudePermille, 0)

        let contradictoryRegen = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerMilliwatts: 1_250_000,
                batteryCurrent: .currentIn(milliamps: 6_400)
            )
        )
        XCTAssertEqual(contradictoryRegen.state, .unknownDirection)
        XCTAssertEqual(contradictoryRegen.powerMilliwatts, 1_250_000)
        XCTAssertEqual(contradictoryRegen.normalizedMagnitudePermille, 0)

        for powerMilliwatts in [Int64(900_000), -900_000] {
            let nonzeroPowerWithZeroCurrent = mobileProjectHorizonPowerFlow(
                input: horizonPowerFlowInput(
                    powerMilliwatts: powerMilliwatts,
                    batteryCurrent: .zero
                )
            )
            XCTAssertEqual(nonzeroPowerWithZeroCurrent.state, .unknownDirection)
            XCTAssertEqual(nonzeroPowerWithZeroCurrent.powerMilliwatts, powerMilliwatts)
            XCTAssertEqual(nonzeroPowerWithZeroCurrent.normalizedMagnitudePermille, 0)
        }

        let coasting = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerMilliwatts: 0,
                batteryCurrent: .zero
            )
        )
        XCTAssertEqual(coasting.state, .coasting)
        XCTAssertEqual(coasting.powerSource, MobileRiderPowerSourceDto.reported)
        XCTAssertEqual(coasting.powerFreshness, .fresh)
        XCTAssertEqual(coasting.currentFreshness, .fresh)
        XCTAssertEqual(coasting.normalizedMagnitudePermille, 0)

        // The same incoming current is charging only with a resolved charging state.
        let charging = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerMilliwatts: -640_000,
                batteryCurrent: .currentIn(milliamps: 6_400),
                operatingState: .charging,
                speedMmPerS: 0
            )
        )
        XCTAssertEqual(charging.state, .charging)
        XCTAssertEqual(charging.powerSource, MobileRiderPowerSourceDto.reported)
        XCTAssertEqual(charging.powerFreshness, .fresh)
        XCTAssertEqual(charging.currentFreshness, .fresh)
        XCTAssertEqual(charging.normalizedMagnitudePermille, 0)
    }

    func testHorizonPowerFlowRejectsUnknownStaleAndFutureCurrentAndSpeed() {
        let scalarWithoutDomain = mobileProjectHorizonPowerFlow(
            input: MobileHorizonPowerFlowInputDto(
                powerMilliwatts: 900_000,
                powerSource: .reported,
                powerDomain: .unknown,
                powerObservedAtMs: 9_000,
                batteryCurrent: .currentOut(milliamps: 100),
                batteryCurrentObservedAtMs: 9_000,
                voltageObservedAtMs: 9_000,
                operatingState: .riding,
                speedMmPerS: 5_000,
                speedObservedAtMs: 9_000,
                nowMs: 10_000
            )
        )
        XCTAssertEqual(scalarWithoutDomain.state, .unavailable)
        XCTAssertEqual(scalarWithoutDomain.powerDomain, .unknown)

        for domain in [MobilePowerMeasurementDomainDto.motor, .unknown, .rider] {
            let nonPackReported = mobileProjectHorizonPowerFlow(
                input: horizonPowerFlowInput(powerDomain: domain)
            )
            XCTAssertEqual(nonPackReported.state, .unavailable, "domain=\(domain)")
            XCTAssertEqual(nonPackReported.currentFreshness, .fresh, "domain=\(domain)")
            XCTAssertEqual(nonPackReported.powerDomain, domain)
        }

        let unknown = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerMilliwatts: -500_000,
                batteryCurrent: .unknown(milliamps: 5_000)
            )
        )
        XCTAssertEqual(unknown.state, .unknownDirection)
        XCTAssertEqual(unknown.powerSource, MobileRiderPowerSourceDto.reported)
        XCTAssertEqual(unknown.powerMilliwatts, -500_000)
        XCTAssertEqual(unknown.powerFreshness, .fresh)
        XCTAssertEqual(unknown.currentFreshness, .fresh)
        XCTAssertEqual(unknown.normalizedMagnitudePermille, 0)

        // 4_999 is outside the 5_000 ms freshness window; 10_001 is future-dated.
        for observedAt in [UInt64(4_999), UInt64(10_001)] {
            let rejected = mobileProjectHorizonPowerFlow(
                input: horizonPowerFlowInput(batteryCurrentObservedAtMs: observedAt)
            )
            XCTAssertEqual(rejected.state, .unknownDirection, "observedAt=\(observedAt)")
            XCTAssertEqual(rejected.currentFreshness, .stale, "observedAt=\(observedAt)")
            XCTAssertEqual(rejected.powerFreshness, .fresh, "observedAt=\(observedAt)")
            XCTAssertEqual(rejected.powerMilliwatts, 900_000, "observedAt=\(observedAt)")
            XCTAssertEqual(rejected.normalizedMagnitudePermille, 0, "observedAt=\(observedAt)")
        }

        let missingCurrentClock = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(batteryCurrentObservedAtMs: nil)
        )
        XCTAssertEqual(missingCurrentClock.state, .unknownDirection)
        XCTAssertEqual(missingCurrentClock.currentFreshness, .unavailable)

        // A stale speed value is not used for motion classification; riding state is.
        let staleSpeed = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerMilliwatts: 0,
                batteryCurrent: .zero,
                speedMmPerS: 0,
                speedObservedAtMs: 4_999
            )
        )
        XCTAssertEqual(staleSpeed.state, .coasting)
        XCTAssertEqual(staleSpeed.powerFreshness, .fresh)
        XCTAssertEqual(staleSpeed.currentFreshness, .fresh)

        let futureSpeed = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerMilliwatts: 0,
                batteryCurrent: .zero,
                speedMmPerS: 0,
                speedObservedAtMs: 10_001
            )
        )
        XCTAssertEqual(futureSpeed.state, .coasting)

        let freshStoppedSpeed = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerMilliwatts: 0,
                batteryCurrent: .zero,
                speedMmPerS: 0
            )
        )
        XCTAssertEqual(freshStoppedSpeed.state, .stoppedZero)

        for observedAt in [UInt64(4_999), UInt64(10_001)] {
            let stalePower = mobileProjectHorizonPowerFlow(
                input: horizonPowerFlowInput(powerObservedAtMs: observedAt)
            )
            XCTAssertEqual(stalePower.state, .unavailable, "observedAt=\(observedAt)")
            XCTAssertEqual(stalePower.powerFreshness, .stale, "observedAt=\(observedAt)")
            XCTAssertEqual(
                stalePower.powerSource, MobileRiderPowerSourceDto.reported,
                "observedAt=\(observedAt)")
            XCTAssertNil(stalePower.powerMilliwatts, "observedAt=\(observedAt)")
            XCTAssertEqual(stalePower.powerObservedAtMs, observedAt, "observedAt=\(observedAt)")
        }
    }

    func testHorizonCalculatedPackPowerRequiresFreshIndependentCurrentAndVoltageClocks() {
        let fresh = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerSource: .calculatedPackCurrent,
                powerObservedAtMs: nil,
                batteryCurrentObservedAtMs: 8_000,
                voltageObservedAtMs: 9_500
            )
        )
        XCTAssertEqual(fresh.powerSource, MobileRiderPowerSourceDto.calculatedPackCurrent)
        XCTAssertEqual(fresh.state, .draw)
        XCTAssertEqual(fresh.powerFreshness, .fresh)
        XCTAssertEqual(fresh.currentFreshness, .fresh)
        XCTAssertEqual(fresh.powerMilliwatts, 900_000)
        // Calculated pack power is timestamped by its older dependency.
        XCTAssertEqual(fresh.powerObservedAtMs, 8_000)
        XCTAssertEqual(fresh.batteryCurrentObservedAtMs, 8_000)
        XCTAssertEqual(fresh.voltageObservedAtMs, 9_500)

        // A fresh power clock cannot renew a stale current or voltage dependency.
        for (currentAt, voltageAt) in [(UInt64(4_999), UInt64(9_500)), (UInt64(9_500), UInt64(4_999))] {
            let staleDependency = mobileProjectHorizonPowerFlow(
                input: horizonPowerFlowInput(
                    powerSource: .calculatedPackCurrent,
                    powerObservedAtMs: 9_000,
                    batteryCurrentObservedAtMs: currentAt,
                    voltageObservedAtMs: voltageAt
                )
            )
            XCTAssertEqual(staleDependency.powerSource, MobileRiderPowerSourceDto.calculatedPackCurrent)
            XCTAssertEqual(staleDependency.state, .unavailable)
            XCTAssertEqual(staleDependency.powerFreshness, .stale)
            XCTAssertNil(staleDependency.powerMilliwatts)
            XCTAssertEqual(staleDependency.powerObservedAtMs, 4_999)
            XCTAssertEqual(staleDependency.normalizedMagnitudePermille, 0)
        }

        let futureVoltage = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerSource: .calculatedPackCurrent,
                batteryCurrentObservedAtMs: 9_000,
                voltageObservedAtMs: 10_001
            )
        )
        XCTAssertEqual(futureVoltage.state, .unavailable)
        XCTAssertEqual(futureVoltage.powerFreshness, .stale)
        XCTAssertEqual(futureVoltage.powerObservedAtMs, 9_000)

        let missingVoltageClock = mobileProjectHorizonPowerFlow(
            input: horizonPowerFlowInput(
                powerSource: .calculatedPackCurrent,
                batteryCurrentObservedAtMs: 9_000,
                voltageObservedAtMs: nil
            )
        )
        XCTAssertEqual(missingVoltageClock.powerSource, MobileRiderPowerSourceDto.calculatedPackCurrent)
        XCTAssertEqual(missingVoltageClock.state, .unavailable)
        XCTAssertEqual(missingVoltageClock.powerFreshness, .unavailable)
        XCTAssertEqual(missingVoltageClock.currentFreshness, .fresh)
        XCTAssertNil(missingVoltageClock.powerObservedAtMs)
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

    func testHorizonLearningShowsUnavailableEfficiencyAndLearningRangeSlot() throws {
        let projection = MobileRideEfficiencyProjectionDto(
            status: .learning,
            whPerKmTenths: 277,
            whPerMileTenths: 446,
            estimatedRangeMeters: nil
        )
        let efficiency = RideHorizonCockpitView<EmptyView, EmptyView>.resolveEfficiencyMetric(
            projection: projection,
            isStale: false,
            useMetricUnits: false
        )

        XCTAssertEqual(efficiency.value, "—")
        XCTAssertEqual(efficiency.unit, "")
        XCTAssertEqual(efficiency.accessibilityValue, pevLocalizedText("ride.horizon.unavailable"))

        let range = try XCTUnwrap(
            RideHorizonSummaryMetric.learningRangeMetric(
                decision: .learningEligible,
                isLearning: true
            )
        )
        XCTAssertEqual(range.label, pevLocalizedText("ride.horizon.range"))
        XCTAssertEqual(range.value, pevLocalizedText("ride.horizon.learning"))
        XCTAssertFalse(range.value.hasSuffix("…"))
        XCTAssertEqual(range.unit, "")
    }

    func testOnlyTypedVescTemperatureWarningsOverrideTheRangeSlot() {
        XCTAssertTrue(VescRideWarning.mosfetTemperature.isThermal)
        XCTAssertTrue(VescRideWarning.motorTemperature.isThermal)
        XCTAssertTrue(VescRideWarning.temperaturePushback.isThermal)
        XCTAssertFalse(VescRideWarning.lowVoltage.isThermal)
        XCTAssertFalse(VescRideWarning.dutyPushback.isThermal)
        XCTAssertFalse(VescRideWarning.unknown.isThermal)

        XCTAssertTrue(RideHorizonSummaryMetric.isThermalWarning(.mosfetTemperature))
        XCTAssertTrue(RideHorizonSummaryMetric.isThermalWarning(.motorTemperature))
        XCTAssertTrue(RideHorizonSummaryMetric.isThermalWarning(.temperaturePushback))
        XCTAssertFalse(RideHorizonSummaryMetric.isThermalWarning(.lowVoltage))
        XCTAssertFalse(RideHorizonSummaryMetric.isThermalWarning(.dutyPushback))
        XCTAssertFalse(RideHorizonSummaryMetric.isThermalWarning(nil))
    }

    func testRustHorizonPolicyHelpersCoverConnectionSeverityAndRangeSlotDecisions() throws {
        XCTAssertEqual(
            resolveHorizonConnectionCondition(state: .demo(isLost: false)),
            .live
        )
        XCTAssertEqual(
            resolveHorizonConnectionCondition(state: .demo(isLost: true)),
            .signalLost
        )
        XCTAssertEqual(
            resolveHorizonConnectionCondition(state: .connecting),
            .connecting
        )
        XCTAssertEqual(
            resolveHorizonConnectionCondition(state: .reconnecting),
            .reconnecting
        )
        XCTAssertEqual(
            resolveHorizonConnectionCondition(state: .disconnected),
            .signalLost
        )
        XCTAssertEqual(
            resolveHorizonConnectionCondition(state: .waitingForData),
            .waitingForData
        )
        XCTAssertEqual(
            resolveHorizonConnectionCondition(state: .verifiedTelemetry(isStale: false)),
            .live
        )
        XCTAssertEqual(
            resolveHorizonConnectionCondition(state: .verifiedTelemetry(isStale: true)),
            .dataStale
        )

        XCTAssertEqual(
            RideHorizonStatusState.resolve(
                isStale: false,
                warningTitle: nil,
                headroomPermille: 320,
                trend: .steady,
                alarmThresholdPermille: 200
            ),
            .caution
        )
        XCTAssertEqual(
            RideHorizonStatusState.resolve(
                isStale: false,
                warningTitle: nil,
                headroomPermille: 321,
                trend: .steady,
                alarmThresholdPermille: 200
            ),
            .healthy
        )
        XCTAssertEqual(
            RideHorizonStatusState.resolve(
                isStale: false,
                warningTitle: nil,
                headroomPermille: 600,
                trend: .dipping,
                alarmThresholdPermille: 200
            ),
            .caution
        )

        let learning = MobileHorizonRangeLearningInputDto(
            isLive: true,
            isStale: false,
            operatingState: .riding,
            chargeMode: .notCharging,
            packCapacityWh: 900,
            batteryReported: MobileHorizonBatteryReadingDto(percent: 75, observedAtMs: 10_000),
            batteryEstimated: nil,
            nowMs: 11_000
        )
        let range = RideHorizonSummaryMetric(
            label: "Est. range", value: "~14", unit: "mi", accessibilityValue: "approximately 14 miles"
        )
        let unavailableRange = RideHorizonSummaryMetric(
            label: "Est. range", value: "—", unit: "", accessibilityValue: "unavailable"
        )
        let temperature = RideHorizonSummaryMetric(
            label: "Temperature", value: "41", unit: "°C", accessibilityValue: "41 °C"
        )

        let showDecision = mobileResolveHorizonRangeSlotDecision(
            input: MobileHorizonRangeSlotInputDto(
                showEstimatedRange: true,
                warning: .dutyPushback,
                learning: learning,
                efficiencyStatus: .ready,
                estimatedRangeMeters: 22_531
            )
        )
        XCTAssertEqual(showDecision, .showRange)
        XCTAssertEqual(
            RideHorizonSummaryMetric.rangeSlot(
                range: range, temperature: temperature, showEstimatedRange: true, decision: showDecision
            ),
            range
        )

        let thermalDecision = mobileResolveHorizonRangeSlotDecision(
            input: MobileHorizonRangeSlotInputDto(
                showEstimatedRange: true,
                warning: .temperaturePushback,
                learning: learning,
                efficiencyStatus: .ready,
                estimatedRangeMeters: 22_531
            )
        )
        XCTAssertEqual(thermalDecision, .hideForThermalWarning)
        XCTAssertEqual(
            RideHorizonSummaryMetric.rangeSlot(
                range: range, temperature: temperature, showEstimatedRange: true, decision: thermalDecision
            ),
            temperature
        )
        for warning in [VescRideWarning.motorTemperature, .mosfetTemperature] {
            let thermalLearningDecision = mobileResolveHorizonRangeSlotDecision(
                input: MobileHorizonRangeSlotInputDto(
                    showEstimatedRange: true,
                    warning: RideHorizonSummaryMetric.isThermalWarning(warning) ? .temperaturePushback : nil,
                    learning: learning,
                    efficiencyStatus: .learning,
                    estimatedRangeMeters: nil
                )
            )
            XCTAssertEqual(thermalLearningDecision, .hideForThermalWarning)
        }

        let learningDecision = mobileResolveHorizonRangeSlotDecision(
            input: MobileHorizonRangeSlotInputDto(
                showEstimatedRange: true,
                warning: nil,
                learning: learning,
                efficiencyStatus: .learning,
                estimatedRangeMeters: nil
            )
        )
        XCTAssertEqual(learningDecision, .learningEligible)
        XCTAssertEqual(
            RideHorizonSummaryMetric.rangeSlot(
                range: unavailableRange, temperature: temperature, showEstimatedRange: true, decision: learningDecision
            ),
            unavailableRange
        )
        let learningMetric = try XCTUnwrap(
            RideHorizonSummaryMetric.learningRangeMetric(decision: learningDecision, isLearning: true)
        )
        XCTAssertTrue(learningMetric.value.localizedCaseInsensitiveContains("learning"))
        XCTAssertEqual(learningMetric.unit, "")
        XCTAssertEqual(learningMetric.accessibilityValue, learningMetric.value)
        XCTAssertNil(RideHorizonSummaryMetric.learningRangeMetric(decision: learningDecision, isLearning: false))

        let staleChargingScreen = RideHorizonCockpitView(
            heroSpeed: RideCockpitHeroSpeed(
                valueText: "0.0",
                unitText: "mph",
                captionText: "Speed",
                accessibilityValue: "0.0 mph",
                isUnavailableOrStale: true
            ),
            vehicleKind: .onewheel,
            projection: makeSampleProjection(permille: 1_000, trend: .steady, isStale: true),
            isStale: false,
            warningTitle: nil,
            headroomLabel: "PWM headroom",
            headroomAccessibilityValue: "unavailable",
            batteryPercent: 68,
            isBatteryEstimated: false,
            packVoltageText: "83.9",
            cellSpreadMillivolts: nil,
            tripMetric: RideHorizonSummaryMetric(
                label: "Trip", value: "14.8", unit: "mi", accessibilityValue: "14.8 mi"),
            powerMetric: RideHorizonSummaryMetric(
                label: "Power", value: "—", unit: "", accessibilityValue: "unavailable"),
            temperatureMetric: temperature,
            additionalTiles: [],
            showSessionStrip: false,
            rideDistanceMillimetres: 23_818_000,
            sessionPeaks: MobileRideSessionPeaksDto(
                maxSpeedMmPerS: nil,
                minHeadroomPermille: nil,
                peakPwmPermille: nil,
                startBatteryPercent: nil,
                latestBatteryPercent: nil,
                batteryUsedPercent: nil,
                maxPowerMilliwatts: nil,
                maxTemperatureMillicelsius: nil
            ),
            operatingProjection: MobileHorizonOperatingProjectionDto(
                label: .charging,
                displayText: "Charging",
                isMissing: false,
                isOfflineDesaturated: false,
                isRestoredTransition: false,
                usesChargeHero: true,
                usesChargePanel: true,
                chargeSparkActive: true,
                isMoving: false,
                padGlowEngaged: false
            ),
            chargePowerWattsText: "250 W"
        ) {
            RideHorizonTopBar(title: "Onewheel", statusText: "Telemetry lost")
        }
        .frame(width: 390, height: 844)

        let renderer = ImageRenderer(content: staleChargingScreen)
        renderer.scale = 1
        let image = try XCTUnwrap(renderer.cgImage)
        XCTAssertGreaterThan(image.width, 0)
    }

    func testSecondaryMetricsPreserveTripWhileWithholdingLiveMetricsWhenOperatingMissing() {
        let trip = RideHorizonSummaryMetric(label: "Trip", value: "1.4", unit: "mi", accessibilityValue: "1.4 mi")
        let power = RideHorizonSummaryMetric(label: "Power", value: "520", unit: "W", accessibilityValue: "520 W")
        let efficiency = RideHorizonSummaryMetric(
            label: "Efficiency", value: "28.4", unit: "Wh/mi", accessibilityValue: "28.4 Wh/mi"
        )
        let range = RideHorizonSummaryMetric(
            label: "Est. range", value: "18", unit: "mi", accessibilityValue: "18 mi"
        )

        let balanceMissing = RideHorizonCockpitView<EmptyView, EmptyView>.resolveSecondaryMetrics(
            mode: .balance,
            isOperatingMissing: true,
            tripMetric: trip,
            powerMetric: power,
            efficiencyMetric: efficiency,
            lastMetric: range
        )
        XCTAssertEqual(balanceMissing.map(\.label), ["Trip", "Efficiency", "Est. range"])
        XCTAssertEqual(balanceMissing.map(\.value), ["1.4", "—", "—"])
        XCTAssertEqual(balanceMissing.first?.unit, "mi")

        let driveMissing = RideHorizonCockpitView<EmptyView, EmptyView>.resolveSecondaryMetrics(
            mode: .drive,
            isOperatingMissing: true,
            tripMetric: trip,
            powerMetric: power,
            efficiencyMetric: efficiency,
            lastMetric: range
        )
        XCTAssertEqual(driveMissing.map(\.label), ["Trip", "Efficiency", "Est. range"])
        XCTAssertEqual(driveMissing.map(\.value), ["1.4", "—", "—"])
        XCTAssertEqual(driveMissing.first?.unit, "mi")

        let unknown = RideHorizonCockpitView<EmptyView, EmptyView>.resolveSecondaryMetrics(
            mode: .unavailable,
            isOperatingMissing: false,
            tripMetric: trip,
            powerMetric: power,
            efficiencyMetric: efficiency,
            lastMetric: range
        )
        XCTAssertEqual(unknown, [trip])
    }

    func testStaleHeadroomPreservesDrivePowerAndBatteryAndGatesHeadroomWarningsOnBalance() throws {
        let emptyPeaks = MobileRideSessionPeaksDto(
            maxSpeedMmPerS: nil,
            minHeadroomPermille: nil,
            peakPwmPermille: nil,
            startBatteryPercent: nil,
            latestBatteryPercent: nil,
            batteryUsedPercent: nil,
            maxPowerMilliwatts: nil,
            maxTemperatureMillicelsius: nil
        )
        let trip = RideHorizonSummaryMetric(label: "Trip", value: "2.3", unit: "mi", accessibilityValue: "2.3 mi")
        let power = RideHorizonSummaryMetric(label: "Power", value: "1.42", unit: "kW", accessibilityValue: "1.42 kW")
        let temp = RideHorizonSummaryMetric(label: "Controller", value: "41", unit: "°C", accessibilityValue: "41 °C")
        func makeCockpit(
            vehicleKind: MobileVehicleKindDto,
            isStale: Bool = false,
            projection: MobileHeadroomTraceProjectionDto,
            warningTitle: String? = nil
        ) -> RideHorizonCockpitView<RideHorizonTopBar, EmptyView> {
            RideHorizonCockpitView(
                heroSpeed: RideCockpitHeroSpeed(
                    valueText: "18",
                    unitText: "mph",
                    captionText: "Speed",
                    accessibilityValue: "18 mph"
                ),
                vehicleKind: vehicleKind,
                powerMilliwatts: 1_420_000,
                speedMmPerS: 8_000,
                projection: projection,
                isStale: isStale,
                warningTitle: warningTitle,
                headroomLabel: "Duty headroom",
                headroomAccessibilityValue: "12%",
                batteryPercent: 78,
                isBatteryEstimated: false,
                packVoltageText: "84.0",
                cellSpreadMillivolts: nil,
                tripMetric: trip,
                powerMetric: power,
                temperatureMetric: temp,
                additionalTiles: [],
                showSessionStrip: false,
                rideDistanceMillimetres: 3_700_000,
                sessionPeaks: emptyPeaks
            ) {
                RideHorizonTopBar(title: "Board", statusText: "Riding")
            }
        }

        let staleTrace = makeSampleProjection(permille: 120, trend: .dipping, isStale: true)
        let lowFreshTrace = makeSampleProjection(permille: 120, trend: .dipping, isStale: false)

        // Drive with a stale headroom trace keeps fresh battery and power visible.
        let driveStaleHeadroom = makeCockpit(vehicleKind: .scooter, projection: staleTrace)
        XCTAssertFalse(driveStaleHeadroom.commonStale)
        XCTAssertTrue(driveStaleHeadroom.headroomStale)
        XCTAssertEqual(driveStaleHeadroom.activeBatteryPercent, 78)
        XCTAssertEqual(driveStaleHeadroom.activePowerMilliwatts, 1_420_000)
        XCTAssertNil(driveStaleHeadroom.activeHeadroomPermille)
        XCTAssertEqual(driveStaleHeadroom.statusState, .unavailable)

        let renderer = ImageRenderer(content: driveStaleHeadroom.frame(width: 390, height: 844))
        renderer.scale = 1
        XCTAssertGreaterThan(try XCTUnwrap(renderer.cgImage).width, 0)

        // Drive ignores presentation-derived headroom severity/trend but preserves explicit faults.
        let driveLowHeadroom = makeCockpit(vehicleKind: .eskate, projection: lowFreshTrace)
        XCTAssertNil(driveLowHeadroom.activeHeadroomPermille)
        XCTAssertEqual(driveLowHeadroom.statusState, .unavailable)
        let driveFault = makeCockpit(vehicleKind: .eskate, projection: lowFreshTrace, warningTitle: "Controller hot")
        XCTAssertEqual(driveFault.statusState, .alarm(title: "Controller hot"))

        // Unavailable ignores presentation-derived headroom severity/trend but preserves explicit faults.
        let unknownLowHeadroom = makeCockpit(vehicleKind: .unknown, projection: lowFreshTrace)
        XCTAssertNil(unknownLowHeadroom.activeHeadroomPermille)
        XCTAssertEqual(unknownLowHeadroom.statusState, .unavailable)
        let unknownFault = makeCockpit(vehicleKind: .unknown, projection: staleTrace, warningTitle: "Low voltage")
        XCTAssertEqual(unknownFault.statusState, .alarm(title: "Low voltage"))

        // Balance retains headroom severity when fresh, dims only headroom on stale trace, and clears on common stale.
        let balanceLowHeadroom = makeCockpit(vehicleKind: .onewheel, projection: lowFreshTrace)
        XCTAssertEqual(balanceLowHeadroom.activeHeadroomPermille, 120)
        if case .alarm = balanceLowHeadroom.statusState {
            // Expected headroom alarm in Balance mode.
        } else {
            XCTFail("Expected Balance headroom alarm, got \(balanceLowHeadroom.statusState)")
        }

        let balanceStaleHeadroom = makeCockpit(vehicleKind: .onewheel, projection: staleTrace)
        XCTAssertFalse(balanceStaleHeadroom.commonStale)
        XCTAssertTrue(balanceStaleHeadroom.headroomStale)
        XCTAssertEqual(balanceStaleHeadroom.activeBatteryPercent, 78)
        XCTAssertNil(balanceStaleHeadroom.activeHeadroomPermille)
        XCTAssertEqual(balanceStaleHeadroom.headroomState, .stale)
        XCTAssertEqual(balanceStaleHeadroom.statusState, .unavailable)

        let balanceStaleHeadroomFault = makeCockpit(
            vehicleKind: .onewheel, projection: staleTrace, warningTitle: "Motor hot")
        XCTAssertEqual(balanceStaleHeadroomFault.statusState, .alarm(title: "Motor hot"))

        let balanceCommonStale = makeCockpit(vehicleKind: .onewheel, isStale: true, projection: lowFreshTrace)
        XCTAssertTrue(balanceCommonStale.commonStale)
        XCTAssertNil(balanceCommonStale.activeBatteryPercent)
        XCTAssertNil(balanceCommonStale.activePowerMilliwatts)
        XCTAssertNil(balanceCommonStale.activeHeadroomPermille)
        XCTAssertEqual(balanceCommonStale.statusState, .stale)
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

    func testHorizonPortraitReflowsAndScrollsForLargeDynamicType() {
        let standard = HorizonPortraitLayout(visibleHeight: 722, dynamicTypeSize: .large)
        XCTAssertFalse(standard.usesLargeTextReflow)
        XCTAssertEqual(standard.scenicHeight, 470, accuracy: 0.001)

        let largeText = HorizonPortraitLayout(visibleHeight: 722, dynamicTypeSize: .xxLarge)
        XCTAssertTrue(largeText.usesLargeTextReflow)
        XCTAssertEqual(HorizonPortraitLayout.summaryMetricColumnCount(for: .xxLarge), 2)

        let accessibilityText = HorizonPortraitLayout(visibleHeight: 722, dynamicTypeSize: .accessibility1)
        XCTAssertTrue(accessibilityText.usesLargeTextReflow)
        XCTAssertEqual(HorizonPortraitLayout.summaryMetricColumnCount(for: .accessibility1), 1)
    }

    func testHorizonLargeTextAlignmentAndMetricValueReflow() {
        XCTAssertEqual(HorizonPortraitLayout.primaryTrailingColumnAlignment(for: .large), .trailing)
        XCTAssertEqual(HorizonPortraitLayout.primaryTrailingColumnAlignment(for: .accessibility3), .leading)
        XCTAssertEqual(HorizonPortraitLayout.summaryMetricColumnCount(for: .xxLarge), 2)
        XCTAssertEqual(HorizonPortraitLayout.summaryMetricColumnCount(for: .accessibility3), 1)
        XCTAssertEqual(HorizonPortraitLayout.summaryValueFlow(for: .large), .inline)
        XCTAssertEqual(HorizonPortraitLayout.summaryValueFlow(for: .accessibility3), .stacked)
        XCTAssertEqual(
            HorizonPortraitLayout.primaryLabelRowHeight(
                for: .large,
                scaledLabelSize: 16,
                compact: false
            ),
            22
        )
        XCTAssertGreaterThan(
            HorizonPortraitLayout.primaryLabelRowHeight(
                for: .accessibility3,
                scaledLabelSize: 40,
                compact: false
            ),
            22
        )
        XCTAssertEqual(
            HorizonPortraitLayout.primaryValueRowHeight(
                for: .large,
                scaledValueSize: 51,
                scaledUnitSize: 18,
                includesUnit: true,
                compact: false
            ),
            58
        )
        XCTAssertGreaterThan(
            HorizonPortraitLayout.primaryValueRowHeight(
                for: .accessibility3,
                scaledValueSize: 102,
                scaledUnitSize: 36,
                includesUnit: true,
                compact: false
            ),
            58
        )

        let balanceAlignments = (0..<4).map { index in
            HorizonPortraitLayout.summaryMetricAlignment(mode: .balance, index: index, dynamicTypeSize: .large)
        }
        XCTAssertEqual(balanceAlignments, Array(repeating: .center, count: 4))
        XCTAssertEqual(
            (0..<4).map { index in
                HorizonPortraitLayout.summaryMetricAlignment(
                    mode: .balance,
                    index: index,
                    dynamicTypeSize: .accessibility3
                )
            },
            Array(repeating: .leading, count: 4)
        )

        XCTAssertEqual(
            (0..<3).map { index in
                HorizonPortraitLayout.summaryMetricAlignment(mode: .drive, index: index, dynamicTypeSize: .large)
            },
            [.leading, .center, .trailing]
        )
        XCTAssertEqual(
            (0..<3).map { index in
                HorizonPortraitLayout.summaryMetricAlignment(
                    mode: .drive,
                    index: index,
                    dynamicTypeSize: .accessibility3
                )
            },
            Array(repeating: .leading, count: 3)
        )

        let longEfficiency = RideHorizonSummaryMetric(
            label: "Efficiency",
            value: "12,345.6",
            unit: "Wh per kilometer",
            accessibilityValue: "12,345.6 watt hours per kilometer"
        )
        let longRange = RideHorizonSummaryMetric(
            label: "Est. range",
            value: "≈ 12,345",
            unit: "km",
            accessibilityValue: "Approximately 12,345 kilometers"
        )
        for metric in [longEfficiency, longRange] {
            XCTAssertFalse(metric.value.isEmpty)
            XCTAssertFalse(metric.unit.isEmpty)
            XCTAssertEqual(HorizonPortraitLayout.summaryValueFlow(for: .large), .inline, metric.label)
            XCTAssertEqual(HorizonPortraitLayout.summaryValueFlow(for: .accessibility3), .stacked, metric.label)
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

    func testRideDatabaseDisplayTargetScopingAndAlarmHeadroomBounds() throws {
        let database = try XCTUnwrap(MobileRideMapState.debugDatabase)
        func clearDefaultRow() {
            var connection: OpaquePointer?
            guard sqlite3_open(MobileRideMapState.debugDatabasePath, &connection) == SQLITE_OK else {
                if let connection { sqlite3_close(connection) }
                return
            }
            defer { sqlite3_close(connection) }
            sqlite3_busy_timeout(connection, 5_000)
            sqlite3_exec(
                connection,
                "DELETE FROM ride_display_preferences WHERE device_identity = 'default'",
                nil,
                nil,
                nil
            )
        }
        clearDefaultRow()
        defer { clearDefaultRow() }

        let baseDefaults = mobileDefaultRideDisplayPreferences(vehicleKind: .electricUnicycle)
        for invalidIdentity in ["", "   \n\t ", String(repeating: "a", count: 513)] {
            XCTAssertThrowsError(
                try database.rideDisplayPreferences(
                    deviceIdentity: invalidIdentity,
                    vehicleKind: .electricUnicycle
                )
            ) { error in
                XCTAssertEqual(error as? MobileRideDatabaseError, .StorageFailure)
            }
            XCTAssertThrowsError(
                try database.saveRideDisplayPreferences(
                    deviceIdentity: invalidIdentity,
                    preferences: baseDefaults
                )
            ) { error in
                XCTAssertEqual(error as? MobileRideDatabaseError, .StorageFailure)
            }
        }

        // Clamping bounds: HeadroomPermille::MIN_ALARM (50)..=MAX_ALARM (500).
        let clampCases: [(input: UInt16, expected: UInt16)] = [
            (0, 50),
            (49, 50),
            (50, 50),
            (275, 275),
            (500, 500),
            (501, 500),
            (1_000, 500),
            (UInt16.max, 500),
        ]
        for (inputAlarm, expectedAlarm) in clampCases {
            let deviceID = "clamp-\(inputAlarm)-\(UUID().uuidString)"
            let candidate = MobileRideDisplayPreferencesDto(
                faceStyle: baseDefaults.faceStyle,
                palette: baseDefaults.palette,
                tiles: baseDefaults.tiles,
                showSessionStrip: baseDefaults.showSessionStrip,
                showEstimatedRange: baseDefaults.showEstimatedRange,
                useMetricUnits: baseDefaults.useMetricUnits,
                alarmHeadroomPermille: inputAlarm
            )
            let saved = try database.saveRideDisplayPreferences(
                deviceIdentity: deviceID,
                preferences: candidate
            )
            XCTAssertEqual(saved.alarmHeadroomPermille, expectedAlarm, "input=\(inputAlarm)")
            let reloaded = try database.rideDisplayPreferences(
                deviceIdentity: deviceID,
                vehicleKind: .electricUnicycle
            )
            XCTAssertEqual(reloaded.alarmHeadroomPermille, expectedAlarm, "input=\(inputAlarm)")
        }

        // 512-character trimmed device identity is accepted.
        let maxLengthIdentity = String(repeating: "b", count: 512)
        let savedMaxLength = try database.saveRideDisplayPreferences(
            deviceIdentity: "  \(maxLengthIdentity)  ",
            preferences: baseDefaults
        )
        XCTAssertEqual(
            try database.rideDisplayPreferences(
                deviceIdentity: maxLengthIdentity,
                vehicleKind: .electricUnicycle
            ),
            savedMaxLength
        )

        // "default" target scoping and whitespace trimming.
        let defaultPreferences = MobileRideDisplayPreferencesDto(
            faceStyle: .horizon,
            palette: .graphiteSignal,
            tiles: [.packVoltage, .power],
            showSessionStrip: false,
            showEstimatedRange: false,
            useMetricUnits: true,
            alarmHeadroomPermille: 12
        )
        let savedDefault = try database.saveRideDisplayPreferences(
            deviceIdentity: "  default  ",
            preferences: defaultPreferences
        )
        XCTAssertEqual(savedDefault.alarmHeadroomPermille, 50)
        XCTAssertEqual(savedDefault.palette, .graphiteSignal)
        XCTAssertTrue(savedDefault.useMetricUnits)
        XCTAssertEqual(
            try database.rideDisplayPreferences(
                deviceIdentity: "default",
                vehicleKind: .electricUnicycle
            ),
            savedDefault
        )

        // Unconfigured devices inherit the saved "default" profile regardless of vehicle kind.
        let unseenWheel = "unseen-wheel-\(UUID().uuidString)"
        XCTAssertEqual(
            try database.rideDisplayPreferences(
                deviceIdentity: "  \(unseenWheel)  ",
                vehicleKind: .onewheel
            ),
            savedDefault
        )

        // Per-device override trims whitespace and stays isolated from "default" and other devices.
        let scopedWheel = "wheel-scoped-\(UUID().uuidString)"
        let scopedPreferences = MobileRideDisplayPreferencesDto(
            faceStyle: .horizon,
            palette: .systemAdaptive,
            tiles: [.controllerTemperature],
            showSessionStrip: true,
            showEstimatedRange: true,
            useMetricUnits: false,
            alarmHeadroomPermille: 850
        )
        let savedScoped = try database.saveRideDisplayPreferences(
            deviceIdentity: "  \(scopedWheel)\t",
            preferences: scopedPreferences
        )
        XCTAssertEqual(savedScoped.alarmHeadroomPermille, 500)
        XCTAssertEqual(savedScoped.palette, .systemAdaptive)
        XCTAssertEqual(
            try database.rideDisplayPreferences(
                deviceIdentity: scopedWheel,
                vehicleKind: .electricUnicycle
            ),
            savedScoped
        )
        XCTAssertEqual(
            try database.rideDisplayPreferences(
                deviceIdentity: "  default  ",
                vehicleKind: .electricUnicycle
            ),
            savedDefault
        )
        XCTAssertEqual(
            try database.rideDisplayPreferences(
                deviceIdentity: "other-wheel-\(UUID().uuidString)",
                vehicleKind: .electricUnicycle
            ),
            savedDefault
        )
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
        XCTAssertEqual(pevLocalizedText("ride.horizon.controls"), "Ride controls")
        XCTAssertEqual(pevLocalizedText("ride.horizon.vehicle_type_not_confirmed"), "Vehicle type not confirmed")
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
        XCTAssertEqual(
            RideDisplayPreferencesCatalog.headerSubtitle(vehicleTitle: "Sherman-L"),
            "Sherman-L · Horizon"
        )
        XCTAssertEqual(
            RideDisplayPreferencesCatalog.headerSubtitle(vehicleTitle: "   "),
            "Horizon"
        )
        XCTAssertEqual(
            RideDisplayPreferencesCatalog.headerSubtitle(vehicleTitle: nil),
            "Horizon"
        )
        XCTAssertEqual(
            RideDisplayPreferencesCatalog.previewSpeedText(
                millimetersPerSecond: nil,
                useMetricUnits: false
            ),
            "— mph"
        )
        XCTAssertEqual(
            RideDisplayPreferencesCatalog.previewSpeedText(
                millimetersPerSecond: nil,
                useMetricUnits: true
            ),
            "— km/h"
        )
        XCTAssertEqual(
            RideDisplayPreferencesCatalog.previewSpeedText(
                millimetersPerSecond: 0,
                useMetricUnits: false
            ),
            "0.0 mph"
        )
        XCTAssertEqual(
            RideDisplayPreferencesCatalog.previewSpeedAccessibilityValue(
                millimetersPerSecond: nil,
                useMetricUnits: false
            ),
            "Speed unavailable"
        )
        XCTAssertEqual(RideDisplayPreferencesCatalog.headroomIndicatorPercent(permille: 0), 5)
        XCTAssertEqual(RideDisplayPreferencesCatalog.headroomIndicatorPercent(permille: 49), 5)
        XCTAssertEqual(RideDisplayPreferencesCatalog.headroomIndicatorPercent(permille: 50), 5)
        XCTAssertEqual(RideDisplayPreferencesCatalog.headroomIndicatorPercent(permille: 194), 19)
        XCTAssertEqual(RideDisplayPreferencesCatalog.headroomIndicatorPercent(permille: 195), 20)
        XCTAssertEqual(RideDisplayPreferencesCatalog.headroomIndicatorPercent(permille: 199), 20)
        XCTAssertEqual(RideDisplayPreferencesCatalog.headroomIndicatorPercent(permille: 205), 21)
        XCTAssertEqual(RideDisplayPreferencesCatalog.headroomIndicatorPercent(permille: 495), 50)
        XCTAssertEqual(RideDisplayPreferencesCatalog.headroomIndicatorPercent(permille: 900), 50)
        XCTAssertEqual(
            pevLocalizedText("ride.display.headroom_indicator", Int64(25)),
            "Headroom indicator · 25%"
        )
        XCTAssertEqual(pevLocalizedText("ride.display.preview_ride"), "Preview Ride")
        XCTAssertEqual(pevLocalizedText("ride.display.more_options"), "More display options")
        XCTAssertEqual(
            pevLocalizedText("ride.display.drive_note"),
            "Power flow shows when you draw power, coast or regenerate."
        )
        XCTAssertNotEqual(
            pevLocalizedText("ride.display.unavailable_note"),
            "ride.display.unavailable_note"
        )
        for season in RideDisplayPreferencesCatalog.allSeasons {
            XCTAssertNotEqual(
                RideDisplayPreferencesCatalog.seasonTitle(for: season),
                "ride.display.season.\(season)"
            )
        }
        for skyTime in RideDisplayPreferencesCatalog.allSkyTimes {
            XCTAssertNotEqual(
                RideDisplayPreferencesCatalog.skyTitle(for: skyTime),
                "ride.display.sky.\(skyTime)"
            )
        }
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

    func testRenderHorizonParityAuditFrames() throws {
        struct FrameSpec {
            let name: String
            let size: CGSize
            let title: String
            let statusText: String
            let vehicleKind: MobileVehicleKindDto
            let speed: String
            let speedMmPerS: UInt32?
            let context: String?
            let headroomPermille: UInt16
            let battery: Int?
            let packVoltageMv: Int32
            let packVoltageText: String
            let batteryCurrent: BatteryCurrent
            let powerMw: Int64?
            let tripText: String
            let effWhPerMiTenths: UInt32?
            let rangeMeters: UInt32?
            let footpad: FootpadTelemetry?
            let warning: String?
            let isStale: Bool
            let operatingState: RideOperatingState
            let chargeMode: ChargeMode?
            let operating: MobileHorizonOperatingProjectionDto?
            let chargeWattsText: String?
            var animationTime: TimeInterval = 0
        }

        let emptyPeaks = MobileRideSessionPeaksDto(
            maxSpeedMmPerS: 14_500, minHeadroomPermille: 320, peakPwmPermille: 680,
            startBatteryPercent: 90, latestBatteryPercent: 78, batteryUsedPercent: 12,
            maxPowerMilliwatts: 2_840_000, maxTemperatureMillicelsius: 62_000
        )
        // Reference scale and values match docs/mockups/ride-cockpit/horizon-drive.html (sampleMaxMv = 3300).
        let padLight = FootpadTelemetry(
            state: 0x03, contactState: .both, adc1Milliunits: 660, adc2Milliunits: 660,
            adc1ScaleMaxMilliunits: 3_300, adc2ScaleMaxMilliunits: 3_300
        )
        let padRide = FootpadTelemetry(
            state: 0x03, contactState: .both, adc1Milliunits: 2_880, adc2Milliunits: 1_680,
            adc1ScaleMaxMilliunits: 3_300, adc2ScaleMaxMilliunits: 3_300
        )
        let padFirm = FootpadTelemetry(
            state: 0x03, contactState: .both, adc1Milliunits: 3_130, adc2Milliunits: 3_130,
            adc1ScaleMaxMilliunits: 3_300, adc2ScaleMaxMilliunits: 3_300
        )
        let padDigital = FootpadTelemetry(
            state: 0x03, contactState: .both, adc1Milliunits: nil, adc2Milliunits: nil
        )
        let padClear = FootpadTelemetry(
            state: 0x00, contactState: FootpadContactState.none, adc1Milliunits: 0, adc2Milliunits: 0,
            adc1ScaleMaxMilliunits: 3_300, adc2ScaleMaxMilliunits: 3_300
        )

        let chargeActiveOp = mobileProjectHorizonOperatingState(
            input: MobileHorizonOperatingInputDto(
                condition: .live,
                vehicleKind: .onewheel,
                operatingState: .charging,
                chargeMode: .charging,
                speedMmPerS: 0,
                powerMilliwatts: 0,
                batteryPercent: 68,
                isRefloatPackage: true,
                footpadActive: false
            )
        )
        let chargeFullOp = mobileProjectHorizonOperatingState(
            input: MobileHorizonOperatingInputDto(
                condition: .live,
                vehicleKind: .onewheel,
                operatingState: .charging,
                chargeMode: .charging,
                speedMmPerS: 0,
                powerMilliwatts: 0,
                batteryPercent: 100,
                isRefloatPackage: true,
                footpadActive: false
            )
        )
        let chargeStoppedOp = MobileHorizonOperatingProjectionDto(
            label: .chargingStopped,
            displayText: "Charging stopped",
            isMissing: false,
            isOfflineDesaturated: false,
            isRestoredTransition: false,
            usesChargeHero: false,
            usesChargePanel: true,
            chargeSparkActive: false,
            isMoving: false,
            padGlowEngaged: false
        )
        let staleOp = mobileProjectHorizonOperatingState(
            input: MobileHorizonOperatingInputDto(
                condition: .dataStale,
                vehicleKind: .scooter,
                operatingState: .riding,
                chargeMode: nil,
                speedMmPerS: 8_136,
                powerMilliwatts: 930_000,
                batteryPercent: 62,
                isRefloatPackage: false,
                footpadActive: false
            )
        )
        // Portrait size matches HorizonPortraitLayout.referenceContentHeight (390x722 no-tabs content region).
        let portraitSize = CGSize(width: 390, height: 722)
        let specs: [FrameSpec] = [
            .init(
                name: "ios-vehicle-euc", size: portraitSize, title: "EUC", statusText: "Cruising",
                vehicleKind: .electricUnicycle, speed: "26.4", speedMmPerS: 11_802, context: "Controller 41°C",
                headroomPermille: 580, battery: 78, packVoltageMv: 100_000, packVoltageText: "100.0",
                batteryCurrent: .currentOut(milliamps: 14_200), powerMw: 1_420_000, tripText: "14.8",
                effWhPerMiTenths: 296, rangeMeters: 61_155, footpad: nil, warning: nil, isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil
            ),
            .init(
                name: "ios-vehicle-wheel", size: portraitSize, title: "Onewheel", statusText: "Cruising",
                vehicleKind: .onewheel, speed: "16.8", speedMmPerS: 7_510, context: nil,
                headroomPermille: 430, battery: 65, packVoltageMv: 80_000, packVoltageText: "80.0",
                batteryCurrent: .currentOut(milliamps: 8_500), powerMw: 680_000, tripText: "14.8",
                effWhPerMiTenths: 184, rangeMeters: 22_531, footpad: padRide, warning: nil, isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil
            ),
            .init(
                name: "ios-pressure-light", size: portraitSize, title: "Onewheel", statusText: "Light pressure",
                vehicleKind: .onewheel, speed: "16.8", speedMmPerS: 7_510, context: nil,
                headroomPermille: 430, battery: 65, packVoltageMv: 80_000, packVoltageText: "80.0",
                batteryCurrent: .currentOut(milliamps: 8_500), powerMw: 680_000, tripText: "14.8",
                effWhPerMiTenths: 184, rangeMeters: 22_531, footpad: padLight, warning: nil, isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil
            ),
            .init(
                name: "ios-pressure-firm", size: portraitSize, title: "Onewheel", statusText: "Firm pressure",
                vehicleKind: .onewheel, speed: "16.8", speedMmPerS: 7_510, context: nil,
                headroomPermille: 430, battery: 65, packVoltageMv: 80_000, packVoltageText: "80.0",
                batteryCurrent: .currentOut(milliamps: 8_500), powerMw: 680_000, tripText: "14.8",
                effWhPerMiTenths: 184, rangeMeters: 22_531, footpad: padFirm, warning: nil, isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil
            ),
            .init(
                name: "ios-pads-digital", size: portraitSize, title: "Onewheel", statusText: "Contact only",
                vehicleKind: .onewheel, speed: "16.8", speedMmPerS: 7_510, context: nil,
                headroomPermille: 430, battery: 65, packVoltageMv: 80_000, packVoltageText: "80.0",
                batteryCurrent: .currentOut(milliamps: 8_500), powerMw: 680_000, tripText: "14.8",
                effWhPerMiTenths: 184, rangeMeters: 22_531, footpad: padDigital, warning: nil, isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil
            ),
            .init(
                name: "ios-vehicle-skate", size: portraitSize, title: "Skateboard", statusText: "Riding",
                vehicleKind: .eskate, speed: "21.6", speedMmPerS: 9_656, context: "Remote 86%",
                headroomPermille: 580, battery: 73, packVoltageMv: 50_000, packVoltageText: "50.0",
                batteryCurrent: .currentOut(milliamps: 56_800), powerMw: 2_840_000, tripText: "14.8",
                effWhPerMiTenths: 240, rangeMeters: 28_968, footpad: nil, warning: nil, isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil
            ),
            .init(
                name: "ios-vehicle-scooter-regen", size: portraitSize, title: "Scooter", statusText: "Regen",
                vehicleKind: .scooter, speed: "17.2", speedMmPerS: 7_689, context: "Sport mode",
                headroomPermille: 580, battery: 62, packVoltageMv: 64_000, packVoltageText: "64.0",
                batteryCurrent: .currentIn(milliamps: 10_000), powerMw: -640_000, tripText: "14.8",
                effWhPerMiTenths: 330, rangeMeters: 33_796, footpad: nil, warning: nil, isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil
            ),
            .init(
                name: "ios-vehicle-bike", size: portraitSize, title: "E-bike", statusText: "Riding",
                vehicleKind: .ebike, speed: "15.6", speedMmPerS: 6_974, context: "Assist 2 / 5",
                headroomPermille: 580, battery: 81, packVoltageMv: 50_000, packVoltageText: "50.0",
                batteryCurrent: .currentOut(milliamps: 7_600), powerMw: 380_000, tripText: "14.8",
                effWhPerMiTenths: 140, rangeMeters: 67_592, footpad: nil, warning: nil, isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil
            ),
            .init(
                name: "ios-vehicle-moto", size: portraitSize, title: "E-moto", statusText: "Riding",
                vehicleKind: .emoto, speed: "34.7", speedMmPerS: 15_512, context: "Motor 62°C",
                headroomPermille: 580, battery: 57, packVoltageMv: 100_000, packVoltageText: "100.0",
                batteryCurrent: .currentOut(milliamps: 46_300), powerMw: 4_630_000, tripText: "14.8",
                effWhPerMiTenths: 710, rangeMeters: 49_890, footpad: nil, warning: nil, isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil
            ),
            .init(
                name: "ios-state-charge-full", size: portraitSize, title: "Onewheel", statusText: "Battery full",
                vehicleKind: .onewheel, speed: "0.0", speedMmPerS: 0, context: nil,
                headroomPermille: 1_000, battery: 100, packVoltageMv: 83_900, packVoltageText: "83.9",
                batteryCurrent: .zero, powerMw: 0, tripText: "14.8",
                effWhPerMiTenths: 184, rangeMeters: nil, footpad: padClear, warning: nil, isStale: false,
                operatingState: .charging, chargeMode: .charging, operating: chargeFullOp, chargeWattsText: nil
            ),
            .init(
                name: "ios-state-charge-stopped", size: portraitSize, title: "Onewheel", statusText: "Charging stopped",
                vehicleKind: .onewheel, speed: "0.0", speedMmPerS: 0, context: nil,
                headroomPermille: 1_000, battery: 68, packVoltageMv: 78_500, packVoltageText: "78.5",
                batteryCurrent: .zero, powerMw: 0, tripText: "14.8",
                effWhPerMiTenths: 184, rangeMeters: nil, footpad: padClear, warning: nil, isStale: false,
                operatingState: .parked, chargeMode: .notCharging, operating: chargeStoppedOp, chargeWattsText: nil
            ),
            .init(
                name: "ios-state-warning", size: portraitSize, title: "Onewheel", statusText: "Low headroom",
                vehicleKind: .onewheel, speed: "16.8", speedMmPerS: 7_510, context: nil,
                headroomPermille: 160, battery: 65, packVoltageMv: 80_000, packVoltageText: "80.0",
                batteryCurrent: .currentOut(milliamps: 8_500), powerMw: 680_000, tripText: "14.8",
                effWhPerMiTenths: 184, rangeMeters: 22_531, footpad: padRide, warning: "Low headroom", isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil
            ),
            .init(
                name: "ios-state-stale", size: portraitSize, title: "Scooter", statusText: "Data stale",
                vehicleKind: .scooter, speed: "18.2", speedMmPerS: 8_136, context: nil,
                headroomPermille: 580, battery: 62, packVoltageMv: 64_000, packVoltageText: "64.0",
                batteryCurrent: .currentOut(milliamps: 14_531), powerMw: 930_000, tripText: "14.8",
                effWhPerMiTenths: 330, rangeMeters: nil, footpad: nil, warning: nil, isStale: true,
                operatingState: .riding, chargeMode: nil, operating: staleOp, chargeWattsText: nil
            ),
            .init(
                name: "ios-euc-landscape", size: CGSize(width: 844, height: 390), title: "EUC", statusText: "Cruising",
                vehicleKind: .electricUnicycle, speed: "26.4", speedMmPerS: 11_802, context: "Controller 41°C",
                headroomPermille: 580, battery: 78, packVoltageMv: 100_000, packVoltageText: "100.0",
                batteryCurrent: .currentOut(milliamps: 14_200), powerMw: 1_420_000, tripText: "14.8",
                effWhPerMiTenths: 296, rangeMeters: 61_155, footpad: nil, warning: nil, isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil
            ),
            .init(
                name: "ios-state-charge-spark-t1800", size: portraitSize, title: "Onewheel", statusText: "Charging",
                vehicleKind: .onewheel, speed: "0.0", speedMmPerS: 0, context: nil,
                headroomPermille: 1_000, battery: 68, packVoltageMv: 79_800, packVoltageText: "79.8",
                batteryCurrent: .zero, powerMw: 0, tripText: "14.8",
                effWhPerMiTenths: 184, rangeMeters: nil, footpad: padClear, warning: nil, isStale: false,
                operatingState: .charging, chargeMode: .charging, operating: chargeActiveOp, chargeWattsText: nil,
                animationTime: 1.8
            ),
            .init(
                name: "ios-travel-t3500", size: portraitSize, title: "EUC", statusText: "Cruising",
                vehicleKind: .electricUnicycle, speed: "26.4", speedMmPerS: 11_802, context: "Controller 41°C",
                headroomPermille: 580, battery: 78, packVoltageMv: 100_000, packVoltageText: "100.0",
                batteryCurrent: .currentOut(milliamps: 14_200), powerMw: 1_420_000, tripText: "14.8",
                effWhPerMiTenths: 296, rangeMeters: 61_155, footpad: nil, warning: nil, isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil,
                animationTime: 3.5
            ),
            .init(
                name: "ios-flow-draw-t0510", size: portraitSize, title: "Skateboard", statusText: "Riding",
                vehicleKind: .eskate, speed: "21.6", speedMmPerS: 9_656, context: "Remote 86%",
                headroomPermille: 580, battery: 73, packVoltageMv: 50_000, packVoltageText: "50.0",
                batteryCurrent: .currentOut(milliamps: 56_800), powerMw: 2_840_000, tripText: "14.8",
                effWhPerMiTenths: 240, rangeMeters: 28_968, footpad: nil, warning: nil, isStale: false,
                operatingState: .riding, chargeMode: nil, operating: nil, chargeWattsText: nil,
                animationTime: 0.51
            ),
        ]

        let auditRoot = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../../target/parity-audit").standardizedFileURL
        let auditDir = auditRoot.appendingPathComponent("ios")
        let writeFiles = FileManager.default.fileExists(atPath: auditRoot.path)
        if writeFiles {
            try FileManager.default.createDirectory(at: auditDir, withIntermediateDirectories: true)
        }

        let now = MonotonicMilliseconds(10_000)
        // Older than both the 2s telemetry window and the 5s power-flow window.
        let staleAt = MonotonicMilliseconds(4_000)
        func renderFrame(
            _ spec: FrameSpec,
            animationTime: TimeInterval? = nil,
            operatingOverride: MobileHorizonOperatingProjectionDto? = nil,
            reduceMotion: Bool = false
        ) throws -> CGImage {
            let sampleAt = spec.isStale ? staleAt : now
            let telemetry = TelemetrySnapshot(
                at: sampleAt,
                speed: spec.speedMmPerS.map { Speed(value: Int32($0)) },
                speedObservedAt: spec.speedMmPerS == nil ? nil : sampleAt,
                speedSource: spec.speedMmPerS == nil ? nil : .reported,
                speedQuality: spec.speedMmPerS == nil ? nil : .known,
                operatingState: spec.operatingState,
                voltage: Voltage(value: spec.packVoltageMv),
                batteryCurrent: spec.batteryCurrent,
                batteryCurrentObservedAt: sampleAt,
                voltageObservedAt: sampleAt,
                pwmObservedAt: sampleAt,
                power: spec.powerMw.map { Power(value: $0) },
                powerDomain: .batteryPack,
                powerObservedAt: spec.powerMw == nil ? nil : sampleAt,
                controllerTemperature: Temperature(value: 41_000),
                controllerTemperatureObservedAt: sampleAt,
                controllerTemperatureSource: .reported,
                controllerTemperatureQuality: .known,
                pwm: DutyCycle(permille: 1_000 - Int16(spec.headroomPermille)),
                footpad: spec.footpad,
                footpadContactObservedAt: spec.footpad?.contactState == nil ? nil : sampleAt,
                footpadAdc1ObservedAt: spec.footpad?.adc1Milliunits == nil ? nil : sampleAt,
                footpadAdc2ObservedAt: spec.footpad?.adc2Milliunits == nil ? nil : sampleAt,
                batteryLevelReported: spec.battery.map { BatteryLevel(value: UInt8($0)) },
                batteryLevelReportedObservedAt: spec.battery == nil ? nil : sampleAt,
                chargeMode: spec.chargeMode
            )
            let effProj: MobileRideEfficiencyProjectionDto? = spec.effWhPerMiTenths.map { whMi in
                MobileRideEfficiencyProjectionDto(
                    status: .ready,
                    whPerKmTenths: UInt32((Double(whMi) / 1.609344).rounded()),
                    whPerMileTenths: whMi,
                    estimatedRangeMeters: spec.rangeMeters
                )
            }
            let power = spec.powerMw.map { RideUnits.horizonPowerFlowDisplay(milliwatts: $0) }
            let powerVal = power?.text ?? "—"
            let powerUnit = power?.unitSymbol ?? ""
            let resolvedOperating = operatingOverride ?? spec.operating

            let screen = RideHorizonCockpitView(
                heroSpeed: RideCockpitHeroSpeed(
                    valueText: spec.speed,
                    unitText: "mph",
                    captionText: "Speed",
                    accessibilityValue: "\(spec.speed) mph"
                ),
                vehicleKind: spec.vehicleKind,
                vehicleContext: spec.context,
                powerMilliwatts: spec.powerMw,
                telemetry: telemetry,
                now: now,
                speedMmPerS: spec.speedMmPerS,
                isCharging: resolvedOperating?.usesChargeHero == true,
                efficiencyProjection: effProj,
                rangeLearningEligible: spec.rangeMeters != nil,
                projection: makeSampleProjection(
                    permille: spec.headroomPermille, trend: .steady, isStale: spec.isStale),
                isStale: spec.isStale,
                warningTitle: spec.warning,
                headroomLabel: "PWM headroom",
                headroomAccessibilityValue: "\(spec.headroomPermille / 10)%",
                batteryPercent: spec.battery,
                isBatteryEstimated: false,
                packVoltageText: spec.packVoltageText,
                cellSpreadMillivolts: spec.isStale ? nil : 12,
                tripMetric: RideHorizonSummaryMetric(
                    label: "Trip", value: spec.tripText, unit: "mi", accessibilityValue: "\(spec.tripText) mi"),
                powerMetric: RideHorizonSummaryMetric(
                    label: "Power", value: powerVal, unit: powerUnit, accessibilityValue: "\(powerVal) \(powerUnit)"),
                temperatureMetric: RideHorizonSummaryMetric(
                    label: "Controller", value: "41", unit: "°C", accessibilityValue: "41 °C"),
                additionalTiles: [],
                showSessionStrip: false,
                rideDistanceMillimetres: 23_818_000,
                sessionPeaks: emptyPeaks,
                useMetricUnits: false,
                footpad: spec.footpad,
                showsFootpads: spec.vehicleKind == .onewheel,
                operatingProjection: resolvedOperating,
                chargePowerWattsText: spec.chargeWattsText,
                onOpenReadings: {}
            ) {
                RideHorizonTopBar(
                    title: spec.title,
                    statusText: spec.statusText,
                    onDisconnect: {}
                )
            }
            .environment(
                \.horizonMotionSample,
                HorizonMotionSample(elapsed: animationTime ?? spec.animationTime, reduceMotion: reduceMotion)
            )
            .frame(width: spec.size.width, height: spec.size.height)

            let renderer = ImageRenderer(content: screen)
            renderer.scale = 2
            return try XCTUnwrap(renderer.cgImage)
        }

        func regionDiffers(
            _ a: CGImage, _ b: CGImage, rows: Range<Int>, cols: Range<Int>? = nil, tolerance: Int = 8
        ) throws -> Bool {
            guard a.width == b.width, a.height == b.height, a.bytesPerRow == b.bytesPerRow,
                a.bitsPerPixel == b.bitsPerPixel
            else { return true }
            let aData = try XCTUnwrap(a.dataProvider?.data) as Data
            let bData = try XCTUnwrap(b.dataProvider?.data) as Data
            let bpr = a.bytesPerRow
            let bpp = max(1, a.bitsPerPixel / 8)
            let colRange = cols ?? 0..<a.width
            return aData.withUnsafeBytes { (aBuf: UnsafeRawBufferPointer) in
                bData.withUnsafeBytes { (bBuf: UnsafeRawBufferPointer) in
                    for y in rows {
                        let rowStart = y * bpr
                        let start = rowStart + colRange.lowerBound * bpp
                        let end = min(min(aData.count, bData.count), rowStart + colRange.upperBound * bpp)
                        guard start < end else { continue }
                        for i in start..<end where abs(Int(aBuf[i]) - Int(bBuf[i])) > tolerance {
                            return true
                        }
                    }
                    return false
                }
            }
        }

        var rendered: [String: CGImage] = [:]
        for spec in specs {
            let cgImage = try renderFrame(spec)
            XCTAssertEqual(cgImage.width, Int(spec.size.width) * 2, "Width mismatch for \(spec.name)")
            XCTAssertEqual(cgImage.height, Int(spec.size.height) * 2, "Height mismatch for \(spec.name)")
            rendered[spec.name] = cgImage

            if writeFiles {
                let url = auditDir.appendingPathComponent("\(spec.name).png")
                let dest = try XCTUnwrap(
                    CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)
                )
                CGImageDestinationAddImage(dest, cgImage, nil)
                XCTAssertTrue(CGImageDestinationFinalize(dest))
            }
        }

        let specsByName = Dictionary(uniqueKeysWithValues: specs.map { ($0.name, $0) })
        let chargeSparkSpec = try XCTUnwrap(specsByName["ios-state-charge-spark-t1800"])
        let chargeSparkImg = try XCTUnwrap(rendered[chargeSparkSpec.name])
        let chargeSparkRepeat = try renderFrame(chargeSparkSpec)
        XCTAssertFalse(
            try regionDiffers(chargeSparkImg, chargeSparkRepeat, rows: 0..<chargeSparkImg.height, tolerance: 0),
            "Timed charge spark cockpit frame must be reproducible"
        )
        var chargeSparkOffOp = chargeActiveOp
        chargeSparkOffOp.chargeSparkActive = false
        let chargeSparkOffImg = try renderFrame(chargeSparkSpec, operatingOverride: chargeSparkOffOp)
        XCTAssertTrue(
            try regionDiffers(chargeSparkImg, chargeSparkOffImg, rows: 680..<940),
            "Charge spark must be visible on the road at t=1.8s"
        )
        XCTAssertFalse(
            try regionDiffers(
                try renderFrame(chargeSparkSpec, animationTime: 1.8, reduceMotion: true),
                try renderFrame(chargeSparkSpec, animationTime: 0.0, reduceMotion: true),
                rows: 0..<chargeSparkImg.height,
                tolerance: 0
            ),
            "Reduced motion must freeze cockpit animation even with an injected clock"
        )

        let travelSpec = try XCTUnwrap(specsByName["ios-travel-t3500"])
        let travelImg = try XCTUnwrap(rendered[travelSpec.name])
        let travelRepeat = try renderFrame(travelSpec)
        XCTAssertFalse(
            try regionDiffers(travelImg, travelRepeat, rows: 0..<travelImg.height, tolerance: 0),
            "Timed travel cockpit frame must be reproducible"
        )
        var travelOperating = mobileProjectHorizonOperatingState(
            input: MobileHorizonOperatingInputDto(
                condition: .live, vehicleKind: travelSpec.vehicleKind, operatingState: .riding, chargeMode: nil,
                speedMmPerS: travelSpec.speedMmPerS, powerMilliwatts: travelSpec.powerMw,
                batteryPercent: 78, isRefloatPackage: false, footpadActive: false
            )
        )
        XCTAssertTrue(travelOperating.isMoving)
        let moving = try renderFrame(travelSpec, operatingOverride: travelOperating)
        travelOperating.isMoving = false
        XCTAssertTrue(
            try regionDiffers(
                moving,
                try renderFrame(travelSpec, operatingOverride: travelOperating),
                rows: 680..<940
            ),
            "Road traveler must be visible at t=3.5s while moving"
        )

        let flowSpec = try XCTUnwrap(specsByName["ios-flow-draw-t0510"])
        let flowImg = try XCTUnwrap(rendered[flowSpec.name])
        let flowRepeat = try renderFrame(flowSpec)
        XCTAssertFalse(
            try regionDiffers(flowImg, flowRepeat, rows: 0..<flowImg.height, tolerance: 0),
            "Timed power-flow cockpit frame must be reproducible"
        )
        let flowStartImg = try renderFrame(flowSpec, animationTime: 0.0)
        XCTAssertTrue(
            try regionDiffers(flowImg, flowStartImg, rows: 1120..<1190, cols: 48..<380),
            "Power-flow pulse must differ between t=0.51s and t=0.0s inside the flow track"
        )
        XCTAssertFalse(
            try regionDiffers(
                try renderFrame(flowSpec, animationTime: 0.51, reduceMotion: true),
                try renderFrame(flowSpec, animationTime: 0.0, reduceMotion: true),
                rows: 0..<flowImg.height,
                tolerance: 0
            ),
            "Reduced motion must keep power-flow pulse static across injected timestamps"
        )

        let staleSpec = try XCTUnwrap(specsByName["ios-state-stale"])
        let staleImg = try XCTUnwrap(rendered[staleSpec.name])
        XCTAssertFalse(
            try regionDiffers(
                try renderFrame(staleSpec, animationTime: 1.8),
                try renderFrame(staleSpec, animationTime: 3.5),
                rows: 0..<staleImg.height,
                tolerance: 0
            ),
            "Stale cockpit must remain frozen across injected timestamps"
        )
    }

    func testSpeedHeroAccessibilityValueCombinesUnitAndStatusOnce() {
        XCTAssertEqual(
            RideHorizonCockpitView<EmptyView, EmptyView>.speedHeroAccessibilityValue(
                baseValue: "28.4 mph",
                statusLabel: "Riding"
            ),
            rideAccessibilityValue(["28.4 mph", "Riding"])
        )
        XCTAssertEqual(
            RideHorizonCockpitView<EmptyView, EmptyView>.speedHeroAccessibilityValue(
                baseValue: "28.4 mph",
                statusLabel: nil
            ),
            "28.4 mph"
        )
        XCTAssertEqual(
            RideHorizonCockpitView<EmptyView, EmptyView>.speedHeroAccessibilityValue(
                baseValue: "Signal lost",
                statusLabel: "Signal lost"
            ),
            "Signal lost"
        )
        XCTAssertEqual(
            RideHorizonCockpitView<EmptyView, EmptyView>.speedHeroAccessibilityValue(
                baseValue: "unavailable",
                statusLabel: "Signal lost"
            ),
            rideAccessibilityValue(["unavailable", "Signal lost"])
        )
    }

    func testWarningBadgeAndRestoredPillRenderAcrossChargingDemoHeightAndLargeText() throws {
        let emptyPeaks = MobileRideSessionPeaksDto(
            maxSpeedMmPerS: nil,
            minHeadroomPermille: nil,
            peakPwmPermille: nil,
            startBatteryPercent: nil,
            latestBatteryPercent: nil,
            batteryUsedPercent: nil,
            maxPowerMilliwatts: nil,
            maxTemperatureMillicelsius: nil
        )
        let trip = RideHorizonSummaryMetric(label: "Trip", value: "14.8", unit: "mi", accessibilityValue: "14.8 mi")
        let power = RideHorizonSummaryMetric(label: "Power", value: "—", unit: "", accessibilityValue: "unavailable")
        let temperature = RideHorizonSummaryMetric(
            label: "Controller", value: "41", unit: "°C", accessibilityValue: "41 °C"
        )

        func makeView(
            battery: Int,
            operating: MobileHorizonOperatingProjectionDto,
            warning: String? = nil,
            size: CGSize = CGSize(width: 390, height: 814),
            dynamicType: DynamicTypeSize = .large
        ) -> some View {
            RideHorizonCockpitView(
                heroSpeed: RideCockpitHeroSpeed(
                    valueText: "24.0",
                    unitText: "mph",
                    captionText: "Speed",
                    accessibilityValue: "24.0 mph"
                ),
                vehicleKind: .onewheel,
                projection: makeSampleProjection(permille: 580, trend: .steady, isStale: false),
                isStale: false,
                warningTitle: warning,
                headroomLabel: "PWM headroom",
                headroomAccessibilityValue: "58%",
                batteryPercent: battery,
                isBatteryEstimated: false,
                packVoltageText: battery == 100 ? "83.9" : "78.5",
                cellSpreadMillivolts: nil,
                tripMetric: trip,
                powerMetric: power,
                temperatureMetric: temperature,
                additionalTiles: [],
                showSessionStrip: false,
                rideDistanceMillimetres: 23_818_000,
                sessionPeaks: emptyPeaks,
                showsFootpads: true,
                operatingProjection: operating
            ) {
                RideHorizonTopBar(title: "Onewheel", statusText: operating.displayText)
            }
            .environment(\.dynamicTypeSize, dynamicType)
            .frame(width: size.width, height: size.height)
        }

        let chargingRestored = MobileHorizonOperatingProjectionDto(
            label: .charging,
            displayText: "Charging",
            isMissing: false,
            isOfflineDesaturated: false,
            isRestoredTransition: true,
            usesChargeHero: true,
            usesChargePanel: true,
            chargeSparkActive: true,
            isMoving: false,
            padGlowEngaged: false
        )
        let fullRestored = MobileHorizonOperatingProjectionDto(
            label: .batteryFull,
            displayText: "Battery full",
            isMissing: false,
            isOfflineDesaturated: false,
            isRestoredTransition: true,
            usesChargeHero: true,
            usesChargePanel: true,
            chargeSparkActive: false,
            isMoving: false,
            padGlowEngaged: false
        )
        let riding = MobileHorizonOperatingProjectionDto(
            label: .riding,
            displayText: "Riding",
            isMissing: false,
            isOfflineDesaturated: false,
            isRestoredTransition: false,
            usesChargeHero: false,
            usesChargePanel: false,
            chargeSparkActive: false,
            isMoving: true,
            padGlowEngaged: true
        )

        let cases = [
            makeView(battery: 68, operating: chargingRestored),
            makeView(battery: 100, operating: fullRestored),
            makeView(
                battery: 68,
                operating: riding,
                warning: "Motor hot · 89°C",
                size: CGSize(width: 390, height: 636)
            ),
            makeView(
                battery: 68,
                operating: riding,
                warning: "Motor hot · 89°C",
                size: CGSize(width: 320, height: 480)
            ),
            makeView(
                battery: 68,
                operating: riding,
                warning: "Motor hot · 89°C",
                size: CGSize(width: 390, height: 814),
                dynamicType: .accessibility3
            ),
        ]
        for view in cases {
            let renderer = ImageRenderer(content: view)
            renderer.scale = 1
            let image = try XCTUnwrap(renderer.cgImage)
            XCTAssertGreaterThan(image.width, 0)
            XCTAssertGreaterThan(image.height, 0)
        }

        // Verify the portrait scenic-height threshold keeps short demo-bar viewports in vertical reflow.
        let tinyLayout = HorizonPortraitLayout(visibleHeight: 480, dynamicTypeSize: .large)
        XCTAssertLessThan(tinyLayout.scenicHeight, 320)
        let demoLayout = HorizonPortraitLayout(visibleHeight: 636, dynamicTypeSize: .large)
        XCTAssertGreaterThanOrEqual(demoLayout.scenicHeight, 320)
    }
}
