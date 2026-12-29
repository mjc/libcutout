import CutoutMobileFFI
import XCTest

@testable import CutoutApp
@testable import CutoutMobile

final class VescRideScreenPresentationTests: XCTestCase {
    func testVescHeroRequiresSpeedObservationTimeAndPreservesFreshZero() {
        let now = MonotonicMilliseconds(10_000)
        let missingSpeedTime = VescRideSnapshot(
            title: "Refloat", vehicleKind: .onewheel, application: .refloat,
            controllerState: .disarmed, boardSpeed: Speed(value: 0), lastUpdate: now)
        guard
            case .unavailable(freshness: .unavailable, severity: _) = RideHeroReadout.vesc(
                snapshot: missingSpeedTime, now: now
            )
        else {
            return XCTFail("A fresh aggregate must not make an untimestamped speed available")
        }

        let freshZero = VescRideSnapshot(
            title: "Refloat", vehicleKind: .onewheel, application: .refloat,
            controllerState: .disarmed, boardSpeed: Speed(value: 0),
            speedObservedAt: now, lastUpdate: now)
        guard
            case .available(let value, _, .fresh, _) = RideHeroReadout.vesc(
                snapshot: freshZero, now: now
            )
        else {
            return XCTFail("A fresh zero speed must remain available")
        }
        XCTAssertEqual(value, "0.0")
    }

    func testCockpitProjectionUsesOnlyFreshSnapshotSpeedAndKeepsFreshZero() {
        let freshZero = VescRideSnapshot(
            title: "Refloat", vehicleKind: .onewheel, application: .refloat,
            controllerState: .disarmed, boardSpeed: Speed(value: 0),
            speedObservedAt: MonotonicMilliseconds(100), lastUpdate: MonotonicMilliseconds(100))
        XCTAssertEqual(
            VescRideScreenPresentation.freshBoardSpeedMillimetresPerSecond(
                readout: .available(value: "0", unit: "mph", freshness: .fresh, severity: .nominal),
                snapshot: freshZero
            ),
            0,
            "A fresh stationary reading is a real zero, not unavailable"
        )

        XCTAssertNil(
            VescRideScreenPresentation.freshBoardSpeedMillimetresPerSecond(
                readout: .unavailable(freshness: .unavailable, severity: .unavailable),
                snapshot: freshZero
            ),
            "A snapshot speed cannot bypass the readout freshness decision"
        )

        XCTAssertNil(
            VescRideScreenPresentation.freshBoardSpeedMillimetresPerSecond(
                readout: .available(value: "0", unit: "mph", freshness: .stale, severity: .nominal),
                snapshot: freshZero
            ),
            "A stale sample cannot establish stopped state"
        )
    }

    func testWarningSpeechFollowsPriorityAndLossThroughRecovery() {
        let now = MonotonicMilliseconds(1_000)
        let fault = VescRideSnapshot(
            title: "Refloat", vehicleKind: .onewheel, application: .refloat,
            controllerState: .armed, operatingState: .riding,
            warning: .motorTemperature, stopReason: .pitch, lastUpdate: now)
        let live = VescRideScreenPresentation(
            snapshot: fault, phase: .live, now: now, connectionStatusText: nil)
        let expected = localizedAppText("accessibility.vesc_warning.motor_temperature")
        XCTAssertEqual(live.warningAnnouncement(isStale: false), expected)
        XCTAssertNil(live.warningAnnouncement(isStale: true))
        XCTAssertEqual(live.warningAnnouncement(isStale: false), expected)
        let missing = VescRideScreenPresentation(
            snapshot: nil, phase: .live, now: now, connectionStatusText: nil)
        XCTAssertNil(missing.warningAnnouncement(isStale: false))
    }

    func testVescBatteryDetailUsesFreshEstimateWhenReportedSourceIsStale() throws {
        let now = MonotonicMilliseconds(10_000)
        let snapshot = VescRideSnapshot(
            title: "VESC", vehicleKind: .eskate, application: .absent,
            controllerState: .armed, batteryLevelReported: BatteryLevel(value: 81),
            lastUpdate: now)
        let telemetry = TelemetrySnapshot(
            at: now,
            batteryLevelReported: BatteryLevel(value: 81),
            batteryLevelReportedObservedAt: MonotonicMilliseconds(7_999),
            batteryLevelEstimated: BatteryLevel(value: 74),
            batteryLevelEstimatedObservedAt: MonotonicMilliseconds(9_900)
        )

        let presentation = VescRideScreenPresentation(
            snapshot: snapshot, telemetry: telemetry, phase: .live, now: now, connectionStatusText: nil)
        let battery = try XCTUnwrap(presentation.dashboardTiles.first { $0.kind == .batteryLevel })

        XCTAssertEqual(battery.value, RideUnits.percentText(74))
        XCTAssertEqual(battery.detail, localizedAppText("ride.detail.estimated"))
    }

