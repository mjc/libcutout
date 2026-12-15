import CutoutMobileFFI
import Foundation
import SwiftUI

/// Fixed illustrated sunset palette for the Horizon Ride cockpit face.
public enum RideHorizonTheme {
    public static let canvas = Color(red: 0x12 / 255.0, green: 0x10 / 255.0, blue: 0x19 / 255.0)
    public static let elevatedSurface = Color(red: 0x1B / 255.0, green: 0x16 / 255.0, blue: 0x24 / 255.0)
    public static let cardSurface = Color(red: 0x17 / 255.0, green: 0x13 / 255.0, blue: 0x20 / 255.0)

    public static let skyStops: [Gradient.Stop] = [
        .init(color: Color(red: 0x16 / 255.0, green: 0x13 / 255.0, blue: 0x26 / 255.0), location: 0.0),
        .init(color: Color(red: 0x3C / 255.0, green: 0x2E / 255.0, blue: 0x54 / 255.0), location: 0.25),
        .init(color: Color(red: 0x7C / 255.0, green: 0x47 / 255.0, blue: 0x64 / 255.0), location: 0.61),
        .init(color: Color(red: 0xFF / 255.0, green: 0x96 / 255.0, blue: 0x6E / 255.0), location: 0.82),
        .init(color: Color(red: 0xFF / 255.0, green: 0xCC / 255.0, blue: 0x82 / 255.0), location: 1.0),
    ]

    public static let haloInner = Color(red: 0xFF / 255.0, green: 0xE9 / 255.0, blue: 0x97 / 255.0).opacity(0.87)
    public static let haloOuter = Color(red: 0xFF / 255.0, green: 0x93 / 255.0, blue: 0x45 / 255.0).opacity(0.0)

    public static let sunColors: [Color] = [
        Color(red: 0xFF / 255.0, green: 0xFE / 255.0, blue: 0xCD / 255.0),
        Color(red: 0xFF / 255.0, green: 0xE5 / 255.0, blue: 0xA1 / 255.0),
        Color(red: 0xFF / 255.0, green: 0xA3 / 255.0, blue: 0x6A / 255.0),
    ]

    public static let cloudStreak = Color(red: 0xFF / 255.0, green: 0xF1 / 255.0, blue: 0xBE / 255.0)
    public static let foregroundDot = Color(red: 0xFF / 255.0, green: 0xC5 / 255.0, blue: 0x97 / 255.0)
    public static let fireflyGlow = Color(red: 0xFF / 255.0, green: 0xE6 / 255.0, blue: 0x80 / 255.0)
    public static let fireflyCore = Color(red: 0xFF / 255.0, green: 0xF0 / 255.0, blue: 0xA6 / 255.0)

    public static let ridgeColors: [Color] = [
        Color(red: 0xDC / 255.0, green: 0x75 / 255.0, blue: 0x65 / 255.0),
        Color(red: 0xA5 / 255.0, green: 0x4F / 255.0, blue: 0x5E / 255.0),
        Color(red: 0x73 / 255.0, green: 0x3B / 255.0, blue: 0x56 / 255.0),
        Color(red: 0x45 / 255.0, green: 0x2A / 255.0, blue: 0x47 / 255.0),
    ]
    public static let nearRidgeTop = Color(red: 0x26 / 255.0, green: 0x1D / 255.0, blue: 0x34 / 255.0)

    public static let trailGlow = Color(red: 0xFF / 255.0, green: 0x80 / 255.0, blue: 0x5C / 255.0)
    public static let trailEndpointGlow = Color(red: 0xFA / 255.0, green: 0x77 / 255.0, blue: 0x53 / 255.0)
    public static let trailColors: [Color] = [
        Color(red: 0xFF / 255.0, green: 0xF1 / 255.0, blue: 0xBF / 255.0),
        Color(red: 0xFF / 255.0, green: 0xAD / 255.0, blue: 0x79 / 255.0),
        Color(red: 0xF7 / 255.0, green: 0x6A / 255.0, blue: 0x58 / 255.0),
    ]

    public static let ink = Color(red: 0xFF / 255.0, green: 0xF5 / 255.0, blue: 0xE8 / 255.0)
    public static let mutedInk = Color(red: 0xC9 / 255.0, green: 0xBD / 255.0, blue: 0xCA / 255.0)
    public static let peach = Color(red: 0xFF / 255.0, green: 0xAD / 255.0, blue: 0x83 / 255.0)
    public static let amber = Color(red: 0xFF / 255.0, green: 0xC2 / 255.0, blue: 0x48 / 255.0)
    public static let coral = Color(red: 0xFF / 255.0, green: 0x68 / 255.0, blue: 0x59 / 255.0)
    public static let stalePlate = Color(red: 0xC1 / 255.0, green: 0xC6 / 255.0, blue: 0xC9 / 255.0)
    public static let bannerInk = Color(red: 0x11 / 255.0, green: 0x0E / 255.0, blue: 0x10 / 255.0)
    public static let barTrack = Color(red: 0x41 / 255.0, green: 0x36 / 255.0, blue: 0x48 / 255.0)
    public static let alarmTick = Color(red: 0xFF / 255.0, green: 0x66 / 255.0, blue: 0x57 / 255.0)
    public static let divider = Color(red: 0x38 / 255.0, green: 0x2E / 255.0, blue: 0x3B / 255.0)

    /// Palette tokens aligned with Horizon's sunset surface for nested shared components
    /// (`RideCockpitTileDeck`, `RideCockpitSessionStrip`, `RideCockpitFootpadBar`).
    public static let cockpitPalette = RideCockpitPaletteTokens(
        palette: .graphiteSignal,
        colorScheme: .dark,
        contrast: .standard,
        canvas: canvas,
        card: cardSurface,
        elevatedCard: elevatedSurface,
        border: divider,
        ink: ink,
        mutedInk: mutedInk,
        accent: peach,
        accentInk: bannerInk,
        safe: peach,
        caution: amber,
        alert: coral,
        barTrack: barTrack,
        staleFill: stalePlate,
        staleInk: bannerInk,
        staleBorder: stalePlate,
        warningFill: coral,
        warningInk: bannerInk,
        warningBorder: coral,
        controlFill: Color.white.opacity(0.14),
        controlInk: ink,
        borderWidth: 1,
        canvasRgba: RideCockpitRgba(red: 0x12, green: 0x10, blue: 0x19),
        cardRgba: RideCockpitRgba(red: 0x17, green: 0x13, blue: 0x20),
        inkRgba: RideCockpitRgba(red: 0xFF, green: 0xF5, blue: 0xE8),
        safeRgba: RideCockpitRgba(red: 0xFF, green: 0xAD, blue: 0x83),
        cautionRgba: RideCockpitRgba(red: 0xFF, green: 0xC2, blue: 0x48),
        alertRgba: RideCockpitRgba(red: 0xFF, green: 0x68, blue: 0x59),
        accentRgba: RideCockpitRgba(red: 0xFF, green: 0xAD, blue: 0x83)
    )
}

/// Precomputed deterministic geometry for the Horizon sunset backdrop in 390x470 reference coordinates.
struct HorizonArtworkGeometry: Sendable {
    struct Star: Sendable {
        let x: Double
        let y: Double
        let radius: Double
        let opacity: Double
    }

    struct CloudStreak: Sendable {
        let x: Double
        let y: Double
        let width: Double
        let height: Double
    }

    struct ForegroundDot: Sendable {
        let x: Double
        let y: Double
        let radius: Double
        let opacity: Double
    }

    struct Firefly: Sendable {
        let x: Double
        let y: Double
    }

    static let referenceWidth: Double = 390
    static let referenceHeight: Double = 470
    static let skyHeight: Double = 358
    static let sunCenter = CGPoint(x: 270, y: 303)
    static let sunRadius: Double = 57
    static let haloCenter = CGPoint(x: 270, y: 314)
    static let haloRadius: Double = 176
    static let trailEndpoint = CGPoint(x: 81, y: 448)

    static let shared = HorizonArtworkGeometry()

    let stars: [Star]
    let cloudStreaks: [CloudStreak]
    let ridgePaths: [Path]
    let foregroundDots: [ForegroundDot]
    let fireflies: [Firefly]
    let trailGlowPath: Path
    let trailFillPath: Path

