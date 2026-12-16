import CutoutMobileFFI
import Foundation
import SwiftUI

/// Exact palette data for the eight Horizon skies and four seasonal landscapes.
public enum RideHorizonSceneColors {
    public struct Palette {
        public let sky: [Color]
        public let hills: [Color]
        public let accent: Color
        public let trailHighlight: Color
        public let tint: Color
        public let ink: Color
        public let stars: Int
        public let celestial: (x: CGFloat, y: CGFloat, radius: CGFloat)
        public let isDay: Bool
        public let isNight: Bool
        public let isOriginal: Bool
    }

    public static func color(hex: String, saturation: Double = 1.0) -> Color {
        let value = UInt32(hex.dropFirst(), radix: 16) ?? 0
        let r = Double((value >> 16) & 255) / 255
        let g = Double((value >> 8) & 255) / 255
        let b = Double(value & 255) / 255
        guard saturation < 1.0 else {
            return Color(red: r, green: g, blue: b)
        }
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b
        return Color(
            red: ((luma + (r - luma) * saturation) * 255).rounded() / 255,
            green: ((luma + (g - luma) * saturation) * 255).rounded() / 255,
            blue: ((luma + (b - luma) * saturation) * 255).rounded() / 255
        )
    }

    private static func blend(_ from: String, _ to: String, _ amount: Double) -> String {
        func channels(_ value: String) -> [Int] {
            let hex = Array(value.dropFirst())
            return stride(from: 0, to: 6, by: 2).map { Int(String(hex[$0..<($0 + 2)]), radix: 16) ?? 0 }
        }
        let a = channels(from)
        let b = channels(to)
        return "#"
            + zip(a, b).map { pair in
                String(format: "%02x", Int((Double(pair.0) + (Double(pair.1) - Double(pair.0)) * amount).rounded()))
            }.joined()
    }