    func testVescBatteryDetailDoesNotUseAggregateClockWithoutBatterySourceClock() throws {
        let now = MonotonicMilliseconds(10_000)
        let snapshot = VescRideSnapshot(
            title: "VESC", vehicleKind: .eskate, application: .absent,
            controllerState: .armed, batteryLevelReported: BatteryLevel(value: 81),
            lastUpdate: now)

        let presentation = VescRideScreenPresentation(
            snapshot: snapshot, phase: .live, now: now, connectionStatusText: nil)

        XCTAssertNil(presentation.dashboardTiles.first { $0.kind == .batteryLevel })
    }

    func testReverseMountedRefloatShowsForwardRideSpeedMagnitude() {
        let snapshot = VescRideSnapshot(
            title: "Refloat", vehicleKind: .onewheel, application: .refloat,
            controllerState: .armed, boardSpeed: Speed(value: -10_500),
            speedObservedAt: MonotonicMilliseconds(100), lastUpdate: MonotonicMilliseconds(100))
        let readout = RideHeroReadout.vesc(snapshot: snapshot, now: MonotonicMilliseconds(100))
        guard case .available(let value, _, _, _) = readout else {
            return XCTFail("Fresh reverse-mounted Refloat speed should be available")
        }
        XCTAssertEqual(value, RideUnits.speedText(millimetersPerSecond: 10_500))
    }

    func testNonRefloatVescRetainsDirectionalSpeedPresentation() {
        let snapshot = VescRideSnapshot(
            title: "VESC", vehicleKind: .eskate, application: .absent,
            controllerState: .armed, boardSpeed: Speed(value: -10_500),
            speedObservedAt: MonotonicMilliseconds(100), lastUpdate: MonotonicMilliseconds(100))
        let readout = RideHeroReadout.vesc(snapshot: snapshot, now: MonotonicMilliseconds(100))
        guard case .available(let value, _, _, _) = readout else {
            return XCTFail("Fresh VESC speed should be available")
        }
        XCTAssertEqual(value, RideUnits.speedText(millimetersPerSecond: -10_500))
    }

    func testStaleVehicleSpeedKeepsMetricUnitWithoutSubstitutingGPS() {
        let hero = RideCockpitHeroSpeed.from(
            readout: .unavailable(freshness: .stale, severity: .caution),
            captionText: "Speed", gpsText: "36.0", useMetricUnits: true)
        XCTAssertTrue(hero.isUnavailableOrStale)
        XCTAssertEqual(hero.valueText, RideCockpitTelemetryFormatter.unavailablePlaceholder)
        XCTAssertEqual(hero.unitText, "km/h")
        XCTAssertEqual(hero.gpsText, "36.0")
        XCTAssertFalse(hero.accessibilityValue.contains("36.0"))
    }

    func testMetricRideHeroUsesMetricValueAndUnitFromRawSpeed() {
        let snapshot = VescRideSnapshot(
            title: "VESC", vehicleKind: .eskate, application: .absent,
            controllerState: .armed, boardSpeed: Speed(value: -10_500),
            speedObservedAt: MonotonicMilliseconds(100), lastUpdate: MonotonicMilliseconds(100))
        let readout = RideHeroReadout.vesc(
            snapshot: snapshot, now: MonotonicMilliseconds(100), useMetricUnits: true
        )
        guard case .available(let value, let unit, _, _) = readout else {
            return XCTFail("Fresh VESC speed should be available")
        }
        XCTAssertEqual(value, "-37.8")
        XCTAssertEqual(unit, "km/h")
        XCTAssertTrue(readout.accessibilityValue.contains("-37.8"))
        XCTAssertTrue(readout.accessibilityValue.contains("km/h"))
    }