    private init() {
        var seed: Int64 = 177
        func nextRandom() -> Double {
            seed = (seed * 16807) % 2_147_483_647
            return Double(seed) / 2_147_483_647.0
        }

        var builtStars: [Star] = []
        builtStars.reserveCapacity(61)
        for _ in 0..<61 {
            builtStars.append(
                Star(
                    x: nextRandom() * 390.0,
                    y: nextRandom() * 225.0,
                    radius: 0.35 + nextRandom() * 0.66,
                    opacity: 0.1 + nextRandom() * 0.5
                )
            )
        }
        self.stars = builtStars

        var builtClouds: [CloudStreak] = []
        builtClouds.reserveCapacity(13)
        for _ in 0..<13 {
            builtClouds.append(
                CloudStreak(
                    x: nextRandom() * 350.0,
                    y: 236.0 + nextRandom() * 81.0,
                    width: 32.0 + nextRandom() * 98.0,
                    height: 0.45 + nextRandom() * 1.4
                )
            )
        }
        self.cloudStreaks = builtClouds

        func buildRidge(_ points: [(Double, Double)], roughness: Double) -> Path {
            var path = Path()
            path.move(to: CGPoint(x: -2, y: 470))
            for index in 1..<points.count {
                let (x, y) = points[index - 1]
                let (b, h) = points[index]
                var u = x
                while u < b {
                    let v =
                        y
                        + ((h - y) * (u - x)) / (b - x)
                        + roughness * (sin(u / 6.0) + 0.45 * sin(u / 2.0) + nextRandom() * 1.4)
                    path.addLine(to: CGPoint(x: u, y: (v * 10.0).rounded() / 10.0))
                    u += 1.5
                }
            }
            path.addLine(to: CGPoint(x: 392, y: 405))
            path.addLine(to: CGPoint(x: 392, y: 470))
            path.closeSubpath()
            return path
        }

        self.ridgePaths = [
            buildRidge(
                [
                    (0, 297), (26, 284), (64, 305), (110, 284), (122, 288),
                    (145, 278), (173, 296), (189, 292), (225, 314), (248, 315),
                    (278, 309), (300, 314), (344, 289), (364, 297), (390, 285),
                ],
                roughness: 1.3
            ),
            buildRidge(
                [
                    (0, 279), (51, 299), (74, 292), (117, 314), (145, 307),
                    (192, 326), (224, 324), (259, 339), (322, 311), (339, 313), (390, 297),
                ],
                roughness: 1.5
            ),
            buildRidge(
                [
                    (0, 308), (29, 314), (55, 311), (77, 324), (103, 322),
                    (168, 345), (212, 343), (257, 352), (309, 326), (323, 331),
                    (370, 305), (390, 302),
                ],
                roughness: 1.8
            ),
            buildRidge(
                [
                    (0, 325), (28, 342), (61, 343), (106, 362), (145, 355),
                    (173, 363), (232, 355), (250, 351), (304, 342), (332, 349), (390, 322),
                ],
                roughness: 1.1
            ),
            buildRidge(
                [
                    (0, 346), (26, 356), (73, 363), (139, 381), (219, 370), (306, 361), (390, 337),
                ],
                roughness: 1.1
            ),
        ]

        var builtDots: [ForegroundDot] = []
        builtDots.reserveCapacity(55)
        for _ in 0..<55 {
            let x = nextRandom() * 390.0
            let y = 360.0 + nextRandom() * 15.0 - abs(x - 180.0) * 0.095
            builtDots.append(
                ForegroundDot(
                    x: x,
                    y: y,
                    radius: 0.35 + nextRandom() * 0.85,
                    opacity: 0.32 + nextRandom() * 0.64
                )
            )
        }
        self.foregroundDots = builtDots

        var builtFireflies: [Firefly] = []
        builtFireflies.reserveCapacity(18)
        for _ in 0..<18 {
            builtFireflies.append(
                Firefly(
                    x: nextRandom() * 420.0 - 35.0,
                    y: 365.0 + nextRandom() * 84.0
                )
            )
        }
        self.fireflies = builtFireflies

        var glow = Path()
        glow.move(to: CGPoint(x: 248, y: 347))
        glow.addCurve(
            to: CGPoint(x: 206, y: 367),
            control1: CGPoint(x: 192, y: 357),
            control2: CGPoint(x: 323, y: 357)
        )
        glow.addCurve(
            to: CGPoint(x: 164, y: 390),
            control1: CGPoint(x: 89, y: 377),
            control2: CGPoint(x: 85, y: 384)
        )
        glow.addCurve(
            to: CGPoint(x: 81, y: 446),
            control1: CGPoint(x: 243, y: 396),
            control2: CGPoint(x: 310, y: 408)
        )
        self.trailGlowPath = glow

        var fill = Path()
        fill.move(to: CGPoint(x: 248, y: 347))
        fill.addCurve(
            to: CGPoint(x: 206, y: 367),
            control1: CGPoint(x: 192, y: 357),
            control2: CGPoint(x: 323, y: 357)
        )
        fill.addCurve(
            to: CGPoint(x: 164, y: 390),
            control1: CGPoint(x: 89, y: 377),
            control2: CGPoint(x: 85, y: 384)
        )
        fill.addCurve(
            to: CGPoint(x: 94, y: 448),
            control1: CGPoint(x: 243, y: 396),
            control2: CGPoint(x: 310, y: 408)
        )
        fill.addLine(to: CGPoint(x: 80, y: 451))
        fill.addCurve(
            to: CGPoint(x: 158, y: 393),
            control1: CGPoint(x: 310, y: 410),
            control2: CGPoint(x: 215, y: 398)
        )
        fill.addCurve(
            to: CGPoint(x: 205, y: 366),
            control1: CGPoint(x: 101, y: 388),
            control2: CGPoint(x: 86, y: 376)
        )
        fill.addCurve(
            to: CGPoint(x: 248, y: 347),
            control1: CGPoint(x: 324, y: 356),
            control2: CGPoint(x: 191, y: 357)
        )
        fill.closeSubpath()
        self.trailFillPath = fill
    }
}

/// Portrait layout anchors follow the 390 x 814 Horizon reference, whose ride content
/// ends at y=722 before the host-owned tab divider.
struct HorizonPortraitLayout: Sendable {
    static let referenceContentHeight: CGFloat = 722
    static let referenceScenicHeight: CGFloat = 470

    let compact: Bool
    let scale: CGFloat
    let scenicHeight: CGFloat

    init(visibleHeight: CGFloat) {
        // Keep a compact metrics budget on ordinary phone heights, while letting
        // taller screens use their extra room for a larger scenic instrument.
        compact = visibleHeight < 680
        scale = max(0.55, visibleHeight / Self.referenceContentHeight)
        let summaryClearance =
            visibleHeight >= 680 && visibleHeight < Self.referenceContentHeight
            ? (Self.referenceContentHeight - visibleHeight) * 0.36
            : 0
        scenicHeight = (Self.referenceScenicHeight * scale - summaryClearance).rounded()
    }
}

/// Deterministic cached sunset backdrop for the Horizon cockpit face.
public struct RideHorizonBackdrop: View, Equatable {
    public var isStale: Bool
    public var scene: MobileHorizonScenePreferencesDto

