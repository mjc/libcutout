import CutoutMobile
import CutoutMobileFFI
import SwiftUI
import XCTest

@testable import CutoutApp

#if os(macOS)
    import AppKit
#endif

@MainActor
final class PevScreenThemeTests: XCTestCase {
    func testRideMapSpeedMetricUsesTypedValueOrExplicitUnavailableCopy() {
        XCTAssertEqual(
            RideMapSummaryView.speedText(for: SpeedReadout(millimetersPerSecond: nil)),
            localizedAppText("ride_map.speed_unavailable")
        )
        XCTAssertEqual(
            RideMapSummaryView.speedText(for: SpeedReadout(millimetersPerSecond: 12_070)),
            "27.0 mph"
        )
    }

    func testRideMapVehicleFallbackDoesNotExposePlatformIdentity() {
        XCTAssertEqual(RideMapSummaryView.vehicleLabel(for: nil), "GPS-only ride")
        XCTAssertEqual(RideMapSummaryView.vehicleLabel(for: "corebluetooth-1"), "Vehicle name unavailable")
    }

    func testBmsScreenPresentationUsesTheAppCatalog() {
        XCTAssertEqual(localizedAppText("bms.screen.subtitle"), "CutOut · BMS")
        XCTAssertEqual(localizedAppText("bms.unknown.temperature_sensors"), "sensors")
    }

    func testBmsResistanceUsesTypedUnavailableValue() {
        XCTAssertEqual(BmsGroupSnapshot(index: 0).resistanceMetricValue, .unavailable)
        XCTAssertEqual(
            BmsGroupSnapshot(index: 0, resistance: Resistance(value: 21)).resistanceMetricValue,
            .available(display: "21", accessibility: "21")
        )
    }

    func testVescRideSnapshotUsesTypedDashboardMetricValues() {
        let unavailable = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown
        )
        XCTAssertEqual(unavailable.batteryVoltageMetricValue, .unavailable)