    func testControllerReadingsKeepPackEnergyAndGeometryUnitsExplicit() {
        let configuration = MobileVescMotorConfigurationDto(
            batteryType: .liIon, seriesCells: 20, configuredCapacityMah: 10_500,
            nominalPackVoltageMv: 74_000, ratedPackEnergyWh: 777,
            wheelDiameterMicrometres: 279_125, motorPoles: 30, gearRatioMilli: 1_250,
            drivetrainDraft: MobileVescDrivetrainDraft(
                wheelDiameterMm: "279.125", motorPolePairs: "15", motorToWheelRatio: "1.25"))
        let rows = vescMotorConfigurationRows(configuration)

        XCTAssertEqual(rows.first(where: { $0.id == "configured-pack-capacity" })?.value, "10.5 Ah · 777 Wh")
        XCTAssertEqual(rows.first(where: { $0.id == "configured-pack-series" })?.value, "20S")
        XCTAssertEqual(rows.first(where: { $0.id == "configured-wheel-diameter" })?.value, "279.125 mm")
        XCTAssertEqual(rows.first(where: { $0.id == "configured-gear-ratio" })?.value, "1.25")
    }

    func testParkedRetainedFootpadStopDoesNotBecomeRideWarning() {
        for reason in [VescRideStopReason.switchHalf, .switchFull] {
            let snapshot = VescRideSnapshot(
                title: "Refloat", vehicleKind: .onewheel, application: .refloat,
                controllerState: .disarmed, operatingState: .parked,
                warning: .none, stopReason: reason, boardSpeed: Speed(value: 0),
                lastUpdate: MonotonicMilliseconds(100))
            let presentation = VescRideScreenPresentation(
                snapshot: snapshot, phase: .live, now: MonotonicMilliseconds(100), connectionStatusText: nil)

            XCTAssertNil(presentation.warningCard)
            XCTAssertNil(presentation.warningAnnouncement(isStale: false))
            XCTAssertEqual(snapshot.stopReason, reason, "The diagnostic reason remains available")
        }
    }

    func testFootpadStopWhileMovingAndOtherStopReasonsRemainWarnings() {
        let movingRefloat = VescRideSnapshot(
            title: "Refloat", vehicleKind: .onewheel, application: .refloat,
            controllerState: .armed, operatingState: .riding, warning: .none,
            stopReason: .switchFull, boardSpeed: Speed(value: 1_000),
            lastUpdate: MonotonicMilliseconds(100))
        XCTAssertNotNil(
            VescRideScreenPresentation(
                snapshot: movingRefloat, phase: .live, now: MonotonicMilliseconds(100),
                connectionStatusText: nil
            ).warningCard
        )

        let independentFault = VescRideSnapshot(
            title: "Refloat", vehicleKind: .onewheel, application: .refloat,
            controllerState: .disarmed, operatingState: .parked,
            warning: .lowVoltage, stopReason: .switchFull, boardSpeed: Speed(value: 0),
            lastUpdate: MonotonicMilliseconds(100))
        let faultPresentation = VescRideScreenPresentation(
            snapshot: independentFault, phase: .live, now: MonotonicMilliseconds(100), connectionStatusText: nil)
        XCTAssertEqual(
            faultPresentation.warningAnnouncement(isStale: false), VescRideWarning.lowVoltage.accessibilityAnnouncement)
        XCTAssertNotNil(faultPresentation.warningCard, "Independent live faults remain visible")
        XCTAssertEqual(faultPresentation.warningCard?.title, localizedAppText("vesc.warning.low_voltage"))

        let pitchStop = VescRideSnapshot(
            title: "VESC", vehicleKind: .eskate, application: .absent,
            controllerState: .disarmed, operatingState: .parked,
            warning: .none, stopReason: .pitch, boardSpeed: Speed(value: 0),
            lastUpdate: MonotonicMilliseconds(100))
        XCTAssertNotNil(
            VescRideScreenPresentation(
                snapshot: pitchStop, phase: .live, now: MonotonicMilliseconds(100),
                connectionStatusText: nil
            ).warningCard
        )
    }