    public init(
        isStale: Bool = false, scene: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset)
    ) {
        self.isStale = isStale
        self.scene = scene
    }

    public var body: some View {
        Canvas(rendersAsynchronously: false) { context, size in
            guard size.width > 0, size.height > 0 else { return }

            let geometry = HorizonArtworkGeometry.shared
            let scaleX = size.width / HorizonArtworkGeometry.referenceWidth
            let ridgeScaleY = min(scaleX, size.height / HorizonArtworkGeometry.referenceHeight)
            let uniformScale = min(scaleX, ridgeScaleY)

            func mapY(_ refY: Double) -> Double {
                size.height - (HorizonArtworkGeometry.referenceHeight - refY) * ridgeScaleY
            }

            func mapPoint(_ point: CGPoint) -> CGPoint {
                CGPoint(x: point.x * scaleX, y: mapY(point.y))
            }

            let horizonBottomY = mapY(HorizonArtworkGeometry.skyHeight)

            // Base near-black plum canvas.
            context.fill(Path(CGRect(origin: .zero, size: size)), with: .color(RideHorizonTheme.canvas))

            // Sky gradient filling from top down to the horizon behind the ridges.
            let skyRect = CGRect(x: 0, y: 0, width: size.width, height: max(1, horizonBottomY))
            context.fill(
                Path(skyRect),
                with: .linearGradient(
                    Gradient(colors: skyColors),
                    startPoint: CGPoint(x: 0, y: 0),
                    endPoint: CGPoint(x: 0, y: skyRect.maxY)
                )
            )

            // Sun halo radial gradient.
            let haloCenter = mapPoint(HorizonArtworkGeometry.haloCenter)
            let haloRadius = HorizonArtworkGeometry.haloRadius * uniformScale
            let haloRect = CGRect(
                x: haloCenter.x - haloRadius,
                y: haloCenter.y - haloRadius,
                width: haloRadius * 2,
                height: haloRadius * 2
            )
            context.fill(
                Path(ellipseIn: haloRect),
                with: .radialGradient(
                    Gradient(colors: [skyColors[1].opacity(0.34), skyColors[2].opacity(0)]),
                    center: haloCenter,
                    startRadius: 0,
                    endRadius: haloRadius
                )
            )

            // 61 deterministic stars in the upper sky above the horizon.
            let starAreaHeight = max(0, mapY(225.0))
            let starScaleY = starAreaHeight / 225.0
            for star in geometry.stars {
                let r = max(0.35, star.radius * uniformScale)
                let rect = CGRect(
                    x: star.x * scaleX - r,
                    y: star.y * starScaleY - r,
                    width: r * 2,
                    height: r * 2
                )
                context.fill(
                    Path(ellipseIn: rect),
                    with: .color(Color.white.opacity(star.opacity))
                )
            }

            // Pale sun circle behind the mountain ridges.
            let sunCenter = mapPoint(HorizonArtworkGeometry.sunCenter)
            let sunRadius = HorizonArtworkGeometry.sunRadius * uniformScale
            let sunRect = CGRect(
                x: sunCenter.x - sunRadius,
                y: sunCenter.y - sunRadius,
                width: sunRadius * 2,
                height: sunRadius * 2
            )
            context.fill(
                Path(ellipseIn: sunRect),
                with: .linearGradient(
                    Gradient(
                        colors: scene.skyTime == .night
                            ? [Color(red: 0.76, green: 0.82, blue: 0.94), Color(red: 0.37, green: 0.45, blue: 0.64)]
                            : RideHorizonTheme.sunColors),
                    startPoint: CGPoint(x: sunCenter.x, y: sunRect.minY),
                    endPoint: CGPoint(x: sunCenter.x, y: sunRect.maxY)
                )
            )

            // 13 faint cloud streaks in front of the sun glow and behind the ridges.
            for streak in geometry.cloudStreaks {
                let rect = CGRect(
                    x: streak.x * scaleX,
                    y: mapY(streak.y),
                    width: streak.width * scaleX,
                    height: max(0.5, streak.height * ridgeScaleY)
                )
                context.fill(
                    Path(roundedRect: rect, cornerRadius: max(0.5, 1.0 * uniformScale)),
                    with: .color(RideHorizonTheme.cloudStreak.opacity(0.28))
                )
            }

            // Transform for mountain ridges and foreground trail mapped cleanly to the bottom of the scenic band.
            let ridgeTransform = CGAffineTransform(
                a: scaleX,
                b: 0,
                c: 0,
                d: ridgeScaleY,
                tx: 0,
                ty: size.height - HorizonArtworkGeometry.referenceHeight * ridgeScaleY
            )

            for (index, color) in RideHorizonTheme.ridgeColors.enumerated() {
                let transformed = geometry.ridgePaths[index].applying(ridgeTransform)
                context.fill(transformed, with: .color(color))
            }

            let nearRidge = geometry.ridgePaths[4].applying(ridgeTransform)
            let nearBounds = nearRidge.boundingRect
            context.fill(
                nearRidge,
                with: .linearGradient(
                    Gradient(colors: [RideHorizonTheme.nearRidgeTop, RideHorizonTheme.canvas]),
                    startPoint: CGPoint(x: nearBounds.midX, y: nearBounds.minY),
                    endPoint: CGPoint(x: nearBounds.midX, y: size.height)
                )
            )

            // 55 foreground valley dots.
            for dot in geometry.foregroundDots {
                let r = max(0.35, dot.radius * uniformScale)
                let rect = CGRect(
                    x: dot.x * scaleX - r,
                    y: mapY(dot.y) - r,
                    width: r * 2,
                    height: r * 2
                )
                context.fill(
                    Path(ellipseIn: rect),
                    with: .color(RideHorizonTheme.foregroundDot.opacity(dot.opacity))
                )
            }

            // Seasonal particles are deterministic and stop moving with Reduce Motion.
            for (index, firefly) in geometry.fireflies.enumerated() where scene.season == .summer {
                let cx = firefly.x * scaleX
                let cy = mapY(firefly.y)
                let glowR = max(1.2, 2.6 * uniformScale)
                let coreR = max(0.6, 0.95 * uniformScale)
                let center = CGPoint(x: cx, y: cy)
                context.fill(
                    Path(ellipseIn: CGRect(x: cx - glowR, y: cy - glowR, width: glowR * 2, height: glowR * 2)),
                    with: .radialGradient(
                        Gradient(colors: [
                            RideHorizonTheme.fireflyGlow.opacity(0.16),
                            RideHorizonTheme.fireflyGlow.opacity(0.0),
                        ]),
                        center: center,
                        startRadius: 0,
                        endRadius: glowR
                    )
                )
                context.fill(
                    Path(ellipseIn: CGRect(x: cx - coreR, y: cy - coreR, width: coreR * 2, height: coreR * 2)),
                    with: .color(RideHorizonTheme.fireflyCore.opacity(0.80))
                )
            }
            if scene.season != .summer {
                for (index, particle) in geometry.foregroundDots.enumerated().prefix(24) {
                    let point = CGPoint(x: particle.x * scaleX, y: mapY(particle.y) - CGFloat(index % 5) * 4)
                    let radius = max(1.1, particle.radius * uniformScale * (scene.season == .winter ? 1.25 : 1.8))
                    let color: Color =
                        scene.season == .winter
                        ? .white
                        : (scene.season == .autumn
                            ? Color(red: 0.94, green: 0.55, blue: 0.25) : Color(red: 1, green: 0.72, blue: 0.76))
                    context.fill(
                        Path(
                            ellipseIn: CGRect(
                                x: point.x - radius, y: point.y - radius, width: radius * 2, height: radius * 2)),
                        with: .color(color.opacity(0.58)))
                }
            }

            // Warm glowing S-shaped light trail.
            let glowPath = geometry.trailGlowPath.applying(ridgeTransform)
            context.drawLayer { layerContext in
                layerContext.addFilter(.blur(radius: 5.0 * uniformScale))
                layerContext.stroke(
                    glowPath,
                    with: .color(RideHorizonTheme.trailGlow.opacity(0.65)),
                    style: StrokeStyle(lineWidth: 6.0 * uniformScale, lineCap: .round, lineJoin: .round)
                )
            }

            let fillPath = geometry.trailFillPath.applying(ridgeTransform)
            let trailBounds = fillPath.boundingRect
            context.fill(
                fillPath,
                with: .linearGradient(
                    Gradient(colors: RideHorizonTheme.trailColors),
                    startPoint: CGPoint(x: trailBounds.midX, y: trailBounds.minY),
                    endPoint: CGPoint(x: trailBounds.midX, y: trailBounds.maxY)
                )
            )

            // Glowing endpoint dot.
            let endpoint = mapPoint(HorizonArtworkGeometry.trailEndpoint)
            let outerRadius = 11.0 * uniformScale
            let innerRadius = 5.0 * uniformScale
            context.fill(
                Path(
                    ellipseIn: CGRect(
                        x: endpoint.x - outerRadius,
                        y: endpoint.y - outerRadius,
                        width: outerRadius * 2,
                        height: outerRadius * 2
                    )
                ),
                with: .color(RideHorizonTheme.trailEndpointGlow.opacity(0.25))
            )
            context.fill(
                Path(
                    ellipseIn: CGRect(
                        x: endpoint.x - innerRadius,
                        y: endpoint.y - innerRadius,
                        width: innerRadius * 2,
                        height: innerRadius * 2
                    )
                ),
                with: .color(RideHorizonTheme.ink)
            )
        }
        .saturation(isStale ? 0.18 : 1.0)
        .accessibilityHidden(true)
    }

    private var skyColors: [Color] {
        switch scene.skyTime {
        case .dawn:
            [
                Color(red: 0.12, green: 0.10, blue: 0.24), Color(red: 0.44, green: 0.26, blue: 0.43),
                Color(red: 0.91, green: 0.48, blue: 0.38),
            ]
        case .sunrise:
            [
                Color(red: 0.22, green: 0.20, blue: 0.40), Color(red: 0.74, green: 0.38, blue: 0.40),
                Color(red: 1.0, green: 0.68, blue: 0.40),
            ]
        case .morning:
            [
                Color(red: 0.24, green: 0.48, blue: 0.66), Color(red: 0.48, green: 0.68, blue: 0.76),
                Color(red: 0.95, green: 0.76, blue: 0.57),
            ]
        case .noon:
            [
                Color(red: 0.19, green: 0.43, blue: 0.68), Color(red: 0.44, green: 0.66, blue: 0.79),
                Color(red: 0.97, green: 0.85, blue: 0.65),
            ]
        case .afternoon:
            [
                Color(red: 0.26, green: 0.35, blue: 0.61), Color(red: 0.66, green: 0.43, blue: 0.52),
                Color(red: 0.98, green: 0.66, blue: 0.39),
            ]
        case .sunset: RideHorizonTheme.skyStops.map(\.color)
        case .dusk:
            [
                Color(red: 0.08, green: 0.09, blue: 0.23), Color(red: 0.26, green: 0.19, blue: 0.43),
                Color(red: 0.61, green: 0.30, blue: 0.48),
            ]
        case .night:
            [
                Color(red: 0.025, green: 0.04, blue: 0.12), Color(red: 0.07, green: 0.11, blue: 0.25),
                Color(red: 0.17, green: 0.20, blue: 0.34),
            ]
        }
    }
}

/// Screen-wide visual warning state exposed to Horizon hosts for outer edge and tab tinting.
public enum RideHorizonVisualAlert: Equatable, Sendable {
    case none
    case caution
    case alarm
    case stale

    public var tabAccent: Color {
        switch self {
        case .none: RideHorizonTheme.peach
        case .caution: RideHorizonTheme.amber
        case .alarm: RideHorizonTheme.coral
        case .stale: RideHorizonTheme.mutedInk
        }
    }

    var edgeColor: Color? {
        switch self {
        case .caution: RideHorizonTheme.amber
        case .alarm: RideHorizonTheme.coral
        case .none, .stale: nil
        }
    }

    var edgeWidth: CGFloat {
        switch self {
        case .caution: 2.5
        case .alarm: 5.0
        case .none, .stale: 0
        }
    }

    var washTint: Color? {
        switch self {
        case .caution: Color(red: 1.0, green: 0x9F / 255.0, blue: 0x16 / 255.0)
        case .alarm: Color(red: 1.0, green: 0x36 / 255.0, blue: 0x26 / 255.0)
        case .none, .stale: nil
        }
    }

    var washOpacity: Double {
        switch self {
        case .caution: 0.055
        case .alarm: 0.105
        case .none, .stale: 0
        }
    }

    var edgeGlowOpacity: Double {
        switch self {
        case .caution: 0.38
        case .alarm: 0.52
        case .none, .stale: 0
        }
    }
}

/// Propagates the active Horizon warning alert level from nested Ride views to the shell.
public struct RideHorizonAlertPreferenceKey: PreferenceKey {
    public static let defaultValue: RideHorizonVisualAlert = .none

    public static func reduce(value: inout RideHorizonVisualAlert, nextValue: () -> RideHorizonVisualAlert) {
        let next = nextValue()
        if next != .none {
            value = next
        }
    }
}

private struct HorizonHostOwnsWarningEdgeKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    public var horizonHostOwnsWarningEdge: Bool {
        get { self[HorizonHostOwnsWarningEdgeKey.self] }
        set { self[HorizonHostOwnsWarningEdgeKey.self] = newValue }
    }
}

/// Non-interactive ambient wash & inward edge glow rendered behind foreground readings.
struct RideHorizonWarningWashOverlay: View {
    let alert: RideHorizonVisualAlert
    var includeBottomFade: Bool = true

