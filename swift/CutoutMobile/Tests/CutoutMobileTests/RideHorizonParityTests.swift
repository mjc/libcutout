import CutoutMobileFFI
import Foundation
import SwiftUI
import XCTest

@testable import CutoutMobile

@MainActor
final class RideHorizonParityTests: XCTestCase {
    func testFootpadRidgeGlowScalesMonotonicallyAndKeepsEndsDistinct() throws {
        XCTAssertNil(HorizonFootpadRidgeGeometry.glowMetrics(level: 0.0))

        // Reference viewer examples: light (660 mV), medium (1810 mV), firm (3130 mV) over 3300 mV.
        let light = try XCTUnwrap(HorizonFootpadRidgeGeometry.glowMetrics(level: 660.0 / 3300.0))
        let medium = try XCTUnwrap(HorizonFootpadRidgeGeometry.glowMetrics(level: 1810.0 / 3300.0))
        let firm = try XCTUnwrap(HorizonFootpadRidgeGeometry.glowMetrics(level: 3130.0 / 3300.0))
        let full = try XCTUnwrap(HorizonFootpadRidgeGeometry.glowMetrics(level: 1.0))

        // Length (gradient span and trim), width, and brightness all advance monotonically.
        XCTAssertLessThan(light.gradientEndX, medium.gradientEndX)
        XCTAssertLessThan(medium.gradientEndX, firm.gradientEndX)
        XCTAssertLessThan(firm.gradientEndX, full.gradientEndX)

        XCTAssertLessThan(light.blurStrokeWidth, medium.blurStrokeWidth)
        XCTAssertLessThan(medium.blurStrokeWidth, firm.blurStrokeWidth)
        XCTAssertLessThan(light.coreStrokeWidth, medium.coreStrokeWidth)
        XCTAssertLessThan(medium.coreStrokeWidth, firm.coreStrokeWidth)

        XCTAssertLessThan(light.blurOpacity, medium.blurOpacity)
        XCTAssertLessThan(medium.blurOpacity, firm.blurOpacity)
        XCTAssertLessThan(light.coreOpacity, medium.coreOpacity)
        XCTAssertLessThan(medium.coreOpacity, firm.coreOpacity)

        // Exact reference formulas at full signal.
        XCTAssertEqual(full.blurStrokeWidth, 30.0, accuracy: 0.001)
        XCTAssertEqual(full.blurOpacity, 0.75, accuracy: 0.001)
        XCTAssertEqual(full.coreStrokeWidth, 11.0, accuracy: 0.001)
        XCTAssertEqual(full.coreOpacity, 1.0, accuracy: 0.001)
        XCTAssertEqual(full.echoes.map(\.offsetY), [10.0, 17.0, 24.0])
        XCTAssertEqual(full.echoes.map(\.trimFraction), [0.90, 0.81, 0.72])
        XCTAssertEqual(full.echoes[0].opacity, 0.8, accuracy: 0.001)
        XCTAssertEqual(full.echoes[1].opacity, 0.4, accuracy: 0.001)
        XCTAssertEqual(full.echoes[2].opacity, 0.8 / 3.0, accuracy: 0.001)

        // Mirrored right end stays distinctly separated from left end at full scale (183 vs 207).
        let leftEnd = CGPoint(x: full.gradientEndX, y: 464)
        let rightEnd = CGPoint(x: full.gradientEndX, y: 464)
            .applying(HorizonFootpadRidgeGeometry.rightMirrorTransform)
        XCTAssertEqual(leftEnd.x, 183.0, accuracy: 0.001)
        XCTAssertEqual(rightEnd.x, 207.0, accuracy: 0.001)
        XCTAssertEqual(rightEnd.x - leftEnd.x, 24.0, accuracy: 0.001)
    }

