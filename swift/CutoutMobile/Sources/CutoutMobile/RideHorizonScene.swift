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

    private struct ResolvedHexPalette: Sendable {
        let sky: [String]
        let hills: [String]
        let accent: String
        let trailHighlight: String
        let tint: String
        let ink: String
        let leaves: [String]?
        let stars: Int
        let celestial: (x: CGFloat, y: CGFloat, radius: CGFloat)
        let isDay: Bool
        let isNight: Bool
        let isOriginal: Bool
    }

    private static func resolveHex(_ scene: MobileHorizonScenePreferencesDto) -> ResolvedHexPalette {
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
        let land: ([String], String, String, [String]?)
        switch scene.season {
        case .spring:
            land = (
                ["#ecc3d5", "#92657c", "#624052", "#3b2b46", "#26182e"], "#ffadca", "#ffafce",
                ["#ffdfeb", "#f9a5c1", "#c45e88", "#963e69"]
            )
        case .summer:
            land = (["#95cebf", "#429e8b", "#1d736c", "#115253", "#122e38"], "#ffad83", "#ffdc89", nil)
        case .autumn:
            land = (
                ["#ffb946", "#d67022", "#993916", "#622021", "#301a27"], "#ffc066", "#ffb95d",
                ["#ffd876", "#ff972a", "#e84919", "#a32217"]
            )
        case .winter:
            land = (["#d0ebff", "#90b7de", "#537eaf", "#2b507e", "#172c51"], "#a4e4ff", "#8bddff", nil)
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
        return ResolvedHexPalette(
            sky: sky,
            hills: hills,
            accent: land.1,
            trailHighlight: blend(land.1, "#ffffff", 0.2),
            tint: land.2,
            ink: day ? "#102238" : "#fff5e8",
            leaves: land.3,
            stars: skyData.2,
            celestial: (skyData.3.0, skyData.3.1, skyData.3.2),
            isDay: day,
            isNight: night,
            isOriginal: original
        )
    }

    public static func resolve(_ scene: MobileHorizonScenePreferencesDto, isStale: Bool = false) -> Palette {
        let hex = resolveHex(scene)
        let sat = isStale ? 0.18 : 1.0
        return Palette(
            sky: hex.sky.map { color(hex: $0, saturation: sat) },
            hills: hex.hills.map { color(hex: $0, saturation: sat) },
            accent: color(hex: hex.accent, saturation: sat),
            trailHighlight: color(hex: hex.trailHighlight, saturation: sat),
            tint: color(hex: hex.tint, saturation: sat),
            ink: color(hex: hex.ink, saturation: sat),
            stars: hex.stars,
            celestial: hex.celestial,
            isDay: hex.isDay,
            isNight: hex.isNight,
            isOriginal: hex.isOriginal
        )
    }

    static func resolveCanopyLeaves(_ scene: MobileHorizonScenePreferencesDto, isStale: Bool = false) -> [Color] {
        let hex = resolveHex(scene)
        guard let rawLeaves = hex.leaves else { return [] }
        let sat = isStale ? 0.18 : 1.0
        let blendAmount = hex.isNight ? 0.53 : 0.06
        return rawLeaves.map { color(hex: blend($0, hex.hills[4], blendAmount), saturation: sat) }
    }

    static func resolveAutumnParticleLeaves(isStale: Bool = false) -> [Color] {
        let sat = isStale ? 0.18 : 1.0
        return ["#ffd876", "#ff972a", "#e84919"].map { color(hex: $0, saturation: sat) }
    }
}

/// Core Horizon palette tokens shared across Ride and nested cockpit components.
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

    /// Exact reference instrument colors from `docs/mockups/ride-cockpit/horizon-drive.html`.
    static let instrumentIvory = Color(red: 1.0, green: 0xF6 / 255.0, blue: 0xEC / 255.0)
    static let instrumentMuted = Color(red: 0xC4 / 255.0, green: 0xBC / 255.0, blue: 0xCF / 255.0)
    static let instrumentPeach = Color(red: 1.0, green: 0xAC / 255.0, blue: 0x76 / 255.0)
    static let instrumentAqua = Color(red: 0x69 / 255.0, green: 0xE7 / 255.0, blue: 0xD0 / 255.0)
    static let instrumentBase = Color(red: 0x40 / 255.0, green: 0x39 / 255.0, blue: 0x4C / 255.0)
    static let badgeDarkFill = Color(red: 0x19 / 255.0, green: 0x15 / 255.0, blue: 0x24 / 255.0).opacity(0.88)
    static let badgeWarningInk = Color(red: 0x24 / 255.0, green: 0x15 / 255.0, blue: 0x20 / 255.0)

    /// Palette tokens aligned with Horizon's sunset surface for nested shared cockpit components.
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

/// Precomputed deterministic geometry for the Horizon backdrop in 390x470 reference coordinates,
/// matching `docs/mockups/ride-cockpit/horizon-drive.html`.
struct HorizonArtworkGeometry: Sendable {
    struct Star: Sendable {
        let x: Double
        let y: Double
        let radius: Double
        let opacity: Double
    }

    struct DayCloud: Sendable {
        let x: Double
        let y: Double
        let scale: Double
    }

    struct Bird: Sendable {
        let x: Double
        let y: Double
        let scale: Double
    }

    struct CloudStreak: Sendable {
        let x: Double
        let y: Double
        let width: Double
        let height: Double
    }

    struct CanopyDot: Sendable {
        let x: Double
        let y: Double
        let rx: Double
        let ry: Double
        let level: Int
    }

    enum EvergreenShade: Sendable {
        case hill3
        case hill4
        case deepNavy
        case darkSlate
    }

    struct EvergreenTree: Sendable {
        let x: Double
        let y: Double
        let scale: Double
        let mirrored: Bool
        let shade: EvergreenShade
    }

    struct ForegroundDot: Sendable {
        let x: Double
        let y: Double
        let radius: Double
        let opacity: Double
    }

    struct SeasonalParticle: Sendable {
        let x: Double
        let y: Double
        let delay: Double
        let duration: Double
        let radius: Double
        let colorIndex: Int
    }

    private struct SceneKey: Hashable, Sendable {
        let seasonIndex: Int
        let skyTimeIndex: Int

        init(_ scene: MobileHorizonScenePreferencesDto) {
            switch scene.season {
            case .spring: seasonIndex = 0
            case .summer: seasonIndex = 1
            case .autumn: seasonIndex = 2
            case .winter: seasonIndex = 3
            }
            switch scene.skyTime {
            case .dawn: skyTimeIndex = 0
            case .sunrise: skyTimeIndex = 1
            case .morning: skyTimeIndex = 2
            case .noon: skyTimeIndex = 3
            case .afternoon: skyTimeIndex = 4
            case .sunset: skyTimeIndex = 5
            case .dusk: skyTimeIndex = 6
            case .night: skyTimeIndex = 7
            }
        }
    }

    private final class Cache: @unchecked Sendable {
        private let lock = NSLock()
        private var storage: [SceneKey: HorizonArtworkGeometry] = [:]

        func geometry(for scene: MobileHorizonScenePreferencesDto) -> HorizonArtworkGeometry {
            let key = SceneKey(scene)
            lock.lock()
            if let existing = storage[key] {
                lock.unlock()
                return existing
            }
            lock.unlock()

            let created = HorizonArtworkGeometry(scene: scene)
            lock.lock()
            storage[key] = created
            lock.unlock()
            return created
        }
    }

    static let referenceWidth: Double = 390
    static let referenceHeight: Double = 470
    static let skyHeight: Double = 358
    static let sunCenter = CGPoint(x: 270, y: 303)
    static let sunRadius: Double = 57
    static let haloCenter = CGPoint(x: 270, y: 314)
    static let haloRadius: Double = 176
    static let trailEndpoint = CGPoint(x: 81, y: 448)