    var body: some View {
        if let tint = alert.washTint {
            GeometryReader { proxy in
                let w = max(1, proxy.size.width)
                let h = max(1, proxy.size.height)
                let xInner = min(0.08, 32.0 / w)
                let xOuter = min(0.24, 96.0 / w)
                let yInner = min(0.05, 36.0 / h)
                let yOuter = min(0.14, 112.0 / h)
                let edgeAlpha = alert.edgeGlowOpacity
                let bottomInnerAlpha = includeBottomFade ? 0.10 : 0.0
                let bottomEdgeAlpha = includeBottomFade ? edgeAlpha : 0.0

                ZStack {
                    tint.opacity(alert.washOpacity)

                    LinearGradient(
                        stops: [
                            .init(color: tint.opacity(edgeAlpha), location: 0),
                            .init(color: tint.opacity(0.10), location: xInner),
                            .init(color: tint.opacity(0), location: xOuter),
                            .init(color: tint.opacity(0), location: 1 - xOuter),
                            .init(color: tint.opacity(0.10), location: 1 - xInner),
                            .init(color: tint.opacity(edgeAlpha), location: 1),
                        ],
                        startPoint: .leading,
                        endPoint: .trailing
                    )

                    LinearGradient(
                        stops: [
                            .init(color: tint.opacity(edgeAlpha), location: 0),
                            .init(color: tint.opacity(0.10), location: yInner),
                            .init(color: tint.opacity(0), location: yOuter),
                            .init(color: tint.opacity(0), location: 1 - yOuter),
                            .init(color: tint.opacity(bottomInnerAlpha), location: 1 - yInner),
                            .init(color: tint.opacity(bottomEdgeAlpha), location: 1),
                        ],
                        startPoint: .top,
                        endPoint: .bottom
                    )
                }
            }
            .ignoresSafeArea()
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
}

/// Non-interactive outer edge border for low-headroom (2.5pt amber) and alarm (5pt coral) states.
public struct RideHorizonWarningEdgeOverlay: View {
    let alert: RideHorizonVisualAlert

    public init(alert: RideHorizonVisualAlert) {
        self.alert = alert
    }

    public var body: some View {
        if let edgeColor = alert.edgeColor, alert.edgeWidth > 0 {
            Rectangle()
                .strokeBorder(edgeColor, lineWidth: alert.edgeWidth)
                .ignoresSafeArea()
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        }
    }
}

/// Decorative Horizon miniature thumbnail used inside Ride display settings.
public struct RideHorizonPreviewThumbnail: View {
    public init() {}

    public var body: some View {
        ZStack(alignment: .top) {
            RideHorizonBackdrop()
            Text("28")
                .font(.system(size: 16, weight: .semibold))
                .monospacedDigit()
                .tracking(-0.8)
                .foregroundStyle(RideHorizonTheme.ink)
                .padding(.top, 7)
        }
        .frame(width: 44, height: 56)
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .stroke(RideHorizonTheme.divider, lineWidth: 1)
        )
        .accessibilityHidden(true)
    }
}

/// Evaluates Horizon status banner and headroom accent state from projection and warning inputs.
enum RideHorizonStatusState: Equatable {
    case healthy
    case caution
    case alarm(title: String)
    case stale

    static func resolve(
        isStale: Bool,
        warningTitle: String?,
        headroomPermille: Int?,
        trend: MobileHeadroomTrendDto,
        alarmThresholdPermille: UInt16
    ) -> RideHorizonStatusState {
        if isStale {
            return .stale
        }
        if let warningTitle, !warningTitle.isEmpty {
            return .alarm(title: warningTitle)
        }
        let alarmThreshold = Int(alarmThresholdPermille)
        if let headroomPermille, headroomPermille <= alarmThreshold {
            return .alarm(title: pevLocalizedText("ride.cockpit.horizon.headroom_alarm"))
        }
        if trend == .dipping || (headroomPermille.map { $0 <= alarmThreshold + 120 } ?? false) {
            return .caution
        }
        return .healthy
    }

    var visualAlert: RideHorizonVisualAlert {
        switch self {
        case .healthy: .none
        case .caution: .caution
        case .alarm: .alarm
        case .stale: .stale
        }
    }

    var headroomColor: Color {
        switch self {
        case .healthy: RideHorizonTheme.peach
        case .caution: RideHorizonTheme.amber
        case .alarm: RideHorizonTheme.coral
        case .stale: RideHorizonTheme.mutedInk
        }
    }

    var bannerSpec: (text: String, fill: Color, identifier: String)? {
        switch self {
        case .healthy:
            nil
        case .caution:
            (
                pevLocalizedText("ride.cockpit.horizon.low_headroom"),
                RideHorizonTheme.amber,
                "ride.cockpit.caution"
            )
        case .alarm(let title):
            (title, RideHorizonTheme.coral, "ride.cockpit.warning")
        case .stale:
            (
                pevLocalizedText("ride.cockpit.telemetry_lost"),
                RideHorizonTheme.stalePlate,
                "ride.cockpit.stale"
            )
        }
    }
}

/// Full-width solid status plate overlaid across the Horizon sky band when active.
struct RideHorizonStatusBanner: View {
    let text: String
    let fill: Color
    let compact: Bool

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font((compact ? Font.caption : Font.subheadline).weight(.bold))
                .foregroundStyle(RideHorizonTheme.bannerInk)
                .accessibilityHidden(true)
            Text(text)
                .font((compact ? Font.caption : Font.subheadline).weight(.bold))
                .foregroundStyle(RideHorizonTheme.bannerInk)
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
        .padding(.horizontal, 16)
        .frame(maxWidth: .infinity, minHeight: compact ? 28 : 34, alignment: .center)
        .background(fill)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(text)
    }
}

/// Summary reading formatted for the 3-column Horizon bottom row (`Trip`, `Power`, `Temp`).
public struct RideHorizonSummaryMetric: Equatable, Sendable {
    public let label: String
    public let value: String
    public let unit: String
    public let accessibilityValue: String

    public init(label: String, value: String, unit: String, accessibilityValue: String) {
        self.label = label
        self.value = value
        self.unit = unit
        self.accessibilityValue = accessibilityValue
    }

    public static func from(reading: RideCockpitTileReading) -> RideHorizonSummaryMetric {
        RideHorizonSummaryMetric(
            label: reading.label,
            value: reading.value,
            unit: reading.isAvailable ? reading.unit : "",
            accessibilityValue: reading.accessibilityValue
        )
    }
}

/// Full Horizon Ride cockpit screen composition shared by EUC, VESC/Refloat, and Demo.
private struct HorizonPowerFlowInstrument: View {
    let projection: MobileHorizonPowerFlowDto
    let compact: Bool

    private var color: Color {
        projection.state == .regen || projection.state == .charging
            ? Color(red: 0x7B / 255, green: 0xE4 / 255, blue: 0xC3 / 255) : RideHorizonTheme.peach
    }

    private var title: String {
        switch projection.state {
        case .draw: "Power →"
        case .coasting: "Coasting"
        case .regen: "← Regen"
        case .charging: "Charging"
        case .idle: "Idle"
        case .unavailable: "Power"
        }
    }

    private var value: String {
        guard let mw = projection.powerMilliwatts else { return "—" }
        let absValue = RideUnits.powerText(milliwatts: abs(mw), fractionDigits: abs(mw) >= 1_000_000 ? 1 : 2)
        guard mw < 0 else { return absValue }
        return "−\(absValue)"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: compact ? 4 : 6) {
            Text(title).font(compact ? .caption.weight(.medium) : .system(size: 16, weight: .medium)).foregroundStyle(
                color
            ).lineLimit(1)
            Text(value).font(.system(size: compact ? 34 : 48, weight: .semibold)).monospacedDigit().foregroundStyle(
                color
            ).lineLimit(1).minimumScaleFactor(0.55)
            GeometryReader { proxy in
                let width = max(0, proxy.size.width)
                let center = width / 2
                let amount = width * min(1, Double(projection.normalizedMagnitudePermille) / 1000) / 2
                ZStack {
                    Capsule().fill(RideHorizonTheme.elevatedSurface)
                    if projection.state == .draw {
                        Rectangle().fill(Color.clear).overlay(alignment: .leading) {
                            Rectangle().fill(RideHorizonTheme.peach).frame(width: amount).offset(x: center)
                        }.clipShape(Capsule())
                    } else if projection.state == .regen {
                        Rectangle().fill(RideHorizonTheme.mint).frame(width: amount).position(
                            x: center - amount / 2, y: 3)
                    }
                    Rectangle().fill(RideHorizonTheme.ink.opacity(0.8)).frame(width: 1, height: 9).position(
                        x: center, y: 3)
                }
            }
            .frame(height: 6)
            .accessibilityLabel("Power flow")
            .accessibilityValue("\(title), \(value)")
        }
    }
}

private struct HorizonFootpadRidgeOverlay: View {
    let vehicleKind: MobileVehicleKindDto
    let footpad: FootpadTelemetry?
    let isStale: Bool

    private var projection: MobileHorizonFootpadRidgeDto {
        let contact = footpad?.contactState.map { state -> MobileFootpadContactState in
            switch state {
            case .none: .none
            case .left: .left
            case .right: .right
            case .both: .both
            }
        }
        let dto = footpad.map {
            MobileFootpadTelemetryDto(
                state: $0.state,
                contactState: contact,
                adc1Milliunits: $0.adc1Milliunits,
                adc2Milliunits: $0.adc2Milliunits
            )
        }
        return mobileProjectHorizonFootpadRidge(vehicleKind: vehicleKind, footpad: dto, isStale: isStale)
    }