    func testFootpadRevealOnlyAffectsBlurTrimAndKeepsMarkersIndependentOfGlow() throws {
        let midReveal = try XCTUnwrap(HorizonFootpadRidgeGeometry.glowMetrics(level: 0.8, reveal: 0.5))
        XCTAssertEqual(midReveal.trimFraction, 0.4, accuracy: 0.001)
        XCTAssertEqual(midReveal.level, 0.8, accuracy: 0.001)
        XCTAssertEqual(midReveal.gradientEndX, 183.0 * 0.8, accuracy: 0.001)

        let activeLeft = HorizonFootpadRidgeGeometry.markerStyle(
            isRight: false, active: true, contactUnavailable: false
        )
        XCTAssertEqual(activeLeft.title, "L")
        XCTAssertEqual(activeLeft.fill, RideHorizonTheme.instrumentIvory)
        XCTAssertFalse(activeLeft.isDashed)

        let inactiveRight = HorizonFootpadRidgeGeometry.markerStyle(
            isRight: true, active: false, contactUnavailable: false
        )
        XCTAssertEqual(inactiveRight.title, "R")
        XCTAssertEqual(inactiveRight.fill, HorizonFootpadRidgeGeometry.markerInactiveFill)
        XCTAssertFalse(inactiveRight.isDashed)

        let unknownRight = HorizonFootpadRidgeGeometry.markerStyle(
            isRight: true, active: false, contactUnavailable: true
        )
        XCTAssertEqual(unknownRight.title, "?")
        XCTAssertTrue(unknownRight.isDashed)

        // Caption halo uses 8 evenly spaced points so diagonal corners do not bleed bright glow.
        let offsets = HorizonFootpadRidgeGeometry.captionOutlineOffsets(radius: 2.5)
        XCTAssertEqual(offsets.count, 8)
        for offset in offsets {
            XCTAssertEqual(hypot(offset.x, offset.y), 2.5, accuracy: 0.001)
        }
    }

    func testFreshPadChannelsSurviveAggregateExpiryAndClearOnLinkLoss() {
        let now = MonotonicMilliseconds(10_000)
        let old = MonotonicMilliseconds(5_000)
        let sample = TelemetrySnapshot(
            at: old,
            footpad: FootpadTelemetry(
                state: 3, contactState: .both, adc1Milliunits: 3_100, adc2Milliunits: 3_000,
                adc1ScaleMaxMilliunits: 3_300, adc2ScaleMaxMilliunits: 3_300),
            footpadContactObservedAt: now, footpadAdc1ObservedAt: now, footpadAdc2ObservedAt: old)
        var overlay = HorizonFootpadRidgeOverlay(
            vehicleKind: .onewheel, telemetry: sample, now: now, isStale: true, operatingLabel: .dataStale)
        let partial = overlay.projection(at: now)
        XCTAssertEqual(partial.mode, .analog)
        XCTAssertEqual(partial.contactSummary, .bothActive)
        XCTAssertGreaterThan(partial.leftGlowPermille, 0)
        XCTAssertEqual(partial.rightGlowPermille, 0)
        for label in [MobileHorizonOperatingLabelDto.signalLost, .reconnecting, .waitingForData] {
            overlay.operatingLabel = label
            let missing = overlay.projection(at: now)
            XCTAssertEqual(missing.mode, .unavailable)
            XCTAssertEqual(missing.contactSummary, .unavailable)
        }
    }

    func testDecodedContactDrivesMarkersWithoutChangingFreshAsymmetricGlow() {
        let now = MonotonicMilliseconds(20_000)
        // Onewheel FM status bits: 0x02 left, 0x04 right. Every raw state below
        // contradicts its decoded contact, so only the decoded value may drive markers.
        let cases:
            [(
                contact: FootpadContactState?,
                rawState: UInt8,
                summary: MobileHorizonFootpadContactSummaryDto,
                left: Bool,
                right: Bool
            )] = [
                (.left, 0x06, .leftOnly, true, false),
                (.right, 0x02, .rightOnly, false, true),
                (.both, 0x00, .bothActive, true, true),
                (FootpadContactState.none, 0x04, .noContact, false, false),
                (nil, 0x06, .unavailable, false, false),
            ]

        // 1200 / 3300 and 2400 / 3300 truncated to permille.
        let expectedLeftGlow: UInt16 = 363
        let expectedRightGlow: UInt16 = 727

        for testCase in cases {
            let sample = TelemetrySnapshot(
                at: now,
                footpad: FootpadTelemetry(
                    state: testCase.rawState,
                    contactState: testCase.contact,
                    adc1Milliunits: 1_200,
                    adc2Milliunits: 2_400,
                    adc1ScaleMaxMilliunits: 3_300,
                    adc2ScaleMaxMilliunits: 3_300),
                footpadContactObservedAt: now,
                footpadAdc1ObservedAt: now,
                footpadAdc2ObservedAt: now)
            let overlay = HorizonFootpadRidgeOverlay(vehicleKind: .onewheel, telemetry: sample, now: now)
            let projection = overlay.projection(at: now)
            let label = "contact \(String(describing: testCase.contact))"

            XCTAssertEqual(projection.mode, .analog, label)
            // Contact changes never disturb the two fresh, asymmetric ADC channels.
            XCTAssertEqual(projection.leftGlowPermille, expectedLeftGlow, label)
            XCTAssertEqual(projection.rightGlowPermille, expectedRightGlow, label)
            XCTAssertEqual(projection.contactSummary, testCase.summary, label)
            XCTAssertEqual(projection.leftContact, testCase.left, label)
            XCTAssertEqual(projection.rightContact, testCase.right, label)
        }
    }