    func testResolvedRefloatAndStandardVescOwnTheirHorizonHeader() {
        XCTAssertTrue(
            VescRideScreenPresentation.usesOwnHeader(
                application: .absent,
                classificationRequirement: .resolved
            )
        )
        XCTAssertTrue(
            VescRideScreenPresentation.usesOwnHeader(
                application: .refloat,
                classificationRequirement: .resolved
            )
        )
        XCTAssertTrue(
            VescRideScreenPresentation.usesOwnHeader(
                application: .refloat,
                classificationRequirement: nil
            )
        )
        XCTAssertFalse(
            VescRideScreenPresentation.usesOwnHeader(
                application: .pending,
                classificationRequirement: .pending
            )
        )
        XCTAssertFalse(
            VescRideScreenPresentation.usesOwnHeader(
                application: .absent,
                classificationRequirement: .userSelectionRequired
            )
        )
    }

    func testDrivetrainRecoveryRequiresResolvedDriveVehicle() {
        func shouldOffer(
            classificationRequirement: MobileVehicleClassificationRequirementDto?,
            isDriveVehicle: Bool
        ) -> Bool {
            VescRideScreenPresentation.shouldOfferDrivetrainRecovery(
                phase: .live,
                speedIsAvailable: false,
                isVescProtocol: true,
                classificationRequirement: classificationRequirement,
                isDriveVehicle: isDriveVehicle,
                hasDrivetrainEditor: true
            )
        }

        XCTAssertFalse(shouldOffer(classificationRequirement: .pending, isDriveVehicle: true))
        XCTAssertFalse(shouldOffer(classificationRequirement: .userSelectionRequired, isDriveVehicle: true))
        XCTAssertFalse(shouldOffer(classificationRequirement: .resolved, isDriveVehicle: false))
        XCTAssertTrue(shouldOffer(classificationRequirement: .resolved, isDriveVehicle: true))
    }

    func testHorizonVehicleContextUsesOnlyFreshVehicleSpecificEvidence() {
        let now = MonotonicMilliseconds(10_000)
        let telemetry = TelemetrySnapshot(
            ebikeAssistLevel: 2,
            ebikeAssistLevelObservedAt: now,
            ebikeAssistLevelSource: .reported,
            ebikeAssistLevelQuality: .known,
            controllerTemperature: Temperature(value: 41_000),
            controllerTemperatureObservedAt: now,
            controllerTemperatureSource: .reported,
            controllerTemperatureQuality: .known,
            motorTemperature: Temperature(value: 62_000),
            motorTemperatureObservedAt: now,
            motorTemperatureSource: .reported,
            motorTemperatureQuality: .known
        )

        XCTAssertEqual(
            VescRideScreenPresentation.vehicleContext(
                vehicleKind: .electricUnicycle, telemetry: telemetry, now: now),
            localizedAppText("ride.horizon.context.controller_temperature", "41")
        )
        XCTAssertEqual(
            VescRideScreenPresentation.vehicleContext(
                vehicleKind: .ebike, telemetry: telemetry, now: now),
            localizedAppText("ride.horizon.context.assist_level", Int64(2))
        )
        XCTAssertEqual(
            VescRideScreenPresentation.vehicleContext(
                vehicleKind: .emoto, telemetry: telemetry, now: now),
            localizedAppText("ride.horizon.context.motor_temperature", "62")
        )
        for kind in [VehicleKind.onewheel, .eskate, .scooter, .unknown] {
            XCTAssertNil(
                VescRideScreenPresentation.vehicleContext(
                    vehicleKind: kind, telemetry: telemetry, now: now),
                "\(kind) must not borrow another vehicle type's context"
            )
        }
    }

    func testHorizonVehicleContextOmitsMissingOrStaleReadings() {
        let now = MonotonicMilliseconds(10_000)
        let stale = TelemetrySnapshot(
            ebikeAssistLevel: 2,
            ebikeAssistLevelObservedAt: MonotonicMilliseconds(1_000),
            controllerTemperature: Temperature(value: 41_000),
            controllerTemperatureObservedAt: MonotonicMilliseconds(1_000)
        )

        XCTAssertNil(
            VescRideScreenPresentation.vehicleContext(
                vehicleKind: .electricUnicycle, telemetry: stale, now: now))
        XCTAssertNil(
            VescRideScreenPresentation.vehicleContext(
                vehicleKind: .ebike, telemetry: stale, now: now))
        XCTAssertNil(
            VescRideScreenPresentation.vehicleContext(
                vehicleKind: .ebike,
                telemetry: TelemetrySnapshot(ebikeAssistLevel: 2),
                now: now
            ),
            "A reported level without its observation time is not fresh context"
        )
    }

