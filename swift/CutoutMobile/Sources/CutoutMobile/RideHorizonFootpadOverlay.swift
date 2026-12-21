import CutoutMobileFFI
import Foundation
import SwiftUI

/// VoiceOver and caption semantics for the integrated Horizon footpad ridges.
enum RideHorizonFootpadAccessibility {
    static func isContactUnavailable(_ state: MobileHorizonFootpadContactSummaryDto) -> Bool {
        state == .unavailable
    }

    static func contactText(_ state: MobileHorizonFootpadContactSummaryDto) -> String {
        switch state {
        case .bothActive: pevLocalizedText("footpad.contact.both")
        case .leftOnly: pevLocalizedText("footpad.contact.left")
        case .rightOnly: pevLocalizedText("footpad.contact.right")
        case .noContact: pevLocalizedText("footpad.contact.none")
        case .unavailable: pevLocalizedText("footpad.unavailable")
        }
    }

    static func ridgeCaption(_ state: MobileHorizonFootpadContactSummaryDto) -> String {
        switch state {
        case .bothActive: pevLocalizedText("ride.horizon.pads.both")
        case .leftOnly: pevLocalizedText("ride.horizon.pads.left")
        case .rightOnly: pevLocalizedText("ride.horizon.pads.right")
        case .noContact: pevLocalizedText("ride.horizon.pads.none")
        case .unavailable: pevLocalizedText("ride.horizon.pads.unavailable")
        }
    }

    static func value(
        contactSummary: MobileHorizonFootpadContactSummaryDto,
        leftChannelAvailable: Bool,
        rightChannelAvailable: Bool
    ) -> String {
        let leftAvailability = pevLocalizedText(
            leftChannelAvailable ? "readback.availability.available" : "readback.availability.unavailable")
        let rightAvailability = pevLocalizedText(
            rightChannelAvailable ? "readback.availability.available" : "readback.availability.unavailable")
        return pevLocalizedText(
            "footpad.accessibility.summary",
            pevLocalizedText("footpad.adc1"),
            leftAvailability,
            pevLocalizedText("footpad.adc2"),
            rightAvailability,
            contactText(contactSummary)
        )
    }
}

/// Pure geometry and glow math matching `contactRidges` in `docs/mockups/ride-cockpit/horizon-drive.html`.
///
/// The curve spans `x in [0, 183]` in the `390 x 470` reference space; the right ridge mirrors it
/// via `translate(390, 0) scale(-1, 1)`. Gradient stops and endpoints are evaluated inside the
/// unmirrored curve space so both ridges share identical math and stay separated at full signal.
enum HorizonFootpadRidgeGeometry {
    struct EchoSpec: Equatable, Sendable {
        let offsetY: Double
        let trimFraction: Double
        let opacity: Double
    }

    struct RidgeGlowMetrics: Equatable, Sendable {
        let level: Double
        let trimFraction: Double
        let gradientEndX: Double
        let blurStrokeWidth: Double
        let blurOpacity: Double
        let coreStrokeWidth: Double
        let coreOpacity: Double
        let echoes: [EchoSpec]
    }

    struct MarkerStyle: Equatable, Sendable {
        let title: String
        let fill: Color
        let stroke: Color
        let textColor: Color
        let isDashed: Bool
    }

    static let curveMaxX: Double = 183.0
    static let markerRadius: Double = 16.0
    static let leftMarkerCenter = CGPoint(x: 35.0, y: 436.0)
    static let rightMarkerCenter = CGPoint(x: 355.0, y: 436.0)
    static let captionCenter = CGPoint(x: 195.0, y: 426.5)

    static let bankFill = Color(red: 0x15 / 255.0, green: 0x12 / 255.0, blue: 0x20 / 255.0)
    static let crestStroke = Color(red: 0x71 / 255.0, green: 0x66 / 255.0, blue: 0x7A / 255.0)
    static let glowEdgeColor = Color(red: 0xEF / 255.0, green: 0x60 / 255.0, blue: 0x3E / 255.0)
    static let glowTipColor = Color(red: 1.0, green: 0xF5 / 255.0, blue: 0xCC / 255.0)
    static let markerInactiveFill = Color(red: 0x18 / 255.0, green: 0x16 / 255.0, blue: 0x22 / 255.0)
    static let markerActiveInk = Color(red: 0x21 / 255.0, green: 0x15 / 255.0, blue: 0x22 / 255.0)