    static let shared = HorizonArtworkGeometry(scene: .init(season: .summer, skyTime: .sunset))
    private static let cache = Cache()

    static func forScene(_ scene: MobileHorizonScenePreferencesDto) -> HorizonArtworkGeometry {
        if scene.season == .summer && scene.skyTime == .sunset {
            return shared
        }
        return cache.geometry(for: scene)
    }

    static let cloudPuffPath: Path = {
        var path = Path()
        path.move(to: CGPoint(x: 0, y: 0))
        path.addQuadCurve(to: CGPoint(x: 23, y: -6), control: CGPoint(x: 6, y: -7))
        path.addQuadCurve(to: CGPoint(x: 43, y: -15), control: CGPoint(x: 32, y: -19))
        path.addQuadCurve(to: CGPoint(x: 79, y: -22), control: CGPoint(x: 54, y: -40))
        path.addQuadCurve(to: CGPoint(x: 97, y: -11), control: CGPoint(x: 89, y: -23))
        path.addQuadCurve(to: CGPoint(x: 121, y: -6), control: CGPoint(x: 118, y: -12))
        path.addQuadCurve(to: CGPoint(x: 144, y: 0), control: CGPoint(x: 132, y: -6))
        path.closeSubpath()
        return path
    }()

    static let birdPath: Path = {
        var path = Path()
        path.move(to: CGPoint(x: -7, y: -2))
        path.addQuadCurve(to: CGPoint(x: 0, y: 2), control: CGPoint(x: -2, y: -3))
        path.addQuadCurve(to: CGPoint(x: 8, y: -2), control: CGPoint(x: 3, y: -3))
        return path
    }()

    static let auroraPrimaryPath: Path = {
        var path = Path()
        path.move(to: CGPoint(x: -15, y: 75))
        path.addQuadCurve(to: CGPoint(x: 146, y: 115), control: CGPoint(x: 70, y: 52))
        path.addQuadCurve(to: CGPoint(x: 404, y: 38), control: CGPoint(x: 222, y: 178))
        path.addLine(to: CGPoint(x: 402, y: 156))
        path.addCurve(
            to: CGPoint(x: 194, y: 205),
            control1: CGPoint(x: 310, y: 172),
            control2: CGPoint(x: 267, y: 218)
        )
        path.addCurve(
            to: CGPoint(x: -15, y: 164),
            control1: CGPoint(x: 121, y: 192),
            control2: CGPoint(x: 98, y: 98)
        )
        path.closeSubpath()
        return path
    }()

    static let auroraSecondaryPath: Path = {
        var path = Path()
        path.move(to: CGPoint(x: -10, y: 114))
        path.addCurve(
            to: CGPoint(x: 400, y: 126),
            control1: CGPoint(x: 119, y: 50),
            control2: CGPoint(x: 141, y: 255)
        )
        path.addLine(to: CGPoint(x: 400, y: 194))
        path.addQuadCurve(to: CGPoint(x: 154, y: 208), control: CGPoint(x: 279, y: 267))
        path.addQuadCurve(to: CGPoint(x: -10, y: 213), control: CGPoint(x: 29, y: 149))
        path.closeSubpath()
        return path
    }()

    static let snowyPeaksBasePath: Path = buildClosedSubpaths([
        [
            (-8, 325), (89, 245), (125, 283), (145, 268), (208, 333),
            (300, 272), (321, 290), (361, 244), (405, 292), (405, 360), (-8, 360),
        ]
    ])

    static let snowyPeaksShadowPath: Path = buildClosedSubpaths([
        [(89, 245), (120, 326), (173, 329), (145, 268), (125, 283)],
        [(300, 272), (334, 340), (389, 317), (361, 244), (321, 290)],
    ])

    static let snowyPeaksHighlightPath: Path = buildClosedSubpaths([
        [(42, 284), (89, 245), (125, 283), (100, 271), (106, 284), (82, 260), (78, 279), (73, 270)],
        [(125, 283), (145, 268), (176, 300), (145, 281), (137, 293), (139, 281)],
        [(272, 291), (300, 272), (321, 290), (296, 282), (292, 292), (288, 286)],
        [(321, 290), (361, 244), (392, 278), (365, 259), (358, 278), (354, 264)],
    ])

    static let canopyRightTransform = CGAffineTransform(translationX: 390, y: 0)
        .scaledBy(x: -0.79, y: 0.9)
        .translatedBy(x: 0, y: 48)

    static let canopyBranchLeftPath: Path = {
        var path = Path()
        path.move(to: CGPoint(x: -8, y: 453))
        path.addQuadCurve(to: CGPoint(x: 10, y: 362), control: CGPoint(x: 23, y: 390))
        path.addLine(to: CGPoint(x: -5, y: 350))
        path.addLine(to: CGPoint(x: -5, y: 340))
        path.addLine(to: CGPoint(x: 13, y: 357))
        path.addQuadCurve(to: CGPoint(x: 34, y: 312), control: CGPoint(x: 15, y: 336))
        path.addLine(to: CGPoint(x: 23, y: 342))
        path.addQuadCurve(to: CGPoint(x: 93, y: 310), control: CGPoint(x: 65, y: 337))
        path.addQuadCurve(to: CGPoint(x: 47, y: 343), control: CGPoint(x: 76, y: 335))
        path.addLine(to: CGPoint(x: 54, y: 344))
        path.addLine(to: CGPoint(x: 84, y: 347))
        path.addLine(to: CGPoint(x: 39, y: 347))
        path.addQuadCurve(to: CGPoint(x: 45, y: 370), control: CGPoint(x: 10, y: 364))
        path.addLine(to: CGPoint(x: 80, y: 359))
        path.addLine(to: CGPoint(x: 45, y: 375))
        path.addLine(to: CGPoint(x: 26, y: 374))
        path.addLine(to: CGPoint(x: 15, y: 446))
        path.closeSubpath()
        return path
    }()

    static let canopyBranchRightPath: Path = canopyBranchLeftPath.applying(canopyRightTransform)

    static let evergreenPinePath: Path = buildClosedSubpaths([
        [
            (0, -104), (-8, -82), (-4, -83), (-14, -64), (-8, -66), (-19, -48),
            (-11, -50), (-24, -31), (-14, -34), (-29, -10), (-3, -15), (-2, 0),
            (2, 0), (3, -15), (29, -10), (14, -34), (24, -31), (11, -50),
            (19, -48), (8, -66), (14, -64), (4, -83), (8, -82),
        ]
    ])

    static let evergreenFrostPath: Path = buildClosedSubpaths([
        [(0, -104), (-8, -82), (-2, -87), (2, -84), (3, -89), (8, -82)],
        [(-5, -80), (-14, -64), (-3, -70), (2, -67), (4, -72), (14, -64), (8, -76), (1, -77)],
        [(-10, -62), (-19, -48), (-5, -54), (0, -52), (4, -56), (19, -48), (12, -58), (4, -58)],
        [(-14, -46), (-24, -31), (-5, -39), (2, -36), (7, -42), (24, -31), (16, -42), (6, -43)],
        [(-18, -28), (-29, -10), (-9, -20), (-1, -17), (9, -22), (29, -10), (18, -25), (6, -26)],
    ])

    static let springPetalPath: Path = {
        var path = Path()
        path.move(to: CGPoint(x: -4, y: 1))
        path.addQuadCurve(to: CGPoint(x: 4, y: -2), control: CGPoint(x: 0, y: -5))
        path.addQuadCurve(to: CGPoint(x: -4, y: 1), control: CGPoint(x: 4, y: 2))
        path.closeSubpath()
        return path
    }()

    static let autumnLeafPath: Path = buildClosedSubpaths([
        [(-4, 0), (-3, -2), (-1, -1), (0, -5), (2, -2), (4, -3), (3, 0), (5, 1), (0, 3)]
    ])