    func testEmotoVehicleContextFallsBackFromIneligibleMotorToControllerAndKeepsZero() {
        let now = MonotonicMilliseconds(10_000)
        let staleMotorFreshController = TelemetrySnapshot(
            controllerTemperature: Temperature(value: 0),
            controllerTemperatureObservedAt: now,
            controllerTemperatureSource: .reported,
            controllerTemperatureQuality: .known,
            motorTemperature: Temperature(value: 80_000),
            motorTemperatureObservedAt: MonotonicMilliseconds(7_999),
            motorTemperatureSource: .reported,
            motorTemperatureQuality: .known
        )
        XCTAssertEqual(
            VescRideScreenPresentation.vehicleContext(
                vehicleKind: .emoto, telemetry: staleMotorFreshController, now: now),
            localizedAppText(
                "ride.horizon.context.controller_temperature",
                RideUnits.temperatureText(millicelsius: 0, fractionDigits: 0)
            )
        )
        XCTAssertNil(
            VescRideScreenPresentation.vehicleContext(
                vehicleKind: .electricUnicycle,
                telemetry: TelemetrySnapshot(
                    motorTemperature: Temperature(value: 62_000),
                    motorTemperatureObservedAt: now,
                    motorTemperatureSource: .reported,
                    motorTemperatureQuality: .known
                ),
                now: now
            )
        )
        XCTAssertNil(
            VescRideScreenPresentation.vehicleContext(
                vehicleKind: .emoto, telemetry: nil, now: now)
        )
    }

    func testHorizonVehicleContextRejectsEstimatedOrInferredReadings() {
        let now = MonotonicMilliseconds(10_000)
        let telemetry = TelemetrySnapshot(
            ebikeAssistLevel: 3,
            ebikeAssistLevelObservedAt: now,
            ebikeAssistLevelSource: .estimated,
            ebikeAssistLevelQuality: .known,
            controllerTemperature: Temperature(value: 70_000),
            controllerTemperatureObservedAt: now,
            controllerTemperatureSource: .reported,
            controllerTemperatureQuality: .inferred,
            motorTemperature: Temperature(value: 65_000),
            motorTemperatureObservedAt: now,
            motorTemperatureSource: .reported,
            motorTemperatureQuality: .inferred
        )

        XCTAssertNil(
            VescRideScreenPresentation.vehicleContext(vehicleKind: .ebike, telemetry: telemetry, now: now))
        XCTAssertNil(
            VescRideScreenPresentation.vehicleContext(
                vehicleKind: .electricUnicycle, telemetry: telemetry, now: now))
        XCTAssertNil(
            VescRideScreenPresentation.vehicleContext(vehicleKind: .emoto, telemetry: telemetry, now: now))

        let zeroAssist = TelemetrySnapshot(
            ebikeAssistLevel: 0,
            ebikeAssistLevelObservedAt: now,
            ebikeAssistLevelSource: .reported,
            ebikeAssistLevelQuality: .known
        )
        XCTAssertEqual(
            VescRideScreenPresentation.vehicleContext(
                vehicleKind: .ebike, telemetry: zeroAssist, now: now),
            localizedAppText("ride.horizon.context.assist_level", Int64(0))
        )
    }