    static let referenceCurve: Path = {
        var path = Path()
        path.move(to: CGPoint(x: 0, y: 382))
        path.addQuadCurve(to: CGPoint(x: 65, y: 414), control: CGPoint(x: 32, y: 390))
        path.addCurve(
            to: CGPoint(x: 183, y: 464),
            control1: CGPoint(x: 98, y: 438),
            control2: CGPoint(x: 134, y: 441)
        )
        return path
    }()

    static let referenceBank: Path = {
        var path = referenceCurve
        path.addLine(to: CGPoint(x: 184, y: 471))
        path.addLine(to: CGPoint(x: -4, y: 471))
        path.closeSubpath()
        return path
    }()

    static let rightMirrorTransform = CGAffineTransform(a: -1, b: 0, c: 0, d: 1, tx: 390, ty: 0)

    static func normalizedLevel(permille: UInt16) -> Double {
        max(0.0, min(1.0, Double(permille) / 1_000.0))
    }

    /// Computes continuous monotonic glow width, brightness, length, gradient span, and contour echoes.
    static func glowMetrics(level rawLevel: Double, reveal: Double = 1.0) -> RidgeGlowMetrics? {
        let level = max(0.0, min(1.0, rawLevel))
        let clampedReveal = max(0.0, min(1.0, reveal))
        guard level > 0.0 else { return nil }
        let trimFraction = level * clampedReveal
        let echoes = (0..<3).map { index -> EchoSpec in
            let maxRatio = (90.0 - 9.0 * Double(index)) / 100.0
            return EchoSpec(
                offsetY: 10.0 + Double(index) * 7.0,
                trimFraction: min(1.0, level * maxRatio),
                opacity: (0.8 * level) / Double(1 + index)
            )
        }
        return RidgeGlowMetrics(
            level: level,
            trimFraction: trimFraction,
            gradientEndX: curveMaxX * level,
            blurStrokeWidth: 12.0 + 18.0 * level,
            blurOpacity: 0.2 + 0.55 * level,
            coreStrokeWidth: 3.0 + 8.0 * level,
            coreOpacity: 0.65 + 0.35 * level,
            echoes: echoes
        )
    }

    /// Resolves marker appearance strictly from decoded contact state, never from glow intensity.
    static func markerStyle(
        isRight: Bool,
        active: Bool,
        contactUnavailable: Bool
    ) -> MarkerStyle {
        let title = contactUnavailable ? "?" : (isRight ? "R" : "L")
        let fill = active ? RideHorizonTheme.instrumentIvory : markerInactiveFill
        let stroke = active ? RideHorizonTheme.instrumentIvory : RideHorizonTheme.instrumentMuted
        let textColor = active ? markerActiveInk : RideHorizonTheme.instrumentIvory
        return MarkerStyle(
            title: title,
            fill: fill,
            stroke: stroke,
            textColor: textColor,
            isDashed: contactUnavailable
        )
    }

    /// Eight-direction circular ring approximating SVG `paint-order="stroke" stroke-width="5"`.
    static func captionOutlineOffsets(radius: Double) -> [CGPoint] {
        (0..<8).map { index in
            let angle = Double(index) * (Double.pi / 4.0)
            return CGPoint(x: cos(angle) * radius, y: sin(angle) * radius)
        }
    }

    static func hasQualifiedChannel(
        value: Int32?,
        scaleMaxMilliunits: UInt16?,
        observedAt: MonotonicMilliseconds?,
        now: MonotonicMilliseconds
    ) -> Bool {
        guard value != nil, let scaleMaxMilliunits, scaleMaxMilliunits > 0 else { return false }
        return RideDisplayPolicy.telemetryIsFresh(observedAt: observedAt, now: now)
    }