        let voltage = Voltage(value: 81_600)
        let available = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown,
            batteryVoltage: voltage
        )
        let text = RideUnits.voltageText(millivolts: voltage.value)
        XCTAssertEqual(
            available.batteryVoltageMetricValue,
            .available(display: text, accessibility: text)
        )

        let current = PhaseCurrent(value: 71_000)
        let batteryCurrent = BatteryCurrent.currentOut(milliamps: 12_400)
        let angle = Angle(value: -1_800)
        let temperature = Temperature(value: 54_000)
        let dutyCycle = DutyCycle(permille: -450)
        let headroom = BatteryLevel(value: 55)
        let balanceAngle = Angle(value: 500)
        let motorTemperature = Temperature(value: 49_000)
        let footpad = FootpadTelemetry(state: 3, adc1Milliunits: 1_250, adc2Milliunits: 875)
        let metrics = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown,
            dutyCycle: dutyCycle,
            dutyHeadroom: headroom,
            batteryCurrent: batteryCurrent,
            motorCurrent: current,
            boardAngle: angle,
            balanceAngle: balanceAngle,
            controllerTemperature: temperature,
            motorTemperature: motorTemperature,
            footpad: footpad
        )
        let currentText = RideUnits.currentText(milliamps: current.value)
        let angleText = RideUnits.angleText(millidegrees: angle.value)
        let temperatureText = RideUnits.temperatureText(
            millicelsius: temperature.value,
            fractionDigits: 1
        )
        XCTAssertEqual(
            metrics.motorCurrentMetricValue,
            .available(display: currentText, accessibility: currentText)
        )
        let batteryCurrentText = batteryCurrent.displayText
        XCTAssertEqual(
            metrics.batteryCurrentMetricValue,
            .available(display: batteryCurrentText, accessibility: batteryCurrentText)
        )
        XCTAssertEqual(
            metrics.boardAngleMetricValue,
            .available(display: angleText, accessibility: angleText)
        )
        XCTAssertEqual(
            metrics.controllerTemperatureMetricValue,
            .available(display: temperatureText, accessibility: temperatureText)
        )
        let dutyText = RideUnits.percentText(45)
        let headroomText = RideUnits.percentText(headroom.value)
        let balanceText = RideUnits.angleText(millidegrees: balanceAngle.value)
        let motorTemperatureText = RideUnits.temperatureText(
            millicelsius: motorTemperature.value,
            fractionDigits: 1
        )
        XCTAssertEqual(
            metrics.dutyCycleMetricValue,
            .available(display: dutyText, accessibility: dutyText)
        )
        XCTAssertEqual(
            metrics.dutyHeadroomMetricValue,
            .available(display: headroomText, accessibility: headroomText)
        )
        XCTAssertEqual(
            metrics.balanceAngleMetricValue,
            .available(display: balanceText, accessibility: balanceText)
        )
        XCTAssertEqual(
            metrics.motorTemperatureMetricValue,
            .available(display: motorTemperatureText, accessibility: motorTemperatureText)
        )
        XCTAssertEqual(
            metrics.footpadMetricValue,
            .available(display: footpad.stateDisplayText, accessibility: footpad.stateDisplayText)
        )
    }

    func testVescSnapshotOwnsDashboardDetailFacts() {
        let reportedBattery = BatteryLevel(value: 71)
        let estimatedBattery = BatteryLevel(value: 68)
        let current = BatteryCurrent.currentOut(milliamps: 12_400)
        let balance = Angle(value: 500)
        let motorTemperature = Temperature(value: 49_000)

        let detailed = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown,
            batteryLevelReported: reportedBattery,
            batteryLevelEstimated: estimatedBattery,
            batteryCurrent: current,
            powerFlow: .discharge,
            motorCurrent: PhaseCurrent(value: 71_000),
            boardAngle: Angle(value: -1_800),
            balanceAngle: balance,
            motorTemperature: motorTemperature
        )
        let missing = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown
        )

        XCTAssertEqual(detailed.batteryDetail, .reported(level: reportedBattery, current: current))
        XCTAssertEqual(detailed.motorCurrentDetail, .available(powerFlow: .discharge))
        XCTAssertEqual(
            detailed.boardAngleDetail,
            .available(orientation: .noseDown, balanceAngle: balance)
        )
        XCTAssertEqual(detailed.controllerTemperatureDetail, .available(motorTemperature: motorTemperature))
        XCTAssertEqual(missing.batteryDetail, .unavailable(current: nil))
        XCTAssertEqual(missing.motorCurrentDetail, .unavailable)
        XCTAssertEqual(missing.boardAngleDetail, .unavailable)
        XCTAssertEqual(missing.controllerTemperatureDetail, .unavailable)
    }

    func testVescRideSnapshotOwnsTheStrictStaleTelemetryBoundary() {
        let snapshot = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown,
            lastUpdate: MonotonicMilliseconds(1_000)
        )

        XCTAssertNil(
            snapshot.staleTelemetryElapsed(
                at: MonotonicMilliseconds(2_999),
                staleAfter: MonotonicMilliseconds(2_000)
            )
        )
        XCTAssertNil(
            snapshot.staleTelemetryElapsed(
                at: MonotonicMilliseconds(3_000),
                staleAfter: MonotonicMilliseconds(2_000)
            )
        )
        XCTAssertEqual(
            snapshot.staleTelemetryElapsed(
                at: MonotonicMilliseconds(3_001),
                staleAfter: MonotonicMilliseconds(2_000)
            ),
            MonotonicMilliseconds(2_001)
        )
    }

    func testVescRideSnapshotOwnsDashboardSupportPriority() {
        let snapshot = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown,
            dutyHeadroom: BatteryLevel(value: 75),
            lastUpdate: MonotonicMilliseconds(1_000)
        )

        XCTAssertEqual(
            VescRideSnapshot.dashboardSupport(
                for: snapshot,
                phase: .live,
                at: MonotonicMilliseconds(3_001),
                staleAfter: MonotonicMilliseconds(2_000)
            ),
            .telemetryStale(elapsed: MonotonicMilliseconds(2_001))
        )
        XCTAssertEqual(
            VescRideSnapshot.dashboardSupport(
                for: snapshot,
                phase: .live,
                at: MonotonicMilliseconds(3_000),
                staleAfter: MonotonicMilliseconds(2_000)
            ),
            .dutyHeadroom(
                metricValue: .available(display: "75%", accessibility: "75%"),
                progress: 0.75
            )
        )
        XCTAssertEqual(
            VescRideSnapshot.dashboardSupport(
                for: nil,
                phase: .live,
                at: MonotonicMilliseconds(3_000),
                staleAfter: MonotonicMilliseconds(2_000)
            ),
            .telemetryPending
        )
        XCTAssertEqual(
            VescRideSnapshot.dashboardSupport(
                for: nil,
                phase: .starting,
                at: MonotonicMilliseconds(3_000),
                staleAfter: MonotonicMilliseconds(2_000)
            ),
            .none
        )
    }

    func testEucRideStateOwnsTheStrictStaleTelemetryBoundary() {
        let state = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(lastUpdate: MonotonicMilliseconds(1_000))
        )

        XCTAssertEqual(
            state.updateAge(
                at: MonotonicMilliseconds(2_999),
                staleAfter: RideTelemetryFreshnessPolicy.staleAfter
            ).freshness,
            .fresh
        )
        XCTAssertEqual(
            state.updateAge(
                at: MonotonicMilliseconds(3_000),
                staleAfter: RideTelemetryFreshnessPolicy.staleAfter
            ).freshness,
            .fresh
        )
        XCTAssertEqual(
            state.updateAge(
                at: MonotonicMilliseconds(3_001),
                staleAfter: RideTelemetryFreshnessPolicy.staleAfter
            ).freshness,
            .stale
        )
    }

    func testEucHeroKeepsOperatingStatusWhenTelemetryAges() {
        let state = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(1_000),
                    operatingState: .riding
                )
            )
        )
        let view = EucRideScreenView(
            rideState: state,
            rideTitle: "EUC",
            now: MonotonicMilliseconds(3_001),
            captureStatusText: nil,
            connectionStatusText: "Connected",
            phoneLocationReadback: PhoneLocationReadback(
                snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
            )
        )

        XCTAssertEqual(view.phaseText, "Riding")
        XCTAssertEqual(view.statusTone, PevDashboardStatusPillTone.eucRide)
    }

    func testEucRideAppPresentationUsesTheAppCatalog() {
        XCTAssertEqual(PevScreenCatalog.live.screen(id: .eucRide)?.title, "EUC ride")
        XCTAssertEqual(localizedAppText("euc.ride.connecting"), "Connecting")
        XCTAssertEqual(localizedAppText("euc.ride.untitled"), "EUC")
        XCTAssertEqual(localizedAppText("euc.metric.gps_speed"), "GPS speed")
        XCTAssertEqual(localizedAppText("euc.speed.caption"), "speed")
    }

    func testEucGpsTileKeepsUnavailableSeparateFromValidZero() {
        let unavailable = PhoneLocationReadback(
            snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
        )
        XCTAssertEqual(unavailable.speedMetricValue, .unavailable)
        XCTAssertEqual(eucGpsSpeedTile(from: unavailable, at: MonotonicMilliseconds(0)).metricValue, .unavailable)
        XCTAssertEqual(eucGpsSpeedTile(from: unavailable, at: MonotonicMilliseconds(0)).unit, "")

        let zero = PhoneLocationReadback(
            snapshot: MobilePhoneLocationSnapshotDto(
                latestSample: nil,
                gpsSpeed: SpeedReading(
                    value: Speed(value: 0),
                    source: .reported,
                    quality: .known,
                    verification: .unverified
                )
            )
        )
        let tile = eucGpsSpeedTile(from: zero, at: MonotonicMilliseconds(0))
        let value = RideUnits.speedText(millimetersPerSecond: 0)
        XCTAssertEqual(
            zero.speedMetricValue,
            .available(display: value, accessibility: value)
        )
        XCTAssertEqual(tile.metricValue, .available(display: value, accessibility: value))
        XCTAssertEqual(tile.unit, RideUnits.speedUnit)
    }

    func testVescDebugPresentationUsesTheAppCatalog() {
        XCTAssertEqual(localizedAppText("vesc.debug.section"), "VESC debug")
        XCTAssertEqual(localizedAppText("vesc.debug.title"), "VESC Debug")
        XCTAssertEqual(localizedAppText("vesc.debug.metric.duty"), "duty")
        XCTAssertEqual(localizedAppText("vesc.debug.detail.motor_duty"), "motor duty cycle")
        XCTAssertEqual(localizedAppText("vesc.debug.metric.headroom"), "headroom")
        XCTAssertEqual(localizedAppText("vesc.debug.detail.remaining_duty"), "remaining duty")
        XCTAssertEqual(localizedAppText("vesc.debug.metric.board"), "board")
        XCTAssertEqual(localizedAppText("vesc.debug.detail.balance", "0.5"), "balance 0.5°")
        XCTAssertEqual(localizedAppText("vesc.debug.metric.controller"), "controller")
        XCTAssertEqual(localizedAppText("vesc.debug.detail.motor_temperature", "49.0"), "motor 49.0 °C")
        XCTAssertEqual(localizedAppText("vesc.debug.row.session"), "Session")
        XCTAssertEqual(localizedAppText("vesc.debug.row.protocol"), "Protocol")
        XCTAssertEqual(localizedAppText("vesc.debug.row.state"), "State")
        XCTAssertEqual(localizedAppText("vesc.debug.row.notifications"), "Notifications")
        XCTAssertEqual(localizedAppText("vesc.debug.row.pack_voltage"), "Pack voltage")
        XCTAssertEqual(localizedAppText("vesc.debug.row.battery_current"), "Battery current")
        XCTAssertEqual(localizedAppText("vesc.debug.row.motor_current"), "Motor current")
        XCTAssertEqual(localizedAppText("vesc.debug.row.footpad"), "Footpad")
        XCTAssertEqual(localizedAppText("vesc.debug.value.voltage", "54.3"), "54.3 V")
        XCTAssertEqual(localizedAppText("vesc.debug.value.current", "12.4"), "12.4 A")
    }

    func testVescDebugUsesTypedUnavailableMetricValues() {
        let snapshot = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown
        )

        let tiles = vescDebugTiles(snapshot)

        XCTAssertEqual(
            tiles.map(\.metricValue),
            [.unavailable, .unavailable, .unavailable, .unavailable]
        )
        XCTAssertEqual(
            tiles[2].detail,
            localizedAppText("vesc.debug.detail.balance", "unavailable")
        )
        XCTAssertEqual(
            tiles[3].detail,
            localizedAppText("vesc.debug.detail.motor_temperature", "unavailable")
        )
    }

    func testVescDebugTilesForwardSnapshotMetricValues() {
        let snapshot = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown,
            dutyCycle: DutyCycle(permille: 450),
            dutyHeadroom: BatteryLevel(value: 55),
            boardAngle: Angle(value: -1_800),
            balanceAngle: Angle(value: 500),
            controllerTemperature: Temperature(value: 54_000),
            motorTemperature: Temperature(value: 49_000)
        )

        XCTAssertEqual(
            vescDebugTiles(snapshot).map(\.metricValue),
            [
                snapshot.dutyCycleMetricValue,
                snapshot.dutyHeadroomMetricValue,
                snapshot.boardAngleMetricValue,
                snapshot.controllerTemperatureMetricValue,
            ]
        )
    }

    func testVescDebugRowsUseTypedUnavailableMetricValues() {
        let snapshot = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown
        )

        let rows = vescDebugRows(snapshot, phase: .live, notificationCount: 0)

        XCTAssertEqual(
            rows.prefix(4).map(\.metricValue),
            [
                .status(display: "Live", accessibility: "Live"),
                .status(display: "VESC", accessibility: "VESC"),
                .status(display: "Unknown", accessibility: "Unknown"),
                .status(display: "0", accessibility: "0"),
            ]
        )
        XCTAssertEqual(
            vescDebugRows(snapshot, phase: .live, notificationCount: 12_345)[3].metricValue,
            .status(display: "12,345", accessibility: "12,345")
        )
        XCTAssertEqual(
            rows.suffix(4).map(\.metricValue),
            [.unavailable, .unavailable, .unavailable, .unavailable]
        )
        XCTAssertEqual(rows.suffix(4).map(\.accessibilityValueText), Array(repeating: "unavailable", count: 4))
    }

    func testLiveDashboardRendersRustSelectedMetricsInDescriptorOrder() {
        let telemetry = TelemetrySnapshot()
        let state = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(telemetry: telemetry)
        )

        XCTAssertEqual(
            liveDashboardTiles(from: state, telemetry: telemetry).map(\.kind),
            [.batteryLevel, .packVoltage, .power, .thermal]
        )
        XCTAssertEqual(liveSafetyBars(for: state).map(\.id), [.pwmHeadroom])
    }

    func testLiveDashboardPreservesZeroAndIncludesOnlyProducedOptionalMetrics() {
        let telemetry = TelemetrySnapshot(
            operatingState: .riding,
            voltage: Voltage(value: 60_000),
            batteryCurrent: BatteryCurrent.zero,
            power: Power(value: 0),
            pwm: DutyCycle(permille: 1_000),
            limpHomeRange: Distance(value: 22_852_500)
        )
        let state = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(telemetry: telemetry)
        )
        let tiles = liveDashboardTiles(from: state, telemetry: telemetry)

        XCTAssertEqual(
            tiles.map(\.kind),
            [
                .batteryLevel, .packVoltage, .power, .thermal, .limpHomeRange,
            ])
        XCTAssertEqual(
            tiles.first { $0.kind == .power }?.metricValue,
            .available(display: "0.00", accessibility: "0.00")
        )
        XCTAssertEqual(
            liveSafetyBars(for: state).first?.metricValue,
            .available(display: "0%", accessibility: "0%")
        )
    }

    func testRideTilesDoNotDisplayInternalDiagnosticsOrDuplicateUnavailableDetails() {
        for telemetry in [
            TelemetrySnapshot(),
            TelemetrySnapshot(
                voltage: Voltage(value: 98_300),
                batteryCurrent: BatteryCurrent.currentIn(milliamps: 1_220),
                powerFlow: .unknown
            ),
        ] {
            let state = EucRideScreenState(
                phase: .live,
                displayState: RideDisplayState(telemetry: telemetry)
            )
            let tiles = liveDashboardTiles(from: state, telemetry: telemetry)
            XCTAssertTrue(tiles.allSatisfy { $0.detail.isEmpty }, "\(tiles.map(\.detail))")
            XCTAssertEqual(tiles.first { $0.kind == .thermal }?.metricValue, .unavailable)
            XCTAssertNil(tiles.first { $0.kind == .chargeEstimate })
            if telemetry.voltage != nil {
                XCTAssertEqual(
                    tiles.first { $0.kind == .power }?.metricValue,
                    .available(display: "-0.12", accessibility: "-0.12")
                )
                XCTAssertEqual(telemetry.powerFlow, .unknown)
            }
        }
    }

    func testRideBatteryUsesTheProducedEstimateAndPrefersReportedZero() throws {
        let readings: [BatteryLevel?] = [nil, BatteryLevel(value: 0)]
        for reported in readings {
            let telemetry = TelemetrySnapshot(
                batteryLevelReported: reported,
                batteryLevelEstimated: BatteryLevel(value: 62)
            )
            let state = EucRideScreenState(phase: .live, displayState: RideDisplayState(telemetry: telemetry))
            let tile = try XCTUnwrap(liveDashboardTiles(from: state, telemetry: telemetry).first)
            XCTAssertEqual(tile.kind, .batteryLevel)
            XCTAssertEqual(tile.label, "Battery")
            XCTAssertEqual(tile.value, reported == nil ? "62" : "0")
            XCTAssertEqual(tile.unit, "%")
            XCTAssertEqual(tile.detail, "")
        }
    }

    func testRideSafetyWarningsUseTheStatusPill() {
        for (pwm, now, expectedStatus) in [
            (500, UInt64(1_000), "Riding"), (990, 1_000, "Reduce acceleration"), (500, 4_000, "Riding"),
        ] {
            let telemetry = TelemetrySnapshot(
                at: MonotonicMilliseconds(1_000),
                speed: Speed(value: 5_000),
                operatingState: .riding,
                pwm: DutyCycle(permille: Int16(pwm))
            )
            let view = EucRideScreenView(
                rideState: EucRideScreenState(phase: .live, displayState: RideDisplayState(telemetry: telemetry)),
                rideTitle: "Begode Falcon",
                now: MonotonicMilliseconds(now),
                captureStatusText: nil,
                connectionStatusText: "Connected",
                phoneLocationReadback: PhoneLocationReadback(
                    snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
                )
            )
            XCTAssertEqual(view.phaseText, expectedStatus)
        }
    }

    func testRideHeaderDistinguishesStationaryAndParkedAndPreservesWarningPriority() {
        for (state, pwm, expected) in [
            (RideOperatingState.standing, Int16(500), "Stationary"),
            (.parked, 500, "Parked"), (.unknown, 500, "Connected"),
            (.standing, 990, "Reduce acceleration"), (.charging, 990, "Charging"),
        ] {
            let telemetry = TelemetrySnapshot(
                at: MonotonicMilliseconds(1_000), speed: Speed(value: 0),
                operatingState: state, pwm: DutyCycle(permille: pwm))
            let view = EucRideScreenView(
                rideState: EucRideScreenState(phase: .live, displayState: RideDisplayState(telemetry: telemetry)),
                rideTitle: "NOSFET Aero", now: MonotonicMilliseconds(1_000),
                captureStatusText: nil, connectionStatusText: "Connected",
                phoneLocationReadback: PhoneLocationReadback(
                    snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)))
            XCTAssertEqual(view.phaseText, expected)
        }
    }

    func testRideOnlyOffersTimeToFullWhileCharging() {
        for operatingState in [RideOperatingState.riding, .parked, .standing, .unknown, .charging] {
            let telemetry = TelemetrySnapshot(operatingState: operatingState)
            let state = EucRideScreenState(phase: .live, displayState: RideDisplayState(telemetry: telemetry))
            let tile = liveDashboardTiles(from: state, telemetry: telemetry).first { $0.kind == .chargeEstimate }
            XCTAssertEqual(tile != nil, operatingState == .charging)
            if let tile {
                XCTAssertEqual(tile.label, "Charging")
                XCTAssertTrue(tile.detail.isEmpty)
            }
        }
    }

    func testTelemetrySnapshotUsesTypedLiveVoltageAndThermalMetrics() {
        let unavailable = TelemetrySnapshot()
        XCTAssertEqual(unavailable.packVoltageMetricValue, .unavailable)
        XCTAssertEqual(unavailable.thermalMetricValue, .unavailable)

        let snapshot = TelemetrySnapshot(
            voltage: Voltage(value: 62_800),
            controllerTemperature: Temperature(value: 42_000),
            motorTemperature: Temperature(value: 54_000)
        )
        let voltageText = RideUnits.voltageText(millivolts: 62_800, fractionDigits: 1)
        let thermalText = RideUnits.temperatureText(millicelsius: 54_000, fractionDigits: 0)
        XCTAssertEqual(
            snapshot.packVoltageMetricValue,
            .available(display: voltageText, accessibility: voltageText)
        )
        XCTAssertEqual(
            snapshot.thermalMetricValue,
            .available(display: thermalText, accessibility: thermalText)
        )
    }

    func testTelemetrySnapshotPowerPresentationOwnsSourceAndValidZeroRule() {
        XCTAssertEqual(TelemetrySnapshot().powerPresentation, .unavailable)

        let derived = TelemetrySnapshot(
            voltage: Voltage(value: 60_000),
            batteryCurrent: BatteryCurrent.currentOut(milliamps: 10_000),
            power: Power(value: 900_000)
        )
        let derivedPower = Power(value: 600_000)
        let derivedText = RideUnits.powerText(milliwatts: derivedPower.value, fractionDigits: 2)
        XCTAssertEqual(derived.powerPresentation, .calculatedPackCurrent(derivedPower))
        XCTAssertEqual(
            derived.powerPresentation.metricValue,
            .available(display: derivedText, accessibility: derivedText)
        )

        let reportedZero = TelemetrySnapshot(
            voltage: Voltage(value: 60_000),
            batteryCurrent: BatteryCurrent.zero,
            power: Power(value: 0)
        )
        let zeroText = RideUnits.powerText(milliwatts: 0, fractionDigits: 2)
        XCTAssertEqual(reportedZero.powerPresentation, .calculatedPackCurrent(Power(value: 0)))
        XCTAssertEqual(
            reportedZero.powerPresentation.metricValue,
            .available(display: zeroText, accessibility: zeroText)
        )
    }

    func testEucRideStateOwnsLimpHomeRangeMetricValue() {
        let unavailable = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState()
        )
        XCTAssertEqual(unavailable.limpHomeRangeMetricValue, .unavailable)
        XCTAssertNil(
            liveDashboardTiles(from: unavailable, telemetry: TelemetrySnapshot())
                .first { $0.kind == .limpHomeRange }
        )

        let range = Distance(value: 22_852_500)
        let telemetry = TelemetrySnapshot(limpHomeRange: range)
        let state = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(telemetry: telemetry)
        )
        let text = RideUnits.distanceText(
            millimetres: range.value,
            unit: RideUnits.distanceUnit(forSpeedUnit: state.speedUnit),
            fractionDigits: 1
        )
        XCTAssertEqual(
            state.limpHomeRangeMetricValue,
            .available(display: text, accessibility: text)
        )
        XCTAssertEqual(
            liveDashboardTiles(from: state, telemetry: telemetry).first { $0.kind == .limpHomeRange }?.metricValue,
            state.limpHomeRangeMetricValue
        )
    }

    func testEucSafetyBarsKeepUnavailableProgressDistinctFromValidZero() {
        let unavailable = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(telemetry: TelemetrySnapshot())
        )
        let unavailableBars = liveSafetyBars(for: unavailable)
        XCTAssertEqual(unavailableBars.map(\.id), [.pwmHeadroom])
        XCTAssertEqual(unavailableBars.first?.metricValue, .unavailable)
        XCTAssertNil(unavailableBars.first?.progress)

        let zeroHeadroom = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(
                telemetry: TelemetrySnapshot(
                    operatingState: .riding,
                    pwm: DutyCycle(permille: 1_000)
                )
            )
        )
        let headroom = try? XCTUnwrap(liveSafetyBars(for: zeroHeadroom).first)
        XCTAssertEqual(headroom?.metricValue, .available(display: "0%", accessibility: "0%"))
        XCTAssertEqual(headroom?.progress, 0)
    }

    func testBmsNoDataWarningUsesLocaleAwareAccessibilityList() {
        let card = BmsNoDataWarningCard(
            snapshot: BmsSnapshot(
                availability: .unavailable,
                topology: BmsTopology(
                    layoutLabel: "test",
                    seriesGroupCount: nil,
                    parallelCount: nil,
                    packCount: 0,
                    bmsCount: 0,
                    confidence: .unverified
                )
            )
        )

        XCTAssertEqual(
            card.accessibilityValueText,
            "Cell balance data unavailable. and Battery temperature and fault data unavailable."
        )
    }

    func testVescDebugEnumValuesUseTheAppCatalog() {
        XCTAssertEqual(vescDebugProtocolText(.absent), "VESC")

        let snapshot = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown,
            operatingState: .riding
        )
        XCTAssertEqual(vescOperatingStateText(snapshot), "Riding")
    }

    func testVescRideSubtitleUsesTheSharedLocalizedOperatingState() {
        let snapshot = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown,
            operatingState: .charging
        )

        XCTAssertEqual(vescRideSubtitle(snapshot), "Charging")

        for (mode, expected) in [
            (VescRideOperatingMode.darkride, "Darkride"),
            (.handtest, "Hand test"),
            (.flywheel, "Flywheel test"),
        ] {
            XCTAssertEqual(
                vescRideSubtitle(
                    VescRideSnapshot(
                        title: "VESC",
                        vehicleKind: .onewheel,
                        application: .refloat,
                        controllerState: .unknown,
                        operatingState: .riding,
                        operatingMode: mode
                    )),
                expected
            )
        }
    }

    func testVescUnknownStateSubtitleUsesTheAppCatalog() {
        let vehicleKinds: [(VehicleKind, String)] = [
            (.onewheel, "Float"),
            (.ebike, "Bike"),
            (.eskate, "Skateboard"),
            (.electricUnicycle, "EUC"),
            (.unknown, "VESC"),
        ]
        for (vehicleKind, expected) in vehicleKinds {
            XCTAssertEqual(vescVehicleKindText(vehicleKind), expected)
        }

        let snapshot = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown
        )

        XCTAssertEqual(localizedAppText("vesc.vehicle.float"), "Float")
        XCTAssertEqual(vescRideSubtitle(snapshot), localizedAppText("vesc.vehicle.float"))
    }

    func testVescFootpadPresentationUsesTheAppCatalog() {
        XCTAssertEqual(localizedAppText("vesc.footpad.left"), "LEFT / ADC1")
        XCTAssertEqual(localizedAppText("vesc.footpad.right"), "RIGHT / ADC2")
    }

    func testRideHeroReadoutSharesExplicitAvailabilitySemantics() {
        let unavailable = RideHeroReadout.unavailable(
            freshness: .stale,
            severity: .caution
        )
        XCTAssertNil(unavailable.displayValue)
        XCTAssertNil(unavailable.displayUnit)
        XCTAssertEqual(
            unavailable.accessibilityValue,
            "unavailable, vehicle telemetry, stale, caution"
        )
        XCTAssertFalse(unavailable.isAvailable)

        let available = RideHeroReadout.available(
            value: "19",
            unit: "mph",
            freshness: .fresh,
            severity: .nominal
        )
        XCTAssertEqual(available.displayValue, "19")
        XCTAssertEqual(available.displayUnit, "mph")
        XCTAssertEqual(
            available.accessibilityValue,
            "19, mph, available, vehicle telemetry, fresh, nominal"
        )
        XCTAssertTrue(available.isAvailable)
    }

    func testRideHeroReadoutDoesNotInventEucSpeedAvailability() {
        let state = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(
                telemetry: TelemetrySnapshot(at: MonotonicMilliseconds(1_000))
            )
        )

        let readout = RideHeroReadout.euc(
            state: state,
            now: MonotonicMilliseconds(1_500)
        )

        XCTAssertFalse(readout.isAvailable)
        XCTAssertEqual(
            readout.accessibilityValue,
            "unavailable, vehicle telemetry, fresh, caution"
        )
    }

    func testRideHeroReadoutDerivesVescFreshnessAndSeverityFromSnapshot() {
        let snapshot = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .refloat,
            controllerState: .unknown,
            warning: .dutyPushback,
            boardSpeed: Speed(value: 19_000),
            lastUpdate: MonotonicMilliseconds(1_000)
        )

        let readout = RideHeroReadout.vesc(
            snapshot: snapshot,
            now: MonotonicMilliseconds(4_000)
        )

        XCTAssertTrue(readout.isAvailable)
        XCTAssertEqual(
            readout.accessibilityValue,
            "42.5, mph, available, vehicle telemetry, stale, caution"
        )
    }

    func testPowerFlowDetailUsesPlainStateWords() {
        XCTAssertEqual(powerFlowDetail(.discharge, fallback: "fallback"), "discharging")
        XCTAssertEqual(powerFlowDetail(.zero, fallback: "fallback"), "idle")
        XCTAssertEqual(powerFlowDetail(.charging, fallback: "fallback"), "charging input")
        XCTAssertEqual(powerFlowDetail(.regeneration, fallback: "fallback"), "regen")
        XCTAssertEqual(powerFlowDetail(.unknown, fallback: "fallback"), "fallback")
        XCTAssertEqual(powerFlowDetail(nil, fallback: "fallback"), "fallback")
    }

    func testPowerFlowLabelsResolveFromTheAppCatalog() {
        XCTAssertEqual(localizedAppText("telemetry.power_flow.discharge"), "discharging")
        XCTAssertEqual(localizedAppText("telemetry.power_flow.zero"), "idle")
        XCTAssertEqual(localizedAppText("telemetry.power_flow.charging"), "charging input")
        XCTAssertEqual(localizedAppText("telemetry.power_flow.regeneration"), "regen")
    }

    func testSharedRideTilePresentationUsesTheAppCatalog() throws {
        let telemetry = TelemetrySnapshot(
            voltage: Voltage(value: 54_300),
            batteryCurrent: BatteryCurrent.currentOut(milliamps: 12_400),
            powerFlow: .discharge,
            controllerTemperature: Temperature(value: 54_000),
            motorTemperature: Temperature(value: 49_000)
        )

        let expectedPower = RideUnits.powerText(milliwatts: 673_320, fractionDigits: 2)
        let state = EucRideScreenState(
            phase: .live,
            displayState: RideDisplayState(telemetry: telemetry)
        )
        let tiles = liveDashboardTiles(from: state, telemetry: telemetry)
        let powerTile = try XCTUnwrap(tiles.first { $0.kind == .power })
        let thermalTile = try XCTUnwrap(tiles.first { $0.kind == .thermal })
        XCTAssertEqual(powerTile.label, "power")
        XCTAssertEqual(
            powerTile.metricValue,
            .available(display: expectedPower, accessibility: expectedPower)
        )
        XCTAssertEqual(powerTile.detail, "discharging")
        XCTAssertEqual(thermalTile.detail, "ESC 54 °C · motor 49 °C")
        XCTAssertEqual(localizedAppText("ride.metric.power"), "power")
        XCTAssertEqual(
            localizedAppText("ride.thermal.controller_motor", "54", "°C", "49", "°C"),
            "ESC 54 °C · motor 49 °C"
        )
        XCTAssertEqual(localizedAppText("ride.value.unavailable"), "Unavailable")
        XCTAssertEqual(percentageString(fromPercent: 62), "62%")
        XCTAssertEqual(percentageString(fromPermille: 625), "62%")
    }

    func testChargeEstimateMetricValueKeepsEveryTypedStateExplicit() {
        let display = "state value"

        XCTAssertEqual(
            ChargeEstimateStateKind.available.dashboardMetricValue(display: display),
            .available(display: display, accessibility: display)
        )
        for kind in [
            ChargeEstimateStateKind.collectingSamples,
            .full,
            .balancing,
            .stale,
            .unavailable,
            .failed,
        ] {
            XCTAssertEqual(
                kind.dashboardMetricValue(display: display),
                .status(display: display, accessibility: display)
            )
        }
    }

    func testHighlightedBmsGroupAccessibilityUsesTheAppCatalog() {
        XCTAssertEqual(
            bmsGroupAccessibilityValue("Group 4, 3.8 volts", isHighlighted: true),
            "Group 4, 3.8 volts, highlighted"
        )
        XCTAssertEqual(
            bmsGroupAccessibilityValue("Group 4, 3.8 volts", isHighlighted: false),
            "Group 4, 3.8 volts"
        )
    }

    @MainActor
    func testVescDashboardPresentationUsesTheAppCatalog() {
        let snapshot = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .refloat,
            controllerState: .unknown,
            batteryVoltage: Voltage(value: 54_300),
            batteryLevelReported: BatteryLevel(value: 71),
            batteryCurrent: BatteryCurrent.currentOut(milliamps: 12_400),
            powerFlow: .discharge,
            motorCurrent: PhaseCurrent(value: 71_000),
            boardAngle: Angle(value: -1_800),
            balanceAngle: Angle(value: 500),
            controllerTemperature: Temperature(value: 54_000),
            motorTemperature: Temperature(value: 49_000)
        )
        let view = VescRideScreenView(
            liveSnapshot: snapshot,
            phase: .live,
            now: MonotonicMilliseconds(1_000),
            captureStatusText: nil,
            connectionStatusText: nil
        )

        XCTAssertEqual(
            view.dashboardTiles.map(\.label),
            [
                "voltage", "motor current", "board angle", "controller",
            ])
        XCTAssertEqual(
            view.dashboardTiles.map(\.detail),
            [
                "battery 71% · current 12.4 A out",
                "discharging",
                "nose down · balance 0.5°",
                "motor 49.0 °C",
            ])
        XCTAssertEqual(localizedAppText("vesc.metric.battery_voltage"), "voltage")
        XCTAssertEqual(
            localizedAppText("vesc.battery_detail.reported_current", "71%", "12.4 A out"),
            "battery 71% · current 12.4 A out"
        )
        XCTAssertEqual(
            localizedAppText("vesc.battery_detail.reported_unavailable", "71%"),
            "battery 71% · current unavailable"
        )
        XCTAssertEqual(
            localizedAppText("vesc.battery_detail.estimated_current", "71%", "12.4 A out"),
            "battery 71% · current 12.4 A out"
        )
        XCTAssertEqual(
            localizedAppText("vesc.battery_detail.estimated_unavailable", "71%"),
            "battery 71% · current unavailable"
        )
        XCTAssertEqual(
            localizedAppText("vesc.battery_detail.unavailable_current", "12.4 A out"),
            "battery level unavailable · current 12.4 A out"
        )
        XCTAssertEqual(
            localizedAppText("vesc.battery_detail.unavailable_unavailable"),
            "battery level unavailable · current unavailable"
        )
        XCTAssertEqual(
            localizedAppText("vesc.board_angle.nose_down_with_balance", "0.5"),
            "nose down · balance 0.5°"
        )
        XCTAssertEqual(localizedAppText("vesc.board_angle.nose_up"), "nose up")
        XCTAssertEqual(localizedAppText("vesc.board_angle.level"), "level")
    }

    func testVescRidePresentationPrioritizesActiveWarningOverStopReason() {
        let activeWarning = VescRideScreenPresentation(
            snapshot: VescRideSnapshot(
                title: "VESC",
                vehicleKind: .onewheel,
                application: .refloat,
                controllerState: .unknown,
                warning: .lowVoltage,
                stopReason: .pitch
            ),
            phase: .live,
            now: MonotonicMilliseconds(1_000),
            connectionStatusText: nil
        )
        XCTAssertEqual(
            activeWarning.warningCard,
            PevWarningCard(
                title: localizedAppText("vesc.warning.low_voltage"),
                detail: localizedAppText("vesc.warning.live_telemetry")
            )
        )

        let stopped = VescRideScreenPresentation(
            snapshot: VescRideSnapshot(
                title: "VESC",
                vehicleKind: .onewheel,
                application: .refloat,
                controllerState: .unknown,
                warning: .none,
                stopReason: .pitch
            ),
            phase: .live,
            now: MonotonicMilliseconds(1_000),
            connectionStatusText: nil
        )
        XCTAssertEqual(
            stopped.warningCard,
            PevWarningCard(
                title: localizedAppText("vesc.stop.pitch"),
                detail: localizedAppText("vesc.stop.detail")
            )
        )
    }

    func testStandardVescHeaderOwnershipPreservesDiscoverySetupAndRefloatShells() {
        for requirement in [
            MobileVehicleClassificationRequirementDto.pending, .userSelectionRequired,
        ] {
            XCTAssertFalse(
                VescRideScreenPresentation.usesOwnHeader(
                    application: .absent, classificationRequirement: requirement
                ))
        }
        XCTAssertTrue(
            VescRideScreenPresentation.usesOwnHeader(
                application: .absent, classificationRequirement: .resolved
            ))
        XCTAssertTrue(
            VescRideScreenPresentation.usesOwnHeader(
                application: .absent, classificationRequirement: nil
            ))
        for application in [VescApplication.pending, .refloat] {
            XCTAssertFalse(
                VescRideScreenPresentation.usesOwnHeader(
                    application: application, classificationRequirement: .resolved
                ))
        }
        XCTAssertFalse(
            VescRideScreenPresentation.usesOwnHeader(
                application: nil, classificationRequirement: nil
            ))
    }

    func testStandardVescRideShowsMeasuredInstrumentsWithoutBalanceSemantics() {
        let snapshot = VescRideSnapshot(
            title: "Everyday board", vehicleKind: .eskate, application: .absent,
            controllerState: .unknown,
            batteryVoltage: Voltage(value: 49_800),
            batteryCurrent: BatteryCurrent.currentOut(milliamps: 12_400),
            powerFlow: .discharge,
            motorCurrent: PhaseCurrent(value: 21_000),
            controllerTemperature: Temperature(value: 44_000),
            motorTemperature: Temperature(value: 39_000)
        )
        let presentation = VescRideScreenPresentation(
            snapshot: snapshot, phase: .live, now: MonotonicMilliseconds(1_000),
            connectionStatusText: nil
        )

        XCTAssertTrue(presentation.usesStandardInstruments)
        // Without qualified geometry the snapshot carries no road speed.
        XCTAssertFalse(presentation.speedReadout.isAvailable)
        XCTAssertEqual(
            presentation.dashboardTiles.map(\.kind),
            [
                .batteryVoltage, .batteryCurrent, .motorCurrent, .controller, .motorTemperature, .tripDistance,
                .rideDuration,
            ]
        )
        XCTAssertEqual(presentation.standardEnergyTile.kind, .batteryVoltage)
        XCTAssertEqual(presentation.standardEnergyTile.metricValue, snapshot.batteryVoltageMetricValue)
        XCTAssertEqual(
            presentation.standardSecondaryTiles.map(\.metricValue),
            [
                snapshot.batteryCurrentMetricValue, snapshot.controllerTemperatureMetricValue,
                snapshot.motorTemperatureMetricValue,
            ]
        )
        XCTAssertEqual(presentation.standardSummaryTiles.map(\.kind), [.tripDistance, .rideDuration])
        XCTAssertEqual(presentation.standardSummaryTiles.map(\.metricValue), [.unavailable, .unavailable])
        XCTAssertEqual(
            presentation.standardSecondaryTiles.map(\.kind), [.batteryCurrent, .controller, .motorTemperature])
        XCTAssertTrue(presentation.dashboardTiles.contains { $0.kind == .motorCurrent })
        // BatteryCurrent already renders units and the physical in/out direction.
        XCTAssertEqual(presentation.standardSecondaryTiles[0].unit, "")
        XCTAssertEqual(presentation.standardSecondaryTiles[0].metricValue.accessibilityText, "12.4 A out")
    }

    func testStandardVescSummaryUsesRecordedTripAndDurationWithoutRequiringControllerGeometry() {
        let snapshot = VescRideSnapshot(
            title: "Everyday board", vehicleKind: .eskate, application: .absent,
            controllerState: .unknown, tripDistance: Distance(value: 1_609_344),
            rideDuration: MonotonicMilliseconds(522_999)
        )
        let presentation = VescRideScreenPresentation(
            snapshot: snapshot, phase: .live, now: MonotonicMilliseconds(1_000),
            connectionStatusText: nil
        )

        XCTAssertFalse(presentation.speedReadout.isAvailable)
        XCTAssertEqual(presentation.standardSummaryTiles[0].unit, "mi")
        XCTAssertEqual(presentation.standardSummaryTiles[0].value, "1.0")
        XCTAssertEqual(presentation.standardSummaryTiles[1].value, "8:42")
        XCTAssertEqual(presentation.standardSummaryTiles[1].unit, "")
        XCTAssertEqual(presentation.standardEnergyTile.metricValue, .unavailable)
    }

    func testBackfireSummaryShowsBoardTripAndOdometer() {
        let snapshot = VescRideSnapshot(
            title: "Zealot", vehicleKind: .eskate, application: .absent,
            controllerState: .unknown,
            tripDistance: Distance(value: 100_000),
            odometer: Distance(value: 87_800_000),
            isVescProtocol: false
        )
        let presentation = VescRideScreenPresentation(
            snapshot: snapshot, phase: .live, now: MonotonicMilliseconds(1_000),
            connectionStatusText: nil
        )

        XCTAssertEqual(
            presentation.standardSummaryTiles.map(\.kind),
            [.tripDistance, .odometer, .rideDuration]
        )
        XCTAssertEqual(presentation.standardSummaryTiles.map(\.unit), ["mi", "mi", ""])
        XCTAssertEqual(presentation.standardSummaryTiles[0].value, "0.1")
        XCTAssertEqual(presentation.standardSummaryTiles[1].value, "54.6")
        XCTAssertEqual(presentation.standardSummaryTiles[1].label, localizedAppText("ride.metric.odometer"))
        XCTAssertEqual(presentation.standardSummaryTiles[2].metricValue, .unavailable)
    }

    func testStandardVescRidePromotesTypedChargeAndRetainsVoltageInReadings() {
        for reported in [true, false] {
            let snapshot = VescRideSnapshot(
                title: "VESC", vehicleKind: .unknown, application: .absent,
                controllerState: .unknown,
                boardSpeed: Speed(value: 10_000),
                batteryVoltage: Voltage(value: 49_800),
                batteryLevelReported: reported ? BatteryLevel(value: 68) : nil,
                batteryLevelEstimated: reported ? nil : BatteryLevel(value: 68)
            )
            let presentation = VescRideScreenPresentation(
                snapshot: snapshot, phase: .live, now: MonotonicMilliseconds(1_000),
                connectionStatusText: nil
            )

            XCTAssertTrue(presentation.speedReadout.isAvailable)
            XCTAssertEqual(presentation.standardEnergyTile.kind, .batteryLevel)
            XCTAssertEqual(presentation.standardEnergyTile.unit, RideUnits.percentUnit)
            XCTAssertEqual(presentation.standardEnergyTile.value, "68")
            XCTAssertEqual(
                presentation.standardEnergyTile.detail,
                reported ? "" : localizedAppText("ride.detail.estimated")
            )
            XCTAssertEqual(
                presentation.dashboardTiles.first { $0.kind == .batteryVoltage }?.metricValue,
                snapshot.batteryVoltageMetricValue
            )
        }
    }

    func testVehicleChoiceDoesNotEnableStandardInstrumentsBeforeApplicationDiscovery() {
        for application in [VescApplication.pending, .refloat] {
            let presentation = VescRideScreenPresentation(
                snapshot: VescRideSnapshot(
                    title: "VESC", vehicleKind: .eskate, application: application,
                    controllerState: .unknown
                ),
                phase: .live, now: MonotonicMilliseconds(1_000), connectionStatusText: nil
            )
            XCTAssertFalse(presentation.usesStandardInstruments)
            XCTAssertEqual(
                presentation.dashboardTiles.map(\.kind),
                [.batteryVoltage, .motorCurrent, .boardAngle, .controller]
            )
        }
    }

    func testVescDashboardUsesTypedUnavailableMetricValues() {
        let snapshot = VescRideSnapshot(
            title: "VESC",
            vehicleKind: .onewheel,
            application: .absent,
            controllerState: .unknown
        )
        let view = VescRideScreenView(
            liveSnapshot: snapshot,
            phase: .live,
            now: MonotonicMilliseconds(1_000),
            captureStatusText: nil,
            connectionStatusText: nil
        )

        XCTAssertEqual(
            view.dashboardTiles.map(\.metricValue),
            Array(repeating: .unavailable, count: 7)
        )
    }

    @MainActor
    func testBmsAlertIndicatorAlwaysShowsNonNominalSeverity() {
        XCTAssertEqual(
            BmsAlertIndicator.systemImageName(
                for: .critical,
                differentiateWithoutColor: false
            ), "exclamationmark.triangle")
        XCTAssertEqual(
            BmsAlertIndicator.systemImageName(
                for: .critical,
                differentiateWithoutColor: true
            ), "exclamationmark.triangle.fill")
        XCTAssertEqual(
            BmsAlertIndicator.systemImageName(
                for: .warning,
                differentiateWithoutColor: false
            ), "exclamationmark.triangle")
        XCTAssertEqual(
            BmsAlertIndicator.systemImageName(
                for: .unknown,
                differentiateWithoutColor: false
            ), "questionmark.circle")
        XCTAssertNil(
            BmsAlertIndicator.systemImageName(
                for: .nominal,
                differentiateWithoutColor: true
            ))
    }

    @MainActor
    func testBmsNoDataMetricSpeaksTypedUnavailableValue() {
        let metric = BmsNoDataMetric(
            metricValue: .unavailable,
            unit: "V",
            label: "Pack voltage"
        )

        XCTAssertEqual(metric.accessibilityValueText, "unavailable")
    }

    func testBmsNoDataPackEstimateSpeaksTypedUnavailableValue() {
        let metricValue = BmsSnapshot(
            topology: BmsTopology(
                layoutLabel: "test pack",
                seriesGroupCount: nil,
                parallelCount: nil,
                packCount: 1,
                bmsCount: 1,
                confidence: .verified
            )
        ).noDataPackEstimateMetricValue(controllerEstimatePercent: nil)
        let detail = "Controller telemetry is unavailable."
        let card = BmsNoDataPackEstimateCard(
            metricValue: metricValue,
            detail: detail,
            confidenceTitle: "Unknown",
            confidenceDetail: "Telemetry unavailable"
        )

        XCTAssertEqual(metricValue, .unavailable)
        XCTAssertEqual(
            card.accessibilityValueText,
            localizedAppText(
                "bms.no_data.pack_estimate_accessibility_value",
                "unavailable",
                detail
            )
        )
    }

    func testBmsSnapshotOwnsNoDataPresentationFacts() {
        let snapshot = BmsSnapshot(
            topology: BmsTopology(
                layoutLabel: "test pack",
                seriesGroupCount: nil,
                parallelCount: nil,
                packCount: 1,
                bmsCount: 1,
                confidence: .verified
            ),
            voltage: Voltage(value: 84_000),
            current: BatteryCurrent.currentOut(milliamps: 12_400)
        )

        let presentation = snapshot.noDataPresentation(rideState: nil)

        XCTAssertEqual(presentation.controllerEstimateDetail, .recentSag)
        XCTAssertEqual(presentation.controllerConfidence, .medium)
        XCTAssertEqual(
            presentation.packVoltageMetricValue,
            .available(display: "84.0", accessibility: "84.0")
        )
        XCTAssertEqual(
            presentation.loadMetricValue,
            .available(display: "12.4 A out", accessibility: "12.4 A out")
        )
        XCTAssertEqual(presentation.rideSagMetricValue, .unavailable)
    }

    func testBmsVoltageUsesTypedUnavailableMetricValue() {
        let voltage: Voltage? = nil
        XCTAssertEqual(bmsVoltageMetricValue(voltage), .unavailable)
    }

    func testBmsVoltagePreservesAvailableValueForVisualAndSpokenPresentation() {
        XCTAssertEqual(
            bmsVoltageMetricValue(Voltage(value: 4_036)),
            .available(display: "4.036", accessibility: "4.036")
        )
    }

    func testBmsNoDataTelemetryMetricValuesKeepZeroDistinctFromUnavailable() {
        XCTAssertEqual(bmsPackVoltageMetricValue(nil), .unavailable)
        XCTAssertEqual(
            bmsPackVoltageMetricValue(Voltage(value: 0)),
            .available(display: "0.0", accessibility: "0.0")
        )
        XCTAssertEqual(bmsVoltageSagMetricValue(nil), .unavailable)
        XCTAssertEqual(
            bmsVoltageSagMetricValue(VoltageDelta(value: 0)),
            .available(display: "0.0", accessibility: "0.0")
        )
        XCTAssertEqual(bmsBatteryCurrentMetricValue(nil), .unavailable)
        XCTAssertEqual(
            bmsBatteryCurrentMetricValue(BatteryCurrent.zero),
            .available(display: "0.0 A", accessibility: "0.0 A")
        )
    }

    func testBmsDetailTemperatureKeepsAvailabilityAndFormattingTyped() {
        XCTAssertEqual(bmsTemperatureMetricValue(nil), .unavailable)
        XCTAssertEqual(
            bmsTemperatureMetricValue(Temperature(value: 25_500)),
            .available(display: "25.5", accessibility: "25.5")
        )
    }

    func testStaleSpeedReadingClearsVisualAndSpokenValuesWithoutStaleNumber() {
        let reading = PevRideSpeedReading(
            speed: .available(value: "28.4", unit: "km/h", freshness: .stale, severity: .caution),
            caption: "Speed",
            pointSize: 120,
            clearsVisualValue: true
        )
        XCTAssertEqual(reading.resolvedDisplayText, "—")
        XCTAssertTrue(reading.resolvedAccessibilityValue.contains("stale"))
        XCTAssertFalse(reading.resolvedAccessibilityValue.contains("28.4"))

        let hero = PevRideHeroSection(
            style: .vesc,
            title: "VESC",
            subtitle: "Connected",
            statusTone: .warning,
            captureStatusText: nil,
            speedReadout: .available(value: "28.4", unit: "km/h", freshness: .stale, severity: .caution),
            speedCaption: "Speed",
            isStale: true,
            clearsVisualValue: true,
            warningTitle: "PWM warning",
            onOpenDisplaySettings: {}
        )
        XCTAssertEqual(hero.resolvedDisplaySpeedText, "—")
        XCTAssertTrue(hero.resolvedSpeedAccessibilityValue.contains("stale"))
        XCTAssertFalse(hero.resolvedSpeedAccessibilityValue.contains("28.4"))
    }

    #if os(macOS)
        @MainActor
        func testRefloatHeaderIncludesDisconnectAndAccessibilityModeExposesCustomizeAndBanners() {
            let refloatSnapshot = VescRideSnapshot(
                title: "Onewheel XR",
                vehicleKind: .onewheel,
                application: .refloat,
                controllerState: .unknown,
                boardSpeed: Speed(value: 6_667),
                dutyCycle: DutyCycle(permille: 480),
                dutyHeadroom: BatteryLevel(value: 52),
                batteryVoltage: Voltage(value: 60_200),
                batteryLevelReported: BatteryLevel(value: 84),
                lastUpdate: MonotonicMilliseconds(2_000)
            )

            let standardRefloat = VescRideScreenView(
                liveSnapshot: refloatSnapshot,
                phase: .live,
                now: MonotonicMilliseconds(2_200),
                captureStatusText: nil,
                connectionStatusText: "Connected",
                disconnect: {},
                telemetry: TelemetrySnapshot(
                    at: MonotonicMilliseconds(2_000),
                    speed: Speed(value: 6_667),
                    operatingState: .riding,
                    pwm: DutyCycle(permille: 480),
                    batteryLevelReported: BatteryLevel(value: 84)
                ),
                displayPreferences: mobileDefaultRideDisplayPreferences(vehicleKind: .onewheel),
                onSaveDisplayPreferences: { _ in }
            )
            .environment(\.dynamicTypeSize, .large)
            .frame(width: 390, height: 844)

            let standardWindow = NSWindow(
                contentRect: NSRect(x: 0, y: 0, width: 390, height: 844),
                styleMask: [.titled],
                backing: .buffered,
                defer: false
            )
            standardWindow.isReleasedWhenClosed = false
            defer { standardWindow.close() }
            let standardHost = NSHostingView(rootView: standardRefloat)
            standardWindow.contentView = standardHost
            standardHost.layoutSubtreeIfNeeded()
            XCTAssertGreaterThan(standardHost.fittingSize.height, 0)

            let rawStandardRefloat = VescRideScreenView(
                liveSnapshot: refloatSnapshot,
                phase: .live,
                now: MonotonicMilliseconds(2_200),
                captureStatusText: nil,
                connectionStatusText: "Connected",
                disconnect: {},
                telemetry: nil,
                displayPreferences: mobileDefaultRideDisplayPreferences(vehicleKind: .onewheel),
                onSaveDisplayPreferences: { _ in }
            )
            XCTAssertTrue(rawStandardRefloat.refloatCockpitState.exposesDisconnectInHeader)
            XCTAssertTrue(rawStandardRefloat.refloatCockpitState.exposesCustomize)
            XCTAssertFalse(rawStandardRefloat.refloatCockpitState.isStale)

            let rawAccessibleStaleRefloat = VescRideScreenView(
                liveSnapshot: refloatSnapshot,
                phase: .live,
                now: MonotonicMilliseconds(20_000),
                captureStatusText: nil,
                connectionStatusText: "Reconnecting",
                disconnect: {},
                telemetry: nil,
                displayPreferences: mobileDefaultRideDisplayPreferences(vehicleKind: .onewheel),
                onSaveDisplayPreferences: { _ in }
            )
            XCTAssertTrue(rawAccessibleStaleRefloat.refloatCockpitState.isStale)
            XCTAssertTrue(rawAccessibleStaleRefloat.refloatCockpitState.clearsVisualValue)
            XCTAssertTrue(rawAccessibleStaleRefloat.refloatCockpitState.exposesCustomize)
            XCTAssertNil(rawAccessibleStaleRefloat.resolvedRefloatReadingsFootpadText)
            XCTAssertTrue(rawAccessibleStaleRefloat.dashboardTiles.allSatisfy { $0.metricValue == .unavailable })

            let accessibleStaleRefloat =
                rawAccessibleStaleRefloat
                .environment(\.dynamicTypeSize, .accessibility3)
                .frame(width: 390, height: 844)

            let staleWindow = NSWindow(
                contentRect: NSRect(x: 0, y: 0, width: 390, height: 844),
                styleMask: [.titled],
                backing: .buffered,
                defer: false
            )
            staleWindow.isReleasedWhenClosed = false
            defer { staleWindow.close() }
            let staleHost = NSHostingView(rootView: accessibleStaleRefloat)
            staleWindow.contentView = staleHost
            staleHost.layoutSubtreeIfNeeded()
            XCTAssertGreaterThan(staleHost.fittingSize.height, 0)

            let staleHero = PevRideHeroSection(
                style: .vesc,
                title: "Onewheel XR",
                subtitle: "Reconnecting",
                statusTone: .warning,
                captureStatusText: nil,
                speedReadout: .available(value: "24.0", unit: "km/h", freshness: .stale, severity: .caution),
                speedCaption: "Speed",
                isStale: true,
                clearsVisualValue: true,
                warningTitle: "PWM alarm",
                onOpenDisplaySettings: {}
            )
            XCTAssertEqual(staleHero.resolvedDisplaySpeedText, "—")
            XCTAssertTrue(staleHero.resolvedSpeedAccessibilityValue.contains("stale"))

            let eucView = EucRideScreenView(
                rideState: EucRideScreenState(
                    phase: .live,
                    displayState: RideDisplayState(
                        speed: SpeedReadout(millimetersPerSecond: 10_000),
                        telemetry: TelemetrySnapshot(
                            at: MonotonicMilliseconds(2_000),
                            speed: Speed(value: 10_000),
                            operatingState: .riding
                        ),
                        lastUpdate: MonotonicMilliseconds(2_000)
                    )
                ),
                rideTitle: "Lynx",
                now: MonotonicMilliseconds(20_000),
                captureStatusText: nil,
                connectionStatusText: "Reconnecting",
                phoneLocationReadback: PhoneLocationReadback(
                    snapshot: MobilePhoneLocationSnapshotDto(latestSample: nil, gpsSpeed: nil)
                ),
                disconnect: {},
                onSaveDisplayPreferences: { _ in }
            )
            XCTAssertTrue(eucView.accessibilityCockpitState.isStale)
            XCTAssertTrue(eucView.accessibilityCockpitState.clearsVisualValue)
            XCTAssertTrue(eucView.accessibilityCockpitState.exposesCustomize)

            let eucHost = NSHostingView(
                rootView: eucView.environment(\.dynamicTypeSize, .accessibility3).frame(width: 390, height: 844)
            )
            XCTAssertGreaterThan(eucHost.fittingSize.height, 0)
        }
    #endif
}