    private static let sharedTrailGlowPath: Path = {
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
        return glow
    }()

    private static let sharedTrailFillPath: Path = {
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
        return fill
    }()

    private static func buildClosedSubpaths(_ subpaths: [[(Double, Double)]]) -> Path {
        var path = Path()
        for points in subpaths {
            guard let first = points.first else { continue }
            path.move(to: CGPoint(x: first.0, y: first.1))
            for point in points.dropFirst() {
                path.addLine(to: CGPoint(x: point.0, y: point.1))
            }
            path.closeSubpath()
        }
        return path
    }

    let stars: [Star]
    let dayClouds: [DayCloud]
    let birds: [Bird]
    let cloudStreaks: [CloudStreak]
    let ridgePaths: [Path]
    let canopyLeftDots: [CanopyDot]
    let canopyRightDots: [CanopyDot]
    let evergreenTrees: [EvergreenTree]
    let foregroundDots: [ForegroundDot]
    let particles: [SeasonalParticle]
    let trailGlowPath: Path
    let trailFillPath: Path

    private init(scene: MobileHorizonScenePreferencesDto) {
        let starCount: Int
        switch scene.skyTime {
        case .dawn: starCount = 84
        case .sunrise: starCount = 18
        case .morning, .noon, .afternoon: starCount = 0
        case .sunset: starCount = 61
        case .dusk: starCount = 112
        case .night: starCount = 180
        }
        let isDay = starCount == 0
        let isNight = scene.skyTime == .night
        let isOriginal = scene.season == .summer && scene.skyTime == .sunset
        let hasLeaves = scene.season == .spring || scene.season == .autumn

        var seed: Int64 = 177
        func nextRandom() -> Double {
            seed = (seed * 16807) % 2_147_483_647
            return Double(seed) / 2_147_483_647.0
        }

        // 1. lighting(): stars
        var builtStars: [Star] = []
        builtStars.reserveCapacity(starCount)
        let starMaxY = isNight ? 310.0 : 225.0
        let starRadiusSpan = isNight ? 1.0 : 0.66
        let starOpacitySpan = isNight ? 0.84 : 0.5
        for _ in 0..<starCount {
            builtStars.append(
                Star(
                    x: nextRandom() * 390.0,
                    y: nextRandom() * starMaxY,
                    radius: 0.35 + nextRandom() * starRadiusSpan,
                    opacity: 0.1 + nextRandom() * starOpacitySpan
                )
            )
        }
        self.stars = builtStars

        // 2. lighting(): daytime clouds + birds, or twilight cloud streaks
        var builtDayClouds: [DayCloud] = []
        var builtBirds: [Bird] = []
        var builtStreaks: [CloudStreak] = []
        if isDay {
            let shift: Double =
                scene.skyTime == .morning ? 65.0 : scene.skyTime == .afternoon ? -80.0 : 0.0
            builtDayClouds.reserveCapacity(6)
            for i in 0..<6 {
                builtDayClouds.append(
                    DayCloud(
                        x: -93.0 + Double(i) * 81.0 + shift,
                        y: 235.0 + nextRandom() * 55.0,
                        scale: 0.46 + nextRandom() * 0.76
                    )
                )
            }
            let birdStartX: Double = scene.skyTime == .morning ? 256.0 : 91.0
            builtBirds.reserveCapacity(5)
            for i in 0..<5 {
                builtBirds.append(
                    Bird(
                        x: birdStartX + Double(i) * 13.0,
                        y: 245.0 + Double(abs(2 - i)) * 5.0 + nextRandom() * 5.0,
                        scale: 0.52 + nextRandom() * 0.64
                    )
                )
            }
        } else if !isNight {
            builtStreaks.reserveCapacity(13)
            for _ in 0..<13 {
                builtStreaks.append(
                    CloudStreak(
                        x: nextRandom() * 350.0,
                        y: 236.0 + nextRandom() * 81.0,
                        width: 32.0 + nextRandom() * 98.0,
                        height: 0.45 + nextRandom() * 1.4
                    )
                )
            }
        }
        self.dayClouds = builtDayClouds
        self.birds = builtBirds
        self.cloudStreaks = builtStreaks

        // 3. Five mountain ridges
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

        // 4. Seasonal edge framing: canopy (Spring/Autumn) or evergreens (non-original Summer/Winter)
        var builtCanopyLeft: [CanopyDot] = []
        var builtCanopyRight: [CanopyDot] = []
        var builtEvergreens: [EvergreenTree] = []
        if !isOriginal {
            if hasLeaves {
                let isSpring = scene.season == .spring
                let clusters: [(Double, Double, Double)] = [
                    (10, 348, 1.25),
                    (33, 315, 1.1),
                    (68, 328, 0.77),
                    (89, 311, 0.56),
                    (53, 366, 0.69),
                    (80, 354, 0.44),
                ]
                builtCanopyLeft.reserveCapacity(clusters.count * 65)
                builtCanopyRight.reserveCapacity(clusters.count * 65)
                for side in 0..<2 {
                    let mirrored = side == 1
                    for (cx, cy, size) in clusters {
                        for _ in 0..<45 {
                            let angle = nextRandom() * Double.pi * 2.0
                            let radial = sqrt(nextRandom())
                            let u = radial * cos(angle) * 23.0
                            let v = radial * sin(angle) * 16.0
                            let level = max(0, min(3, Int(floor((v + 16.0) / 10.0 + nextRandom() * 0.8))))
                            let radius = (isSpring ? 3.4 : 4.5) + nextRandom() * 3.8
                            let px = cx + u * size
                            let py = cy + v * size
                            let r = radius * size
                            let dot =
                                mirrored
                                ? CanopyDot(
                                    x: 390.0 - 0.79 * px,
                                    y: 0.9 * (py + 48.0),
                                    rx: r * 0.79,
                                    ry: r * 0.9,
                                    level: level
                                )
                                : CanopyDot(x: px, y: py, rx: r, ry: r, level: level)
                            if mirrored {
                                builtCanopyRight.append(dot)
                            } else {
                                builtCanopyLeft.append(dot)
                            }
                        }
                        for _ in 0..<20 {
                            let u = nextRandom() * 46.0 - 23.0
                            let v = nextRandom() * 22.0 - 15.0
                            let radius = nextRandom() * 1.5 + 0.8
                            let px = cx + u * size
                            let py = cy + v * size
                            let r = radius * size
                            let dot =
                                mirrored
                                ? CanopyDot(
                                    x: 390.0 - 0.79 * px,
                                    y: 0.9 * (py + 48.0),
                                    rx: r * 0.79,
                                    ry: r * 0.9,
                                    level: 0
                                )
                                : CanopyDot(x: px, y: py, rx: r, ry: r, level: 0)
                            if mirrored {
                                builtCanopyRight.append(dot)
                            } else {
                                builtCanopyLeft.append(dot)
                            }
                        }
                    }
                }
            } else {
                builtEvergreens.reserveCapacity(30)
                for side in 0..<2 {
                    let mirrored = side == 1
                    for j in 0..<12 {
                        builtEvergreens.append(
                            EvergreenTree(
                                x: Double(j * 8),
                                y: 377.0 + nextRandom() * 15.0,
                                scale: 0.15 + nextRandom() * 0.35,
                                mirrored: mirrored,
                                shade: .hill3
                            )
                        )
                    }
                    builtEvergreens.append(
                        EvergreenTree(x: 49, y: 404, scale: 0.68, mirrored: mirrored, shade: .hill4)
                    )
                    builtEvergreens.append(
                        EvergreenTree(
                            x: 11, y: 426, scale: mirrored ? 1.24 : 1.04, mirrored: mirrored, shade: .deepNavy
                        )
                    )
                    builtEvergreens.append(
                        EvergreenTree(x: 73, y: 399, scale: 0.39, mirrored: mirrored, shade: .darkSlate)
                    )
                }
            }
        }
        self.canopyLeftDots = builtCanopyLeft
        self.canopyRightDots = builtCanopyRight
        self.evergreenTrees = builtEvergreens

        // 5. Valley foreground dots (non-day only)
        var builtDots: [ForegroundDot] = []
        if !isDay {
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
        }
        self.foregroundDots = builtDots

        // 6. particlesForSeason()
        let isSummer = scene.season == .summer
        let isWinter = scene.season == .winter
        let particleCount = isWinter ? 56 : isSummer ? 18 : 23
        var builtParticles: [SeasonalParticle] = []
        builtParticles.reserveCapacity(particleCount)
        for i in 0..<particleCount {
            let rawX = nextRandom() * 420.0 - 35.0
            let rawY =
                isSummer
                ? 365.0 + nextRandom() * 84.0
                : isWinter ? 276.0 + nextRandom() * 40.0 : 300.0 + nextRandom() * 17.0
            let delay = (nextRandom() * 12.0 * 100.0).rounded() / 100.0
            let duration = ((4.0 + nextRandom() * 6.0) * 100.0).rounded() / 100.0
            let radius = isWinter ? (0.6 + nextRandom() * 1.4) : 0.0
            builtParticles.append(
                SeasonalParticle(
                    x: floor(rawX + 0.5),
                    y: floor(rawY + 0.5),
                    delay: delay,
                    duration: duration,
                    radius: radius,
                    colorIndex: i % 3
                )
            )
        }
        self.particles = builtParticles
        self.trailGlowPath = Self.sharedTrailGlowPath
        self.trailFillPath = Self.sharedTrailFillPath
    }
}