    func testThermalWarningTitleUsesFreshReportedKnownSensorAndKeepsStaticFallback() {
        let now = MonotonicMilliseconds(10_000)
        let telemetry = TelemetrySnapshot(
            controllerTemperature: Temperature(value: 72_000),
            controllerTemperatureObservedAt: now,
            controllerTemperatureSource: .reported,
            controllerTemperatureQuality: .known,
            motorTemperature: Temperature(value: 89_000),
            motorTemperatureObservedAt: now,
            motorTemperatureSource: .reported,
            motorTemperatureQuality: .known
        )
        let motorFallback = localizedAppText("vesc.warning.motor_temperature")
        let controllerFallback = localizedAppText("vesc.warning.mosfet_temperature")

        XCTAssertEqual(
            VescRideScreenPresentation.thermalWarningTitle(
                warning: .motorTemperature,
                telemetry: telemetry,
                now: now,
                isStale: false,
                fallbackTitle: motorFallback
            ),
            localizedAppText(
                "ride.horizon.warning.motor_temperature",
                RideUnits.temperatureText(millicelsius: 89_000, fractionDigits: 0),
                RideUnits.temperatureUnit
            )
        )
        XCTAssertEqual(
            VescRideScreenPresentation.thermalWarningTitle(
                warning: .mosfetTemperature,
                telemetry: telemetry,
                now: now,
                isStale: false,
                fallbackTitle: controllerFallback
            ),
            localizedAppText(
                "ride.horizon.warning.controller_temperature",
                RideUnits.temperatureText(millicelsius: 72_000, fractionDigits: 0),
                RideUnits.temperatureUnit
            )
        )

        let inferredMotor = TelemetrySnapshot(
            motorTemperature: Temperature(value: 89_000),
            motorTemperatureObservedAt: now,
            motorTemperatureSource: .reported,
            motorTemperatureQuality: .inferred
        )
        XCTAssertEqual(
            VescRideScreenPresentation.thermalWarningTitle(
                warning: .motorTemperature,
                telemetry: inferredMotor,
                now: now,
                isStale: false,
                fallbackTitle: motorFallback
            ),
            motorFallback
        )
        XCTAssertEqual(
            VescRideScreenPresentation.thermalWarningTitle(
                warning: .mosfetTemperature,
                telemetry: TelemetrySnapshot(),
                now: now,
                isStale: false,
                fallbackTitle: controllerFallback
            ),
            controllerFallback
        )
        XCTAssertEqual(
            VescRideScreenPresentation.thermalWarningTitle(
                warning: .motorTemperature,
                telemetry: telemetry,
                now: MonotonicMilliseconds(40_000),
                isStale: true,
                fallbackTitle: motorFallback
            ),
            motorFallback
        )
        // A motor warning must not borrow a fresh controller temperature.
        let controllerOnly = TelemetrySnapshot(
            controllerTemperature: Temperature(value: 72_000),
            controllerTemperatureObservedAt: now,
            controllerTemperatureSource: .reported,
            controllerTemperatureQuality: .known
        )
        XCTAssertEqual(
            VescRideScreenPresentation.thermalWarningTitle(
                warning: .motorTemperature,
                telemetry: controllerOnly,
                now: now,
                isStale: false
            ),
            motorFallback
        )
        XCTAssertEqual(
            VescRideScreenPresentation.thermalWarningTitle(
                warning: .mosfetTemperature,
                telemetry: nil,
                now: now,
                isStale: false
            ),
            controllerFallback
        )
        // Stale sensor timestamp falls back even when aggregate isStale is false.
        XCTAssertEqual(
            VescRideScreenPresentation.thermalWarningTitle(
                warning: .motorTemperature,
                telemetry: telemetry,
                now: MonotonicMilliseconds(12_001),
                isStale: false,
                fallbackTitle: motorFallback
            ),
            motorFallback
        )
        // Non-component and nil warnings preserve fallbackTitle unchanged.
        XCTAssertEqual(
            VescRideScreenPresentation.thermalWarningTitle(
                warning: .temperaturePushback,
                telemetry: telemetry,
                now: now,
                isStale: false,
                fallbackTitle: "Temperature pushback"
            ),
            "Temperature pushback"
        )
        XCTAssertEqual(
            VescRideScreenPresentation.thermalWarningTitle(
                warning: .lowVoltage,
                telemetry: telemetry,
                now: now,
                isStale: false,
                fallbackTitle: "Low voltage"
            ),
            "Low voltage"
        )
        XCTAssertNil(
            VescRideScreenPresentation.thermalWarningTitle(
                warning: nil,
                telemetry: telemetry,
                now: now,
                isStale: false
            )
        )
        // Fresh zero reading qualifies for display.
        let zeroMotor = TelemetrySnapshot(
            motorTemperature: Temperature(value: 0),
            motorTemperatureObservedAt: now,
            motorTemperatureSource: .reported,
            motorTemperatureQuality: .known
        )
        XCTAssertEqual(
            VescRideScreenPresentation.thermalWarningTitle(
                warning: .motorTemperature,
                telemetry: zeroMotor,
                now: now,
                isStale: false,
                fallbackTitle: motorFallback
            ),
            localizedAppText(
                "ride.horizon.warning.motor_temperature",
                RideUnits.temperatureText(millicelsius: 0, fractionDigits: 0),
                RideUnits.temperatureUnit
            )
        )
    }
}