    func testFootpadChannelQualificationAllowsValidZeroAndRejectsStaleOrUntrustedScale() {
        func project(scale: UInt16?, observedAt: UInt64) -> MobileHorizonFootpadRidgeDto {
            mobileProjectHorizonFootpadRidgeTimed(
                input: MobileHorizonFootpadRidgeInputDto(
                    vehicleKind: .onewheel,
                    footpad: MobileFootpadTelemetryV2Dto(
                        state: 0, contactState: nil,
                        adc1: MobileFootpadAdcReadingDto(milliunits: 0, scaleMaxMilliunits: scale),
                        adc2: MobileFootpadAdcReadingDto(milliunits: 2000, scaleMaxMilliunits: 3300)
                    ),
                    contactObservedAtMs: nil, adc1ObservedAtMs: observedAt, adc2ObservedAtMs: 5000, nowMs: 5000
                ))
        }
        let zero = project(scale: 3300, observedAt: 4500)
        XCTAssertTrue(zero.leftChannelAvailable)
        XCTAssertEqual(zero.leftGlowPermille, 0)
        XCTAssertFalse(project(scale: nil, observedAt: 4500).leftChannelAvailable)
        XCTAssertFalse(project(scale: 0, observedAt: 4500).leftChannelAvailable)
        let expired = project(scale: 3300, observedAt: 100)
        XCTAssertFalse(expired.leftChannelAvailable)
        XCTAssertTrue(expired.rightChannelAvailable)
    }

    func testVisualAlertTokensAndBadgeForegroundMatchReference() {
        XCTAssertEqual(RideHorizonVisualAlert.caution.edgeWidth, 2.5)
        XCTAssertEqual(RideHorizonVisualAlert.caution.washOpacity, 0.055, accuracy: 0.0001)
        XCTAssertEqual(RideHorizonVisualAlert.caution.edgeGlowOpacity, 0.38, accuracy: 0.0001)
        XCTAssertEqual(RideHorizonVisualAlert.caution.badgeForeground, RideHorizonTheme.badgeWarningInk)

        XCTAssertEqual(RideHorizonVisualAlert.alarm.edgeWidth, 5.0)
        XCTAssertEqual(RideHorizonVisualAlert.alarm.washOpacity, 0.105, accuracy: 0.0001)
        XCTAssertEqual(RideHorizonVisualAlert.alarm.edgeGlowOpacity, 0.52, accuracy: 0.0001)
        XCTAssertEqual(RideHorizonVisualAlert.alarm.badgeForeground, RideHorizonTheme.badgeWarningInk)

        XCTAssertNil(RideHorizonVisualAlert.stale.washTint)
        XCTAssertNil(RideHorizonVisualAlert.stale.edgeColor)
        XCTAssertEqual(RideHorizonVisualAlert.stale.edgeWidth, 0)
        XCTAssertEqual(RideHorizonVisualAlert.stale.badgeForeground, RideHorizonTheme.instrumentIvory)

        XCTAssertEqual(
            RideHorizonStatusState.stale.pillSpec?.text,
            pevLocalizedText("ride.cockpit.telemetry_lost")
        )
        XCTAssertEqual(RideHorizonStatusState.stale.pillSpec?.identifier, "ride.cockpit.stale")
        XCTAssertEqual(RideHorizonStatusState.caution.pillSpec?.identifier, "ride.cockpit.caution")
        XCTAssertEqual(
            RideHorizonStatusState.alarm(title: "Motor hot · 89°C").pillSpec?.identifier,
            "ride.cockpit.warning"
        )
        XCTAssertNil(RideHorizonStatusState.healthy.pillSpec)
        XCTAssertNil(RideHorizonStatusState.unavailable.pillSpec)
    }

    func testDeviceCautionKeepsItsOwnTitleAndYieldsToSignalLoss() {
        func status(_ severity: MobileHorizonWarningSeverityDto, stale: Bool = false) -> RideHorizonStatusState {
            RideHorizonStatusState.resolve(
                isStale: stale, warningTitle: "Power limited", warningSeverity: severity,
                headroomPermille: nil, trend: .unavailable, alarmThresholdPermille: 200)
        }
        XCTAssertEqual(status(.caution).pillSpec?.text, "Power limited")
        XCTAssertEqual(status(.caution).visualAlert, .caution)
        XCTAssertEqual(status(.critical).visualAlert, .alarm)
        XCTAssertEqual(status(.caution, stale: true), .stale)
        let simultaneous = RideHorizonStatusState.resolve(
            isStale: false, warningTitle: "Power limited", warningSeverity: .caution,
            headroomPermille: 150, trend: .nearLimit, alarmThresholdPermille: 200)
        XCTAssertEqual(simultaneous, .alarm(title: "Headroom alarm"))
    }