/// Shared CSS keyframe and easing math matching `docs/mockups/ride-cockpit/horizon-drive.html`.
enum HorizonMotion {
    static func positiveMod(_ value: Double, _ period: Double) -> Double {
        let remainder = value.truncatingRemainder(dividingBy: period)
        return remainder < 0 ? remainder + period : remainder
    }

    /// CSS `ease-in-out` (`cubic-bezier(0.42, 0, 0.58, 1)`).
    static func easeInOut(_ x: Double) -> Double {
        let clamped = max(0.0, min(1.0, x))
        var t = clamped
        for _ in 0..<5 {
            let inv = 1.0 - t
            let bx = 3.0 * inv * inv * t * 0.42 + 3.0 * inv * t * t * 0.58 + t * t * t
            let dbx = 3.0 * inv * inv * 0.42 + 6.0 * inv * t * (0.58 - 0.42) + 3.0 * t * t * (1.0 - 0.58)
            if abs(dbx) < 1e-6 { break }
            t = max(0.0, min(1.0, t - (bx - clamped) / dbx))
        }
        let inv = 1.0 - t
        return 3.0 * inv * t * t + t * t * t
    }

    /// The CSS scale spans the whole cycle. Opacity has its own peak at 30%.
    static func powerPulse(elapsed: TimeInterval, reduceMotion: Bool = false) -> (scale: Double, opacity: Double) {
        if reduceMotion { return (1, 1) }
        let phase = positiveMod(max(0, elapsed), 1.7) / 1.7
        let opacity = phase < 0.30 ? easeInOut(phase / 0.30) : 1 - easeInOut((phase - 0.30) / 0.70)
        return (0.05 + 0.95 * easeInOut(phase), opacity)
    }

    static func alternateEased(_ time: Double, duration: Double) -> Double {
        let cycle = positiveMod(time, duration * 2.0) / duration
        let triangle = cycle <= 1.0 ? cycle : 2.0 - cycle
        return easeInOut(triangle)
    }

    static func fallState(
        phase: Double,
        delay: Double,
        duration: Double
    ) -> (dx: Double, dy: Double, angleRad: Double, opacity: Double) {
        let p = positiveMod(phase + delay, duration) / duration
        let opacity: Double
        if p < 0.17 {
            opacity = 0.95 * (p / 0.17)
        } else if p < 0.70 {
            opacity = 0.95 + (0.83 - 0.95) * ((p - 0.17) / (0.70 - 0.17))
        } else {
            opacity = 0.83 * ((1.0 - p) / 0.30)
        }

        let dx: Double
        let dy: Double
        let degrees: Double
        if p < 0.42 {
            let u = p / 0.42
            dx = 19.0 * u
            dy = 61.0 * u
            degrees = 145.0 * u
        } else if p < 0.70 {
            let u = (p - 0.42) / (0.70 - 0.42)
            dx = 19.0 + (9.0 - 19.0) * u
            dy = 61.0 + (99.0 - 61.0) * u
            degrees = 145.0 + (247.0 - 145.0) * u
        } else {
            let u = (p - 0.70) / 0.30
            dx = 9.0 + (41.0 - 9.0) * u
            dy = 99.0 + (148.0 - 99.0) * u
            degrees = 247.0 + (385.0 - 247.0) * u
        }
        return (dx, dy, degrees * Double.pi / 180.0, opacity)
    }

    static func flickerState(
        phase: Double,
        delay: Double,
        duration: Double
    ) -> (dx: Double, dy: Double, opacity: Double) {
        let p = positiveMod(phase + delay, duration) / duration
        if p < 0.35 {
            let e = easeInOut(p / 0.35)
            return (8.0 * e, -11.0 * e, e)
        } else if p < 0.75 {
            let e = easeInOut((p - 0.35) / 0.40)
            return (8.0 + (-7.0 - 8.0) * e, -11.0 + (-25.0 - (-11.0)) * e, 1.0 + (0.44 - 1.0) * e)
        } else {
            let e = easeInOut((p - 0.75) / 0.25)
            return (-7.0 * (1.0 - e), -25.0 * (1.0 - e), 0.44 * (1.0 - e))
        }
    }

    /// `#states` `.offline { filter: saturate(.16); }` in `docs/mockups/ride-cockpit/horizon-drive.html`.
    static let offlineSaturation: Double = 0.16
    /// `#states` `restore-color 450ms ease-out` recovery duration in seconds.
    static let restoreColorDuration: Double = 0.45

    static func signalSaturation(
        isStale: Bool,
        reduceMotion: Bool,
        animatedSaturation: Double
    ) -> Double {
        if isStale { return offlineSaturation }
        if reduceMotion { return 1.0 }
        return animatedSaturation
    }
}

private struct HorizonHostOwnsSignalSaturationKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    var horizonHostOwnsSignalSaturation: Bool {
        get { self[HorizonHostOwnsSignalSaturationKey.self] }
        set { self[HorizonHostOwnsSignalSaturationKey.self] = newValue }
    }
}

/// Applies the `#states` offline desaturation (`saturate(.16)`) and 450 ms `restore-color`
/// ease-out recovery once across a scenic subtree.
///
/// Sets `horizonHostOwnsSignalSaturation` so nested scenic layers skip their standalone pass
/// and never double-desaturate while still rendering accurately standalone.
struct HorizonSignalSaturationModifier: ViewModifier {
    @Environment(\.horizonReduceMotion) private var reduceMotion
    @Environment(\.horizonHostOwnsSignalSaturation) private var hostOwnsSaturation

    let isStale: Bool
    let isRestoringColor: Bool
    let ownsLayer: Bool

    private enum Signal: Equatable {
        case missing
        case live
        case restored
    }

    private var signal: Signal {
        isStale ? .missing : (isRestoringColor ? .restored : .live)
    }

    @State private var recoverySequence = 0