    var body: some View {
        let state = projection
        if state.mode == .hidden {
            EmptyView()
        } else {
            GeometryReader { _ in
                ZStack {
                    if state.mode == .analog {
                        Canvas { context, size in
                            let scaleX = size.width / HorizonArtworkGeometry.referenceWidth
                            let scaleY = min(scaleX, size.height / HorizonArtworkGeometry.referenceHeight)
                            let transform = CGAffineTransform(
                                a: scaleX, b: 0, c: 0, d: scaleY, tx: 0,
                                ty: size.height - HorizonArtworkGeometry.referenceHeight * scaleY)
                            var left = Path()
                            left.move(to: CGPoint(x: 0, y: 346))
                            left.addCurve(
                                to: CGPoint(x: 139, y: 381), control1: CGPoint(x: 35, y: 361),
                                control2: CGPoint(x: 91, y: 380))
                            var right = Path()
                            right.move(to: CGPoint(x: 390, y: 337))
                            right.addCurve(
                                to: CGPoint(x: 250, y: 370), control1: CGPoint(x: 347, y: 357),
                                control2: CGPoint(x: 298, y: 369))
                            for (path, permille) in [(left, state.leftGlowPermille), (right, state.rightGlowPermille)] {
                                let level = min(1, Double(permille) / 1000)
                                guard level > 0 else { continue }
                                let activePath = path.trimmedPath(from: 0, to: level).applying(transform)
                                context.drawLayer { layer in
                                    layer.addFilter(.blur(radius: 8 * scaleX * level))
                                    layer.stroke(
                                        activePath,
                                        with: .color(
                                            Color(red: 0xF2 / 255.0, green: 0xA7 / 255.0, blue: 0x74 / 255.0).opacity(
                                                0.9 * level)),
                                        style: StrokeStyle(lineWidth: 13 * scaleX * level, lineCap: .round)
                                    )
                                }
                                context.stroke(
                                    activePath,
                                    with: .color(
                                        Color(red: 0xFF / 255.0, green: 0xF1 / 255.0, blue: 0xD6 / 255.0).opacity(level)
                                    ),
                                    style: StrokeStyle(lineWidth: 3.5 * scaleX * level, lineCap: .round)
                                )
                            }
                        }
                        .accessibilityHidden(true)
                    }
                    VStack {
                        Spacer()
                        HStack(alignment: .center) {
                            badge(
                                "L", active: state.leftContact, unavailable: state.mode == .unavailable,
                                glow: state.leftGlowPermille)
                            Spacer()
                            Text(contactText(state.contactSummary))
                                .font(.system(size: 11, weight: .semibold))
                                .foregroundStyle(RideHorizonTheme.ink)
                                .padding(.horizontal, 8).padding(.vertical, 4)
                                .background(Color.black.opacity(0.4), in: Capsule())
                                .accessibilityLabel(contactText(state.contactSummary))
                            Spacer()
                            badge(
                                "R", active: state.rightContact, unavailable: state.mode == .unavailable,
                                glow: state.rightGlowPermille)
                        }
                        .padding(.horizontal, 18)
                        .padding(.bottom, 12)
                    }
                }
            }
            .accessibilityElement(children: .contain)
        }
    }

    private func badge(_ title: String, active: Bool, unavailable: Bool, glow: UInt16) -> some View {
        Text(unavailable ? "?" : title)
            .font(.system(size: 12, weight: .bold))
            .foregroundStyle(active ? RideHorizonTheme.canvas : RideHorizonTheme.ink)
            .frame(width: 28, height: 28)
            .background(active ? RideHorizonTheme.ink : Color.black.opacity(0.42), in: Circle())
            .overlay(
                Circle().stroke(
                    unavailable ? RideHorizonTheme.mutedInk : RideHorizonTheme.ink.opacity(0.65),
                    style: StrokeStyle(lineWidth: 1.2, dash: unavailable ? [3, 2] : []))
            )
            .shadow(
                color: active && !isStale ? RideHorizonTheme.peach.opacity(Double(glow) / 1500) : .clear,
                radius: CGFloat(glow) / 90
            )
            .accessibilityLabel(
                unavailable
                    ? "Footpad \(title == "L" ? "left" : "right") unavailable"
                    : "Footpad \(title == "L" ? "left" : "right"), \(active ? "active" : "inactive")")
    }

    private func contactText(_ state: MobileHorizonFootpadContactSummaryDto) -> String {
        switch state {
        case .bothActive: "Both active"
        case .leftOnly: "Left only"
        case .rightOnly: "Right only"
        case .noContact: "No contact"
        case .unavailable: "Footpad unavailable"
        }
    }
}