    public static func resolve(_ scene: MobileHorizonScenePreferencesDto, isStale: Bool = false) -> Palette {
        let skyData: ([String], [String], Int, (CGFloat, CGFloat, CGFloat))
        switch scene.skyTime {
        case .dawn:
            skyData = (
                ["#0e193c", "#253467", "#665494", "#e69ca7", "#ffdfab"],
                ["#b37798", "#755782", "#423d68", "#282744", "#1f1b36"], 84, (82, 228, 17)
            )
        case .sunrise:
            skyData = (
                ["#201936", "#5c385b", "#a0505f", "#ffac66", "#fff5ac"],
                ["#f09a62", "#b55857", "#773850", "#4a2748", "#2c1f35"], 18, (113, 301, 49)
            )
        case .morning:
            skyData = (
                ["#79b9e4", "#a9def1", "#f7eadb", "#fff6d6", "#fff2cf"],
                ["#a2b9b9", "#779b9c", "#466e80", "#2f485f", "#1b293e"], 0, (61, 231, 32)
            )
        case .noon:
            skyData = (
                ["#59b9f4", "#7dd4f9", "#a8e4f7", "#ccf6ff", "#e3f9ff"],
                ["#7bb3cf", "#528fae", "#376387", "#263f63", "#142038"], 0, (211, 58, 20)
            )
        case .afternoon:
            skyData = (
                ["#84becc", "#a5d0ce", "#ffdfa6", "#ffcd78", "#ffaf5b"],
                ["#db9e65", "#a27059", "#725055", "#44364b", "#251d34"], 0, (327, 232, 37)
            )
        case .sunset:
            skyData = (
                ["#161326", "#3c2e54", "#9b5873", "#ff966e", "#ffcc82"],
                ["#dc7565", "#a54f5e", "#733b56", "#452a47", "#261d34"], 61, (270, 303, 57)
            )
        case .dusk:
            skyData = (
                ["#0a0b29", "#262154", "#54347f", "#a2539c", "#ff906c"],
                ["#995897", "#663d80", "#392862", "#211c42", "#181630"], 112, (314, 227, 21)
            )
        case .night:
            skyData = (
                ["#030918", "#07122c", "#0d2050", "#214576", "#3d7399"],
                ["#34557e", "#243862", "#19254b", "#121932", "#101527"], 180, (286, 242, 32)
            )
        }
        let land: ([String], String, String)
        switch scene.season {
        case .spring: land = (["#ecc3d5", "#92657c", "#624052", "#3b2b46", "#26182e"], "#ffadca", "#ffafce")
        case .summer: land = (["#95cebf", "#429e8b", "#1d736c", "#115253", "#122e38"], "#ffad83", "#ffdc89")
        case .autumn: land = (["#ffb946", "#d67022", "#993916", "#622021", "#301a27"], "#ffc066", "#ffb95d")
        case .winter: land = (["#d0ebff", "#90b7de", "#537eaf", "#2b507e", "#172c51"], "#a4e4ff", "#8bddff")
        }
        let day = skyData.2 == 0
        let night = scene.skyTime == .night
        let original = scene.season == .summer && scene.skyTime == .sunset
        let weight = original ? 0.0 : night ? 0.24 : day ? 0.75 : scene.skyTime == .dusk ? 0.35 : 0.5
        var sky = skyData.0.enumerated().map {
            blend($0.element, land.2, original ? 0 : Double($0.offset + 1) * (night ? 0.009 : 0.042))
        }
        if !day { sky[2] = blend(sky[2], "#191035", 0.24) }
        let hills = zip(skyData.1, land.0).map { blend($0.0, $0.1, weight) }
        let sat = isStale ? 0.18 : 1.0
        return Palette(
            sky: sky.map { color(hex: $0, saturation: sat) }, hills: hills.map { color(hex: $0, saturation: sat) },
            accent: color(hex: land.1, saturation: sat),
            trailHighlight: color(hex: blend(land.1, "#ffffff", 0.2), saturation: sat),
            tint: color(hex: land.2, saturation: sat),
            ink: color(hex: day ? "#102238" : "#fff5e8", saturation: sat), stars: skyData.2,
            celestial: (skyData.3.0, skyData.3.1, skyData.3.2), isDay: day, isNight: night, isOriginal: original)
    }
}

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
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    public var isStale: Bool
    public var scene: MobileHorizonScenePreferencesDto
    public var animationPhase: Double?

    public init(
        isStale: Bool = false,
        scene: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset),
        animationPhase: Double? = nil
    ) {
        self.isStale = isStale
        self.scene = scene
        self.animationPhase = animationPhase
    }

    public nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.isStale == rhs.isStale && lhs.scene == rhs.scene && lhs.animationPhase == rhs.animationPhase
    }

    @ViewBuilder
    public var body: some View {
        if reduceMotion || isStale || animationPhase != nil {
            backdropCanvas(phase: 0.0)
                .accessibilityHidden(true)
        } else {
            TimelineView(.animation(minimumInterval: 1.0 / 30.0)) { timeline in
                backdropCanvas(phase: timeline.date.timeIntervalSinceReferenceDate)
            }
            .accessibilityHidden(true)
        }
    }

    private func backdropCanvas(phase: Double) -> some View {
        Canvas(rendersAsynchronously: false) { context, size in
            guard size.width > 0, size.height > 0 else { return }

            let geometry = HorizonArtworkGeometry.shared
            let palette = RideHorizonSceneColors.resolve(scene, isStale: isStale)
            let scaleX = size.width / HorizonArtworkGeometry.referenceWidth
            let ridgeScaleY = min(scaleX, size.height / HorizonArtworkGeometry.referenceHeight)
            let uniformScale = min(scaleX, ridgeScaleY)

            func mapY(_ refY: Double) -> Double {
                size.height - (HorizonArtworkGeometry.referenceHeight - refY) * ridgeScaleY
            }

            func mapPoint(_ point: CGPoint) -> CGPoint {
                CGPoint(x: point.x * scaleX, y: mapY(point.y))
            }

            func refRect(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat) -> CGRect {
                CGRect(x: x * scaleX, y: mapY(Double(y + h)), width: w * scaleX, height: h * ridgeScaleY)
            }
            func ellipse(_ x: CGFloat, _ y: CGFloat, _ radius: CGFloat) -> Path {
                let center = mapPoint(CGPoint(x: x, y: y))
                let r = radius * uniformScale
                return Path(ellipseIn: CGRect(x: center.x - r, y: center.y - r, width: r * 2, height: r * 2))
            }
            func polygon(_ points: [CGPoint]) -> Path {
                var path = Path()
                guard let first = points.first else { return path }
                path.move(to: mapPoint(first))
                for point in points.dropFirst() { path.addLine(to: mapPoint(point)) }
                path.closeSubpath()
                return path
            }
            func seeded(_ seed: inout UInt64) -> Double {
                seed = (seed &* 16807) % 2_147_483_647
                return Double(seed) / 2_147_483_647
            }

            context.fill(
                Path(CGRect(origin: .zero, size: size)),
                with: .color(Color(red: 0x12 / 255, green: 0x10 / 255, blue: 0x19 / 255)))

            let skyRect = CGRect(x: 0, y: 0, width: size.width, height: max(1, mapY(358)))
            context.fill(
                Path(skyRect),
                with: .linearGradient(
                    Gradient(
                        stops: zip(palette.sky, [0.0, 0.25, 0.61, 0.82, 1.0]).map {
                            .init(color: $0.0, location: $0.1)
                        }),
                    startPoint: CGPoint(x: 0, y: 0),
                    endPoint: CGPoint(x: 0, y: skyRect.maxY)
                )
            )

            if palette.isNight && scene.season == .winter {
                let auroraColors = [
                    Color(red: 0x63 / 255, green: 1, blue: 0xee / 255).opacity(0),
                    Color(red: 0x58 / 255, green: 1, blue: 0xd9 / 255).opacity(0.58),
                    Color(red: 0xb2 / 255, green: 1, blue: 0xe3 / 255).opacity(0.58),
                ]
                let aurora = Gradient(colors: auroraColors)
                var first = Path()
                first.move(to: mapPoint(CGPoint(x: -15, y: 75)))
                first.addQuadCurve(to: mapPoint(CGPoint(x: 146, y: 115)), control: mapPoint(CGPoint(x: 70, y: 52)))
                first.addQuadCurve(to: mapPoint(CGPoint(x: 404, y: 38)), control: mapPoint(CGPoint(x: 270, y: 178)))
                first.addLine(to: mapPoint(CGPoint(x: 402, y: 156)))
                first.addCurve(
                    to: mapPoint(CGPoint(x: 194, y: 205)), control1: mapPoint(CGPoint(x: 310, y: 172)),
                    control2: mapPoint(CGPoint(x: 267, y: 218)))
                first.addQuadCurve(to: mapPoint(CGPoint(x: -15, y: 164)), control: mapPoint(CGPoint(x: 98, y: 98)))
                first.closeSubpath()
                var second = Path()
                second.move(to: mapPoint(CGPoint(x: -10, y: 114)))
                second.addCurve(
                    to: mapPoint(CGPoint(x: 400, y: 126)), control1: mapPoint(CGPoint(x: 119, y: 50)),
                    control2: mapPoint(CGPoint(x: 141, y: 255)))
                second.addLine(to: mapPoint(CGPoint(x: 400, y: 194)))
                second.addQuadCurve(
                    to: mapPoint(CGPoint(x: 154, y: 208)), control: mapPoint(CGPoint(x: 279, y: 267)))
                second.addQuadCurve(
                    to: mapPoint(CGPoint(x: -10, y: 213)), control: mapPoint(CGPoint(x: 40, y: 180)))
                second.closeSubpath()
                context.drawLayer { layer in
                    layer.opacity = 0.6 + 0.3 * sin(2 * .pi * phase / 6)
                    layer.addFilter(.blur(radius: 13 * uniformScale))
                    layer.fill(
                        first,
                        with: .linearGradient(
                            aurora, startPoint: mapPoint(CGPoint(x: 0, y: 75)),
                            endPoint: mapPoint(CGPoint(x: 0, y: 205))))
                    layer.fill(
                        second,
                        with: .linearGradient(
                            aurora, startPoint: mapPoint(CGPoint(x: 0, y: 114)),
                            endPoint: mapPoint(CGPoint(x: 0, y: 213))))
                }
            }

            let (cx, cy, celestialRadius) = palette.celestial
            let celestialCenter = mapPoint(CGPoint(x: cx, y: cy + (palette.isOriginal ? 11 : 0)))
            let haloCenter = celestialCenter
            let haloRadius = (palette.isOriginal ? 176 : celestialRadius * 3.1) * uniformScale
            let haloRect = CGRect(
                x: haloCenter.x - haloRadius,
                y: haloCenter.y - haloRadius,
                width: haloRadius * 2,
                height: haloRadius * 2
            )
            let haloColors =
                (palette.isNight || scene.skyTime == .dawn || scene.skyTime == .dusk)
                ? [Color(red: 0x98 / 255, green: 0xc9 / 255, blue: 1).opacity(0.43), Color.clear]
                : palette.isDay
                    ? [Color(red: 1, green: 1, blue: 0xed / 255).opacity(0.87), Color.clear]
                    : [
                        Color(red: 1, green: 0xe9 / 255, blue: 0x97 / 255).opacity(0.87),
                        Color(red: 0xff / 255, green: 0x93 / 255, blue: 0x45 / 255).opacity(0),
                    ]
            context.fill(
                Path(ellipseIn: haloRect),
                with: .radialGradient(
                    Gradient(colors: haloColors),
                    center: haloCenter,
                    startRadius: 0,
                    endRadius: haloRadius
                )
            )

            var randomSeed: UInt64 = 177
            let starMaxY = palette.isNight ? 310.0 : 225.0
            for starIndex in 0..<palette.stars {
                let x = seeded(&randomSeed) * 390
                let y = seeded(&randomSeed) * starMaxY
                let radius = 0.35 + seeded(&randomSeed) * (palette.isNight ? 1.0 : 0.66)
                let opacity = 0.39 + 0.61 * (0.5 + 0.5 * sin(2 * .pi * phase / 4 + Double(starIndex)))
                let r = max(0.35, radius * uniformScale)
                let rect = CGRect(
                    x: x * scaleX - r,
                    y: mapY(y) - r,
                    width: r * 2,
                    height: r * 2
                )
                context.fill(
                    Path(ellipseIn: rect),
                    with: .color(
                        Color.white.opacity(opacity))
                )
            }

            let isCrescent = scene.skyTime == .dawn || scene.skyTime == .dusk
            if isCrescent {
                var moon = Path()
                let r = celestialRadius * uniformScale
                moon.move(to: CGPoint(x: celestialCenter.x, y: celestialCenter.y - r))
                moon.addArc(
                    center: celestialCenter, radius: r, startAngle: .degrees(-90), endAngle: .degrees(180),
                    clockwise: false)
                moon.addQuadCurve(
                    to: CGPoint(x: celestialCenter.x, y: celestialCenter.y - r),
                    control: CGPoint(x: celestialCenter.x + r * 0.4, y: celestialCenter.y + r * 0.15))
                if scene.skyTime == .dawn {
                    moon = moon.applying(
                        CGAffineTransform(a: -1, b: 0, c: 0, d: 1, tx: 2 * celestialCenter.x, ty: 0))
                }
                context.fill(moon, with: .color(Color(red: 0xff / 255, green: 0xf7 / 255, blue: 0xdf / 255)))
            } else {
                let radius = celestialRadius * uniformScale
                let rect = CGRect(
                    x: celestialCenter.x - radius, y: celestialCenter.y - radius, width: radius * 2,
                    height: radius * 2)
                let colors: [Color] =
                    palette.isNight
                    ? [
                        .white, Color(red: 0xd4 / 255, green: 0xed / 255, blue: 1),
                        Color(red: 0xb5 / 255, green: 0xd6 / 255, blue: 1),
                    ]
                    : palette.isDay
                        ? [.white, Color(red: 1, green: 0xfd / 255, blue: 0xe5 / 255)] : RideHorizonTheme.sunColors
                context.fill(
                    Path(ellipseIn: rect),
                    with: .linearGradient(
                        Gradient(colors: colors), startPoint: CGPoint(x: rect.midX, y: rect.minY),
                        endPoint: CGPoint(x: rect.midX, y: rect.maxY)))
            }

            if palette.isDay {
                let drift = CGFloat(16 * sin(2 * .pi * phase / 14))
                for i in 0..<6 {
                    let x =
                        CGFloat(-93 + i * 81)
                        + (scene.skyTime == .morning ? 65 : scene.skyTime == .afternoon ? -80 : 0) + drift
                    let y = CGFloat(235 + (i * 37 % 55))
                    for (dx, dy, rx, ry) in [(0, 0, 28, 10), (18, -7, 24, 14), (42, -2, 35, 11), (65, 0, 25, 8)] {
                        context.fill(
                            ellipse(x + CGFloat(dx), y + CGFloat(dy), CGFloat(max(rx, ry))),
                            with: .color(Color.white.opacity(0.77)))
                    }
                }
                for i in 0..<5 {
                    var bird = Path()
                    let x = CGFloat((scene.skyTime == .morning ? 256 : 91) + i * 13)
                    let y = CGFloat(245 + abs(2 - i) * 5)
                    bird.move(to: mapPoint(CGPoint(x: x - 7, y: y - 2)))
                    bird.addQuadCurve(
                        to: mapPoint(CGPoint(x: x, y: y + 2)), control: mapPoint(CGPoint(x: x - 2, y: y - 3)))
                    bird.addQuadCurve(
                        to: mapPoint(CGPoint(x: x + 8, y: y - 2)), control: mapPoint(CGPoint(x: x + 3, y: y - 3)))
                    context.stroke(
                        bird, with: .color(Color(red: 0x29 / 255, green: 0x41 / 255, blue: 0x5a / 255)),
                        lineWidth: 1.4 * scaleX)
                }
            } else if !palette.isNight {
                for i in 0..<13 {
                    let x = CGFloat(Int(seeded(&randomSeed) * 350))
                    let y = CGFloat(236 + Int(seeded(&randomSeed) * 81))
                    let w = CGFloat(32 + Int(seeded(&randomSeed) * 98))
                    let h = CGFloat(0.45 + seeded(&randomSeed) * 1.4)
                    let driftX = CGFloat(16 * sin(2 * .pi * phase / 14 + Double(i)))
                    context.fill(
                        Path(roundedRect: refRect(x + driftX, y, w, h), cornerRadius: 1),
                        with: .color(Color(red: 1, green: 0xf1 / 255, blue: 0xbe / 255).opacity(0.28)))
                }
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

            for (index, color) in palette.hills.prefix(4).enumerated() {
                let transformed = geometry.ridgePaths[index].applying(ridgeTransform)
                context.fill(transformed, with: .color(color))
            }

            if scene.season == .winter {
                let snow =
                    palette.isNight
                    ? Color(red: 0x90 / 255, green: 0xb2 / 255, blue: 0xda / 255)
                    : Color(red: 0xf4 / 255, green: 0xf8 / 255, blue: 1)
                context.fill(
                    polygon([
                        CGPoint(x: -8, y: 325), CGPoint(x: 89, y: 245), CGPoint(x: 125, y: 283),
                        CGPoint(x: 145, y: 268), CGPoint(x: 208, y: 333), CGPoint(x: 300, y: 272),
                        CGPoint(x: 321, y: 290), CGPoint(x: 361, y: 244), CGPoint(x: 405, y: 292),
                        CGPoint(x: 405, y: 360), CGPoint(x: -8, y: 360),
                    ]), with: .color(palette.hills[0]))
                context.fill(
                    polygon([
                        CGPoint(x: 42, y: 284), CGPoint(x: 89, y: 245), CGPoint(x: 125, y: 283),
                        CGPoint(x: 100, y: 271), CGPoint(x: 106, y: 284), CGPoint(x: 82, y: 260),
                        CGPoint(x: 78, y: 279), CGPoint(x: 73, y: 270), CGPoint(x: 125, y: 283),
                        CGPoint(x: 145, y: 268), CGPoint(x: 176, y: 300), CGPoint(x: 145, y: 281),
                        CGPoint(x: 137, y: 293), CGPoint(x: 139, y: 281), CGPoint(x: 272, y: 291),
                        CGPoint(x: 300, y: 272), CGPoint(x: 321, y: 290), CGPoint(x: 296, y: 282),
                        CGPoint(x: 292, y: 292), CGPoint(x: 288, y: 286), CGPoint(x: 321, y: 290),
                        CGPoint(x: 361, y: 244), CGPoint(x: 392, y: 278), CGPoint(x: 365, y: 259),
                        CGPoint(x: 358, y: 278), CGPoint(x: 354, y: 264),
                    ]), with: .color(snow))
            }

            let nearRidge = geometry.ridgePaths[4].applying(ridgeTransform)
            let nearBounds = nearRidge.boundingRect
            context.fill(
                nearRidge,
                with: .linearGradient(
                    Gradient(colors: [
                        palette.hills[4], Color(red: 0x12 / 255, green: 0x10 / 255, blue: 0x19 / 255),
                    ]),
                    startPoint: CGPoint(x: nearBounds.midX, y: nearBounds.minY),
                    endPoint: CGPoint(x: nearBounds.midX, y: size.height)
                )
            )

            // Seasonal edge framing: flowering branches in spring/autumn, evergreens otherwise.
            if !palette.isOriginal {
                let branchColor = Color(red: 0x21 / 255, green: 0x16 / 255, blue: 0x2a / 255)
                for side in 0..<2 {
                    var branch = Path()
                    branch.move(to: mapPoint(CGPoint(x: side == 0 ? -8 : 398, y: 453)))
                    branch.addQuadCurve(
                        to: mapPoint(CGPoint(x: side == 0 ? 13 : 377, y: 357)),
                        control: mapPoint(CGPoint(x: side == 0 ? 23 : 367, y: 390)))
                    branch.addQuadCurve(
                        to: mapPoint(CGPoint(x: side == 0 ? 34 : 356, y: 312)),
                        control: mapPoint(CGPoint(x: side == 0 ? 15 : 375, y: 336)))
                    context.stroke(
                        branch, with: .color(branchColor),
                        style: StrokeStyle(lineWidth: 15 * scaleX, lineCap: .round))
                    if scene.season == .spring || scene.season == .autumn {
                        let shades =
                            scene.season == .spring
                            ? ["#ffdfeb", "#f9a5c1", "#c45e88", "#963e69"]
                            : ["#ffd876", "#ff972a", "#e84919", "#a32217"]
                        for i in 0..<38 {
                            let x = CGFloat(8 + (i * 19 % 82))
                            let y = CGFloat(310 + (i * 29 % 67))
                            let r = CGFloat(2 + i % 4)
                            context.fill(
                                ellipse(side == 0 ? x : 390 - x, y, r),
                                with: .color(RideHorizonSceneColors.color(hex: shades[i % 4])))
                        }
                    } else {
                        for i in 0..<8 {
                            let x = CGFloat(8 + i * 9)
                            let y = CGFloat(377 + i % 3 * 12)
                            var pine = Path()
                            pine.move(to: mapPoint(CGPoint(x: x, y: y - 40)))
                            pine.addLine(to: mapPoint(CGPoint(x: x - 13, y: y)))
                            pine.addLine(to: mapPoint(CGPoint(x: x + 13, y: y)))
                            pine.closeSubpath()
                            context.fill(pine, with: .color(palette.hills[3]))
                            if scene.season == .winter {
                                context.stroke(
                                    pine,
                                    with: .color(
                                        palette.isNight
                                            ? Color(red: 0x75 / 255, green: 0x9b / 255, blue: 0xbb / 255)
                                            : Color(red: 0xd9 / 255, green: 0xef / 255, blue: 1)),
                                    lineWidth: 1.3 * scaleX)
                            }
                        }
                    }
                }
            }

            // Foreground fireflies and seasonal particles share the deterministic reference distribution.
            for (index, dot) in geometry.foregroundDots.enumerated() where !palette.isDay {
                let drift = (phase * (scene.season == .winter ? 2.0 : 0.4) + Double(index * 7)).truncatingRemainder(
                    dividingBy: 390)
                let x = (dot.x + drift).truncatingRemainder(dividingBy: 390)
                let r = max(0.35, dot.radius * uniformScale)
                let rect = CGRect(
                    x: x * scaleX - r,
                    y: mapY(dot.y) - r,
                    width: r * 2,
                    height: r * 2
                )
                context.fill(
                    Path(ellipseIn: rect),
                    with: .color(
                        (scene.season == .winter ? Color.white : RideHorizonTheme.foregroundDot).opacity(
                            dot.opacity))
                )
            }

            // Seasonal particles are deterministic and stop moving with Reduce Motion.
            for (index, firefly) in geometry.fireflies.enumerated()
            where scene.season == .summer {
                let duration = 4.0 + Double(index % 7)
                let u = 2 * Double.pi * (phase + Double(index) * 0.73) / duration
                let opacity = 0.05 + 0.95 * (0.5 + 0.5 * sin(u))
                let cx = (firefly.x + 8 * sin(u)) * scaleX
                let cy = mapY(firefly.y - 14 * sin(u / 2))
                let glowR = 4.5 * uniformScale
                let coreR = 1.4 * uniformScale
                let center = CGPoint(x: cx, y: cy)
                context.fill(
                    Path(ellipseIn: CGRect(x: cx - glowR, y: cy - glowR, width: glowR * 2, height: glowR * 2)),
                    with: .radialGradient(
                        Gradient(colors: [
                            RideHorizonTheme.fireflyGlow.opacity(opacity),
                            RideHorizonTheme.fireflyGlow.opacity(0.0),
                        ]),
                        center: center,
                        startRadius: 0,
                        endRadius: glowR
                    )
                )
                context.fill(
                    Path(ellipseIn: CGRect(x: cx - coreR, y: cy - coreR, width: coreR * 2, height: coreR * 2)),
                    with: .color(RideHorizonTheme.fireflyCore.opacity(opacity))
                )
            }
            if scene.season != .summer {
                let particleCount = scene.season == .winter ? 55 : 23
                for (index, particle) in geometry.foregroundDots.enumerated().prefix(particleCount) {
                    let duration = 4.0 + Double(index % 7)
                    let progress = (phase / duration + Double(index) * 0.31).truncatingRemainder(dividingBy: 1)
                    let fall = CGFloat(progress * 148)
                    let point = CGPoint(
                        x: (particle.x + 19 * sin(2 * .pi * progress)) * scaleX,
                        y: mapY(particle.y) + fall * ridgeScaleY - CGFloat(index % 5) * 4)
                    let radius = max(1.1, particle.radius * uniformScale * (scene.season == .winter ? 1.25 : 1.8))
                    let color: Color =
                        scene.season == .winter
                        ? .white
                        : (scene.season == .autumn
                            ? Color(red: 0.94, green: 0.55, blue: 0.25) : Color(red: 1, green: 0.72, blue: 0.76))
                    var particlePath = Path()
                    if scene.season == .spring {
                        particlePath.move(to: CGPoint(x: point.x - radius, y: point.y))
                        particlePath.addQuadCurve(
                            to: CGPoint(x: point.x + radius, y: point.y),
                            control: CGPoint(x: point.x, y: point.y - radius * 1.8))
                        particlePath.addQuadCurve(
                            to: CGPoint(x: point.x - radius, y: point.y),
                            control: CGPoint(x: point.x, y: point.y + radius * 0.8))
                    } else if scene.season == .autumn {
                        particlePath.move(to: CGPoint(x: point.x, y: point.y - radius))
                        particlePath.addQuadCurve(
                            to: CGPoint(x: point.x + radius, y: point.y + radius),
                            control: CGPoint(x: point.x + radius * 1.5, y: point.y - radius * 0.5))
                        particlePath.addQuadCurve(
                            to: CGPoint(x: point.x - radius, y: point.y + radius),
                            control: CGPoint(x: point.x - radius * 1.5, y: point.y + radius * 1.4))
                        particlePath.closeSubpath()
                    } else {
                        particlePath = Path(
                            ellipseIn: CGRect(
                                x: point.x - radius, y: point.y - radius, width: radius * 2, height: radius * 2))
                    }
                    if scene.season == .autumn {
                        let tumble = CGAffineTransform(translationX: point.x, y: point.y)
                            .rotated(by: CGFloat(progress * 2 * .pi))
                            .translatedBy(x: -point.x, y: -point.y)
                        particlePath = particlePath.applying(tumble)
                    }
                    context.fill(particlePath, with: .color(color.opacity(0.58)))
                }
            }

            // Seasonal S-shaped road trail.
            let glowPath = geometry.trailGlowPath.applying(ridgeTransform)
            context.drawLayer { layerContext in
                layerContext.addFilter(.blur(radius: 5.0 * uniformScale))
                layerContext.stroke(
                    glowPath,
                    with: .color(palette.accent.opacity(0.65 + 0.12 * sin(phase * 1.2))),
                    style: StrokeStyle(lineWidth: 6.0 * uniformScale, lineCap: .round, lineJoin: .round)
                )
            }
            let travelerCycle = phase.truncatingRemainder(dividingBy: 7) / 7
            let travelerProgress = travelerCycle * 0.93
            let travelerLength = 0.07
            let traveler = geometry.trailGlowPath.trimmedPath(
                from: travelerProgress, to: min(1, travelerProgress + travelerLength)
            ).applying(ridgeTransform)
            let travelerOpacity = min(1, travelerCycle * 10, (1 - travelerCycle) * 7)
            context.drawLayer { layer in
                layer.addFilter(.blur(radius: 3.5 * uniformScale))
                layer.stroke(
                    traveler,
                    with: .color(Color(red: 1, green: 0xfc / 255, blue: 0xe8 / 255).opacity(0.8 * travelerOpacity)),
                    style: StrokeStyle(lineWidth: 6.4 * uniformScale, lineCap: .round))
            }
            context.stroke(
                traveler, with: .color(Color(red: 1, green: 0xfc / 255, blue: 0xe8 / 255).opacity(travelerOpacity)),
                style: StrokeStyle(lineWidth: 3.2 * uniformScale, lineCap: .round))

            let fillPath = geometry.trailFillPath.applying(ridgeTransform)
            let trailBounds = fillPath.boundingRect
            context.fill(
                fillPath,
                with: .linearGradient(
                    Gradient(
                        colors: palette.isOriginal
                            ? RideHorizonTheme.trailColors
                            : [
                                Color(red: 1, green: 0xf6 / 255, blue: 0xdc / 255), palette.accent,
                                palette.trailHighlight,
                            ]),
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
                with: .color(palette.accent.opacity(0.25))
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
                with: .color(palette.ink)
            )
        }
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
        case .caution: Color(red: 0xff / 255, green: 0x9f / 255, blue: 0x16 / 255)
        case .alarm: Color(red: 0xff / 255, green: 0x36 / 255, blue: 0x26 / 255)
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
            RoundedRectangle(cornerRadius: 29, style: .continuous)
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
    case unavailable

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
        guard let headroomPermille else { return .unavailable }
        let alarmThreshold = Int(alarmThresholdPermille)
        if headroomPermille <= alarmThreshold {
            return .alarm(title: pevLocalizedText("ride.cockpit.horizon.headroom_alarm"))
        }
        if trend == .dipping || headroomPermille <= alarmThreshold + 120 {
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
        case .unavailable: .none
        }
    }

    var headroomColor: Color {
        switch self {
        case .healthy: RideHorizonTheme.peach
        case .caution: RideHorizonTheme.amber
        case .alarm: RideHorizonTheme.coral
        case .stale: RideHorizonTheme.mutedInk
        case .unavailable: RideHorizonTheme.mutedInk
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
        case .unavailable:
            nil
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
        .padding(.vertical, compact ? 6 : 8)
        .background(fill, in: Capsule())
        .frame(maxWidth: .infinity, alignment: .center)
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

    public static func rangeSlot(
        range: RideHorizonSummaryMetric,
        temperature: RideHorizonSummaryMetric,
        showEstimatedRange: Bool,
        hasThermalWarning: Bool
    ) -> RideHorizonSummaryMetric {
        hasThermalWarning || !showEstimatedRange ? temperature : range
    }
}

/// Full Horizon Ride cockpit screen composition shared by EUC, VESC/Refloat, and Demo.
private struct HorizonPowerFlowInstrument: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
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
            TimelineView(
                .animation(minimumInterval: 1.0 / 30.0, paused: reduceMotion || projection.state == .unavailable)
            ) { timeline in
                GeometryReader { proxy in
                    let width = max(0, proxy.size.width)
                    let center = width / 2
                    let amount = width * min(1, Double(projection.normalizedMagnitudePermille) / 1000) / 2
                    let tint =
                        projection.state == .regen || projection.state == .charging
                        ? Color(red: 0x69 / 255, green: 0xe7 / 255, blue: 0xd0 / 255)
                        : Color(red: 0xff / 255, green: 0xac / 255, blue: 0x76 / 255)
                    let direction: CGFloat = projection.state == .regen ? -1 : 1
                    let endX = center + direction * amount
                    ZStack {
                        Capsule().fill(Color(red: 0x40 / 255, green: 0x39 / 255, blue: 0x4c / 255))
                        if projection.state == .draw || projection.state == .regen || projection.state == .charging {
                            Capsule().fill(tint).frame(width: amount).position(
                                x: center + direction * amount / 2, y: proxy.size.height / 2)
                            Capsule().fill(Color.white.opacity(0.44)).frame(width: max(5, amount * 0.18), height: 2)
                                .position(
                                    x: center + direction
                                        * CGFloat(
                                            timeline.date.timeIntervalSinceReferenceDate.truncatingRemainder(
                                                dividingBy: max(1, Double(amount)))), y: proxy.size.height / 2)
                        }
                        Rectangle().fill(Color.white).frame(width: 1, height: 9).position(
                            x: center, y: proxy.size.height / 2)
                        if amount > 0 {
                            Circle().fill(tint.opacity(0.22)).frame(width: 24, height: 24).position(
                                x: endX, y: proxy.size.height / 2)
                            Circle().fill(Color(red: 0xff / 255, green: 0xf6 / 255, blue: 0xec / 255)).frame(
                                width: 10, height: 10
                            )
                            .overlay(Circle().stroke(tint, lineWidth: 2)).position(x: endX, y: proxy.size.height / 2)
                        }
                    }
                    .clipShape(Capsule())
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
    var scene: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset)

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
                    Canvas { context, size in
                        let scaleX = size.width / HorizonArtworkGeometry.referenceWidth
                        let scaleY = min(scaleX, size.height / HorizonArtworkGeometry.referenceHeight)
                        let transform = CGAffineTransform(
                            a: scaleX, b: 0, c: 0, d: scaleY, tx: 0,
                            ty: size.height - HorizonArtworkGeometry.referenceHeight * scaleY)
                        var left = Path()
                        left.move(to: CGPoint(x: 0, y: 382))
                        left.addQuadCurve(to: CGPoint(x: 65, y: 414), control: CGPoint(x: 32, y: 390))
                        left.addCurve(
                            to: CGPoint(x: 183, y: 464), control1: CGPoint(x: 98, y: 438),
                            control2: CGPoint(x: 134, y: 441))
                        var bank = left
                        bank.addLine(to: CGPoint(x: 184, y: 471))
                        bank.addLine(to: CGPoint(x: -4, y: 471))
                        bank.closeSubpath()
                        let rightTransform = CGAffineTransform(a: -1, b: 0, c: 0, d: 1, tx: 390, ty: 0)
                        let right = left.applying(rightTransform)
                        context.fill(
                            bank.applying(transform),
                            with: .color(Color(red: 0x15 / 255, green: 0x12 / 255, blue: 0x20 / 255)))
                        context.fill(
                            bank.applying(rightTransform).applying(transform),
                            with: .color(Color(red: 0x15 / 255, green: 0x12 / 255, blue: 0x20 / 255)))
                        let crest = Color(red: 0x71 / 255, green: 0x66 / 255, blue: 0x7a / 255)
                        for (index, path) in [left, right].enumerated() {
                            let unknown = state.mode == .unavailable
                            context.stroke(
                                path.applying(transform), with: .color(crest),
                                style: StrokeStyle(
                                    lineWidth: 1.5 * scaleX, dash: unknown ? [4 * scaleX, 6 * scaleX] : []))
                            guard state.mode == .analog else { continue }
                            let level = min(
                                1, Double(index == 0 ? state.leftGlowPermille : state.rightGlowPermille) / 1000)
                            guard level > 0 else { continue }
                            let activePath = path.trimmedPath(from: 0, to: level).applying(transform)
                            let palette = RideHorizonSceneColors.resolve(scene)
                            let glow = Gradient(stops: [
                                .init(
                                    color: Color(red: 0xef / 255, green: 0x60 / 255, blue: 0x3e / 255), location: 0),
                                .init(color: palette.accent, location: 0.6),
                                .init(color: Color(red: 1, green: 0xf5 / 255, blue: 0xcc / 255), location: 1),
                            ])
                            context.drawLayer { layer in
                                layer.addFilter(.blur(radius: 5 * scaleX))
                                layer.stroke(
                                    activePath,
                                    with: .linearGradient(
                                        glow,
                                        startPoint: CGPoint(
                                            x: activePath.boundingRect.minX, y: activePath.boundingRect.midY),
                                        endPoint: CGPoint(
                                            x: activePath.boundingRect.maxX, y: activePath.boundingRect.midY)),
                                    style: StrokeStyle(lineWidth: (12 + 18 * level) * scaleX, lineCap: .round))
                            }
                            context.stroke(
                                activePath,
                                with: .linearGradient(
                                    glow, startPoint: CGPoint(x: 0, y: 0), endPoint: CGPoint(x: size.width, y: 0)),
                                style: StrokeStyle(lineWidth: (3 + 8 * level) * scaleX, lineCap: .round))
                            for (ripple, offset) in [(0.90, 10.0), (0.81, 17.0), (0.72, 24.0)] {
                                let echo = path.trimmedPath(from: 0, to: min(1, level * ripple)).applying(
                                    CGAffineTransform(translationX: 0, y: offset).concatenating(transform))
                                context.stroke(
                                    echo,
                                    with: .linearGradient(
                                        glow, startPoint: .zero, endPoint: CGPoint(x: size.width, y: 0)),
                                    style: StrokeStyle(lineWidth: 2 * scaleX, lineCap: .round))
                            }
                        }
                        let verticalOffset = size.height - 470 * scaleY
                        let leftCenter = CGPoint(x: 35 * scaleX, y: 436 * scaleY + verticalOffset)
                        let rightCenter = CGPoint(x: 355 * scaleX, y: 436 * scaleY + verticalOffset)
                        let radius = 16 * scaleX
                        let cream = RideHorizonSceneColors.resolve(scene).ink
                        let leftTitle = state.mode == .unavailable ? "?" : "L"
                        let rightTitle = state.mode == .unavailable ? "?" : "R"
                        for (title, center, active) in [
                            (leftTitle, leftCenter, state.leftContact),
                            (rightTitle, rightCenter, state.rightContact),
                        ] {
                            let circle = Path(
                                ellipseIn: CGRect(
                                    x: center.x - radius, y: center.y - radius,
                                    width: radius * 2, height: radius * 2))
                            if active {
                                context.fill(circle, with: .color(cream))
                            } else {
                                context.stroke(
                                    circle,
                                    with: .color(cream.opacity(0.72)),
                                    style: StrokeStyle(
                                        lineWidth: 1.5 * scaleX,
                                        dash: state.mode == .unavailable ? [4 * scaleX, 6 * scaleX] : []))
                            }
                            let markerColor =
                                active
                                ? Color(red: 0x21 / 255, green: 0x15 / 255, blue: 0x22 / 255) : cream
                            let marker = Text(title)
                                .font(.system(size: 12 * scaleX, weight: .bold))
                                .foregroundColor(markerColor)
                            context.draw(marker, at: center)
                        }
                        let captionText = contactText(state.contactSummary)
                        let caption = Text(captionText)
                            .font(.system(size: 11 * scaleX, weight: .semibold))
                            .foregroundColor(cream)
                        let captionPoint = CGPoint(x: 195 * scaleX, y: 432 * scaleY + verticalOffset)
                        let outline = Text(captionText)
                            .font(.system(size: 11 * scaleX, weight: .semibold))
                            .foregroundColor(Color(red: 0x15 / 255, green: 0x12 / 255, blue: 0x20 / 255))
                        for offset in [
                            CGPoint(x: -1, y: 0), CGPoint(x: 1, y: 0), CGPoint(x: 0, y: -1), CGPoint(x: 0, y: 1),
                        ] {
                            context.draw(
                                outline,
                                at: CGPoint(x: captionPoint.x + offset.x, y: captionPoint.y + offset.y))
                        }
                        context.draw(caption, at: captionPoint)
                    }
                    .accessibilityHidden(true)
                }
            }
            .accessibilityElement(children: .contain)
        }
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
    let speedActionTitle: String?
    let onSpeedAction: (() -> Void)?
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
    let hasThermalWarning: Bool
    let additionalTiles: [RideCockpitTileReading]
    let showSessionStrip: Bool
    let showEstimatedRange: Bool
    let rideDistanceMillimetres: UInt64?
    let sessionPeaks: MobileRideSessionPeaksDto
    let speedUnit: String
    let useMetricUnits: Bool
    let footpad: FootpadTelemetry?
    let scenePreferences: MobileHorizonScenePreferencesDto
    let efficiencyProjection: MobileRideEfficiencyProjectionDto?
    let rangeLearningEligible: Bool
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
        speedActionTitle: String? = nil,
        onSpeedAction: (() -> Void)? = nil,
        powerMilliwatts: Int64? = nil,
        speedMmPerS: UInt32? = nil,
        isCharging: Bool = false,
        scenePreferences: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset),
        efficiencyProjection: MobileRideEfficiencyProjectionDto? = nil,
        rangeLearningEligible: Bool = false,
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
        hasThermalWarning: Bool = false,
        additionalTiles: [RideCockpitTileReading],
        showSessionStrip: Bool,
        showEstimatedRange: Bool = true,
        rideDistanceMillimetres: UInt64?,
        sessionPeaks: MobileRideSessionPeaksDto,
        speedUnit: String,
        useMetricUnits: Bool = false,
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
        self.speedActionTitle = speedActionTitle
        self.onSpeedAction = onSpeedAction
        self.powerMilliwatts = powerMilliwatts
        self.speedMmPerS = speedMmPerS
        self.isCharging = isCharging
        self.scenePreferences = scenePreferences
        self.efficiencyProjection = efficiencyProjection
        self.rangeLearningEligible = rangeLearningEligible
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
        self.hasThermalWarning = hasThermalWarning
        self.additionalTiles = additionalTiles
        self.showSessionStrip = showSessionStrip
        self.showEstimatedRange = showEstimatedRange
        self.rideDistanceMillimetres = rideDistanceMillimetres
        self.sessionPeaks = sessionPeaks
        self.speedUnit = speedUnit
        self.useMetricUnits = useMetricUnits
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

    private var headroomState: RideHorizonStatusState {
        RideHorizonStatusState.resolve(
            isStale: effectivelyStale,
            warningTitle: nil,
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

        content
            .frame(width: width, height: visibleHeight, alignment: .top)
            .clipped()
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

            HorizonFootpadRidgeOverlay(
                vehicleKind: vehicleKind, footpad: footpad, isStale: effectivelyStale, scene: scenePreferences
            )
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
            Text(heroSpeed.isUnavailableOrStale || heroSpeed.valueText == "--" ? "—" : heroSpeed.valueText)
                .font(.system(size: pointSize, weight: .semibold))
                .monospacedDigit()
                .tracking(-pointSize * 0.06)
                .foregroundStyle(RideHorizonSceneColors.resolve(scenePreferences).ink)
                .lineLimit(1)
                .minimumScaleFactor(0.45)
                .allowsTightening(true)
                .contentTransition(.identity)
                .padding(.horizontal, 12)
                .padding(.vertical, compact ? -8 : -14)

            Text(heroSpeed.unitText)
                .font(.system(size: compact ? 17 : 22, weight: .semibold))
                .foregroundStyle(RideHorizonSceneColors.resolve(scenePreferences).ink)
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
            if let speedActionTitle, let onSpeedAction {
                Button(speedActionTitle, action: onSpeedAction)
                    .font(.system(size: compact ? 10 : 11, weight: .semibold))
                    .foregroundStyle(RideHorizonTheme.ink)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 4)
                    .background(RideHorizonTheme.elevatedSurface.opacity(0.92), in: Capsule())
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("vesc.drivetrain.open")
            }
        }
        .frame(maxWidth: .infinity)
        .transaction { $0.animation = nil }
        .accessibilityElement(children: .contain)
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
                .foregroundStyle(headroomState.headroomColor)
                .lineLimit(1)
                .minimumScaleFactor(0.6)
                .contentTransition(.identity)

            RideHorizonHeadroomTrack(
                headroomPermille: activeHeadroomPermille,
                alarmThresholdPermille: projection.alarmThresholdPermille,
                fillColor: headroomState.headroomColor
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
        let distanceUnit = RideUnits.distanceUnit(useMetricUnits: useMetricUnits)
        let efficiency = efficiencyMetric(compact: compact, distanceUnit: distanceUnit)
        let range = rangeMetric(compact: compact, distanceUnit: distanceUnit)
        let lastMetric = RideHorizonSummaryMetric.rangeSlot(
            range: range,
            temperature: temperatureMetric,
            showEstimatedRange: showEstimatedRange,
            hasThermalWarning: hasThermalWarning
        )
        let metrics =
            balance ? [tripMetric, powerMetric, efficiency, lastMetric] : [tripMetric, efficiency, lastMetric]
        let alignments: [HorizontalAlignment] =
            balance
            ? Array(repeating: .center, count: metrics.count)
            : [.leading, .center, .trailing]
        let row = GeometryReader { geometry in
            HStack(alignment: .top, spacing: 0) {
                ForEach(Array(metrics.enumerated()), id: \.offset) { index, metric in
                    let alignment: Alignment =
                        alignments[index] == .leading
                        ? .leading : alignments[index] == .trailing ? .trailing : .center
                    secondaryMetricColumn(metric, alignment: alignments[index], compact: compact)
                        .frame(width: geometry.size.width / CGFloat(metrics.count), alignment: alignment)
                        .accessibilityIdentifier("ride.horizon.metric.\(index)")
                }
            }
        }
        // Three centered lines for Balance and three aligned value groups for Drive.
        .frame(height: 68)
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
        var unit = ""
        if effectivelyStale {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        } else if projection?.status == .learning {
            value = pevLocalizedText("ride.horizon.learning")
            accessible = pevLocalizedText("ride.horizon.learning")
        } else if projection?.status == .recovering {
            value = pevLocalizedText("ride.horizon.recovering")
            accessible = pevLocalizedText("ride.horizon.recovering")
        } else if projection?.status == .unavailable || projection == nil {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        } else if useMetricUnits, let tenths = projection?.whPerKmTenths {
            value = RideUnits.decimalString(Double(tenths) / 10, fractionDigits: 1)
            unit = "Wh/km"
            accessible = "\(value) \(pevLocalizedText("ride.horizon.efficiency.wh_per_kilometer"))"
        } else if !useMetricUnits, let tenths = projection?.whPerMileTenths {
            value = RideUnits.decimalString(Double(tenths) / 10, fractionDigits: 1)
            unit = "Wh/mi"
            accessible = "\(value) \(pevLocalizedText("ride.horizon.efficiency.wh_per_mile"))"
        } else {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        }
        return RideHorizonSummaryMetric(
            label: pevLocalizedText("ride.horizon.efficiency"), value: value,
            unit: unit,
            accessibilityValue: accessible
        )
    }

    private func rangeMetric(compact: Bool, distanceUnit: String) -> RideHorizonSummaryMetric {
        let value: String
        let accessible: String
        var showsEstimatedRange = false
        if effectivelyStale || efficiencyProjection?.status == .unavailable || efficiencyProjection == nil {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        } else if efficiencyProjection?.status == .recovering {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        } else if efficiencyProjection?.status == .learning {
            if rangeLearningEligible {
                value = pevLocalizedText("ride.horizon.learning")
                accessible = pevLocalizedText("ride.horizon.learning")
            } else {
                value = "—"
                accessible = pevLocalizedText("ride.horizon.unavailable")
            }
        } else if rangeLearningEligible,
            let meters = efficiencyProjection?.estimatedRangeMeters
        {
            let distanceMillimetres = Int64(clamping: meters).multipliedReportingOverflow(by: 1_000)
            let safeMillimetres = distanceMillimetres.overflow ? Int64.max : distanceMillimetres.partialValue
            let distanceDisplay = RideUnits.distanceDisplay(
                millimetres: safeMillimetres, useMetricUnits: useMetricUnits
            )
            let distance = distanceDisplay.text
            value = pevLocalizedText("ride.horizon.range.approximate_value", distance)
            showsEstimatedRange = true
            let spokenUnit =
                useMetricUnits
                ? pevLocalizedText("ride.horizon.range.kilometers")
                : pevLocalizedText("ride.horizon.range.miles")
            accessible = pevLocalizedText("ride.horizon.range.approximately", distance, spokenUnit)
        } else {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        }
        return RideHorizonSummaryMetric(
            label: pevLocalizedText("ride.horizon.range"), value: value,
            unit: showsEstimatedRange ? distanceUnit : "",
            accessibilityValue: accessible)
    }

    private func secondaryMetricColumn(
        _ metric: RideHorizonSummaryMetric,
        alignment: HorizontalAlignment,
        compact: Bool
    ) -> some View {
        VStack(alignment: alignment, spacing: compact ? 2 : 3) {
            Text(metric.label)
                .font(compact ? .caption.weight(.medium) : .system(size: 14, weight: .medium))
                .foregroundStyle(RideHorizonTheme.mutedInk)
                .lineLimit(1)
                .minimumScaleFactor(0.75)

            Text(metric.value)
                .font(.system(size: compact ? 22 : 26, weight: .semibold))
                .monospacedDigit()
                .tracking(-1.0)
                .foregroundStyle(RideHorizonTheme.ink)
                .lineLimit(1)
                .minimumScaleFactor(0.6)
            if !metric.unit.isEmpty {
                Text(metric.unit)
                    .font(compact ? .caption.weight(.medium) : .system(size: 13, weight: .medium))
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .lineLimit(1)
            } else {
                Color.clear.frame(height: compact ? 15 : 16)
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
                    speedUnit: speedUnit,
                    useMetricUnits: useMetricUnits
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
    let inkColor: Color
    let logoColor: Color
    var onOpenDisplaySettings: (() -> Void)?
    var onOpenPhoneSettings: (() -> Void)?
    var onDisconnect: (() -> Void)?

    public init(
        title: String,
        statusText: String,
        isWarning: Bool = false,
        isRecordingOrLive: Bool = true,
        inkColor: Color = RideHorizonTheme.ink,
        logoColor: Color = RideHorizonTheme.peach,
        onOpenDisplaySettings: (() -> Void)? = nil,
        onOpenPhoneSettings: (() -> Void)? = nil,
        onDisconnect: (() -> Void)? = nil
    ) {
        self.title = title
        self.statusText = statusText
        self.isWarning = isWarning
        self.isRecordingOrLive = isRecordingOrLive
        self.inkColor = inkColor
        self.logoColor = logoColor
        self.onOpenDisplaySettings = onOpenDisplaySettings
        self.onOpenPhoneSettings = onOpenPhoneSettings
        self.onDisconnect = onDisconnect
    }

    public var body: some View {
        HStack(spacing: 8) {
            HStack(spacing: 9) {
                CutoutBrandMarkShape()
                    .fill(logoColor)
                    .frame(width: 22, height: 20)
                    .accessibilityHidden(true)
                Text(title)
                    .font(.system(size: 18, weight: .semibold))
                    .tracking(-0.4)
                    .foregroundStyle(inkColor)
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
                        .foregroundStyle(inkColor)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(pevLocalizedText("ride.display.customize"))
                .accessibilityIdentifier("ride.display.customize")
            }

            if let onOpenPhoneSettings {
                Button(action: onOpenPhoneSettings) {
                    Image(systemName: "gearshape")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(inkColor)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(pevLocalizedText("phone_control.settings"))
                .accessibilityIdentifier("ride.phone-control.settings")
            }

            if let onDisconnect {
                Button(action: onDisconnect) {
                    Image(systemName: "xmark")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(inkColor)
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
        speedActionTitle: String? = nil,
        onSpeedAction: (() -> Void)? = nil,
        powerMilliwatts: Int64? = nil,
        speedMmPerS: UInt32? = nil,
        isCharging: Bool = false,
        scenePreferences: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset),
        efficiencyProjection: MobileRideEfficiencyProjectionDto? = nil,
        rangeLearningEligible: Bool = false,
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
        hasThermalWarning: Bool = false,
        additionalTiles: [RideCockpitTileReading],
        showSessionStrip: Bool,
        showEstimatedRange: Bool = true,
        rideDistanceMillimetres: UInt64?,
        sessionPeaks: MobileRideSessionPeaksDto,
        speedUnit: String,
        useMetricUnits: Bool = false,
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
            speedActionTitle: speedActionTitle,
            onSpeedAction: onSpeedAction,
            powerMilliwatts: powerMilliwatts,
            speedMmPerS: speedMmPerS,
            isCharging: isCharging,
            scenePreferences: scenePreferences,
            efficiencyProjection: efficiencyProjection,
            rangeLearningEligible: rangeLearningEligible,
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
            hasThermalWarning: hasThermalWarning,
            additionalTiles: additionalTiles,
            showSessionStrip: showSessionStrip,
            showEstimatedRange: showEstimatedRange,
            rideDistanceMillimetres: rideDistanceMillimetres,
            sessionPeaks: sessionPeaks,
            speedUnit: speedUnit,
            useMetricUnits: useMetricUnits,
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