    func body(content: Content) -> some View {
        if hostOwnsSaturation && !ownsLayer {
            content
        } else {
            content
                .environment(\.horizonHostOwnsSignalSaturation, true)
                .keyframeAnimator(initialValue: 1.0, trigger: recoverySequence) {
                    [isStale, reduceMotion] view, saturation in
                    view.saturation(
                        HorizonMotion.signalSaturation(
                            isStale: isStale,
                            reduceMotion: reduceMotion,
                            animatedSaturation: saturation
                        )
                    )
                } keyframes: { _ in
                    KeyframeTrack {
                        MoveKeyframe(HorizonMotion.offlineSaturation)
                        LinearKeyframe(
                            1.0,
                            duration: HorizonMotion.restoreColorDuration,
                            timingCurve: .easeOut
                        )
                    }
                }
                .onChange(of: signal, initial: true) { previous, current in
                    guard !reduceMotion, current != .missing else { return }
                    if previous == .missing || current == .restored {
                        recoverySequence &+= 1
                    }
                }
        }
    }
}

extension View {
    func horizonSignalSaturation(
        isStale: Bool,
        isRestoringColor: Bool = false,
        ownsLayer: Bool = false
    ) -> some View {
        modifier(
            HorizonSignalSaturationModifier(
                isStale: isStale,
                isRestoringColor: isRestoringColor,
                ownsLayer: ownsLayer
            )
        )
    }
}

/// A Canvas and a pre-trimmed Path both need an interpolated fraction on every frame.
struct HorizonChargeProgress<Content: View>: View {
    @Environment(\.horizonReduceMotion) private var reduceMotion
    let percent: Int?
    @ViewBuilder let content: (Double) -> Content

    var body: some View {
        let target = Double(max(0, min(100, percent ?? 0))) / 100
        if reduceMotion || percent == nil {
            content(target)
        } else {
            KeyframeAnimator(initialValue: target, trigger: target) { fraction in
                content(fraction)
            } keyframes: { _ in
                LinearKeyframe(target, duration: 0.45, timingCurve: .easeOut)
            }
        }
    }
}

/// Deterministic cached seasonal backdrop for the Horizon cockpit face.
///
/// Desaturation uses a single view-level `.saturation(0.16)` pass matching
/// `#states` in `horizon-drive.html` (`.offline { filter: saturate(.16); }`)
/// and recovers over 450 ms ease-out via `horizonSignalSaturation` so stale
/// scenery is never double-desaturated.
public struct RideHorizonBackdrop: View, Equatable {
    /// Align full-screen input feedback with the bottom of the painted landscape.
    public static func portraitScenicHeight(visibleHeight: CGFloat) -> CGFloat {
        HorizonPortraitLayout(visibleHeight: visibleHeight).scenicHeight
    }

    @Environment(\.horizonReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.horizonMotionSample) private var motionSample
    public var isStale: Bool
    public var scene: MobileHorizonScenePreferencesDto
    public var animationPhase: Double?
    public var isMoving: Bool
    public var isCharging: Bool
    public var chargeProgressPercent: Int?
    public var chargeSparkActive: Bool
    public var isRestoringColor: Bool