    func testPowerPulseRepeatsWhileSkyKeepsDriftingAcrossTravelerCycles() {
        for time in [0.0, 0.51, 1.65] {
            let stationary = HorizonMotion.powerPulse(elapsed: time, reduceMotion: true)
            XCTAssertEqual(stationary.opacity, 1)
            XCTAssertEqual(stationary.scale, 1)
        }
        XCTAssertEqual(HorizonMotion.powerPulse(elapsed: 0).scale, 0.05, accuracy: 0.001)
        XCTAssertEqual(HorizonMotion.powerPulse(elapsed: 0.51).opacity, 1, accuracy: 0.001)
        XCTAssertEqual(HorizonMotion.powerPulse(elapsed: 0.85).scale, 0.525, accuracy: 0.001)
        XCTAssertEqual(HorizonMotion.powerPulse(elapsed: 1.7).opacity, 0, accuracy: 0.001)
        XCTAssertEqual(HorizonMotion.powerPulse(elapsed: 2.21).opacity, 1, accuracy: 0.001)
        XCTAssertEqual(HorizonMotion.alternateEased(7, duration: 14), 0.5, accuracy: 0.001)
        XCTAssertEqual(HorizonMotion.alternateEased(14, duration: 14), 1, accuracy: 0.001)
        XCTAssertEqual(HorizonMotion.alternateEased(28, duration: 14), 0, accuracy: 0.001)
    }

    func testRenderedRoadShowsTravelAndChargeSparkOnlyWhileActive() throws {
        func frame(
            _ time: Double, moving: Bool = false, charging: Bool = false, spark: Bool = false, stale: Bool = false
        ) throws -> Data {
            let renderer = ImageRenderer(
                content: RideHorizonBackdrop(
                    isStale: stale, animationPhase: time, isMoving: moving, isCharging: charging,
                    chargeProgressPercent: 68, chargeSparkActive: spark
                ).frame(width: 390, height: 470)
            )
            renderer.scale = 1
            let image = try XCTUnwrap(renderer.cgImage)
            return try XCTUnwrap(image.dataProvider?.data) as Data
        }
        // Hold the sky clock fixed so a moving cloud cannot satisfy a road assertion.
        func roadDiffers(_ a: Data, _ b: Data) -> Bool {
            zip(a.suffix(130 * 390 * 4), b.suffix(130 * 390 * 4)).contains { abs(Int($0) - Int($1)) > 8 }
        }
        XCTAssertTrue(try roadDiffers(frame(3.5, moving: true), frame(3.5)))
        XCTAssertTrue(try roadDiffers(frame(1.8, charging: true, spark: true), frame(1.8, charging: true)))
        XCTAssertFalse(try roadDiffers(frame(3.6, charging: true, spark: true), frame(3.6, charging: true)))
        XCTAssertFalse(
            try roadDiffers(frame(1.8, charging: true, spark: true, stale: true), frame(3.5, moving: true, stale: true))
        )
    }

    func testHorizonMotionEaseInOutMatchesEndpointsAndSymmetry() {
        XCTAssertEqual(HorizonMotion.easeInOut(0.0), 0.0, accuracy: 0.001)
        XCTAssertEqual(HorizonMotion.easeInOut(0.5), 0.5, accuracy: 0.005)
        XCTAssertEqual(HorizonMotion.easeInOut(1.0), 1.0, accuracy: 0.001)
        XCTAssertLessThan(HorizonMotion.easeInOut(0.25), 0.25)
        XCTAssertGreaterThan(HorizonMotion.easeInOut(0.75), 0.75)
    }