    static func mapFootpadDto(_ footpad: FootpadTelemetry?) -> MobileFootpadTelemetryV2Dto? {
        footpad.map { pad in
            let contact = pad.contactState.map { state -> MobileFootpadContactState in
                switch state {
                case .none: .none
                case .left: .left
                case .right: .right
                case .both: .both
                }
            }
            return MobileFootpadTelemetryV2Dto(
                state: pad.state,
                contactState: contact,
                adc1: pad.adc1Milliunits.map {
                    MobileFootpadAdcReadingDto(
                        milliunits: $0,
                        scaleMaxMilliunits: pad.adc1ScaleMaxMilliunits
                    )
                },
                adc2: pad.adc2Milliunits.map {
                    MobileFootpadAdcReadingDto(
                        milliunits: $0,
                        scaleMaxMilliunits: pad.adc2ScaleMaxMilliunits
                    )
                }
            )
        }
    }
}

/// Integrated left and right footpad ridges painted into the Balance foreground landscape.
///
/// Glow width, brightness, length, and gradient span respond independently to each qualified ADC
/// channel. Filled L/R markers and the short contact caption respond solely to decoded contact.
struct HorizonFootpadRidgeOverlay: View {
    @Environment(\.horizonReduceMotion) private var reduceMotion
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    let vehicleKind: MobileVehicleKindDto
    let telemetry: TelemetrySnapshot?
    let now: MonotonicMilliseconds?
    var scene: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset)
    var isStale: Bool = false
    var operatingLabel: MobileHorizonOperatingLabelDto? = nil
    var padGlowEngaged: Bool = false

    // Only a verified link can report newer contact or ADC samples after the
    // aggregate expires. Let the Rust projection age those channels separately.
    private var effectiveTelemetry: TelemetrySnapshot? {
        !isStale || operatingLabel == .dataStale ? telemetry : nil
    }

    func projection(at nowMs: MonotonicMilliseconds) -> MobileHorizonFootpadRidgeDto {
        return mobileProjectHorizonFootpadRidgeTimed(
            input: MobileHorizonFootpadRidgeInputDto(
                vehicleKind: vehicleKind,
                footpad: HorizonFootpadRidgeGeometry.mapFootpadDto(effectiveTelemetry?.footpad),
                contactObservedAtMs: effectiveTelemetry?.footpadContactObservedAt?.rawValue,
                adc1ObservedAtMs: effectiveTelemetry?.footpadAdc1ObservedAt?.rawValue,
                adc2ObservedAtMs: effectiveTelemetry?.footpadAdc2ObservedAt?.rawValue,
                nowMs: nowMs.rawValue
            )
        )
    }

    var body: some View {
        let projectionNow = now ?? .init(UInt64(ProcessInfo.processInfo.systemUptime * 1_000))
        let state = projection(at: projectionNow)
        if state.mode == .hidden {
            EmptyView()
        } else {
            let footpad = effectiveTelemetry?.footpad
            let leftChannelAvailable = HorizonFootpadRidgeGeometry.hasQualifiedChannel(
                value: footpad?.adc1Milliunits,
                scaleMaxMilliunits: footpad?.adc1ScaleMaxMilliunits,
                observedAt: effectiveTelemetry?.footpadAdc1ObservedAt,
                now: projectionNow
            )
            let rightChannelAvailable = HorizonFootpadRidgeGeometry.hasQualifiedChannel(
                value: footpad?.adc2Milliunits,
                scaleMaxMilliunits: footpad?.adc2ScaleMaxMilliunits,
                observedAt: effectiveTelemetry?.footpadAdc2ObservedAt,
                now: projectionNow
            )
            // Keep internal palette full-saturation; outer horizonSignalSaturation applies the single .16 filter.
            let palette = RideHorizonSceneColors.resolve(scene, isStale: false)
            let highContrast = colorSchemeContrast == .increased
            let animatedEngagement = padGlowEngaged && !reduceMotion && !isStale && state.mode == .analog

            // Drive actual intermediate Canvas frames. Contact and the bright core
            // read the current sample immediately, regardless of the blur timeline.
            KeyframeAnimator(initialValue: 1.0, trigger: animatedEngagement) { progress in
                let revealFraction = animatedEngagement ? progress : 1.0
                Canvas(rendersAsynchronously: false) { context, size in
                    guard size.width > 0, size.height > 0 else { return }

                    let scaleX = size.width / HorizonArtworkGeometry.referenceWidth
                    let scaleY = min(scaleX, size.height / HorizonArtworkGeometry.referenceHeight)
                    let uniformScale = min(scaleX, scaleY)
                    let baseTransform = CGAffineTransform(
                        a: scaleX,
                        b: 0,
                        c: 0,
                        d: scaleY,
                        tx: 0,
                        ty: size.height - HorizonArtworkGeometry.referenceHeight * scaleY
                    )

                    let unknownContact = RideHorizonFootpadAccessibility.isContactUnavailable(
                        state.contactSummary
                    )
                    let crestColor =
                        highContrast
                        ? RideHorizonTheme.instrumentMuted
                        : HorizonFootpadRidgeGeometry.crestStroke
                    let glowPermilles: [UInt16] = [state.leftGlowPermille, state.rightGlowPermille]

                    for index in 0..<2 {
                        let isRight = index == 1
                        let sideTransform =
                            isRight
                            ? HorizonFootpadRidgeGeometry.rightMirrorTransform.concatenating(baseTransform)
                            : baseTransform

                        context.fill(
                            HorizonFootpadRidgeGeometry.referenceBank.applying(sideTransform),
                            with: .color(HorizonFootpadRidgeGeometry.bankFill)
                        )
                        context.stroke(
                            HorizonFootpadRidgeGeometry.referenceCurve.applying(sideTransform),
                            with: .color(crestColor),
                            style: StrokeStyle(
                                lineWidth: 1.5 * uniformScale,
                                dash: unknownContact ? [4 * uniformScale, 6 * uniformScale] : []
                            )
                        )

                        guard state.mode == .analog else { continue }
                        let level = HorizonFootpadRidgeGeometry.normalizedLevel(permille: glowPermilles[index])
                        guard
                            let metrics = HorizonFootpadRidgeGeometry.glowMetrics(
                                level: level,
                                reveal: revealFraction
                            )
                        else { continue }

                        let gradient = Gradient(stops: [
                            .init(color: HorizonFootpadRidgeGeometry.glowEdgeColor, location: 0.0),
                            .init(color: palette.accent, location: 0.6),
                            .init(color: HorizonFootpadRidgeGeometry.glowTipColor, location: 1.0),
                        ])
                        let gradStart = CGPoint(x: 0, y: 0).applying(sideTransform)
                        let gradEnd = CGPoint(x: metrics.gradientEndX, y: 0).applying(sideTransform)
                        let shading: GraphicsContext.Shading = .linearGradient(
                            gradient,
                            startPoint: gradStart,
                            endPoint: gradEnd
                        )

                        // Pass 1: blurred ambient ridge glow (reveals over 800 ms on engagement unless reduced motion).
                        let glowPath = HorizonFootpadRidgeGeometry.referenceCurve
                            .trimmedPath(from: 0, to: metrics.trimFraction)
                            .applying(sideTransform)
                        context.drawLayer { layer in
                            layer.opacity = metrics.blurOpacity
                            layer.addFilter(.blur(radius: 5.0 * uniformScale))
                            layer.stroke(
                                glowPath,
                                with: shading,
                                style: StrokeStyle(
                                    lineWidth: metrics.blurStrokeWidth * uniformScale,
                                    lineCap: .round
                                )
                            )
                        }

                        // Pass 2: crisp ridge core.
                        let corePath = HorizonFootpadRidgeGeometry.referenceCurve
                            .trimmedPath(from: 0, to: metrics.level)
                            .applying(sideTransform)
                        var coreContext = context
                        coreContext.opacity = metrics.coreOpacity
                        coreContext.stroke(
                            corePath,
                            with: shading,
                            style: StrokeStyle(
                                lineWidth: metrics.coreStrokeWidth * uniformScale,
                                lineCap: .round
                            )
                        )

                        // Pass 3: three descending contour echo lines sharing the same gradient span.
                        for echo in metrics.echoes {
                            let echoTransform = CGAffineTransform(translationX: 0, y: echo.offsetY)
                                .concatenating(sideTransform)
                            let echoPath = HorizonFootpadRidgeGeometry.referenceCurve
                                .trimmedPath(from: 0, to: echo.trimFraction)
                                .applying(echoTransform)
                            var echoContext = context
                            echoContext.opacity = echo.opacity
                            echoContext.stroke(
                                echoPath,
                                with: shading,
                                style: StrokeStyle(
                                    lineWidth: 2.0 * uniformScale,
                                    lineCap: .round
                                )
                            )
                        }
                    }

                    // Independent decoded contact markers (L / R / ?).
                    let radius = HorizonFootpadRidgeGeometry.markerRadius * uniformScale
                    let markers: [(isRight: Bool, refCenter: CGPoint, active: Bool)] = [
                        (false, HorizonFootpadRidgeGeometry.leftMarkerCenter, state.leftContact),
                        (true, HorizonFootpadRidgeGeometry.rightMarkerCenter, state.rightContact),
                    ]
                    for marker in markers {
                        let center = marker.refCenter.applying(baseTransform)
                        let style = HorizonFootpadRidgeGeometry.markerStyle(
                            isRight: marker.isRight,
                            active: marker.active,
                            contactUnavailable: unknownContact
                        )
                        let circle = Path(
                            ellipseIn: CGRect(
                                x: center.x - radius,
                                y: center.y - radius,
                                width: radius * 2,
                                height: radius * 2
                            )
                        )
                        context.fill(circle, with: .color(style.fill))
                        context.stroke(
                            circle,
                            with: .color(style.stroke),
                            style: StrokeStyle(
                                lineWidth: 2.0 * uniformScale,
                                dash: style.isDashed ? [3 * uniformScale, 4 * uniformScale] : []
                            )
                        )
                        let label = Text(style.title)
                            .font(.system(size: 17.0 * uniformScale, weight: .bold))
                            .foregroundColor(style.textColor)
                        context.draw(label, at: center, anchor: .center)
                    }

                    // Center contact caption with continuous 8-point stroke halo for full-glow readability.
                    let captionString = RideHorizonFootpadAccessibility.ridgeCaption(state.contactSummary)
                    let captionPoint = HorizonFootpadRidgeGeometry.captionCenter.applying(baseTransform)
                    let outlineText = Text(captionString)
                        .font(.system(size: 16.0 * uniformScale, weight: .semibold))
                        .foregroundColor(HorizonFootpadRidgeGeometry.bankFill)
                    for offset in HorizonFootpadRidgeGeometry.captionOutlineOffsets(radius: 2.5 * uniformScale) {
                        context.draw(
                            outlineText,
                            at: CGPoint(x: captionPoint.x + offset.x, y: captionPoint.y + offset.y),
                            anchor: .center
                        )
                    }
                    let captionText = Text(captionString)
                        .font(.system(size: 16.0 * uniformScale, weight: .semibold))
                        .foregroundColor(RideHorizonTheme.instrumentIvory)
                    context.draw(captionText, at: captionPoint, anchor: .center)
                }
                .accessibilityHidden(true)
            } keyframes: { _ in
                KeyframeTrack {
                    MoveKeyframe(animatedEngagement ? 0.0 : 1.0)
                    LinearKeyframe(1.0, duration: animatedEngagement ? 0.8 : 0, timingCurve: .easeOut)
                }
            }
            .horizonSignalSaturation(isStale: isStale)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(pevLocalizedText("footpad.title"))
            .accessibilityValue(
                RideHorizonFootpadAccessibility.value(
                    contactSummary: state.contactSummary,
                    leftChannelAvailable: leftChannelAvailable,
                    rightChannelAvailable: rightChannelAvailable
                )
            )
            .accessibilityIdentifier("ride.horizon.footpad-ridges")
        }
    }
}