    public init(
        isStale: Bool = false,
        scene: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset),
        animationPhase: Double? = nil,
        isMoving: Bool = true,
        isCharging: Bool = false,
        chargeProgressPercent: Int? = nil,
        chargeSparkActive: Bool = false,
        isRestoringColor: Bool = false
    ) {
        self.isStale = isStale
        self.scene = scene
        self.animationPhase = animationPhase
        self.isMoving = isMoving
        self.isCharging = isCharging
        self.chargeProgressPercent = chargeProgressPercent
        self.chargeSparkActive = chargeSparkActive
        self.isRestoringColor = isRestoringColor
    }

    public nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.isStale == rhs.isStale
            && lhs.scene == rhs.scene
            && lhs.animationPhase == rhs.animationPhase
            && lhs.isMoving == rhs.isMoving
            && lhs.isCharging == rhs.isCharging
            && lhs.chargeProgressPercent == rhs.chargeProgressPercent
            && lhs.chargeSparkActive == rhs.chargeSparkActive
            && lhs.isRestoringColor == rhs.isRestoringColor
    }

    @ViewBuilder
    public var body: some View {
        HorizonChargeProgress(percent: isCharging && !isStale ? chargeProgressPercent : nil) { fraction in
            if reduceMotion {
                backdropCanvas(chargeFraction: fraction, phase: 0.0, isReducedMotion: true)
                    .accessibilityHidden(true)
            } else if isStale {
                backdropCanvas(chargeFraction: fraction, phase: 0.0, isReducedMotion: false)
                    .accessibilityHidden(true)
            } else if let fixedPhase = animationPhase ?? motionSample?.elapsed {
                backdropCanvas(chargeFraction: fraction, phase: fixedPhase, isReducedMotion: false)
                    .accessibilityHidden(true)
            } else {
                TimelineView(.animation(minimumInterval: 1.0 / 30.0, paused: scenePhase != .active)) { timeline in
                    backdropCanvas(
                        chargeFraction: fraction,
                        phase: timeline.date.timeIntervalSinceReferenceDate,
                        isReducedMotion: false
                    )
                }
                .accessibilityHidden(true)
            }
        }
        .horizonSignalSaturation(isStale: isStale, isRestoringColor: isRestoringColor)
    }

    private func backdropCanvas(chargeFraction fraction: Double, phase: Double, isReducedMotion: Bool) -> some View {
        Canvas(rendersAsynchronously: false) { context, size in
            guard size.width > 0, size.height > 0 else { return }

            let geometry = HorizonArtworkGeometry.forScene(scene)
            // Keep internal palette full-saturation; outer .saturation(...) applies the single reference filter.
            let palette = RideHorizonSceneColors.resolve(scene, isStale: false)
            let scaleX = size.width / HorizonArtworkGeometry.referenceWidth
            let ridgeScaleY = min(scaleX, size.height / HorizonArtworkGeometry.referenceHeight)
            let uniformScale = min(scaleX, ridgeScaleY)

            func mapY(_ refY: Double) -> Double {
                size.height - (HorizonArtworkGeometry.referenceHeight - refY) * ridgeScaleY
            }

            func mapPoint(_ point: CGPoint) -> CGPoint {
                CGPoint(x: point.x * scaleX, y: mapY(point.y))
            }

            func hexColor(_ hex: String, opacity: Double = 1.0) -> Color {
                RideHorizonSceneColors.color(hex: hex, saturation: 1.0).opacity(opacity)
            }

            let ridgeTransform = CGAffineTransform(
                a: scaleX,
                b: 0,
                c: 0,
                d: ridgeScaleY,
                tx: 0,
                ty: size.height - HorizonArtworkGeometry.referenceHeight * ridgeScaleY
            )

            // Base canvas fill (#121019).
            context.fill(
                Path(CGRect(origin: .zero, size: size)),
                with: .color(RideHorizonTheme.canvas)
            )

            // Sky gradient (day uses evenly spaced stops; non-day uses [0, 0.25, 0.61, 0.82, 1]).
            let skyLocations = palette.isDay ? [0.0, 0.25, 0.5, 0.75, 1.0] : [0.0, 0.25, 0.61, 0.82, 1.0]
            let skyRect = CGRect(x: 0, y: 0, width: size.width, height: max(1, mapY(358)))
            context.fill(
                Path(skyRect),
                with: .linearGradient(
                    Gradient(stops: zip(palette.sky, skyLocations).map { .init(color: $0.0, location: $0.1) }),
                    startPoint: CGPoint(x: 0, y: 0),
                    endPoint: CGPoint(x: 0, y: skyRect.maxY)
                )
            )

            // Celestial halo.
            let (cx, cy, celestialRadius) = palette.celestial
            let isCrescent = scene.skyTime == .dawn || scene.skyTime == .dusk
            let isMoon = isCrescent || palette.isNight
            let haloCenter = mapPoint(CGPoint(x: cx, y: cy + (palette.isOriginal ? 11 : 0)))
            let haloRadius = (palette.isOriginal ? 176 : celestialRadius * 3.1) * uniformScale
            let haloRect = CGRect(
                x: haloCenter.x - haloRadius,
                y: haloCenter.y - haloRadius,
                width: haloRadius * 2,
                height: haloRadius * 2
            )
            let haloInnerHex = isMoon ? "#98c9ff" : palette.isDay ? "#ffffed" : "#ffe997"
            let haloOuterHex = isMoon ? "#89a9ff" : palette.isDay ? "#fffbe0" : "#ff9345"
            context.fill(
                Path(ellipseIn: haloRect),
                with: .radialGradient(
                    Gradient(colors: [
                        hexColor(haloInnerHex, opacity: isMoon ? 0.43 : 0.87),
                        hexColor(haloOuterHex, opacity: 0.0),
                    ]),
                    center: haloCenter,
                    startRadius: 0,
                    endRadius: haloRadius
                )
            )

            // Winter Night dual aurora ribbons with staggered -3s veil motion.
            if palette.isNight && scene.season == .winter {
                let auroraGradient = Gradient(colors: [
                    hexColor("#63ffee", opacity: 0.0),
                    hexColor("#58ffd9", opacity: Double(0x94) / 255.0),
                    hexColor("#b2ffe3", opacity: Double(0x93) / 255.0),
                ])
                let ribbons: [(Path, Double, Double)] = [
                    (HorizonArtworkGeometry.auroraPrimaryPath, 0.64, 0.0),
                    (HorizonArtworkGeometry.auroraSecondaryPath, 0.45, 3.0),
                ]
                for (ribbonPath, baseOpacity, delayOffset) in ribbons {
                    let ribbonTransform: CGAffineTransform
                    let ribbonOpacity: Double
                    if isReducedMotion {
                        ribbonTransform = ridgeTransform
                        ribbonOpacity = baseOpacity
                    } else {
                        let e = HorizonMotion.alternateEased(phase + delayOffset, duration: 6.0)
                        let tx = -8.0 + 11.0 * e
                        let ty = -5.0 + 15.0 * e
                        let skewRad = (-2.0 + 4.0 * e) * Double.pi / 180.0
                        let veil = CGAffineTransform(
                            a: 1, b: tan(skewRad), c: 0, d: 1, tx: tx, ty: ty
                        )
                        ribbonTransform = veil.concatenating(ridgeTransform)
                        ribbonOpacity = baseOpacity * (0.32 + 0.55 * e)
                    }
                    let transformed = ribbonPath.applying(ribbonTransform)
                    let bounds = transformed.boundingRect
                    context.drawLayer { layer in
                        layer.opacity = ribbonOpacity
                        layer.addFilter(.blur(radius: 5.0 * uniformScale))
                        layer.fill(
                            transformed,
                            with: .linearGradient(
                                auroraGradient,
                                startPoint: CGPoint(x: bounds.midX, y: bounds.minY),
                                endPoint: CGPoint(x: bounds.midX, y: bounds.maxY)
                            )
                        )
                    }
                }
            }

            // Starfield with .starlight group twinkle.
            if !geometry.stars.isEmpty {
                let twinkleOpacity =
                    isReducedMotion ? 1.0 : (0.39 + 0.61 * HorizonMotion.alternateEased(phase, duration: 4.0))
                for star in geometry.stars {
                    let r = max(0.35, star.radius * uniformScale)
                    let rect = CGRect(
                        x: star.x * scaleX - r,
                        y: mapY(star.y) - r,
                        width: r * 2,
                        height: r * 2
                    )
                    context.fill(
                        Path(ellipseIn: rect),
                        with: .color(Color.white.opacity(star.opacity * twinkleOpacity))
                    )
                }
            }

            // Celestial body: Dawn/Dusk crescent moon or full sun/moon disc at exact (cx, cy).
            let celestialCenter = mapPoint(CGPoint(x: cx, y: cy))
            let celestialR = celestialRadius * uniformScale
            if isCrescent {
                var moon = Path()
                moon.move(to: CGPoint(x: celestialCenter.x, y: celestialCenter.y - celestialR))
                moon.addArc(
                    center: celestialCenter,
                    radius: celestialR,
                    startAngle: .degrees(-90),
                    endAngle: .degrees(180),
                    clockwise: false
                )
                moon.addQuadCurve(
                    to: CGPoint(x: celestialCenter.x, y: celestialCenter.y - celestialR),
                    control: CGPoint(
                        x: celestialCenter.x + celestialR * 0.4,
                        y: celestialCenter.y + celestialR * 0.15
                    )
                )
                moon.closeSubpath()
                if scene.skyTime == .dawn {
                    moon = moon.applying(
                        CGAffineTransform(a: -1, b: 0, c: 0, d: 1, tx: 2 * celestialCenter.x, ty: 0)
                    )
                }
                context.fill(moon, with: .color(hexColor("#fff7df")))
            } else {
                let rect = CGRect(
                    x: celestialCenter.x - celestialR,
                    y: celestialCenter.y - celestialR,
                    width: celestialR * 2,
                    height: celestialR * 2
                )
                let discColors: [Color] =
                    isMoon
                    ? [hexColor("#ffffff"), hexColor("#d4edff"), hexColor("#b5d6ff")]
                    : palette.isDay
                        ? [hexColor("#ffffff"), hexColor("#fffde5")]
                        : [hexColor("#fffecd"), hexColor("#ffe5a1"), hexColor("#ffa36a")]
                context.fill(
                    Path(ellipseIn: rect),
                    with: .linearGradient(
                        Gradient(colors: discColors),
                        startPoint: CGPoint(x: rect.midX, y: rect.minY),
                        endPoint: CGPoint(x: rect.midX, y: rect.maxY)
                    )
                )
            }

            // Daytime clouds + birds, or twilight cloud streaks with .sky-drift motion.
            let skyDriftX =
                isReducedMotion ? 0.0 : (-15.0 + 35.0 * HorizonMotion.alternateEased(phase, duration: 14.0))
            if palette.isDay {
                let cloudFill = hexColor("#fffefa", opacity: 0.77)
                for cloud in geometry.dayClouds {
                    let cloudTransform = CGAffineTransform(translationX: cloud.x + skyDriftX, y: cloud.y)
                        .scaledBy(x: cloud.scale, y: cloud.scale)
                        .concatenating(ridgeTransform)
                    context.fill(HorizonArtworkGeometry.cloudPuffPath.applying(cloudTransform), with: .color(cloudFill))
                }
                let birdStroke = hexColor("#29415a")
                for bird in geometry.birds {
                    let birdTransform = CGAffineTransform(translationX: bird.x, y: bird.y)
                        .scaledBy(x: bird.scale, y: bird.scale)
                        .concatenating(ridgeTransform)
                    context.stroke(
                        HorizonArtworkGeometry.birdPath.applying(birdTransform),
                        with: .color(birdStroke),
                        style: StrokeStyle(lineWidth: 1.4 * bird.scale * uniformScale)
                    )
                }
            } else if !palette.isNight {
                let streakFill = hexColor("#fff1be", opacity: 0.28)
                let cornerRadius = 1.0 * uniformScale
                for streak in geometry.cloudStreaks {
                    let rect = CGRect(
                        x: (streak.x + skyDriftX) * scaleX,
                        y: mapY(streak.y),
                        width: streak.width * scaleX,
                        height: streak.height * ridgeScaleY
                    )
                    context.fill(Path(roundedRect: rect, cornerRadius: cornerRadius), with: .color(streakFill))
                }
            }

            // Ridge 0 (most distant).
            context.fill(geometry.ridgePaths[0].applying(ridgeTransform), with: .color(palette.hills[0]))

            // Winter snowy alpine peaks between Ridge 0 and Ridge 1.
            if scene.season == .winter {
                let snowHighlight = hexColor(palette.isNight ? "#90b2da" : "#f4f8ff")
                context.fill(
                    HorizonArtworkGeometry.snowyPeaksBasePath.applying(ridgeTransform),
                    with: .color(palette.hills[0])
                )
                context.fill(
                    HorizonArtworkGeometry.snowyPeaksShadowPath.applying(ridgeTransform),
                    with: .color(palette.hills[1])
                )
                context.fill(
                    HorizonArtworkGeometry.snowyPeaksHighlightPath.applying(ridgeTransform),
                    with: .color(snowHighlight)
                )
            }

            // Ridges 1..3.
            for index in 1..<4 {
                context.fill(geometry.ridgePaths[index].applying(ridgeTransform), with: .color(palette.hills[index]))
            }

            // Ridge 4 (foreground slope with vertical fade into #121019).
            let nearRidge = geometry.ridgePaths[4].applying(ridgeTransform)
            let nearBounds = nearRidge.boundingRect
            context.fill(
                nearRidge,
                with: .linearGradient(
                    Gradient(colors: [palette.hills[4], RideHorizonTheme.canvas]),
                    startPoint: CGPoint(x: nearBounds.midX, y: nearBounds.minY),
                    endPoint: CGPoint(x: nearBounds.midX, y: nearBounds.maxY)
                )
            )

            // Seasonal edge framing: Spring/Autumn canopy or non-original Summer/Winter evergreens.
            if !palette.isOriginal {
                if scene.season == .spring || scene.season == .autumn {
                    let branchFill = hexColor("#21162a")
                    let canopyLeaves = RideHorizonSceneColors.resolveCanopyLeaves(scene, isStale: false)

                    func drawCanopySide(branch: Path, dots: [HorizonArtworkGeometry.CanopyDot]) {
                        context.fill(branch.applying(ridgeTransform), with: .color(branchFill))
                        for dot in dots {
                            let center = mapPoint(CGPoint(x: dot.x, y: dot.y))
                            let rx = dot.rx * scaleX
                            let ry = dot.ry * ridgeScaleY
                            let rect = CGRect(x: center.x - rx, y: center.y - ry, width: rx * 2, height: ry * 2)
                            context.fill(Path(ellipseIn: rect), with: .color(canopyLeaves[dot.level]))
                        }
                    }

                    drawCanopySide(
                        branch: HorizonArtworkGeometry.canopyBranchLeftPath,
                        dots: geometry.canopyLeftDots
                    )
                    drawCanopySide(
                        branch: HorizonArtworkGeometry.canopyBranchRightPath,
                        dots: geometry.canopyRightDots
                    )
                } else {
                    let isWinter = scene.season == .winter
                    let frostColor = hexColor(palette.isNight ? "#759bbb" : "#d9efff")
                    let deepNavy = hexColor("#111b28")
                    let darkSlate = hexColor("#121625")

                    for tree in geometry.evergreenTrees {
                        let shadeColor: Color
                        switch tree.shade {
                        case .hill3: shadeColor = palette.hills[3]
                        case .hill4: shadeColor = palette.hills[4]
                        case .deepNavy: shadeColor = deepNavy
                        case .darkSlate: shadeColor = darkSlate
                        }
                        let baseTransform =
                            tree.mirrored
                            ? CGAffineTransform(translationX: 390, y: 0).scaledBy(x: -1, y: 1)
                            : .identity
                        let treeTransform =
                            baseTransform
                            .translatedBy(x: tree.x, y: tree.y)
                            .scaledBy(x: tree.scale, y: tree.scale)
                            .concatenating(ridgeTransform)
                        context.fill(
                            HorizonArtworkGeometry.evergreenPinePath.applying(treeTransform),
                            with: .color(shadeColor)
                        )
                        if isWinter {
                            context.fill(
                                HorizonArtworkGeometry.evergreenFrostPath.applying(treeTransform),
                                with: .color(frostColor)
                            )
                        }
                    }
                }
            }

            // Valley foreground dots (non-day only).
            if !palette.isDay {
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
                        with: .color(hexColor("#ffc597", opacity: dot.opacity))
                    )
                }
            }

            // Road trail glow + filled ribbon + glowing endpoint.
            let glowPath = geometry.trailGlowPath.applying(ridgeTransform)
            let trailGlowColor = palette.isOriginal ? hexColor("#ff805c", opacity: 0.65) : palette.accent.opacity(0.65)
            context.drawLayer { layerContext in
                layerContext.addFilter(.blur(radius: 5.0 * uniformScale))
                layerContext.stroke(
                    glowPath,
                    with: .color(trailGlowColor),
                    style: StrokeStyle(lineWidth: 6.0 * uniformScale, lineCap: .round, lineJoin: .round)
                )
            }

            let fillPath = geometry.trailFillPath.applying(ridgeTransform)
            let trailBounds = fillPath.boundingRect
            let trailColors: [Color] =
                palette.isOriginal
                ? [hexColor("#fff1bf"), hexColor("#ffad79"), hexColor("#f76a58")]
                : [hexColor("#fff6dc"), palette.accent, palette.trailHighlight]
            context.fill(
                fillPath,
                with: .linearGradient(
                    Gradient(colors: trailColors),
                    startPoint: CGPoint(x: trailBounds.midX, y: trailBounds.minY),
                    endPoint: CGPoint(x: trailBounds.midX, y: trailBounds.maxY)
                )
            )

            let endpoint = mapPoint(HorizonArtworkGeometry.trailEndpoint)
            let outerRadius = 11.0 * uniformScale
            let innerRadius = 5.0 * uniformScale
            let endpointOuterColor =
                palette.isOriginal ? hexColor("#fa7753", opacity: 0.25) : palette.accent.opacity(0.25)
            context.fill(
                Path(
                    ellipseIn: CGRect(
                        x: endpoint.x - outerRadius,
                        y: endpoint.y - outerRadius,
                        width: outerRadius * 2,
                        height: outerRadius * 2
                    )
                ),
                with: .color(endpointOuterColor)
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
                with: .color(hexColor("#fff5e8"))
            )

            // particlesForSeason(): Summer fireflies, Winter snow, Spring petals, Autumn maple leaves.
            switch scene.season {
            case .summer:
                for particle in geometry.particles {
                    let motion =
                        isReducedMotion
                        ? (dx: 0.0, dy: 0.0, opacity: 1.0)
                        : HorizonMotion.flickerState(
                            phase: phase, delay: particle.delay, duration: particle.duration
                        )
                    guard motion.opacity > 0.001 else { continue }
                    let center = mapPoint(CGPoint(x: particle.x + motion.dx, y: particle.y + motion.dy))
                    let haloR = 4.0 * uniformScale
                    let coreR = 1.25 * uniformScale
                    context.fill(
                        Path(
                            ellipseIn: CGRect(
                                x: center.x - haloR, y: center.y - haloR, width: haloR * 2, height: haloR * 2
                            )
                        ),
                        with: .color(hexColor("#ffe680", opacity: 0.2 * motion.opacity))
                    )
                    context.fill(
                        Path(
                            ellipseIn: CGRect(
                                x: center.x - coreR, y: center.y - coreR, width: coreR * 2, height: coreR * 2
                            )
                        ),
                        with: .color(hexColor("#fff0a6", opacity: motion.opacity))
                    )
                }
            case .winter:
                for particle in geometry.particles {
                    let motion =
                        isReducedMotion
                        ? (dx: 0.0, dy: 0.0, angleRad: 0.0, opacity: 1.0)
                        : HorizonMotion.fallState(
                            phase: phase, delay: particle.delay, duration: particle.duration
                        )
                    guard motion.opacity > 0.001 else { continue }
                    let center = mapPoint(CGPoint(x: particle.x + motion.dx, y: particle.y + motion.dy))
                    let r = particle.radius * uniformScale
                    context.fill(
                        Path(ellipseIn: CGRect(x: center.x - r, y: center.y - r, width: r * 2, height: r * 2)),
                        with: .color(hexColor("#f6fcff", opacity: motion.opacity))
                    )
                }
            case .spring:
                for particle in geometry.particles {
                    let motion =
                        isReducedMotion
                        ? (dx: 0.0, dy: 0.0, angleRad: 0.0, opacity: 1.0)
                        : HorizonMotion.fallState(
                            phase: phase, delay: particle.delay, duration: particle.duration
                        )
                    guard motion.opacity > 0.001 else { continue }
                    let petalTransform = CGAffineTransform(
                        translationX: particle.x + motion.dx,
                        y: particle.y + motion.dy
                    )
                    .rotated(by: motion.angleRad)
                    .concatenating(ridgeTransform)
                    context.fill(
                        HorizonArtworkGeometry.springPetalPath.applying(petalTransform),
                        with: .color(hexColor("#ffcee6", opacity: motion.opacity))
                    )
                }
            case .autumn:
                let autumnLeaves = RideHorizonSceneColors.resolveAutumnParticleLeaves(isStale: false)
                for particle in geometry.particles {
                    let motion =
                        isReducedMotion
                        ? (dx: 0.0, dy: 0.0, angleRad: 0.0, opacity: 1.0)
                        : HorizonMotion.fallState(
                            phase: phase, delay: particle.delay, duration: particle.duration
                        )
                    guard motion.opacity > 0.001 else { continue }
                    let leafTransform = CGAffineTransform(
                        translationX: particle.x + motion.dx,
                        y: particle.y + motion.dy
                    )
                    .rotated(by: motion.angleRad)
                    .concatenating(ridgeTransform)
                    context.fill(
                        HorizonArtworkGeometry.autumnLeafPath.applying(leafTransform),
                        with: .color(autumnLeaves[particle.colorIndex].opacity(motion.opacity))
                    )
                }
            }

            // Road traveler pulse (.traveler: 7s linear) when moving, or lit aqua trail during charging.
            if isCharging && !isStale {
                let road = geometry.trailGlowPath.applying(ridgeTransform)
                context.stroke(
                    road,
                    with: .color(Color(red: 0x18 / 255.0, green: 0x15 / 255.0, blue: 0x27 / 255.0).opacity(0.65)),
                    style: StrokeStyle(lineWidth: 6 * uniformScale, lineCap: .round, lineJoin: .round)
                )
                let aquaColor = Color(red: 0x86 / 255.0, green: 0xFF / 255.0, blue: 0xE1 / 255.0)
                if fraction > 0.001 {
                    let litRoad = geometry.trailGlowPath.trimmedPath(from: 0, to: fraction).applying(ridgeTransform)
                    context.drawLayer { layer in
                        layer.addFilter(.blur(radius: 6 * uniformScale))
                        layer.stroke(
                            litRoad,
                            with: .color(aquaColor),
                            style: StrokeStyle(lineWidth: 11 * uniformScale, lineCap: .round, lineJoin: .round)
                        )
                    }
                    context.stroke(
                        litRoad,
                        with: .color(aquaColor),
                        style: StrokeStyle(lineWidth: 4 * uniformScale, lineCap: .round, lineJoin: .round)
                    )
                    if chargeSparkActive && !isReducedMotion {
                        let p = HorizonMotion.positiveMod(phase, 3.6) / 3.6
                        let span = 0.04
                        // SVG dash offset travels from +4 to -percent in pathLength=100 space.
                        let pos = (fraction + span) * p
                        let start = max(0.0, pos - span)
                        let end = min(1.0, pos)
                        let sparkOpacity: Double
                        if p < 0.12 {
                            sparkOpacity = p / 0.12
                        } else if p <= 0.82 {
                            sparkOpacity = 1.0
                        } else {
                            sparkOpacity = max(0, (1.0 - p) / 0.18)
                        }
                        if end > start && sparkOpacity > 0.004 {
                            let sparkPath = geometry.trailGlowPath
                                .trimmedPath(from: start, to: end)
                                .applying(ridgeTransform)
                            context.stroke(
                                sparkPath,
                                with: .color(RideHorizonTheme.instrumentIvory.opacity(sparkOpacity)),
                                style: StrokeStyle(lineWidth: 2.4 * uniformScale, lineCap: .round)
                            )
                        }
                    }
                }
                let origin = mapPoint(CGPoint(x: 81, y: 446))
                let dotR = 5 * uniformScale
                context.fill(
                    Path(ellipseIn: CGRect(x: origin.x - dotR, y: origin.y - dotR, width: dotR * 2, height: dotR * 2)),
                    with: .color(RideHorizonTheme.instrumentIvory)
                )
            } else if !isReducedMotion && isMoving && !isStale {
                let p = HorizonMotion.positiveMod(phase, 7.0) / 7.0
                let dashOffset = -95.0 + 100.0 * p
                let trimStart = max(0.0, -dashOffset / 100.0)
                let trimEnd = min(1.0, (-dashOffset + 5.0) / 100.0)
                let travelerOpacity: Double
                if p < 0.10 {
                    travelerOpacity = 0.92 * (p / 0.10)
                } else if p <= 0.85 {
                    travelerOpacity = 0.92
                } else {
                    travelerOpacity = 0.92 * ((1.0 - p) / 0.15)
                }
                if trimEnd > trimStart && travelerOpacity > 0.001 {
                    let traveler = geometry.trailGlowPath
                        .trimmedPath(from: trimStart, to: trimEnd)
                        .applying(ridgeTransform)
                    context.stroke(
                        traveler,
                        with: .color(hexColor("#fffce8", opacity: travelerOpacity)),
                        style: StrokeStyle(lineWidth: 2.6 * uniformScale, lineCap: .round)
                    )
                }
            }

            // Bottom seam clip matching rect(0, 469, 390, 32, "#121019").
            let seamTop = mapY(469)
            if seamTop < size.height {
                context.fill(
                    Path(CGRect(x: 0, y: seamTop, width: size.width, height: size.height - seamTop)),
                    with: .color(RideHorizonTheme.canvas)
                )
            }
        }
    }
}