public struct RideHorizonCockpitView<TopBar: View, Footer: View>: View {
    @Environment(\.verticalSizeClass) private var verticalSizeClass
    @Environment(\.musicCompactPlayerFrame) private var musicCompactPlayerFrame
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.horizonHostOwnsWarningEdge) private var hostOwnsWarningEdge

    let heroSpeed: RideCockpitHeroSpeed
    let vehicleKind: MobileVehicleKindDto
    let vehicleContext: String?
    let powerMilliwatts: Int64?
    let speedMmPerS: UInt32?
    let isCharging: Bool
    let projection: MobileHeadroomTraceProjectionDto
    let isStale: Bool
    let warningTitle: String?
    let headroomLabel: String
    let headroomAccessibilityValue: String
    let headroomAccessibilityIdentifier: String
    let batteryPercent: Int?
    let isBatteryEstimated: Bool
    let packVoltageText: String?
    let cellSpreadMillivolts: Int32?
    let batteryAccessibilityIdentifier: String
    let tripMetric: RideHorizonSummaryMetric
    let powerMetric: RideHorizonSummaryMetric
    let temperatureMetric: RideHorizonSummaryMetric
    let additionalTiles: [RideCockpitTileReading]
    let showSessionStrip: Bool
    let rideDistanceMillimetres: UInt64?
    let sessionPeaks: MobileRideSessionPeaksDto
    let speedUnit: String
    let footpad: FootpadTelemetry?
    let scenePreferences: MobileHorizonScenePreferencesDto
    let efficiencyProjection: MobileRideEfficiencyProjectionDto?
    let showsFootpads: Bool
    let tilesAccessibilityIdentifier: String?
    let sessionStripAccessibilityIdentifier: String?
    let onOpenReadings: (() -> Void)?
    let topBar: TopBar
    let footer: Footer
    let hasFooter: Bool

    @State private var showsMoreReadings = false

    public init(
        heroSpeed: RideCockpitHeroSpeed,
        vehicleKind: MobileVehicleKindDto = .unknown,
        vehicleContext: String? = nil,
        powerMilliwatts: Int64? = nil,
        speedMmPerS: UInt32? = nil,
        isCharging: Bool = false,
        scenePreferences: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset),
        efficiencyProjection: MobileRideEfficiencyProjectionDto? = nil,
        projection: MobileHeadroomTraceProjectionDto,
        isStale: Bool,
        warningTitle: String?,
        headroomLabel: String,
        headroomAccessibilityValue: String,
        headroomAccessibilityIdentifier: String = "euc.ride.headroom",
        batteryPercent: Int?,
        isBatteryEstimated: Bool,
        packVoltageText: String?,
        cellSpreadMillivolts: Int32?,
        batteryAccessibilityIdentifier: String = "ride.readings.open",
        tripMetric: RideHorizonSummaryMetric,
        powerMetric: RideHorizonSummaryMetric,
        temperatureMetric: RideHorizonSummaryMetric,
        additionalTiles: [RideCockpitTileReading],
        showSessionStrip: Bool,
        rideDistanceMillimetres: UInt64?,
        sessionPeaks: MobileRideSessionPeaksDto,
        speedUnit: String,
        footpad: FootpadTelemetry? = nil,
        showsFootpads: Bool = false,
        tilesAccessibilityIdentifier: String? = nil,
        sessionStripAccessibilityIdentifier: String? = nil,
        onOpenReadings: (() -> Void)? = nil,
        @ViewBuilder topBar: () -> TopBar,
        @ViewBuilder footer: () -> Footer
    ) {
        self.heroSpeed = heroSpeed
        self.vehicleKind = vehicleKind
        self.vehicleContext = vehicleContext
        self.powerMilliwatts = powerMilliwatts
        self.speedMmPerS = speedMmPerS
        self.isCharging = isCharging
        self.scenePreferences = scenePreferences
        self.efficiencyProjection = efficiencyProjection
        self.projection = projection
        self.isStale = isStale
        self.warningTitle = warningTitle
        self.headroomLabel = headroomLabel
        self.headroomAccessibilityValue = headroomAccessibilityValue
        self.headroomAccessibilityIdentifier = headroomAccessibilityIdentifier
        self.batteryPercent = batteryPercent
        self.isBatteryEstimated = isBatteryEstimated
        self.packVoltageText = packVoltageText
        self.cellSpreadMillivolts = cellSpreadMillivolts
        self.batteryAccessibilityIdentifier = batteryAccessibilityIdentifier
        self.tripMetric = tripMetric
        self.powerMetric = powerMetric
        self.temperatureMetric = temperatureMetric
        self.additionalTiles = additionalTiles
        self.showSessionStrip = showSessionStrip
        self.rideDistanceMillimetres = rideDistanceMillimetres
        self.sessionPeaks = sessionPeaks
        self.speedUnit = speedUnit
        self.footpad = footpad
        self.showsFootpads = showsFootpads
        self.tilesAccessibilityIdentifier = tilesAccessibilityIdentifier
        self.sessionStripAccessibilityIdentifier = sessionStripAccessibilityIdentifier
        self.onOpenReadings = onOpenReadings
        self.topBar = topBar()
        self.footer = footer()
        self.hasFooter = Footer.self != EmptyView.self
    }

    private var effectivelyStale: Bool {
        isStale || projection.isStale
    }

    private var activeHeadroomPermille: Int? {
        guard !effectivelyStale else { return nil }
        return projection.latestHeadroomPermille.map(Int.init)
    }

    private var statusState: RideHorizonStatusState {
        RideHorizonStatusState.resolve(
            isStale: effectivelyStale,
            warningTitle: warningTitle,
            headroomPermille: activeHeadroomPermille,
            trend: projection.trend,
            alarmThresholdPermille: projection.alarmThresholdPermille
        )
    }

    private var hasExtraReadings: Bool {
        !additionalTiles.isEmpty
            || showSessionStrip
            || packVoltageText != nil
            || cellSpreadMillivolts != nil
    }

    public var body: some View {
        GeometryReader { geometry in
            let bounds = geometry.frame(in: .global)
            let obstruction = musicCompactPlayerFrame?.intersection(bounds)
            let visibleHeight =
                obstruction.map {
                    $0.isNull || $0.isEmpty ? geometry.size.height : max(0, $0.minY - bounds.minY - 12)
                } ?? geometry.size.height
            let landscape =
                verticalSizeClass == .compact
                || (verticalSizeClass == nil && geometry.size.width > geometry.size.height)

            ZStack(alignment: .top) {
                if landscape {
                    landscapeBody(visibleHeight: visibleHeight, width: geometry.size.width)
                } else {
                    portraitBody(visibleHeight: visibleHeight, width: geometry.size.width)
                }

                if !hostOwnsWarningEdge {
                    RideHorizonWarningEdgeOverlay(alert: statusState.visualAlert)
                }
            }
        }
        .background {
            ZStack {
                RideHorizonTheme.canvas
                RideHorizonWarningWashOverlay(alert: statusState.visualAlert)
            }
            .ignoresSafeArea()
        }
        .foregroundStyle(RideHorizonTheme.ink)
        .preference(key: RideHorizonAlertPreferenceKey.self, value: statusState.visualAlert)
    }

    @ViewBuilder
    private func portraitBody(visibleHeight: CGFloat, width: CGFloat) -> some View {
        let layout = HorizonPortraitLayout(visibleHeight: visibleHeight)
        let compact = layout.compact
        let scenicHeight = layout.scenicHeight
        let speedPointSize: CGFloat =
            dynamicTypeSize.isAccessibilitySize
            ? 56
            : (compact ? min(108, width * 0.29) : min(149, width * 0.382))

        let content = VStack(spacing: 0) {
            scenicHeaderSection(
                scenicHeight: scenicHeight,
                speedPointSize: speedPointSize,
                compact: compact,
                includesTopBar: true
            )

            VStack(alignment: .leading, spacing: 0) {
                primaryInstrumentPair(compact: compact)

                Rectangle()
                    .fill(RideHorizonTheme.divider)
                    .frame(height: 1)
                    .accessibilityHidden(true)
                    .padding(.top, compact ? 8 : 29)

                secondaryMetricsRow(compact: compact)
                    .padding(.top, compact ? 8 : 18)

                if showsFootpads {
                    RideCockpitFootpadBar(
                        footpad: footpad,
                        palette: RideHorizonTheme.cockpitPalette,
                        compact: compact
                    )
                }

                if hasExtraReadings && showsMoreReadings {
                    moreReadingsExpandedContent
                }

                if hasFooter {
                    footer
                }
            }
            .padding(.horizontal, 24)
            .padding(.top, compact ? 8 : 14)
            .padding(.bottom, compact ? 8 : 10)
        }
        .frame(width: width, alignment: .top)

        if showsMoreReadings || showsFootpads || hasFooter || visibleHeight < 450 {
            ScrollView(.vertical, showsIndicators: false) {
                content
            }
            .frame(width: width, height: visibleHeight, alignment: .top)
        } else {
            content
                .frame(width: width, height: visibleHeight, alignment: .top)
        }
    }

    private func landscapeBody(visibleHeight: CGFloat, width: CGFloat) -> some View {
        let scenicWidth = max(220, width * 0.48)
        let scenicHeight = max(180, visibleHeight - 8)
        let speedPointSize: CGFloat =
            dynamicTypeSize.isAccessibilitySize ? 52 : min(92, max(58, scenicHeight * 0.30))

        return HStack(alignment: .top, spacing: 18) {
            scenicHeaderSection(
                scenicHeight: scenicHeight,
                speedPointSize: speedPointSize,
                compact: true,
                includesTopBar: true
            )
            .frame(width: scenicWidth, height: scenicHeight)
            .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))

            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 10) {
                    primaryInstrumentPair(compact: true)

                    Rectangle()
                        .fill(RideHorizonTheme.divider)
                        .frame(height: 1)
                        .accessibilityHidden(true)

                    secondaryMetricsRow(compact: true)

                    if showsFootpads {
                        RideCockpitFootpadBar(
                            footpad: footpad,
                            palette: RideHorizonTheme.cockpitPalette,
                            compact: true
                        )
                    }

                    if hasExtraReadings && showsMoreReadings {
                        moreReadingsExpandedContent
                    }

                    if hasFooter {
                        footer
                    }
                }
                .padding(.top, 8)
                .padding(.trailing, 16)
                .padding(.bottom, 12)
            }
            .frame(maxWidth: .infinity, maxHeight: visibleHeight, alignment: .top)
        }
        .frame(width: width, height: visibleHeight, alignment: .top)
    }

    private func scenicHeaderSection(
        scenicHeight: CGFloat,
        speedPointSize: CGFloat,
        compact: Bool,
        includesTopBar: Bool
    ) -> some View {
        let bannerTop = (scenicHeight * (240.0 / 470.0)).rounded()
        return ZStack(alignment: .top) {
            ZStack {
                RideHorizonBackdrop(isStale: effectivelyStale, scene: scenePreferences)
                RideHorizonWarningWashOverlay(alert: statusState.visualAlert, includeBottomFade: false)
            }
            .frame(height: scenicHeight)

            HorizonFootpadRidgeOverlay(vehicleKind: vehicleKind, footpad: footpad, isStale: effectivelyStale)
                .frame(height: scenicHeight)

            VStack(spacing: 0) {
                if includesTopBar {
                    topBar
                        .padding(.horizontal, 16)
                        .padding(.top, compact ? 2 : 6)
                }

                Spacer(minLength: 0)

                speedHeroReadout(pointSize: speedPointSize, compact: compact)

                Spacer(minLength: 0)
            }
            .frame(height: max(120, bannerTop - (compact ? 4 : 6)), alignment: .top)

            if let banner = statusState.bannerSpec {
                RideHorizonStatusBanner(
                    text: banner.text,
                    fill: banner.fill,
                    compact: compact
                )
                .accessibilityIdentifier(banner.identifier)
                .padding(.top, bannerTop)
            }
        }
        .frame(height: scenicHeight)
        .clipped()
    }

    private func speedHeroReadout(pointSize: CGFloat, compact: Bool) -> some View {
        VStack(spacing: 0) {
            Text(heroSpeed.valueText)
                .font(.system(size: pointSize, weight: .semibold))
                .monospacedDigit()
                .tracking(-pointSize * 0.06)
                .foregroundStyle(RideHorizonTheme.ink)
                .lineLimit(1)
                .minimumScaleFactor(0.45)
                .allowsTightening(true)
                .contentTransition(.identity)
                .padding(.horizontal, 12)
                .padding(.vertical, compact ? -8 : -14)

            Text(heroSpeed.unitText)
                .font(.system(size: compact ? 17 : 22, weight: .semibold))
                .foregroundStyle(RideHorizonTheme.ink)
                .shadow(
                    color: Color(red: 0x16 / 255.0, green: 0x10 / 255.0, blue: 0x23 / 255.0).opacity(0.8), radius: 3,
                    y: 1
                )
                .lineLimit(1)

            if let vehicleContext, !effectivelyStale {
                Text(vehicleContext)
                    .font(.system(size: compact ? 10 : 11, weight: .medium))
                    .foregroundStyle(RideHorizonTheme.ink.opacity(0.86))
                    .padding(.horizontal, 9)
                    .padding(.vertical, 3)
                    .background(Color.black.opacity(0.35), in: Capsule())
                    .lineLimit(1)
            }
        }
        .frame(maxWidth: .infinity)
        .transaction { $0.animation = nil }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(heroSpeed.captionText)
        .accessibilityValue(heroSpeed.accessibilityValue)
        .accessibilityIdentifier("ride.hero.speed")
    }

    private func headroomBatteryPair(compact: Bool) -> some View {
        let headroomPercentText =
            activeHeadroomPermille.map { RideUnits.permillePercentText($0) + "%" }
            ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let activeBattery = isStale ? nil : batteryPercent.map { max(0, min(100, $0)) }
        let batteryPercentText =
            activeBattery.map { "\(RideUnits.percentText($0))%" }
            ?? RideCockpitTelemetryFormatter.unavailablePlaceholder

        let valuePointSize: CGFloat =
            dynamicTypeSize.isAccessibilitySize ? 32 : (compact ? 40 : 54)

        let headroomColumn = VStack(alignment: .leading, spacing: compact ? 3 : 4) {
            Text(headroomLabel)
                .font(compact ? .caption.weight(.medium) : .system(size: 16, weight: .medium))
                .foregroundStyle(RideHorizonTheme.mutedInk)
                .lineLimit(1)
                .minimumScaleFactor(0.75)

            Text(headroomPercentText)
                .font(.system(size: valuePointSize, weight: .semibold))
                .monospacedDigit()
                .tracking(-valuePointSize * 0.048)
                .foregroundStyle(statusState.headroomColor)
                .lineLimit(1)
                .minimumScaleFactor(0.6)
                .contentTransition(.identity)

            RideHorizonHeadroomTrack(
                headroomPermille: activeHeadroomPermille,
                alarmThresholdPermille: projection.alarmThresholdPermille,
                fillColor: statusState.headroomColor
            )
            .padding(.top, 2)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .transaction { $0.animation = nil }

        let batteryAccessibilityValue = buildBatteryAccessibilityValue(activeBattery: activeBattery)
        let batteryColumn = VStack(alignment: .trailing, spacing: compact ? 3 : 4) {
            HStack(spacing: 4) {
                if isBatteryEstimated && activeBattery != nil {
                    Text(pevLocalizedText("ride.cockpit.estimated"))
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                        .lineLimit(1)
                }
                Text(pevLocalizedText("ride.cockpit.battery.label"))
                    .font(compact ? .caption.weight(.medium) : .system(size: 16, weight: .medium))
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .lineLimit(1)
            }

            Text(batteryPercentText)
                .font(.system(size: valuePointSize, weight: .semibold))
                .monospacedDigit()
                .tracking(-valuePointSize * 0.048)
                .foregroundStyle(RideHorizonTheme.ink)
                .lineLimit(1)
                .minimumScaleFactor(0.6)
                .contentTransition(.identity)

            RideHorizonBatteryTrack(batteryPercent: activeBattery)
                .padding(.top, 2)
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
        .contentShape(Rectangle())
        .transaction { $0.animation = nil }

        return HStack(alignment: .top, spacing: compact ? 24 : 38) {
            if let onOpenReadings {
                Button(action: onOpenReadings) {
                    headroomColumn
                }
                .buttonStyle(.plain)
                .accessibilityElement(children: .ignore)
                .accessibilityAddTraits(.isButton)
                .accessibilityLabel(headroomLabel)
                .accessibilityValue(headroomAccessibilityValue)
                .accessibilityHint(pevLocalizedText("ride.readings.open"))
                .accessibilityIdentifier(headroomAccessibilityIdentifier)

                Button(action: onOpenReadings) {
                    batteryColumn
                }
                .buttonStyle(.plain)
                .accessibilityElement(children: .ignore)
                .accessibilityAddTraits(.isButton)
                .accessibilityLabel(pevLocalizedText("ride.cockpit.battery.label"))
                .accessibilityValue(batteryAccessibilityValue)
                .accessibilityHint(pevLocalizedText("ride.readings.open"))
                .accessibilityIdentifier(batteryAccessibilityIdentifier)
            } else {
                headroomColumn
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(headroomLabel)
                    .accessibilityValue(headroomAccessibilityValue)
                    .accessibilityIdentifier(headroomAccessibilityIdentifier)

                batteryColumn
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(pevLocalizedText("ride.cockpit.battery.label"))
                    .accessibilityValue(batteryAccessibilityValue)
                    .accessibilityIdentifier(batteryAccessibilityIdentifier)
            }
        }
    }

    @ViewBuilder
    private func primaryInstrumentPair(compact: Bool) -> some View {
        if mobileHorizonRideMode(vehicleKind: vehicleKind) == .drive {
            HStack(alignment: .top, spacing: 18) {
                HorizonPowerFlowInstrument(
                    projection: mobileProjectHorizonPowerFlow(
                        powerMilliwatts: effectivelyStale ? nil : powerMilliwatts,
                        speedMmPerS: effectivelyStale ? nil : speedMmPerS,
                        isCharging: isCharging,
                        isStale: effectivelyStale
                    ), compact: compact
                )
                .frame(maxWidth: .infinity, alignment: .leading)
                VStack(alignment: .trailing, spacing: compact ? 3 : 4) {
                    Text(isBatteryEstimated ? "Est. Battery" : "Battery")
                        .font(compact ? .caption.weight(.medium) : .system(size: 16, weight: .medium))
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                    Text(
                        isStale ? "—" : batteryPercent.map { "\(RideUnits.percentText(max(0, min(100, $0))))%" } ?? "—"
                    )
                    .font(.system(size: compact ? 40 : 54, weight: .semibold)).monospacedDigit()
                    .foregroundStyle(RideHorizonTheme.ink).lineLimit(1).minimumScaleFactor(0.6)
                    RideHorizonBatteryTrack(batteryPercent: isStale ? nil : batteryPercent)
                }
                .frame(maxWidth: .infinity, alignment: .trailing)
            }
        } else {
            headroomBatteryPair(compact: compact)
        }
    }

    private func buildBatteryAccessibilityValue(activeBattery: Int?) -> String {
        var parts: [String] = []
        if let activeBattery {
            parts.append("\(activeBattery)%")
            if isBatteryEstimated {
                parts.append(pevLocalizedText("ride.cockpit.estimated"))
            }
        }
        if let packVoltageText, !isStale {
            parts.append("\(packVoltageText) \(RideUnits.voltageUnit)")
        }
        if let cellSpreadMillivolts, !isStale {
            parts.append("\(cellSpreadMillivolts) mV")
        }
        guard !parts.isEmpty else {
            return pevLocalizedText("metric.availability.unavailable")
        }
        return rideAccessibilityValue(parts)
    }

    private func secondaryMetricsRow(compact: Bool) -> some View {
        let balance = mobileHorizonRideMode(vehicleKind: vehicleKind) == .balance
        let distanceUnit = RideUnits.distanceUnit(forSpeedUnit: speedUnit)
        let efficiency = efficiencyMetric(compact: compact, distanceUnit: distanceUnit)
        let range = rangeMetric(compact: compact, distanceUnit: distanceUnit)
        let metrics = balance ? [tripMetric, powerMetric, efficiency, range] : [tripMetric, efficiency, range]
        let row = GeometryReader { geometry in
            HStack(alignment: .top, spacing: 0) {
                ForEach(Array(metrics.enumerated()), id: \.offset) { index, metric in
                    secondaryMetricColumn(metric, alignment: .leading, compact: compact)
                        .frame(width: geometry.size.width / CGFloat(metrics.count), alignment: .leading)
                        .accessibilityIdentifier("ride.horizon.metric.\(index)")
                }
            }
        }
        // 15pt label + 5pt gap + 28pt value line, with a little line-height room.
        .frame(height: 53)
        .frame(maxWidth: .infinity, alignment: .leading)
        return Group {
            if hasExtraReadings {
                row
                    .contentShape(Rectangle())
                    .onTapGesture {
                        showsMoreReadings.toggle()
                    }
                    .accessibilityAction(named: pevLocalizedText("ride.horizon.more_readings")) {
                        showsMoreReadings.toggle()
                    }
            } else {
                row
            }
        }
    }

    private func efficiencyMetric(compact: Bool, distanceUnit: String) -> RideHorizonSummaryMetric {
        let projection = efficiencyProjection
        let value: String
        let accessible: String
        if effectivelyStale {
            value = "—"
            accessible = value
        } else if projection?.status == .learning {
            value = "Learning…"
            accessible = value
        } else if projection?.status == .unavailable || projection == nil {
            value = "—"
            accessible = value
        } else if distanceUnit == RideUnits.distanceUnitMetric, let tenths = projection?.whPerKmTenths {
            value = String(format: "%.1f Wh/km", Double(tenths) / 10)
            accessible = value
        } else if let tenths = projection?.whPerMileTenths {
            value = String(format: "%.1f Wh/mi", Double(tenths) / 10)
            accessible = value
        } else {
            value = "—"
            accessible = value
        }
        return RideHorizonSummaryMetric(
            label: "Efficiency", value: value, unit: "", accessibilityValue: accessible
        )
    }

    private func rangeMetric(compact: Bool, distanceUnit: String) -> RideHorizonSummaryMetric {
        let value: String
        if !effectivelyStale, let meters = efficiencyProjection?.estimatedRangeMeters {
            let distance = RideUnits.distanceText(
                millimetres: UInt64(meters) * 1000,
                unit: distanceUnit,
                fractionDigits: 1
            )
            value = "\(distance) \(distanceUnit)"
        } else {
            value = "—"
        }
        return RideHorizonSummaryMetric(label: "Est. range", value: value, unit: "", accessibilityValue: value)
    }

    private func secondaryMetricColumn(
        _ metric: RideHorizonSummaryMetric,
        alignment: HorizontalAlignment,
        compact: Bool
    ) -> some View {
        VStack(alignment: alignment, spacing: compact ? 3 : 5) {
            Text(metric.label)
                .font(compact ? .caption.weight(.medium) : .system(size: 15, weight: .medium))
                .foregroundStyle(RideHorizonTheme.mutedInk)
                .lineLimit(1)
                .minimumScaleFactor(0.75)

            HStack(alignment: .firstTextBaseline, spacing: 3) {
                Text(metric.value)
                    .font(.system(size: compact ? 22 : 28, weight: .medium))
                    .monospacedDigit()
                    .tracking(-1.0)
                    .foregroundStyle(RideHorizonTheme.ink)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                if !metric.unit.isEmpty {
                    Text(metric.unit)
                        .font(compact ? .caption.weight(.medium) : .system(size: 15, weight: .medium))
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                        .lineLimit(1)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: alignment == .trailing ? .trailing : .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(metric.label)
        .accessibilityValue(metric.accessibilityValue)
    }

    private var moreReadingsExpandedContent: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !isStale && (packVoltageText != nil || cellSpreadMillivolts != nil) {
                HStack(spacing: 12) {
                    if let packVoltageText {
                        Label {
                            Text("\(packVoltageText) \(RideUnits.voltageUnit)")
                                .font(.caption.weight(.bold).monospacedDigit())
                                .foregroundStyle(RideHorizonTheme.ink)
                        } icon: {
                            Text(RideCockpitTelemetryFormatter.shortTitle(for: .packVoltage))
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                        }
                    }
                    if let cellSpreadMillivolts {
                        Label {
                            Text("\(cellSpreadMillivolts) mV")
                                .font(.caption.weight(.bold).monospacedDigit())
                                .foregroundStyle(RideHorizonTheme.ink)
                        } icon: {
                            Text(RideCockpitTelemetryFormatter.shortTitle(for: .cellSpread))
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                        }
                    }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(RideHorizonTheme.cardSurface)
                        .overlay(
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .stroke(RideHorizonTheme.divider, lineWidth: 1)
                        )
                )

            }

            if !additionalTiles.isEmpty {
                let deck = RideCockpitTileDeck(
                    readings: additionalTiles,
                    palette: RideHorizonTheme.cockpitPalette,
                    compact: true,
                    tileMinHeight: 34
                )
                if let tilesAccessibilityIdentifier {
                    deck.accessibilityIdentifier(tilesAccessibilityIdentifier)
                } else {
                    deck
                }
            }

            if showSessionStrip {
                let strip = RideCockpitSessionStrip(
                    rideDistanceMillimetres: rideDistanceMillimetres,
                    sessionPeaks: sessionPeaks,
                    palette: RideHorizonTheme.cockpitPalette,
                    compact: true,
                    speedUnit: speedUnit
                )
                if let sessionStripAccessibilityIdentifier {
                    strip.accessibilityIdentifier(sessionStripAccessibilityIdentifier)
                } else {
                    strip
                }
            }
        }
    }
}

/// Geometric CutOut peach C emblem matching the Horizon mockup header.
private struct CutoutBrandMarkShape: Shape {
    func path(in rect: CGRect) -> Path {
        let scaleX = rect.width / 27.0
        let scaleY = rect.height / 24.0
        func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
            CGPoint(x: x * scaleX, y: (y - 1.0) * scaleY)
        }
        var path = Path()
        path.move(to: pt(27, 1))
        path.addLine(to: pt(12, 1))
        path.addLine(to: pt(0, 13))
        path.addLine(to: pt(0, 25))
        path.addLine(to: pt(15, 25))
        path.addLine(to: pt(22, 18))
        path.addLine(to: pt(8, 18))
        path.addLine(to: pt(8, 15))
        path.addLine(to: pt(15, 8))
        path.addLine(to: pt(21, 8))
        path.closeSubpath()

        path.move(to: pt(27, 10))
        path.addLine(to: pt(12, 25))
        path.addLine(to: pt(20, 25))
        path.addLine(to: pt(27, 18))
        path.closeSubpath()
        return path
    }
}

/// Top cockpit bar styled for Horizon's dark night-sky backdrop.
public struct RideHorizonTopBar: View {
    let title: String
    let statusText: String
    let isWarning: Bool
    let isRecordingOrLive: Bool
    var onOpenDisplaySettings: (() -> Void)?
    var onDisconnect: (() -> Void)?

    public init(
        title: String,
        statusText: String,
        isWarning: Bool = false,
        isRecordingOrLive: Bool = true,
        onOpenDisplaySettings: (() -> Void)? = nil,
        onDisconnect: (() -> Void)? = nil
    ) {
        self.title = title
        self.statusText = statusText
        self.isWarning = isWarning
        self.isRecordingOrLive = isRecordingOrLive
        self.onOpenDisplaySettings = onOpenDisplaySettings
        self.onDisconnect = onDisconnect
    }

    public var body: some View {
        HStack(spacing: 8) {
            HStack(spacing: 9) {
                CutoutBrandMarkShape()
                    .fill(RideHorizonTheme.peach)
                    .frame(width: 22, height: 20)
                    .accessibilityHidden(true)
                Text(title)
                    .font(.system(size: 18, weight: .semibold))
                    .tracking(-0.4)
                    .foregroundStyle(RideHorizonTheme.ink)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(title)
            .accessibilityValue(statusText)
            .accessibilityIdentifier("dashboard.status.header")

            Spacer(minLength: 4)

            if let onOpenDisplaySettings {
                Button(action: onOpenDisplaySettings) {
                    Image(systemName: "slider.horizontal.3")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.ink)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(pevLocalizedText("ride.display.customize"))
                .accessibilityIdentifier("ride.display.customize")
            }

            if let onDisconnect {
                Button(action: onDisconnect) {
                    Image(systemName: "xmark")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.ink)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(pevLocalizedText("ride.action.disconnect"))
                .accessibilityIdentifier("dashboard.disconnect")
            }
        }
        .frame(minHeight: 40)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("dashboard.top.navigation")
    }
}

/// Horizon headroom track (`#413648` track, fill, and `#ff6657` vertical alarm threshold tick).
struct RideHorizonHeadroomTrack: View {
    let headroomPermille: Int?
    let alarmThresholdPermille: UInt16
    let fillColor: Color

    var body: some View {
        GeometryReader { proxy in
            let width = proxy.size.width
            let alarmFraction = max(0.0, min(1.0, Double(alarmThresholdPermille) / 1_000.0))
            let tickX = max(1, min(width - 1, width * alarmFraction))

            ZStack(alignment: .leading) {
                Capsule()
                    .fill(RideHorizonTheme.barTrack)
                    .frame(height: 6)

                if let headroomPermille {
                    let fraction = max(0.0, min(1.0, Double(headroomPermille) / 1_000.0))
                    Capsule()
                        .fill(fillColor)
                        .frame(width: max(0, width * fraction), height: 6)
                }

                RoundedRectangle(cornerRadius: 1, style: .continuous)
                    .fill(RideHorizonTheme.alarmTick)
                    .frame(width: 2, height: 14)
                    .position(x: tickX, y: proxy.size.height / 2)
            }
        }
        .frame(height: 14)
        .accessibilityHidden(true)
    }
}

/// Horizon battery track (`#413648` track with `#fff5e8` fill).
struct RideHorizonBatteryTrack: View {
    let batteryPercent: Int?

    var body: some View {
        GeometryReader { proxy in
            let width = proxy.size.width
            ZStack(alignment: .leading) {
                Capsule()
                    .fill(RideHorizonTheme.barTrack)
                    .frame(height: 6)
                    .offset(y: 4)

                if let batteryPercent {
                    let fraction = max(0.0, min(1.0, Double(max(0, min(100, batteryPercent))) / 100.0))
                    Capsule()
                        .fill(RideHorizonTheme.ink)
                        .frame(width: max(0, width * fraction), height: 6)
                        .offset(y: 4)
                }
            }
        }
        .frame(height: 14)
        .accessibilityHidden(true)
    }
}

extension RideHorizonCockpitView where Footer == EmptyView {
    public init(
        heroSpeed: RideCockpitHeroSpeed,
        vehicleKind: MobileVehicleKindDto = .unknown,
        vehicleContext: String? = nil,
        powerMilliwatts: Int64? = nil,
        speedMmPerS: UInt32? = nil,
        isCharging: Bool = false,
        scenePreferences: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset),
        efficiencyProjection: MobileRideEfficiencyProjectionDto? = nil,
        projection: MobileHeadroomTraceProjectionDto,
        isStale: Bool,
        warningTitle: String?,
        headroomLabel: String,
        headroomAccessibilityValue: String,
        headroomAccessibilityIdentifier: String = "euc.ride.headroom",
        batteryPercent: Int?,
        isBatteryEstimated: Bool,
        packVoltageText: String?,
        cellSpreadMillivolts: Int32?,
        batteryAccessibilityIdentifier: String = "ride.readings.open",
        tripMetric: RideHorizonSummaryMetric,
        powerMetric: RideHorizonSummaryMetric,
        temperatureMetric: RideHorizonSummaryMetric,
        additionalTiles: [RideCockpitTileReading],
        showSessionStrip: Bool,
        rideDistanceMillimetres: UInt64?,
        sessionPeaks: MobileRideSessionPeaksDto,
        speedUnit: String,
        footpad: FootpadTelemetry? = nil,
        showsFootpads: Bool = false,
        tilesAccessibilityIdentifier: String? = nil,
        sessionStripAccessibilityIdentifier: String? = nil,
        onOpenReadings: (() -> Void)? = nil,
        @ViewBuilder topBar: () -> TopBar
    ) {
        self.init(
            heroSpeed: heroSpeed,
            vehicleKind: vehicleKind,
            vehicleContext: vehicleContext,
            powerMilliwatts: powerMilliwatts,
            speedMmPerS: speedMmPerS,
            isCharging: isCharging,
            scenePreferences: scenePreferences,
            efficiencyProjection: efficiencyProjection,
            projection: projection,
            isStale: isStale,
            warningTitle: warningTitle,
            headroomLabel: headroomLabel,
            headroomAccessibilityValue: headroomAccessibilityValue,
            headroomAccessibilityIdentifier: headroomAccessibilityIdentifier,
            batteryPercent: batteryPercent,
            isBatteryEstimated: isBatteryEstimated,
            packVoltageText: packVoltageText,
            cellSpreadMillivolts: cellSpreadMillivolts,
            batteryAccessibilityIdentifier: batteryAccessibilityIdentifier,
            tripMetric: tripMetric,
            powerMetric: powerMetric,
            temperatureMetric: temperatureMetric,
            additionalTiles: additionalTiles,
            showSessionStrip: showSessionStrip,
            rideDistanceMillimetres: rideDistanceMillimetres,
            sessionPeaks: sessionPeaks,
            speedUnit: speedUnit,
            footpad: footpad,
            showsFootpads: showsFootpads,
            tilesAccessibilityIdentifier: tilesAccessibilityIdentifier,
            sessionStripAccessibilityIdentifier: sessionStripAccessibilityIdentifier,
            onOpenReadings: onOpenReadings,
            topBar: topBar,
            footer: { EmptyView() }
        )
    }
}