    func testSignalSaturationMatchesStatesOfflineAndReducedMotionRules() {
        XCTAssertEqual(HorizonMotion.offlineSaturation, 0.16, accuracy: 0.0001)
        XCTAssertEqual(HorizonMotion.restoreColorDuration, 0.45, accuracy: 0.0001)

        XCTAssertEqual(
            HorizonMotion.signalSaturation(isStale: true, reduceMotion: false, animatedSaturation: 1.0),
            0.16,
            accuracy: 0.0001
        )
        XCTAssertEqual(
            HorizonMotion.signalSaturation(isStale: true, reduceMotion: true, animatedSaturation: 1.0),
            0.16,
            accuracy: 0.0001
        )
        XCTAssertEqual(
            HorizonMotion.signalSaturation(isStale: false, reduceMotion: true, animatedSaturation: 0.42),
            1.0,
            accuracy: 0.0001
        )
        XCTAssertEqual(
            HorizonMotion.signalSaturation(isStale: false, reduceMotion: false, animatedSaturation: 0.42),
            0.42,
            accuracy: 0.0001
        )
    }

    func testStandaloneAndHostOwnedSignalSaturationAvoidDoubleDesaturation() throws {
        func renderBytes<V: View>(_ view: V) throws -> Data {
            let renderer = ImageRenderer(content: view.frame(width: 390, height: 470))
            renderer.scale = 1
            let image = try XCTUnwrap(renderer.cgImage)
            return try XCTUnwrap(image.dataProvider?.data) as Data
        }

        func maxDelta(_ lhs: Data, _ rhs: Data) -> Int {
            guard lhs.count == rhs.count else { return .max }
            return zip(lhs, rhs).reduce(into: 0) { result, pair in
                let delta = abs(Int(pair.0) - Int(pair.1))
                if delta > result { result = delta }
            }
        }

        let scene = MobileHorizonScenePreferencesDto(season: .summer, skyTime: .sunset)
        let liveBackdrop = try renderBytes(
            RideHorizonBackdrop(isStale: false, scene: scene, animationPhase: 0, isMoving: false, isCharging: false)
        )
        let expectedOfflineBackdrop = try renderBytes(
            RideHorizonBackdrop(isStale: false, scene: scene, animationPhase: 0, isMoving: false, isCharging: false)
                .saturation(0.16)
        )
        let standaloneStaleBackdrop = try renderBytes(
            RideHorizonBackdrop(isStale: true, scene: scene, animationPhase: 0, isMoving: false, isCharging: false)
        )
        let hostOwnedStaleBackdrop = try renderBytes(
            RideHorizonBackdrop(isStale: true, scene: scene, animationPhase: 0, isMoving: false, isCharging: false)
                .environment(\.horizonHostOwnsSignalSaturation, true)
        )
        XCTAssertLessThanOrEqual(maxDelta(standaloneStaleBackdrop, expectedOfflineBackdrop), 1)
        XCTAssertLessThanOrEqual(maxDelta(hostOwnedStaleBackdrop, liveBackdrop), 1)
        XCTAssertGreaterThan(maxDelta(standaloneStaleBackdrop, liveBackdrop), 8)

        let now = MonotonicMilliseconds(10_000)
        let sample = TelemetrySnapshot(
            at: now,
            footpad: FootpadTelemetry(
                state: 3, contactState: .both, adc1Milliunits: 3_100, adc2Milliunits: 3_000,
                adc1ScaleMaxMilliunits: 3_300, adc2ScaleMaxMilliunits: 3_300),
            footpadContactObservedAt: now, footpadAdc1ObservedAt: now, footpadAdc2ObservedAt: now
        )
        let liveRidges = try renderBytes(
            HorizonFootpadRidgeOverlay(
                vehicleKind: .onewheel, telemetry: sample, now: now, scene: scene, isStale: false,
                operatingLabel: .dataStale
            )
        )
        let expectedOfflineRidges = try renderBytes(
            HorizonFootpadRidgeOverlay(
                vehicleKind: .onewheel, telemetry: sample, now: now, scene: scene, isStale: false,
                operatingLabel: .dataStale
            )
            .saturation(0.16)
        )
        let standaloneStaleRidges = try renderBytes(
            HorizonFootpadRidgeOverlay(
                vehicleKind: .onewheel, telemetry: sample, now: now, scene: scene, isStale: true,
                operatingLabel: .dataStale
            )
        )
        let hostOwnedStaleRidges = try renderBytes(
            HorizonFootpadRidgeOverlay(
                vehicleKind: .onewheel, telemetry: sample, now: now, scene: scene, isStale: true,
                operatingLabel: .dataStale
            )
            .environment(\.horizonHostOwnsSignalSaturation, true)
        )
        XCTAssertLessThanOrEqual(maxDelta(standaloneStaleRidges, expectedOfflineRidges), 1)
        XCTAssertLessThanOrEqual(maxDelta(hostOwnedStaleRidges, liveRidges), 1)
        XCTAssertGreaterThan(maxDelta(standaloneStaleRidges, liveRidges), 8)
    }
}