/// The walkthrough crops the same moving landscape to the 390 × 270 band starting at y = 175.
/// Scale after drawing so the sun and ridges stay on the same coordinates at every aspect ratio.
struct HorizonBannerSky: View {
    var scene: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset)
    var compact = false

    var body: some View {
        GeometryReader { proxy in
            let width = proxy.size.width
            let height = proxy.size.height
            let baseHeight = width * 470 / 390
            let scale = height * 390 / (270 * max(width, 1))
            ZStack {
                RideHorizonBackdrop(scene: scene)
                    .frame(width: width, height: baseHeight)
                    .scaleEffect(x: 1, y: scale, anchor: .top)
                    .offset(y: -height * 175 / 270)
                    .frame(width: width, height: height, alignment: .top)
                LinearGradient(
                    stops: [
                        .init(color: RideHorizonTheme.canvas.opacity(0.4), location: 0),
                        .init(color: .clear, location: 0.52),
                        .init(color: RideHorizonTheme.canvas.opacity(0.2), location: 1),
                    ],
                    startPoint: .top, endPoint: .bottom
                )
                LinearGradient(
                    colors: [Color(red: 16 / 255, green: 13 / 255, blue: 32 / 255).opacity(186 / 255), .clear],
                    startPoint: .topLeading, endPoint: UnitPoint(x: 0.9, y: 0.6)
                )
            }
            .clipped()
            .mask {
                LinearGradient(
                    colors: [.black, .clear],
                    startPoint: UnitPoint(x: 0.5, y: compact ? 0 : 0.75), endPoint: .bottom
                )
                .mask {
                    if compact {
                        LinearGradient(
                            colors: [.black.opacity(4 / 15), .black], startPoint: .leading, endPoint: .trailing)
                    } else {
                        Color.black
                    }
                }
            }
            .opacity(compact ? 0.72 : 1)
        }
        .accessibilityHidden(true)
        .allowsHitTesting(false)
    }
}
