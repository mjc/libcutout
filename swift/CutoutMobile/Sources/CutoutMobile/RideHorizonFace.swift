import CutoutMobileFFI
import Foundation
import Observation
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

    struct Firefly: Sendable {
        let x: Double
        let y: Double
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
        // M0 0Q6 -7 23 -6Q32 -19 43 -15Q54 -40 79 -22Q89 -23 97 -11Q118 -12 121 -6Q132 -6 144 0Z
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
        // M-7 -2Q-2 -3 0 2Q3 -3 8 -2
        var path = Path()
        path.move(to: CGPoint(x: -7, y: -2))
        path.addQuadCurve(to: CGPoint(x: 0, y: 2), control: CGPoint(x: -2, y: -3))
        path.addQuadCurve(to: CGPoint(x: 8, y: -2), control: CGPoint(x: 3, y: -3))
        return path
    }()

    static let auroraPrimaryPath: Path = {
        // M-15 75 Q70 52 146 115 T404 38 L402 156 C310 172 267 218 194 205 S98 98 -15 164Z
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
        // M-10 114 C119 50 141 255 400 126 L400 194 Q279 267 154 208 T-10 213Z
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

    static let snowyPeaksBasePath: Path = {
        // M-8 325L89 245L125 283L145 268L208 333L300 272L321 290L361 244L405 292V360H-8Z
        buildClosedSubpaths([
            [
                (-8, 325), (89, 245), (125, 283), (145, 268), (208, 333),
                (300, 272), (321, 290), (361, 244), (405, 292), (405, 360), (-8, 360),
            ]
        ])
    }()

    static let snowyPeaksShadowPath: Path = {
        // M89 245L120 326L173 329L145 268L125 283ZM300 272L334 340L389 317L361 244L321 290Z
        buildClosedSubpaths([
            [(89, 245), (120, 326), (173, 329), (145, 268), (125, 283)],
            [(300, 272), (334, 340), (389, 317), (361, 244), (321, 290)],
        ])
    }()

    static let snowyPeaksHighlightPath: Path = {
        // M42 284L89 245L125 283L100 271L106 284L82 260L78 279L73 270Z
        // M125 283L145 268L176 300L145 281L137 293L139 281Z
        // M272 291L300 272L321 290L296 282L292 292L288 286Z
        // M321 290L361 244L392 278L365 259L358 278L354 264Z
        buildClosedSubpaths([
            [(42, 284), (89, 245), (125, 283), (100, 271), (106, 284), (82, 260), (78, 279), (73, 270)],
            [(125, 283), (145, 268), (176, 300), (145, 281), (137, 293), (139, 281)],
            [(272, 291), (300, 272), (321, 290), (296, 282), (292, 292), (288, 286)],
            [(321, 290), (361, 244), (392, 278), (365, 259), (358, 278), (354, 264)],
        ])
    }()

    static let canopyRightTransform = CGAffineTransform(translationX: 390, y: 0)
        .scaledBy(x: -0.79, y: 0.9)
        .translatedBy(x: 0, y: 48)

    static let canopyBranchLeftPath: Path = {
        // M-8 453Q23 390 10 362L-5 350L-5 340L13 357Q15 336 34 312L23 342Q65 337 93 310Q76 335 47 343L54 344L84 347L39 347Q10 364 45 370L80 359L45 375L26 374L15 446Z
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

    static let evergreenPinePath: Path = {
        // M0 -104L-8 -82L-4 -83L-14 -64L-8 -66L-19 -48L-11 -50L-24 -31L-14 -34L-29 -10L-3 -15L-2 0H2L3 -15L29 -10L14 -34L24 -31L11 -50L19 -48L8 -66L14 -64L4 -83L8 -82Z
        buildClosedSubpaths([
            [
                (0, -104), (-8, -82), (-4, -83), (-14, -64), (-8, -66), (-19, -48),
                (-11, -50), (-24, -31), (-14, -34), (-29, -10), (-3, -15), (-2, 0),
                (2, 0), (3, -15), (29, -10), (14, -34), (24, -31), (11, -50),
                (19, -48), (8, -66), (14, -64), (4, -83), (8, -82),
            ]
        ])
    }()

    static let evergreenFrostPath: Path = {
        // M0 -104L-8 -82L-2 -87L2 -84L3 -89L8 -82Z
        // M-5 -80L-14 -64L-3 -70L2 -67L4 -72L14 -64L8 -76L1 -77Z
        // M-10 -62L-19 -48L-5 -54L0 -52L4 -56L19 -48L12 -58L4 -58Z
        // M-14 -46L-24 -31L-5 -39L2 -36L7 -42L24 -31L16 -42L6 -43Z
        // M-18 -28L-29 -10L-9 -20L-1 -17L9 -22L29 -10L18 -25L6 -26Z
        buildClosedSubpaths([
            [(0, -104), (-8, -82), (-2, -87), (2, -84), (3, -89), (8, -82)],
            [(-5, -80), (-14, -64), (-3, -70), (2, -67), (4, -72), (14, -64), (8, -76), (1, -77)],
            [(-10, -62), (-19, -48), (-5, -54), (0, -52), (4, -56), (19, -48), (12, -58), (4, -58)],
            [(-14, -46), (-24, -31), (-5, -39), (2, -36), (7, -42), (24, -31), (16, -42), (6, -43)],
            [(-18, -28), (-29, -10), (-9, -20), (-1, -17), (9, -22), (29, -10), (18, -25), (6, -26)],
        ])
    }()

    static let springPetalPath: Path = {
        // M-4 1Q0 -5 4 -2Q4 2 -4 1
        var path = Path()
        path.move(to: CGPoint(x: -4, y: 1))
        path.addQuadCurve(to: CGPoint(x: 4, y: -2), control: CGPoint(x: 0, y: -5))
        path.addQuadCurve(to: CGPoint(x: -4, y: 1), control: CGPoint(x: 4, y: 2))
        path.closeSubpath()
        return path
    }()

    static let autumnLeafPath: Path = {
        // M-4 0L-3 -2L-1 -1L0 -5L2 -2L4 -3L3 0L5 1L0 3Z
        buildClosedSubpaths([
            [(-4, 0), (-3, -2), (-1, -1), (0, -5), (2, -2), (4, -3), (3, 0), (5, 1), (0, 3)]
        ])
    }()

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
    let fireflies: [Firefly]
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
        self.fireflies = isSummer ? builtParticles.map { Firefly(x: $0.x, y: $0.y) } : []
        self.trailGlowPath = Self.sharedTrailGlowPath
        self.trailFillPath = Self.sharedTrailFillPath
    }
}

private enum HorizonMotion {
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
}

/// Portrait layout anchors follow the 390 x 814 Horizon reference, whose ride content
/// ends at y=722 before the host-owned tab divider.
struct HorizonPortraitLayout: Sendable {
    enum ColumnAlignment: Equatable {
        case leading
        case center
        case trailing

        var horizontal: HorizontalAlignment {
            switch self {
            case .leading: .leading
            case .center: .center
            case .trailing: .trailing
            }
        }

        var frame: Alignment {
            switch self {
            case .leading: .leading
            case .center: .center
            case .trailing: .trailing
            }
        }

        var bottomFrame: Alignment {
            switch self {
            case .leading: .bottomLeading
            case .center: .bottom
            case .trailing: .bottomTrailing
            }
        }
    }

    enum SummaryValueFlow: Equatable {
        case inline
        case stacked
    }

    static let referenceWidth: CGFloat = 390
    static let referenceContentHeight: CGFloat = 722
    static let referenceScenicHeight: CGFloat = 470
    static let referenceLowerHeight: CGFloat = 252
    static let balanceSummaryX: [CGFloat] = [53, 143, 239, 332]
    static let driveSummaryX: [CGFloat] = [24, 141, 366]

    struct PortraitMetrics: Sendable {
        let width: CGFloat
        let scenicHeight: CGFloat
        let lowerHeight: CGFloat
        let widthScale: CGFloat
        let scenicScaleY: CGFloat
        let lowerScaleY: CGFloat
        let heroScale: CGFloat
        let lowerFontScale: CGFloat

        func x(_ referenceX: CGFloat) -> CGFloat {
            referenceX * widthScale
        }

        func scenicY(_ referenceY: CGFloat) -> CGFloat {
            referenceY * scenicScaleY
        }

        func lowerY(_ referenceSvgY: CGFloat) -> CGFloat {
            (referenceSvgY - HorizonPortraitLayout.referenceScenicHeight) * lowerScaleY
        }
    }

    let compact: Bool
    let scale: CGFloat
    let scenicHeight: CGFloat
    let usesLargeTextReflow: Bool

    init(visibleHeight: CGFloat, dynamicTypeSize: DynamicTypeSize = .large) {
        // Keep a compact metrics budget on ordinary phone heights, while letting
        // taller screens use their extra room for a larger scenic instrument.
        compact = visibleHeight < 680
        usesLargeTextReflow = Self.usesLargeTextReflow(for: dynamicTypeSize)
        scale = max(0.55, visibleHeight / Self.referenceContentHeight)
        let summaryClearance =
            visibleHeight >= 680 && visibleHeight < Self.referenceContentHeight
            ? (Self.referenceContentHeight - visibleHeight) * 0.36
            : 0
        scenicHeight = (Self.referenceScenicHeight * scale - summaryClearance).rounded()
    }

    func portraitMetrics(width: CGFloat, visibleHeight: CGFloat) -> PortraitMetrics {
        let safeWidth = max(1, width)
        let lowerHeight = max(0, visibleHeight - scenicHeight)
        let widthScale = safeWidth / Self.referenceWidth
        let scenicScaleY = scenicHeight / Self.referenceScenicHeight
        let lowerScaleY = min(1.0, max(0.52, lowerHeight / Self.referenceLowerHeight))
        let heroScale = min(widthScale, scenicScaleY)
        let lowerFontScale = min(widthScale, lowerScaleY)
        return PortraitMetrics(
            width: safeWidth,
            scenicHeight: scenicHeight,
            lowerHeight: lowerHeight,
            widthScale: widthScale,
            scenicScaleY: scenicScaleY,
            lowerScaleY: lowerScaleY,
            heroScale: heroScale,
            lowerFontScale: lowerFontScale
        )
    }

    static func summaryMetricColumnCount(for dynamicTypeSize: DynamicTypeSize) -> Int {
        dynamicTypeSize.isAccessibilitySize ? 1 : 2
    }

    static func usesLargeTextReflow(for dynamicTypeSize: DynamicTypeSize) -> Bool {
        dynamicTypeSize == .xxLarge || dynamicTypeSize == .xxxLarge || dynamicTypeSize.isAccessibilitySize
    }

    static func primaryTrailingColumnAlignment(for dynamicTypeSize: DynamicTypeSize) -> ColumnAlignment {
        usesLargeTextReflow(for: dynamicTypeSize) ? .leading : .trailing
    }

    static func summaryMetricAlignment(
        mode: MobileHorizonRideModeDto,
        index: Int,
        dynamicTypeSize: DynamicTypeSize
    ) -> ColumnAlignment {
        if usesLargeTextReflow(for: dynamicTypeSize) { return .leading }
        if mode == .balance { return .center }
        if index == 0 { return .leading }
        return index == 2 ? .trailing : .center
    }

    static func summaryValueFlow(for dynamicTypeSize: DynamicTypeSize) -> SummaryValueFlow {
        usesLargeTextReflow(for: dynamicTypeSize) ? .stacked : .inline
    }

    static func primaryLabelRowHeight(
        for dynamicTypeSize: DynamicTypeSize,
        scaledLabelSize: CGFloat,
        compact: Bool
    ) -> CGFloat {
        usesLargeTextReflow(for: dynamicTypeSize) ? ceil(scaledLabelSize * 2.6) : (compact ? 18 : 22)
    }

    static func primaryValueRowHeight(
        for dynamicTypeSize: DynamicTypeSize,
        scaledValueSize: CGFloat,
        scaledUnitSize: CGFloat,
        includesUnit: Bool,
        compact: Bool
    ) -> CGFloat {
        usesLargeTextReflow(for: dynamicTypeSize)
            ? ceil((scaledValueSize + (includesUnit ? scaledUnitSize : 0)) * 1.3)
            : (compact ? 46 : 58)
    }
}

/// Resolves Horizon connection condition from a structured `MobileHorizonConnectionStateDto`.
public func resolveHorizonConnectionCondition(
    state: MobileHorizonConnectionStateDto
) -> MobileHorizonConnectionConditionDto {
    mobileResolveHorizonConnectionCondition(state: state)
}

/// Builds a Rust operating-state input from Swift `CutoutMobile` telemetry models.
public func makeHorizonOperatingInput(
    condition: MobileHorizonConnectionConditionDto,
    vehicleKind: MobileVehicleKindDto,
    operatingState: RideOperatingState?,
    chargeMode: ChargeMode?,
    speedMmPerS: UInt32?,
    powerMilliwatts: Int64?,
    batteryPercent: UInt8?,
    isRefloatPackage: Bool,
    footpadActive: Bool
) -> MobileHorizonOperatingInputDto {
    let ffiOperating: CutoutMobileFFI.RideOperatingState? = operatingState.map {
        switch $0 {
        case .unknown: .unknown
        case .parked: .parked
        case .standing: .standing
        case .riding: .riding
        case .charging: .charging
        }
    }
    let ffiCharge: MobileChargeModeDto? = chargeMode.map {
        switch $0 {
        case .unknown: .unknown
        case .charging: .charging
        case .notCharging: .notCharging
        }
    }
    return MobileHorizonOperatingInputDto(
        condition: condition,
        vehicleKind: vehicleKind,
        operatingState: ffiOperating,
        chargeMode: ffiCharge,
        speedMmPerS: speedMmPerS,
        powerMilliwatts: powerMilliwatts,
        batteryPercent: batteryPercent,
        isRefloatPackage: isRefloatPackage,
        footpadActive: footpadActive
    )
}

/// Builds a Rust operating-state input by resolving `connectionState` via Rust.
public func makeHorizonOperatingInput(
    connectionState: MobileHorizonConnectionStateDto,
    vehicleKind: MobileVehicleKindDto,
    operatingState: RideOperatingState?,
    chargeMode: ChargeMode?,
    speedMmPerS: UInt32?,
    powerMilliwatts: Int64?,
    batteryPercent: UInt8?,
    isRefloatPackage: Bool,
    footpadActive: Bool
) -> MobileHorizonOperatingInputDto {
    makeHorizonOperatingInput(
        condition: mobileResolveHorizonConnectionCondition(state: connectionState),
        vehicleKind: vehicleKind,
        operatingState: operatingState,
        chargeMode: chargeMode,
        speedMmPerS: speedMmPerS,
        powerMilliwatts: powerMilliwatts,
        batteryPercent: batteryPercent,
        isRefloatPackage: isRefloatPackage,
        footpadActive: footpadActive
    )
}

/// Deterministic cached sunset backdrop for the Horizon cockpit face.
public struct RideHorizonBackdrop: View, Equatable {
    /// Align full-screen input feedback with the bottom of the painted landscape.
    public static func portraitScenicHeight(visibleHeight: CGFloat) -> CGFloat {
        HorizonPortraitLayout(visibleHeight: visibleHeight).scenicHeight
    }

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    public var isStale: Bool
    public var scene: MobileHorizonScenePreferencesDto
    public var animationPhase: Double?
    public var isMoving: Bool
    public var isCharging: Bool
    public var chargeProgressPercent: Int?
    public var chargeSparkActive: Bool
    public var isRestoringColor: Bool
    @State private var animatedChargeFraction: Double? = nil
    @State private var colorSaturation: Double = 1.0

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
        Group {
            if reduceMotion {
                backdropCanvas(phase: 0.0, isReducedMotion: true)
                    .accessibilityHidden(true)
            } else if isStale {
                backdropCanvas(phase: 0.0, isReducedMotion: false)
                    .accessibilityHidden(true)
            } else if let animationPhase {
                backdropCanvas(phase: animationPhase, isReducedMotion: false)
                    .accessibilityHidden(true)
            } else {
                TimelineView(.animation(minimumInterval: 1.0 / 30.0)) { timeline in
                    backdropCanvas(
                        phase: timeline.date.timeIntervalSinceReferenceDate,
                        isReducedMotion: false
                    )
                }
                .accessibilityHidden(true)
            }
        }
        .saturation(isStale ? 0.16 : colorSaturation)
        .onAppear {
            animatedChargeFraction = Double(max(0, min(100, chargeProgressPercent ?? 0))) / 100.0
            colorSaturation = isStale ? 0.16 : 1.0
        }
        .onChange(of: chargeProgressPercent) { _, newValue in
            let next = Double(max(0, min(100, newValue ?? 0))) / 100.0
            if reduceMotion {
                animatedChargeFraction = next
            } else {
                withAnimation(.easeOut(duration: 0.45)) {
                    animatedChargeFraction = next
                }
            }
        }
        .onChange(of: isStale) { oldStale, newStale in
            if newStale {
                colorSaturation = 0.16
            } else if oldStale || isRestoringColor {
                colorSaturation = 0.16
                if reduceMotion {
                    colorSaturation = 1.0
                } else {
                    withAnimation(.easeOut(duration: 0.45)) {
                        colorSaturation = 1.0
                    }
                }
            } else {
                colorSaturation = 1.0
            }
        }
    }

    private func backdropCanvas(phase: Double, isReducedMotion: Bool) -> some View {
        Canvas(rendersAsynchronously: false) { context, size in
            guard size.width > 0, size.height > 0 else { return }

            let geometry = HorizonArtworkGeometry.forScene(scene)
            let palette = RideHorizonSceneColors.resolve(scene, isStale: isStale)
            let sat = isStale ? 0.18 : 1.0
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
                RideHorizonSceneColors.color(hex: hex, saturation: sat).opacity(opacity)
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
                    let canopyLeaves = RideHorizonSceneColors.resolveCanopyLeaves(scene, isStale: isStale)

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
                let autumnLeaves = RideHorizonSceneColors.resolveAutumnParticleLeaves(isStale: isStale)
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
                let targetFraction = Double(max(0, min(100, chargeProgressPercent ?? 0))) / 100.0
                let fraction = reduceMotion ? targetFraction : (animatedChargeFraction ?? targetFraction)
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
                        let pos = fraction * p
                        let start = max(0.0, pos - span)
                        let end = min(fraction, pos)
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
                                with: .color(
                                    Color(red: 1.0, green: 0xF6 / 255.0, blue: 0xEC / 255.0).opacity(sparkOpacity)),
                                style: StrokeStyle(lineWidth: 2.4 * uniformScale, lineCap: .round)
                            )
                        }
                    }
                }
                let origin = mapPoint(CGPoint(x: 81, y: 446))
                let dotR = 5 * uniformScale
                context.fill(
                    Path(ellipseIn: CGRect(x: origin.x - dotR, y: origin.y - dotR, width: dotR * 2, height: dotR * 2)),
                    with: .color(Color(red: 1.0, green: 0xF6 / 255.0, blue: 0xEC / 255.0))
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
        case .caution: Color(red: 1, green: 0xc0 / 255.0, blue: 0x63 / 255.0)
        case .alarm: Color(red: 1, green: 0x77 / 255.0, blue: 0x6d / 255.0)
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
            GeometryReader { _ in
                let xInner = 0.08
                let xOuter = 0.24
                let yInner = 0.05
                let yOuter = 0.17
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
        let hasActiveWarning = warningTitle.map { !$0.isEmpty } ?? false
        let clampedHeadroom = headroomPermille.map { UInt16(max(0, min(1_000, $0))) }
        let severity = mobileResolveHorizonMarginSeverity(
            input: MobileHorizonMarginInputDto(
                headroomPermille: clampedHeadroom,
                alarmThresholdPermille: alarmThresholdPermille,
                trend: trend,
                isStale: isStale,
                hasActiveWarning: hasActiveWarning
            )
        )
        switch severity {
        case .healthy:
            return .healthy
        case .caution:
            return .caution
        case .alarm:
            let title =
                hasActiveWarning
                ? (warningTitle ?? pevLocalizedText("ride.cockpit.horizon.headroom_alarm"))
                : pevLocalizedText("ride.cockpit.horizon.headroom_alarm")
            return .alarm(title: title)
        case .stale:
            return .stale
        case .unavailable:
            return .unavailable
        }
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
        case .healthy: Color(red: 1.0, green: 0xF6 / 255.0, blue: 0xEC / 255.0)
        case .caution: Color(red: 1.0, green: 0xBD / 255.0, blue: 0x60 / 255.0)
        case .alarm: Color(red: 1.0, green: 0x76 / 255.0, blue: 0x6B / 255.0)
        case .stale: Color(red: 0xC4 / 255.0, green: 0xBC / 255.0, blue: 0xCF / 255.0)
        case .unavailable: Color(red: 0xC4 / 255.0, green: 0xBC / 255.0, blue: 0xCF / 255.0)
        }
    }

    var bannerSpec: (text: String, fill: Color, identifier: String)? {
        switch self {
        case .healthy:
            nil
        case .caution:
            (
                pevLocalizedText("ride.cockpit.horizon.low_headroom"),
                RideHorizonVisualAlert.caution.edgeColor ?? RideHorizonTheme.amber,
                "ride.cockpit.caution"
            )
        case .alarm(let title):
            (title, RideHorizonVisualAlert.alarm.edgeColor ?? RideHorizonTheme.coral, "ride.cockpit.warning")
        case .stale:
            (
                pevLocalizedText("ride.cockpit.telemetry_lost"),
                Color(red: 0x19 / 255.0, green: 0x15 / 255.0, blue: 0x24 / 255.0).opacity(0.88),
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
        Text(text)
            .font((compact ? Font.caption : Font.body).weight(.semibold))
            .foregroundStyle(
                fill == Color(red: 0x19 / 255.0, green: 0x15 / 255.0, blue: 0x24 / 255.0).opacity(0.88)
                    ? RideHorizonTheme.ink
                    : Color(red: 0x24 / 255.0, green: 0x15 / 255.0, blue: 0x20 / 255.0)
            )
            .lineLimit(1)
            .minimumScaleFactor(0.75)
            .padding(.horizontal, 21)
            .frame(minWidth: 122, minHeight: 34)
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

    public static func isThermalWarning(_ warning: VescRideWarning?) -> Bool {
        guard let warning else { return false }
        let dto: MobileVescRideWarningDto =
            switch warning {
            case .none: .none
            case .lowVoltage: .lowVoltage
            case .highVoltage: .highVoltage
            case .mosfetTemperature: .mosfetTemperature
            case .motorTemperature: .motorTemperature
            case .current: .current
            case .dutyPushback: .dutyPushback
            case .speedPushback: .speedPushback
            case .temperaturePushback: .temperaturePushback
            case .wheelslip: .wheelslip
            case .sensors: .sensors
            case .lowBattery: .lowBattery
            case .error: .error
            case .bmsConnection: .bmsConnection
            case .unknown: .unknown
            }
        return mobileIsThermalRideWarning(warning: dto)
    }

    public static func rangeSlot(
        range: RideHorizonSummaryMetric,
        temperature: RideHorizonSummaryMetric,
        showEstimatedRange: Bool,
        decision: MobileHorizonRangeSlotDecisionDto
    ) -> RideHorizonSummaryMetric {
        guard showEstimatedRange else { return temperature }
        switch decision {
        case .showRange, .learningEligible, .unavailable:
            return range
        case .hideForThermalWarning:
            return temperature
        }
    }

    static func learningRangeMetric(
        decision: MobileHorizonRangeSlotDecisionDto,
        isLearning: Bool
    ) -> RideHorizonSummaryMetric? {
        guard decision == .learningEligible, isLearning else { return nil }
        let learningText = pevLocalizedText("ride.horizon.learning")
        return RideHorizonSummaryMetric(
            label: pevLocalizedText("ride.horizon.range"),
            value: learningText,
            unit: "",
            accessibilityValue: learningText
        )
    }

    public static func rangeSlot(
        range: RideHorizonSummaryMetric,
        temperature: RideHorizonSummaryMetric,
        showEstimatedRange: Bool,
        hasThermalWarning: Bool
    ) -> RideHorizonSummaryMetric {
        let decision = mobileResolveHorizonRangeSlotDecision(
            input: MobileHorizonRangeSlotInputDto(
                showEstimatedRange: showEstimatedRange,
                warning: hasThermalWarning ? .temperaturePushback : nil,
                learning: MobileHorizonRangeLearningInputDto(
                    isLive: true,
                    isStale: false,
                    operatingState: nil,
                    chargeMode: nil,
                    packCapacityWh: 1,
                    batteryReported: MobileHorizonBatteryReadingDto(percent: 100, observedAtMs: 0),
                    batteryEstimated: nil,
                    nowMs: 0
                ),
                efficiencyStatus: nil,
                estimatedRangeMeters: nil
            )
        )
        return rangeSlot(
            range: range,
            temperature: temperature,
            showEstimatedRange: showEstimatedRange,
            decision: decision
        )
    }
}

/// Full Horizon Ride cockpit screen composition shared by EUC, VESC/Refloat, and Demo.
private struct HorizonPowerFlowInstrument: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @ScaledMetric(relativeTo: .largeTitle) private var largeValueSize: CGFloat = 47
    @ScaledMetric(relativeTo: .title) private var largeUnitSize: CGFloat = 22
    @ScaledMetric(relativeTo: .body) private var largeLabelSize: CGFloat = 17
    @ScaledMetric(relativeTo: .body) private var largeCaptionSize: CGFloat = 14
    let projection: MobileHorizonPowerFlowDto
    let isStale: Bool
    let compact: Bool
    let labelRowHeight: CGFloat
    let valueRowHeight: CGFloat

    var portraitMetrics: HorizonPortraitLayout.PortraitMetrics? = nil

    private static let ivory = Color(red: 1.0, green: 0xF6 / 255.0, blue: 0xEC / 255.0)
    private static let muted = Color(red: 0xC4 / 255.0, green: 0xBC / 255.0, blue: 0xCF / 255.0)
    private static let peach = Color(red: 1.0, green: 0xAC / 255.0, blue: 0x76 / 255.0)
    private static let aqua = Color(red: 0x69 / 255.0, green: 0xE7 / 255.0, blue: 0xD0 / 255.0)
    private static let trackBase = Color(red: 0x40 / 255.0, green: 0x39 / 255.0, blue: 0x4C / 255.0)

    private static func easeInOut(_ progress: Double) -> Double {
        let x = min(1, max(0, progress))
        var lower = 0.0
        var upper = 1.0
        for _ in 0..<16 {
            let t = (lower + upper) / 2
            let curveX = 1.26 * (1 - t) * (1 - t) * t + 1.74 * (1 - t) * t * t + t * t * t
            if curveX < x { lower = t } else { upper = t }
        }
        let t = (lower + upper) / 2
        return 3 * (1 - t) * t * t + t * t * t
    }

    private var activeColor: Color {
        switch projection.state {
        case .draw, .idle:
            guard let mw = projection.powerMilliwatts, mw != 0 else { return Self.ivory }
            return Self.peach
        case .regen:
            guard let mw = projection.powerMilliwatts, mw != 0 else { return Self.ivory }
            return Self.aqua
        case .coasting, .charging, .stoppedZero, .unknownDirection, .unavailable:
            return Self.ivory
        }
    }

    private var title: String {
        switch projection.state {
        case .draw: "Power →"
        case .coasting: "Coasting"
        case .regen: "← Regen"
        case .charging: "Charging"
        case .idle:
            (projection.powerMilliwatts ?? 0) == 0 ? "Stopped" : "Idle draw"
        case .stoppedZero: "Stopped"
        case .unknownDirection, .unavailable: "Power"
        }
    }

    private var formattedPower: (number: String, unit: String) {
        guard projection.state != .unavailable, let mw = projection.powerMilliwatts else {
            return ("—", "")
        }
        let display = RideUnits.horizonPowerFlowDisplay(milliwatts: mw)
        return (display.text, display.unitSymbol)
    }

    private var accessibilityPowerText: String {
        let formatted = formattedPower
        return formatted.unit.isEmpty ? formatted.number : "\(formatted.number) \(formatted.unit)"
    }

    private var showsStatusCaptionInsteadOfTrack: Bool {
        projection.state == .unavailable || projection.state == .unknownDirection || projection.state == .charging
    }

    private var usesLargeTextReflow: Bool {
        HorizonPortraitLayout.usesLargeTextReflow(for: dynamicTypeSize)
    }

    private var statusCaption: String {
        if projection.state == .charging {
            return "External power"
        }
        return isStale ? "Signal lost" : "Flow unavailable"
    }

    var body: some View {
        let formatted = formattedPower
        let numSize: CGFloat = usesLargeTextReflow ? largeValueSize : (compact ? 36 : 47)
        let unitSize: CGFloat = usesLargeTextReflow ? largeUnitSize : (compact ? 17 : 22)
        let labelSize: CGFloat = usesLargeTextReflow ? largeLabelSize : (compact ? 14 : 17)
        let captionSize: CGFloat = usesLargeTextReflow ? largeCaptionSize : (compact ? 12 : 14)
        let numberText = Text(formatted.number)
            .font(.system(size: numSize, weight: .semibold))
            .monospacedDigit()
            .tracking(-numSize * 0.045)
        let unitText = Text(" \(formatted.unit)")
            .font(.system(size: unitSize, weight: .medium))
            .tracking(-0.2)
        let valueText: Text =
            formatted.unit.isEmpty
            ? numberText
            : Text("\(numberText)\(unitText)")

        let instrumentLayout =
            portraitMetrics.map {
                AnyLayout(HorizonPowerFlowReferenceLayout(metrics: $0))
            } ?? AnyLayout(VStackLayout(alignment: .leading, spacing: compact ? 3 : 4))
        instrumentLayout {
            Text(title)
                .font(.system(size: labelSize, weight: .semibold))
                .tracking(-0.3)
                .foregroundStyle(activeColor)
                .lineLimit(usesLargeTextReflow ? 2 : 1)
                .minimumScaleFactor(usesLargeTextReflow ? 1 : 0.75)
                .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                .frame(height: labelRowHeight, alignment: .leading)

            Group {
                if usesLargeTextReflow {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(formatted.number)
                            .font(.system(size: numSize, weight: .semibold))
                            .monospacedDigit()
                            .tracking(-numSize * 0.045)
                            .foregroundStyle(activeColor)
                        if !formatted.unit.isEmpty {
                            Text(formatted.unit)
                                .font(.system(size: unitSize, weight: .medium))
                                .tracking(-0.2)
                                .foregroundStyle(activeColor)
                        }
                    }
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
                } else {
                    valueText
                        .foregroundStyle(activeColor)
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                        .contentTransition(.identity)
                }
            }
            .frame(height: valueRowHeight, alignment: .bottomLeading)

            if showsStatusCaptionInsteadOfTrack {
                Text(statusCaption)
                    .font(.system(size: captionSize, weight: .medium))
                    .foregroundStyle(Self.muted)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                    .frame(
                        height: usesLargeTextReflow ? ceil(captionSize * 2.4) : 18,
                        alignment: .leading
                    )
                    .padding(.top, 2)
            } else {
                TimelineView(
                    .animation(
                        minimumInterval: 1.0 / 30.0,
                        paused: reduceMotion || projection.state == .unavailable
                            || projection.normalizedMagnitudePermille == 0
                    )
                ) { timeline in
                    GeometryReader { proxy in
                        let width = max(0, proxy.size.width)
                        let center = width / 2
                        let midY = proxy.size.height / 2
                        let maxHalf = max(0, center - 2)
                        let fraction = min(1.0, Double(projection.normalizedMagnitudePermille) / 1_000.0)
                        let amount = maxHalf * CGFloat(fraction)
                        let isFlowing =
                            (projection.state == .draw || projection.state == .regen || projection.state == .idle)
                            && amount > 0
                        let tint = projection.state == .regen ? Self.aqua : Self.peach
                        let direction: CGFloat = projection.state == .regen ? -1 : 1
                        let endX = center + direction * amount

                        ZStack {
                            Capsule()
                                .fill(Self.trackBase)
                                .frame(height: 8)

                            if isFlowing {
                                Capsule()
                                    .fill(tint)
                                    .frame(width: amount, height: 8)
                                    .position(x: center + direction * amount / 2, y: midY)

                                if !reduceMotion {
                                    let phase =
                                        timeline.date.timeIntervalSinceReferenceDate
                                        .truncatingRemainder(dividingBy: 1.7) / 1.7
                                    let pulseScale = 0.05 + 0.95 * CGFloat(Self.easeInOut(phase))
                                    let pulseOpacity =
                                        phase < 0.30
                                        ? Self.easeInOut(phase / 0.30)
                                        : 1 - Self.easeInOut((phase - 0.30) / 0.70)
                                    let pulseWidth = max(2, amount * pulseScale)
                                    Capsule()
                                        .fill(Self.ivory.opacity(pulseOpacity))
                                        .frame(width: pulseWidth, height: 3)
                                        .position(x: center + direction * pulseWidth / 2, y: midY)
                                }
                            }

                            Rectangle()
                                .fill(Self.ivory)
                                .frame(width: 2, height: 18)
                                .position(x: center, y: midY)

                            if isFlowing {
                                Circle()
                                    .fill(tint.opacity(0.22))
                                    .frame(width: 24, height: 24)
                                    .position(x: endX, y: midY)
                                Circle()
                                    .fill(Self.ivory)
                                    .frame(width: 10, height: 10)
                                    .overlay(Circle().stroke(tint, lineWidth: 2))
                                    .position(x: endX, y: midY)
                            }
                        }
                    }
                }
                .frame(height: 18)
                .padding(.top, 2)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityValue(accessibilityPowerText)
    }
}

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

private struct HorizonFootpadRidgeOverlay: View {
    let vehicleKind: MobileVehicleKindDto
    let telemetry: TelemetrySnapshot?
    let now: MonotonicMilliseconds?
    var scene: MobileHorizonScenePreferencesDto = .init(season: .summer, skyTime: .sunset)

    private func projection(at nowMs: MonotonicMilliseconds) -> MobileHorizonFootpadRidgeDto {
        let footpad = telemetry?.footpad
        let contact = footpad?.contactState.map { state -> MobileFootpadContactState in
            switch state {
            case .none: .none
            case .left: .left
            case .right: .right
            case .both: .both
            }
        }
        let dto = footpad.map {
            MobileFootpadTelemetryV2Dto(
                state: $0.state,
                contactState: contact,
                adc1: $0.adc1Milliunits.map {
                    MobileFootpadAdcReadingDto(
                        milliunits: $0,
                        scaleMaxMilliunits: footpad?.adc1ScaleMaxMilliunits
                    )
                },
                adc2: $0.adc2Milliunits.map {
                    MobileFootpadAdcReadingDto(
                        milliunits: $0,
                        scaleMaxMilliunits: footpad?.adc2ScaleMaxMilliunits
                    )
                }
            )
        }
        return mobileProjectHorizonFootpadRidgeTimed(
            input: MobileHorizonFootpadRidgeInputDto(
                vehicleKind: vehicleKind,
                footpad: dto,
                contactObservedAtMs: telemetry?.footpadContactObservedAt?.rawValue,
                adc1ObservedAtMs: telemetry?.footpadAdc1ObservedAt?.rawValue,
                adc2ObservedAtMs: telemetry?.footpadAdc2ObservedAt?.rawValue,
                nowMs: nowMs.rawValue
            )
        )
    }

    private static func hasQualifiedSignal(
        value: Int32?,
        scaleMaxMilliunits: UInt16?,
        observedAt: MonotonicMilliseconds?,
        now: MonotonicMilliseconds
    ) -> Bool {
        guard value != nil, let scaleMaxMilliunits, scaleMaxMilliunits > 0 else { return false }
        return RideDisplayPolicy.telemetryIsFresh(observedAt: observedAt, now: now)
    }

    var body: some View {
        let projectionNow = now ?? .init(UInt64(ProcessInfo.processInfo.systemUptime * 1_000))
        let state = projection(at: projectionNow)
        if state.mode == .hidden {
            EmptyView()
        } else {
            let palette = RideHorizonSceneColors.resolve(scene)
            let footpad = telemetry?.footpad
            let leftChannelAvailable = Self.hasQualifiedSignal(
                value: footpad?.adc1Milliunits,
                scaleMaxMilliunits: footpad?.adc1ScaleMaxMilliunits,
                observedAt: telemetry?.footpadAdc1ObservedAt,
                now: projectionNow
            )
            let rightChannelAvailable = Self.hasQualifiedSignal(
                value: footpad?.adc2Milliunits,
                scaleMaxMilliunits: footpad?.adc2ScaleMaxMilliunits,
                observedAt: telemetry?.footpadAdc2ObservedAt,
                now: projectionNow
            )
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
                        let unknownContact = RideHorizonFootpadAccessibility.isContactUnavailable(
                            state.contactSummary)
                        for (index, path) in [left, right].enumerated() {
                            context.stroke(
                                path.applying(transform), with: .color(crest),
                                style: StrokeStyle(
                                    lineWidth: 1.5 * scaleX,
                                    dash: unknownContact ? [4 * scaleX, 6 * scaleX] : []))
                            guard state.mode == .analog else { continue }
                            let level =
                                min(
                                    1, Double(index == 0 ? state.leftGlowPermille : state.rightGlowPermille) / 1000)
                            guard level > 0 else { continue }
                            let activePath = path.trimmedPath(from: 0, to: level).applying(transform)
                            let gradStartX = index == 0 ? 0.0 : (390.0 - 183.0 * level) * scaleX
                            let gradEndX = index == 0 ? 183.0 * level * scaleX : 390.0 * scaleX
                            let glow = Gradient(
                                stops: index == 0
                                    ? [
                                        .init(
                                            color: Color(red: 0xef / 255, green: 0x60 / 255, blue: 0x3e / 255),
                                            location: 0),
                                        .init(color: palette.accent, location: 0.6),
                                        .init(color: Color(red: 1, green: 0xf5 / 255, blue: 0xcc / 255), location: 1),
                                    ]
                                    : [
                                        .init(color: Color(red: 1, green: 0xf5 / 255, blue: 0xcc / 255), location: 0),
                                        .init(color: palette.accent, location: 0.4),
                                        .init(
                                            color: Color(red: 0xef / 255, green: 0x60 / 255, blue: 0x3e / 255),
                                            location: 1),
                                    ])
                            context.drawLayer { layer in
                                layer.opacity = 0.2 + 0.55 * level
                                layer.addFilter(.blur(radius: 5 * scaleX))
                                layer.stroke(
                                    activePath,
                                    with: .linearGradient(
                                        glow,
                                        startPoint: CGPoint(x: gradStartX, y: 0),
                                        endPoint: CGPoint(x: gradEndX, y: 0)),
                                    style: StrokeStyle(lineWidth: (12 + 18 * level) * scaleX, lineCap: .round))
                            }
                            context.drawLayer { layer in
                                layer.opacity = 0.65 + 0.35 * level
                                layer.stroke(
                                    activePath,
                                    with: .linearGradient(
                                        glow,
                                        startPoint: CGPoint(x: gradStartX, y: 0),
                                        endPoint: CGPoint(x: gradEndX, y: 0)),
                                    style: StrokeStyle(lineWidth: (3 + 8 * level) * scaleX, lineCap: .round))
                            }
                            for (i, pair) in [(0.90, 10.0), (0.81, 17.0), (0.72, 24.0)].enumerated() {
                                let (ripple, offset) = pair
                                let echo = path.trimmedPath(from: 0, to: min(1, level * ripple)).applying(
                                    CGAffineTransform(translationX: 0, y: offset).concatenating(transform))
                                context.drawLayer { layer in
                                    layer.opacity = (0.8 * level) / Double(1 + i)
                                    layer.stroke(
                                        echo,
                                        with: .linearGradient(
                                            glow,
                                            startPoint: CGPoint(x: gradStartX, y: 0),
                                            endPoint: CGPoint(x: gradEndX, y: 0)),
                                        style: StrokeStyle(lineWidth: 2 * scaleX, lineCap: .round))
                                }
                            }
                        }
                        let verticalOffset = size.height - 470 * scaleY
                        let leftCenter = CGPoint(x: 35 * scaleX, y: 436 * scaleY + verticalOffset)
                        let rightCenter = CGPoint(x: 355 * scaleX, y: 436 * scaleY + verticalOffset)
                        let radius = 16 * scaleX
                        let cream = Color(red: 1, green: 0xf6 / 255.0, blue: 0xec / 255.0)
                        let leftTitle = unknownContact ? "?" : "L"
                        let rightTitle = unknownContact ? "?" : "R"
                        for (title, center, active) in [
                            (leftTitle, leftCenter, state.leftContact),
                            (rightTitle, rightCenter, state.rightContact),
                        ] {
                            let circle = Path(
                                ellipseIn: CGRect(
                                    x: center.x - radius, y: center.y - radius,
                                    width: radius * 2, height: radius * 2))
                            let markerStroke = active ? cream : RideHorizonTheme.mutedInk
                            context.fill(
                                circle,
                                with: .color(
                                    active
                                        ? cream
                                        : Color(red: 0x18 / 255, green: 0x16 / 255, blue: 0x22 / 255)))
                            context.stroke(
                                circle,
                                with: .color(markerStroke),
                                style: StrokeStyle(
                                    lineWidth: 2 * scaleX,
                                    dash: unknownContact ? [3 * scaleX, 4 * scaleX] : []))
                            let markerColor =
                                active
                                ? Color(red: 0x21 / 255, green: 0x15 / 255, blue: 0x22 / 255) : cream
                            let marker = Text(title)
                                .font(.system(size: 17 * scaleX, weight: .bold))
                                .foregroundColor(markerColor)
                            context.draw(marker, at: center)
                        }
                        let captionText = RideHorizonFootpadAccessibility.ridgeCaption(state.contactSummary)
                        let caption = Text(captionText)
                            .font(.system(size: 16 * scaleX, weight: .semibold))
                            .foregroundColor(cream)
                        let captionPoint = CGPoint(x: 195 * scaleX, y: 426 * scaleY + verticalOffset)
                        let outline = Text(captionText)
                            .font(.system(size: 16 * scaleX, weight: .semibold))
                            .foregroundColor(Color(red: 0x15 / 255, green: 0x12 / 255, blue: 0x20 / 255))
                        for offset in [
                            CGPoint(x: -2.5 * scaleX, y: 0), CGPoint(x: 2.5 * scaleX, y: 0),
                            CGPoint(x: 0, y: -2.5 * scaleY), CGPoint(x: 0, y: 2.5 * scaleY),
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

private struct HorizonChargingArcView: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let percent: Int
    let trackColor: Color
    let progressColor: Color
    @State private var animatedFraction: Double? = nil

    var body: some View {
        GeometryReader { proxy in
            let w = max(proxy.size.width, 1)
            let h = max(proxy.size.height, 1)
            let scale = min(w / 390.0, h / 185.0)
            let radius = 150.0 * scale
            let arcEndY = 123.0 * scale
            let center = CGPoint(x: w * 0.5, y: arcEndY + 38.4057 * scale)
            let startDeg = 194.8395
            let endDeg = 345.1605
            let arc = Path { path in
                let steps = 48
                for step in 0...steps {
                    let t = Double(step) / Double(steps)
                    let deg = startDeg + (endDeg - startDeg) * t
                    let rad = deg * .pi / 180.0
                    let pt = CGPoint(x: center.x + radius * cos(rad), y: center.y + radius * sin(rad))
                    if step == 0 {
                        path.move(to: pt)
                    } else {
                        path.addLine(to: pt)
                    }
                }
            }
            let targetFraction = Double(max(0, min(100, percent))) / 100.0
            let activeFraction = reduceMotion ? targetFraction : (animatedFraction ?? targetFraction)
            ZStack {
                arc.stroke(trackColor, style: StrokeStyle(lineWidth: max(2.5, 4 * scale), lineCap: .round))
                if activeFraction > 0.001 {
                    arc.trimmedPath(from: 0, to: activeFraction)
                        .stroke(progressColor, style: StrokeStyle(lineWidth: max(3, 5 * scale), lineCap: .round))
                }
            }
        }
        .onAppear {
            animatedFraction = Double(max(0, min(100, percent))) / 100.0
        }
        .onChange(of: percent) { _, newValue in
            let next = Double(max(0, min(100, newValue))) / 100.0
            if reduceMotion {
                animatedFraction = next
            } else {
                withAnimation(.easeOut(duration: 0.45)) {
                    animatedFraction = next
                }
            }
        }
    }
}

extension TelemetryPowerPresentation {
    /// FFI source for the selected signed power, or nil when no power is available.
    fileprivate var horizonPowerSource: MobileRiderPowerSourceDto? {
        switch self {
        case .calculatedPackCurrent: .calculatedPackCurrent
        case .reported: .reported
        case .calculated: .calculated
        case .estimated: .estimated
        case .unavailable: nil
        }
    }
}

@MainActor
@Observable
final class RideHorizonRestoredBannerLifecycle {
    private(set) var isVisible = false

    @ObservationIgnored private var cancelDismissal: (@MainActor () -> Void)?
    @ObservationIgnored private var generation: UInt64 = 0
    @ObservationIgnored private let scheduleDismissal:
        @MainActor (Duration, @escaping @MainActor () -> Void) -> (@MainActor () -> Void)

    init(
        scheduleDismissal:
            @escaping @MainActor (
                Duration,
                @escaping @MainActor () -> Void
            ) -> (@MainActor () -> Void) = { duration, dismiss in
                let task = Task { @MainActor in
                    do {
                        try await Task.sleep(for: duration)
                    } catch {
                        return
                    }
                    dismiss()
                }
                return { task.cancel() }
            }
    ) {
        self.scheduleDismissal = scheduleDismissal
    }

    func update(
        from previous: MobileHorizonOperatingProjectionDto?,
        to updated: MobileHorizonOperatingProjectionDto?
    ) {
        if updated?.isMissing == true {
            hide()
            return
        }

        guard updated?.isRestoredTransition == true,
            previous?.isRestoredTransition != true
        else {
            return
        }

        generation &+= 1
        let activeGeneration = generation
        cancelDismissal?()
        isVisible = true
        cancelDismissal = scheduleDismissal(.seconds(2.5)) { [weak self] in
            guard let self, self.generation == activeGeneration else { return }
            self.cancelDismissal = nil
            self.isVisible = false
        }
    }

    func stop() {
        hide()
    }

    private func hide() {
        generation &+= 1
        cancelDismissal?()
        cancelDismissal = nil
        isVisible = false
    }
}

public struct RideHorizonCockpitView<TopBar: View, Footer: View>: View {
    @Environment(\.verticalSizeClass) private var verticalSizeClass
    @Environment(\.musicCompactPlayerFrame) private var musicCompactPlayerFrame
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.horizonHostOwnsWarningEdge) private var hostOwnsWarningEdge
    @ScaledMetric(relativeTo: .body) private var horizonInstrumentLabelSize: CGFloat = 16
    @ScaledMetric(relativeTo: .largeTitle) private var horizonInstrumentValueSize: CGFloat = 51
    @ScaledMetric(relativeTo: .title) private var horizonInstrumentUnitSize: CGFloat = 18
    @ScaledMetric(relativeTo: .body) private var horizonInstrumentCaptionSize: CGFloat = 14
    @ScaledMetric(relativeTo: .body) private var horizonMetricLabelSize: CGFloat = 15
    @ScaledMetric(relativeTo: .title) private var horizonMetricValueSize: CGFloat = 28
    @ScaledMetric(relativeTo: .body) private var horizonMetricUnitSize: CGFloat = 14

    let heroSpeed: RideCockpitHeroSpeed
    let vehicleKind: MobileVehicleKindDto
    let rideLayoutProjection: MobileHorizonRideLayoutProjectionDto?
    let vehicleContext: String?
    let speedActionTitle: String?
    let onSpeedAction: (() -> Void)?
    let powerMilliwatts: Int64?
    let telemetry: TelemetrySnapshot?
    let now: MonotonicMilliseconds?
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
    let useMetricUnits: Bool
    let footpad: FootpadTelemetry?
    let scenePreferences: MobileHorizonScenePreferencesDto
    let efficiencyProjection: MobileRideEfficiencyProjectionDto?
    let rangeLearningEligible: Bool
    let showsFootpads: Bool
    let operatingProjection: MobileHorizonOperatingProjectionDto?
    let chargePowerWattsText: String?
    let tilesAccessibilityIdentifier: String?
    let sessionStripAccessibilityIdentifier: String?
    let onOpenReadings: (() -> Void)?
    let topBar: TopBar
    let footer: Footer
    let hasFooter: Bool
    @State private var restoredBannerLifecycle = RideHorizonRestoredBannerLifecycle()

    private static var horizonIvory: Color { Color(red: 1.0, green: 0xF6 / 255.0, blue: 0xEC / 255.0) }
    private static var horizonMuted: Color { Color(red: 0xC4 / 255.0, green: 0xBC / 255.0, blue: 0xCF / 255.0) }
    private static var horizonHairline: Color { Color(red: 0x40 / 255.0, green: 0x39 / 255.0, blue: 0x4C / 255.0) }
    private static var contextPillFill: Color {
        Color(red: 0x19 / 255.0, green: 0x15 / 255.0, blue: 0x24 / 255.0).opacity(0.88)
    }

    private var usesLargeTextReflow: Bool {
        HorizonPortraitLayout.usesLargeTextReflow(for: dynamicTypeSize)
    }

    public init(
        heroSpeed: RideCockpitHeroSpeed,
        vehicleKind: MobileVehicleKindDto = .unknown,
        rideLayoutProjection: MobileHorizonRideLayoutProjectionDto? = nil,
        vehicleContext: String? = nil,
        speedActionTitle: String? = nil,
        onSpeedAction: (() -> Void)? = nil,
        powerMilliwatts: Int64? = nil,
        telemetry: TelemetrySnapshot? = nil,
        now: MonotonicMilliseconds? = nil,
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
        useMetricUnits: Bool = false,
        footpad: FootpadTelemetry? = nil,
        showsFootpads: Bool = false,
        operatingProjection: MobileHorizonOperatingProjectionDto? = nil,
        chargePowerWattsText: String? = nil,
        tilesAccessibilityIdentifier: String? = nil,
        sessionStripAccessibilityIdentifier: String? = nil,
        onOpenReadings: (() -> Void)? = nil,
        @ViewBuilder topBar: () -> TopBar,
        @ViewBuilder footer: () -> Footer
    ) {
        self.heroSpeed = heroSpeed
        self.vehicleKind = vehicleKind
        self.rideLayoutProjection = rideLayoutProjection
        self.vehicleContext = vehicleContext
        self.speedActionTitle = speedActionTitle
        self.onSpeedAction = onSpeedAction
        self.powerMilliwatts = powerMilliwatts
        self.telemetry = telemetry
        self.now = now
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
        self.useMetricUnits = useMetricUnits
        self.footpad = footpad
        self.showsFootpads = showsFootpads
        self.operatingProjection = operatingProjection
        self.chargePowerWattsText = chargePowerWattsText
        self.tilesAccessibilityIdentifier = tilesAccessibilityIdentifier
        self.sessionStripAccessibilityIdentifier = sessionStripAccessibilityIdentifier
        self.onOpenReadings = onOpenReadings
        self.topBar = topBar()
        self.footer = footer()
        self.hasFooter = Footer.self != EmptyView.self
    }

    var rideLayout: MobileHorizonRideLayoutProjectionDto {
        rideLayoutProjection
            ?? mobileResolveHorizonRideLayout(
                input: MobileHorizonRideLayoutInputDto(
                    connectionGeneration: 0,
                    vehicleKind: vehicleKind,
                    isRefloatPackage: false,
                    speedAvailable: !heroSpeed.isUnavailableOrStale,
                    batteryAvailable: batteryPercent != nil,
                    headroomAvailable: projection.latestHeadroomPermille != nil && !projection.isStale,
                    powerAvailable: powerMilliwatts != nil || telemetry?.powerPresentation.power != nil,
                    footpadAvailable: footpad != nil
                )
            )
    }

    var rideMode: MobileHorizonRideModeDto {
        rideLayout.mode
    }

    var isOperatingMissing: Bool {
        operatingProjection?.isMissing ?? false
    }

    /// Common session/telemetry freshness, decoupled from headroom trace staleness so a stale
    /// headroom trace never erases fresh battery, charging, or Drive power readings.
    var commonStale: Bool {
        isStale || isOperatingMissing
    }

    /// Headroom trace freshness, scoped to Balance headroom readouts and presentation-derived severity.
    var headroomStale: Bool {
        commonStale || projection.isStale
    }

    var activeBatteryPercent: Int? {
        commonStale || !rideLayout.batteryAvailable ? nil : batteryPercent.map { max(0, min(100, $0)) }
    }

    var activePowerMilliwatts: Int64? {
        commonStale || !rideLayout.showsPowerFlow || !rideLayout.powerAvailable ? nil : powerMilliwatts
    }

    /// Typed input for Rust's signed power-flow projection.
    ///
    /// With `telemetry` and `now` the projection owns source selection, per-signal freshness,
    /// flow direction, unit and scale. Scalar-only callers keep the numeric power reading,
    /// treated as reported at the current monotonic time, but withhold direction until physical
    /// battery current is supplied.
    func powerFlowInput(activeCharging: Bool) -> MobileHorizonPowerFlowInputDto {
        let resolvedNow = now ?? telemetry?.at ?? MonotonicMilliseconds(0)
        guard let telemetry else {
            let hasPower = activePowerMilliwatts != nil
            return MobileHorizonPowerFlowInputDto(
                powerMilliwatts: activePowerMilliwatts,
                powerSource: hasPower ? .reported : nil,
                powerDomain: .unknown,
                powerObservedAtMs: hasPower ? resolvedNow.rawValue : nil,
                reportedPowerFallbackMilliwatts: nil,
                reportedPowerFallbackObservedAtMs: nil,
                batteryCurrent: nil,
                batteryCurrentObservedAtMs: nil,
                voltageObservedAtMs: nil,
                operatingState: activeCharging ? .charging : .unknown,
                speedMmPerS: commonStale ? nil : speedMmPerS,
                speedObservedAtMs: nil,
                nowMs: resolvedNow.rawValue
            )
        }
        let presentation = telemetry.powerPresentation
        let isLive = !commonStale && rideLayout.showsPowerFlow
        let telemetrySpeed = telemetry.speed.map { $0.value.magnitude }
        return MobileHorizonPowerFlowInputDto(
            powerMilliwatts: isLive ? presentation.power?.value : nil,
            powerSource: isLive ? presentation.horizonPowerSource : nil,
            powerDomain: telemetry.powerDomain,
            powerObservedAtMs: isLive ? telemetry.powerObservedAt?.rawValue : nil,
            reportedPowerFallbackMilliwatts: isLive && telemetry.powerDomain == .batteryPack
                ? telemetry.reportedPowerFallback?.value : nil,
            reportedPowerFallbackObservedAtMs: isLive
                && telemetry.powerDomain == .batteryPack
                ? telemetry.reportedPowerFallbackObservedAt?.rawValue : nil,
            batteryCurrent: isLive ? telemetry.batteryCurrent : nil,
            batteryCurrentObservedAtMs: isLive ? telemetry.batteryCurrentObservedAt?.rawValue : nil,
            voltageObservedAtMs: isLive ? telemetry.voltageObservedAt?.rawValue : nil,
            operatingState: activeCharging ? .charging : telemetry.operatingState,
            speedMmPerS: isLive ? (telemetrySpeed ?? speedMmPerS) : nil,
            speedObservedAtMs: isLive && telemetrySpeed != nil ? telemetry.speedObservedAt?.rawValue : nil,
            nowMs: resolvedNow.rawValue
        )
    }

    var activeHeadroomPermille: Int? {
        guard rideLayout.allowsHeadroomWarnings, rideLayout.headroomAvailable, !headroomStale else { return nil }
        return projection.latestHeadroomPermille.map(Int.init)
    }

    static func resolveStatusState(
        mode: MobileHorizonRideModeDto,
        commonStale: Bool,
        headroomStale: Bool,
        warningTitle: String?,
        headroomPermille: Int?,
        trend: MobileHeadroomTrendDto,
        alarmThresholdPermille: UInt16
    ) -> RideHorizonStatusState {
        // Gate presentation-derived headroom severity, trend, and guidance strictly on Balance.
        // Explicit faults, configured user alarms, and common staleness remain active in all modes.
        let usesHeadroom = mode == .balance && !headroomStale
        return RideHorizonStatusState.resolve(
            isStale: commonStale,
            warningTitle: warningTitle,
            headroomPermille: usesHeadroom ? headroomPermille : nil,
            trend: usesHeadroom ? trend : .unavailable,
            alarmThresholdPermille: alarmThresholdPermille
        )
    }

    var statusState: RideHorizonStatusState {
        Self.resolveStatusState(
            mode: rideMode,
            commonStale: commonStale,
            headroomStale: headroomStale,
            warningTitle: warningTitle,
            headroomPermille: activeHeadroomPermille,
            trend: projection.trend,
            alarmThresholdPermille: projection.alarmThresholdPermille
        )
    }

    var headroomState: RideHorizonStatusState {
        RideHorizonStatusState.resolve(
            isStale: headroomStale,
            warningTitle: nil,
            headroomPermille: activeHeadroomPermille,
            trend: headroomStale ? .unavailable : projection.trend,
            alarmThresholdPermille: projection.alarmThresholdPermille
        )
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
                || geometry.size.width > geometry.size.height * 1.15

            ZStack(alignment: .top) {
                if landscape {
                    landscapeBody(visibleHeight: visibleHeight, width: geometry.size.width)
                } else {
                    portraitBody(
                        visibleHeight: visibleHeight,
                        width: geometry.size.width,
                        topSafeAreaInset: geometry.safeAreaInsets.top
                    )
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
        .onChange(of: operatingProjection) { previous, updated in
            restoredBannerLifecycle.update(from: previous, to: updated)
        }
        .onDisappear {
            restoredBannerLifecycle.stop()
        }
    }

    private var isChargePanelActive: Bool {
        rideMode != .unavailable && operatingProjection?.usesChargePanel == true && !commonStale
    }

    @ViewBuilder
    private func portraitBody(
        visibleHeight: CGFloat,
        width: CGFloat,
        topSafeAreaInset: CGFloat
    ) -> some View {
        let layout = HorizonPortraitLayout(visibleHeight: visibleHeight, dynamicTypeSize: dynamicTypeSize)
        let compact = layout.compact
        let metrics = layout.portraitMetrics(width: width, visibleHeight: visibleHeight)
        let speedPointSize: CGFloat =
            dynamicTypeSize.isAccessibilitySize
            ? 56
            : (139 * metrics.heroScale)

        let content = VStack(spacing: 0) {
            scenicHeaderSection(
                scenicHeight: metrics.scenicHeight,
                speedPointSize: speedPointSize,
                compact: compact,
                includesTopBar: true,
                topSafeAreaInset: topSafeAreaInset,
                portraitMetrics: layout.usesLargeTextReflow || metrics.scenicHeight < 290 ? nil : metrics
            )

            if layout.usesLargeTextReflow {
                VStack(alignment: .leading, spacing: 0) {
                    primaryInstrumentPair(compact: compact)

                    Rectangle()
                        .fill(Self.horizonHairline)
                        .frame(height: 1)
                        .accessibilityHidden(true)
                        .padding(.top, compact ? 10 : 20)

                    secondaryMetricsRow(compact: compact)
                        .padding(.top, compact ? 10 : 16)

                    if hasFooter {
                        footer
                    }
                }
                .padding(.horizontal, 24)
                .padding(.top, compact ? 8 : 14)
                .padding(.bottom, compact ? 8 : 10)
            } else {
                portraitLowerPanel(metrics: metrics, compact: compact)

                if hasFooter {
                    footer
                        .padding(.horizontal, metrics.x(24))
                }
            }
        }
        .frame(width: width, alignment: .top)

        if layout.usesLargeTextReflow {
            ScrollView(.vertical, showsIndicators: false) {
                content
            }
            .frame(width: width, height: visibleHeight, alignment: .top)
            .accessibilityIdentifier("ride.horizon.large-text-scroll")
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

        let metricsColumn = VStack(alignment: .leading, spacing: 10) {
            primaryInstrumentPair(compact: true)

            Rectangle()
                .fill(Self.horizonHairline)
                .frame(height: 1)
                .accessibilityHidden(true)

            secondaryMetricsRow(compact: true)

            if hasFooter {
                footer
            }
        }
        .padding(.top, 8)
        .padding(.trailing, 16)
        .padding(.bottom, 12)

        return HStack(alignment: .top, spacing: 18) {
            scenicHeaderSection(
                scenicHeight: scenicHeight,
                speedPointSize: speedPointSize,
                compact: true,
                includesTopBar: true
            )
            .frame(width: scenicWidth, height: scenicHeight)
            .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))

            if dynamicTypeSize.isAccessibilitySize || hasFooter {
                ScrollView(.vertical, showsIndicators: false) {
                    metricsColumn
                }
                .frame(maxWidth: .infinity, maxHeight: visibleHeight, alignment: .top)
            } else {
                metricsColumn
                    .frame(maxWidth: .infinity, maxHeight: visibleHeight, alignment: .top)
            }
        }
        .frame(width: width, height: visibleHeight, alignment: .top)
    }

    private func scenicHeaderSection(
        scenicHeight: CGFloat,
        speedPointSize: CGFloat,
        compact: Bool,
        includesTopBar: Bool,
        topSafeAreaInset: CGFloat = 0,
        portraitMetrics: HorizonPortraitLayout.PortraitMetrics? = nil
    ) -> some View {
        let bannerTop = (scenicHeight * (244.0 / 470.0)).rounded()
        let activeChargingHero = (operatingProjection?.usesChargeHero ?? isCharging) && !commonStale
        let isMoving = operatingProjection?.isMoving ?? (!isCharging && (speedMmPerS ?? 0) > 0)
        let badgeScale = portraitMetrics?.heroScale ?? 1.0
        let badgeMinHeight: CGFloat = portraitMetrics.map { max(26, 34 * $0.scenicScaleY) } ?? (compact ? 30 : 34)
        let badgeMinWidth: CGFloat = portraitMetrics.map { 122 * $0.widthScale } ?? (compact ? 104 : 122)
        let badgeMaxWidth: CGFloat =
            portraitMetrics.map { min(358 * $0.widthScale, max(122, $0.width - 32)) } ?? 358
        return ZStack(alignment: .top) {
            HorizonFootpadRidgeOverlay(
                vehicleKind: vehicleKind,
                telemetry: commonStale ? nil : telemetry,
                now: now,
                scene: scenePreferences
            )
            .frame(height: scenicHeight)

            if let portraitMetrics {
                if includesTopBar {
                    topBar
                        .padding(.top, compact ? max(4, portraitMetrics.scenicY(15)) : portraitMetrics.scenicY(15))
                }

                if activeChargingHero {
                    chargingHeroReferenceReadout(metrics: portraitMetrics)
                } else {
                    speedHeroReferenceReadout(metrics: portraitMetrics)
                }
            } else {
                VStack(spacing: 0) {
                    if includesTopBar {
                        topBar
                            .padding(.top, compact ? 2 : 6)
                    }

                    Spacer(minLength: 0)

                    if activeChargingHero {
                        chargingHeroReadout(compact: compact)
                    } else {
                        speedHeroReadout(pointSize: speedPointSize, compact: compact)
                    }

                    Spacer(minLength: 0)
                }
                .frame(height: max(120, bannerTop - (compact ? 4 : 6)), alignment: .top)
            }

            VStack(spacing: 8) {
                if !isOperatingMissing {
                    if let banner = statusState.bannerSpec {
                        RideHorizonStatusBanner(
                            text: banner.text,
                            fill: banner.fill,
                            compact: compact
                        )
                        .frame(maxWidth: badgeMaxWidth)
                        .accessibilityIdentifier(banner.identifier)
                    } else if restoredBannerLifecycle.isVisible {
                        Text("Signal restored")
                            .font(.system(size: max(12, 16 * badgeScale), weight: .semibold))
                            .tracking(-0.3 * badgeScale)
                            .foregroundStyle(Self.horizonIvory)
                            .padding(.horizontal, 16 * badgeScale)
                            .frame(minWidth: badgeMinWidth, minHeight: badgeMinHeight)
                            .fixedSize(horizontal: true, vertical: false)
                            .background(Self.contextPillFill, in: Capsule())
                            .frame(maxWidth: badgeMaxWidth)
                            .lineLimit(1)
                            .minimumScaleFactor(0.8)
                            .accessibilityIdentifier("ride.horizon.restored")
                    } else if rideMode != .unavailable,
                        let vehicleContext,
                        !vehicleContext.isEmpty,
                        !commonStale
                    {
                        Text(vehicleContext)
                            .font(.system(size: max(12, 16 * badgeScale), weight: .semibold))
                            .tracking(-0.3 * badgeScale)
                            .foregroundStyle(Self.horizonIvory)
                            .padding(.horizontal, 16 * badgeScale)
                            .frame(minWidth: badgeMinWidth, minHeight: badgeMinHeight)
                            .fixedSize(horizontal: true, vertical: false)
                            .background(Self.contextPillFill, in: Capsule())
                            .frame(maxWidth: badgeMaxWidth)
                            .lineLimit(1)
                            .minimumScaleFactor(0.8)
                    }

                    if rideMode != .unavailable, let speedActionTitle, let onSpeedAction {
                        Button(speedActionTitle, action: onSpeedAction)
                            .font(.system(size: compact ? 12 : 13, weight: .semibold))
                            .foregroundStyle(Self.horizonIvory)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 6)
                            .background(RideHorizonTheme.elevatedSurface.opacity(0.92), in: Capsule())
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("vesc.drivetrain.open")
                    }
                }
            }
            .padding(.horizontal, portraitMetrics == nil ? 16 : 0)
            .padding(.top, bannerTop)
        }
        .frame(height: scenicHeight, alignment: .top)
        .clipped()
        .background(alignment: .top) {
            ZStack {
                RideHorizonBackdrop(
                    isStale: commonStale,
                    scene: scenePreferences,
                    isMoving: isMoving,
                    isCharging: activeChargingHero,
                    chargeProgressPercent: batteryPercent,
                    chargeSparkActive: operatingProjection?.chargeSparkActive ?? activeChargingHero,
                    isRestoringColor: operatingProjection?.isRestoredTransition ?? false
                )
                RideHorizonWarningWashOverlay(
                    alert: isOperatingMissing ? .none : statusState.visualAlert,
                    includeBottomFade: false
                )
            }
            .frame(height: scenicHeight + topSafeAreaInset)
            .clipped()
            .offset(y: -topSafeAreaInset)
        }
    }

    private func speedHeroReferenceReadout(metrics: HorizonPortraitLayout.PortraitMetrics) -> some View {
        let heroInk = RideHorizonSceneColors.resolve(scenePreferences).ink
        let statusLabel = operatingProjection.flatMap { $0.displayText.isEmpty ? nil : $0.displayText }
        let subtitleText: String =
            if isOperatingMissing {
                statusLabel ?? ""
            } else if let statusLabel {
                "\(heroSpeed.unitText)  ·  \(statusLabel)"
            } else {
                heroSpeed.unitText
            }
        let speedValue =
            (isOperatingMissing || heroSpeed.isUnavailableOrStale || heroSpeed.valueText == "--")
            ? "—"
            : heroSpeed.valueText
        let speedSize = 139 * metrics.heroScale
        let subtitleSize = (statusLabel == nil ? 23 : 21) * metrics.heroScale

        return ZStack(alignment: .topLeading) {
            HorizonBaselineLayout(
                anchorX: metrics.x(190),
                baselineY: metrics.scenicY(191),
                horizontal: .center,
                maxWidth: max(0, metrics.width - 24)
            ) {
                Text(speedValue)
                    .font(.system(size: speedSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-9 * metrics.heroScale)
                    .foregroundStyle(heroInk)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .allowsTightening(true)
                    .contentTransition(.identity)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(195),
                baselineY: metrics.scenicY(223),
                horizontal: .center,
                maxWidth: max(0, metrics.width - 32)
            ) {
                Text(subtitleText)
                    .font(.system(size: subtitleSize, weight: .semibold))
                    .tracking(-0.3 * metrics.heroScale)
                    .foregroundStyle(heroInk)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }
        }
        .frame(width: metrics.width, height: metrics.scenicHeight, alignment: .topLeading)
        .transaction { $0.animation = nil }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(heroSpeed.captionText)
        .accessibilityValue(heroSpeed.accessibilityValue)
        .accessibilityIdentifier("ride.hero.speed")
    }

    private func chargingHeroReferenceReadout(metrics: HorizonPortraitLayout.PortraitMetrics) -> some View {
        let palette = RideHorizonSceneColors.resolve(scenePreferences, isStale: commonStale)
        let heroInk = palette.ink
        let arcColor =
            palette.isDay
            ? Color(red: 0x07 / 255.0, green: 0x59 / 255.0, blue: 0x58 / 255.0)
            : Color(red: 0x86 / 255.0, green: 0xFF / 255.0, blue: 0xE1 / 255.0)
        let percent = batteryPercent.map { max(0, min(100, $0)) }
        let percentAccessibility = percent.map { "\($0)%" } ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let title = operatingProjection?.displayText ?? (percent == 100 ? "Battery full" : "Charging")
        let baseValueSize: CGFloat = percent == 100 ? 90 : 102
        let valueSize = baseValueSize * metrics.heroScale
        let unitSize = (baseValueSize * 0.48).rounded() * metrics.heroScale
        let arcScale = min(metrics.widthScale, metrics.scenicScaleY)
        let arcTop = metrics.scenicY(188) - 123.0 * arcScale

        let readoutText: Text =
            if let percent {
                Text(
                    "\(Text("\(percent)").font(.system(size: valueSize, weight: .semibold)).monospacedDigit().tracking(-valueSize * 0.045))\(Text(" %").font(.system(size: unitSize, weight: .medium)).tracking(-0.2 * metrics.heroScale))"
                )
            } else {
                Text(RideCockpitTelemetryFormatter.unavailablePlaceholder)
                    .font(.system(size: valueSize, weight: .semibold))
                    .tracking(-valueSize * 0.045)
            }

        return ZStack(alignment: .topLeading) {
            HorizonChargingArcView(
                percent: percent ?? 0,
                trackColor: heroInk.opacity(0.19),
                progressColor: arcColor
            )
            .frame(width: metrics.width, height: 185 * metrics.scenicScaleY)
            .offset(y: arcTop)
            .accessibilityHidden(true)

            HorizonBaselineLayout(
                anchorX: metrics.x(195),
                baselineY: metrics.scenicY(181),
                horizontal: .center,
                maxWidth: max(0, metrics.width - 64)
            ) {
                readoutText
                    .foregroundStyle(heroInk)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .contentTransition(.identity)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(195),
                baselineY: metrics.scenicY(222),
                horizontal: .center,
                maxWidth: max(0, metrics.width - 64)
            ) {
                Text(title)
                    .font(.system(size: 23 * metrics.heroScale, weight: .semibold))
                    .tracking(-0.3 * metrics.heroScale)
                    .foregroundStyle(heroInk)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }
        }
        .frame(width: metrics.width, height: metrics.scenicHeight, alignment: .topLeading)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(title)
        .accessibilityValue(percentAccessibility)
        .accessibilityIdentifier("ride.hero.speed")
    }

    private func portraitLowerPanel(metrics: HorizonPortraitLayout.PortraitMetrics, compact: Bool) -> some View {
        let panelHeight =
            hasFooter
            ? min(metrics.lowerHeight, 236 * metrics.lowerScaleY)
            : max(0, metrics.lowerHeight)

        return ZStack(alignment: .topLeading) {
            portraitPrimaryInstruments(metrics: metrics, compact: compact)

            Rectangle()
                .fill(Self.horizonHairline)
                .frame(width: metrics.x(342), height: 1)
                .offset(x: metrics.x(24), y: metrics.lowerY(609))
                .accessibilityHidden(true)

            portraitSummaryRow(metrics: metrics, panelHeight: panelHeight)
        }
        .frame(width: metrics.width, height: panelHeight, alignment: .topLeading)
    }

    private func portraitPrimaryInstruments(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        compact: Bool
    ) -> some View {
        let leftColumnWidth = metrics.x(190)
        let rightColumnX = metrics.x(200)
        let rightColumnWidth = metrics.x(190)
        let columnHeight = max(0, metrics.lowerY(600))

        return ZStack(alignment: .topLeading) {
            Group {
                if rideMode == .unavailable {
                    portraitUnavailableLeadingColumn(metrics: metrics, height: columnHeight)
                } else if isChargePanelActive {
                    portraitChargeLeadingColumn(metrics: metrics, height: columnHeight)
                } else if isOperatingMissing {
                    portraitMissingLeadingColumn(metrics: metrics, height: columnHeight)
                } else {
                    switch rideMode {
                    case .balance:
                        portraitHeadroomLeadingColumn(metrics: metrics, height: columnHeight)
                    case .drive:
                        portraitPowerFlowLeadingColumn(metrics: metrics, compact: compact)
                    case .unavailable:
                        EmptyView()
                    }
                }
            }
            .frame(width: leftColumnWidth, height: columnHeight, alignment: .topLeading)

            Group {
                if isChargePanelActive && operatingProjection?.label != .chargingStopped {
                    portraitChargeTrailingColumn(metrics: metrics, height: columnHeight)
                } else {
                    portraitBatteryTrailingColumn(
                        metrics: metrics,
                        height: columnHeight,
                        isMissing: isOperatingMissing
                    )
                }
            }
            .frame(width: rightColumnWidth, height: columnHeight, alignment: .topLeading)
            .offset(x: rightColumnX)
        }
        .frame(width: metrics.width, height: columnHeight, alignment: .topLeading)
    }

    private func portraitHeadroomLeadingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        height: CGFloat
    ) -> some View {
        let headroomPercentText =
            activeHeadroomPermille.map { RideUnits.permillePercentText($0) + "%" }
            ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let s = metrics.lowerFontScale
        let valueSize = 51 * s
        let content = ZStack(alignment: .topLeading) {
            HorizonBaselineLayout(
                anchorX: metrics.x(24),
                baselineY: metrics.lowerY(493),
                horizontal: .leading,
                maxWidth: metrics.x(150)
            ) {
                Text(headroomLabel)
                    .font(.system(size: 16 * s, weight: .medium))
                    .tracking(-0.3 * s)
                    .foregroundStyle(Self.horizonMuted)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(23),
                baselineY: metrics.lowerY(550),
                horizontal: .leading,
                maxWidth: metrics.x(152)
            ) {
                Text(headroomPercentText)
                    .font(.system(size: valueSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-valueSize * 0.045)
                    .foregroundStyle(headroomState.headroomColor)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .contentTransition(.identity)
            }

            RideHorizonHeadroomTrack(
                headroomPermille: activeHeadroomPermille,
                alarmThresholdPermille: projection.alarmThresholdPermille,
                fillColor: headroomState.headroomColor
            )
            .frame(width: metrics.x(150), height: 18)
            .offset(x: metrics.x(24), y: metrics.lowerY(577) - 9)
        }
        .frame(width: metrics.x(190), height: height, alignment: .topLeading)
        .contentShape(Rectangle())
        .transaction { $0.animation = nil }

        return Group {
            if let onOpenReadings {
                Button(action: onOpenReadings) {
                    content
                }
                .buttonStyle(.plain)
                .accessibilityElement(children: .ignore)
                .accessibilityAddTraits(.isButton)
                .accessibilityLabel(headroomLabel)
                .accessibilityValue(headroomAccessibilityValue)
                .accessibilityHint(pevLocalizedText("ride.readings.open"))
                .accessibilityIdentifier(headroomAccessibilityIdentifier)
            } else {
                content
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(headroomLabel)
                    .accessibilityValue(headroomAccessibilityValue)
                    .accessibilityIdentifier(headroomAccessibilityIdentifier)
            }
        }
    }

    private func portraitPowerFlowLeadingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        compact: Bool
    ) -> some View {
        let activeCharging = (operatingProjection?.usesChargeHero ?? isCharging) && !commonStale
        let labelRowHeight = instrumentLabelRowHeight(compact: compact)
        let valueRowHeight = instrumentValueRowHeight(compact: compact, includesUnit: true)
        let powerColumn = HorizonPowerFlowInstrument(
            projection: mobileProjectHorizonPowerFlow(
                input: powerFlowInput(activeCharging: activeCharging)
            ),
            isStale: commonStale,
            compact: compact,
            labelRowHeight: labelRowHeight,
            valueRowHeight: valueRowHeight,
            portraitMetrics: metrics
        )
        .frame(width: metrics.x(166), alignment: .leading)
        .padding(.leading, metrics.x(24))
        .frame(height: max(0, metrics.lowerY(600)), alignment: .topLeading)
        .contentShape(Rectangle())

        return Group {
            if let onOpenReadings {
                Button(action: onOpenReadings) {
                    powerColumn
                }
                .buttonStyle(.plain)
                .accessibilityHint(pevLocalizedText("ride.readings.open"))
            } else {
                powerColumn
            }
        }
    }

    private func portraitMissingLeadingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        height: CGFloat
    ) -> some View {
        let s = metrics.lowerFontScale
        let valueSize = 45 * s
        let labelText = rideMode == .balance ? headroomLabel : "Power"
        let identifier = rideMode == .balance ? headroomAccessibilityIdentifier : "ride.horizon.power"
        let accessibilityValue =
            rideMode == .balance ? headroomAccessibilityValue : pevLocalizedText("metric.availability.unavailable")

        let content = ZStack(alignment: .topLeading) {
            HorizonBaselineLayout(
                anchorX: metrics.x(24),
                baselineY: metrics.lowerY(493),
                horizontal: .leading,
                maxWidth: metrics.x(150)
            ) {
                Text(labelText)
                    .font(.system(size: 16 * s, weight: .medium))
                    .tracking(-0.3 * s)
                    .foregroundStyle(Self.horizonMuted)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(23),
                baselineY: metrics.lowerY(550),
                horizontal: .leading,
                maxWidth: metrics.x(152)
            ) {
                Text(RideCockpitTelemetryFormatter.unavailablePlaceholder)
                    .font(.system(size: valueSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-valueSize * 0.045)
                    .foregroundStyle(Self.horizonIvory)
                    .lineLimit(1)
            }

            RideHorizonBatteryTrack(batteryPercent: nil)
                .frame(width: metrics.x(150), height: 18)
                .offset(x: metrics.x(24), y: metrics.lowerY(577) - 9)
        }
        .frame(width: metrics.x(190), height: height, alignment: .topLeading)
        .contentShape(Rectangle())

        return Group {
            if let onOpenReadings {
                Button(action: onOpenReadings) {
                    content
                }
                .buttonStyle(.plain)
                .accessibilityElement(children: .ignore)
                .accessibilityAddTraits(.isButton)
                .accessibilityLabel(labelText)
                .accessibilityValue(accessibilityValue)
                .accessibilityHint(pevLocalizedText("ride.readings.open"))
                .accessibilityIdentifier(identifier)
            } else {
                content
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(labelText)
                    .accessibilityValue(accessibilityValue)
                    .accessibilityIdentifier(identifier)
            }
        }
    }

    private func portraitUnavailableLeadingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        height: CGFloat
    ) -> some View {
        let s = metrics.lowerFontScale
        return ZStack(alignment: .topLeading) {
            HorizonBaselineLayout(
                anchorX: metrics.x(24),
                baselineY: metrics.lowerY(493),
                horizontal: .leading,
                maxWidth: metrics.x(166)
            ) {
                Text(pevLocalizedText("ride.horizon.controls"))
                    .font(.system(size: 16 * s, weight: .medium))
                    .tracking(-0.3 * s)
                    .foregroundStyle(Self.horizonMuted)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(24),
                baselineY: metrics.lowerY(542),
                horizontal: .leading,
                maxWidth: metrics.x(166)
            ) {
                Text(pevLocalizedText("ride.horizon.unavailable"))
                    .font(.system(size: 24 * s, weight: .semibold))
                    .tracking(-0.3 * s)
                    .foregroundStyle(Self.horizonIvory)
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(24),
                baselineY: metrics.lowerY(568),
                horizontal: .leading,
                maxWidth: metrics.x(172)
            ) {
                Text(pevLocalizedText("ride.horizon.vehicle_type_not_confirmed"))
                    .font(.system(size: 14 * s, weight: .medium))
                    .tracking(-0.3 * s)
                    .foregroundStyle(Self.horizonMuted)
                    .lineLimit(2)
                    .minimumScaleFactor(0.75)
            }
        }
        .frame(width: metrics.x(190), height: height, alignment: .topLeading)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("ride.horizon.pending_vehicle")
    }

    private func portraitChargeLeadingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        height: CGFloat
    ) -> some View {
        let s = metrics.lowerFontScale
        let valueSize = 47 * s
        let unitSize = (47 * 0.48).rounded() * s
        let activePackVoltageText = commonStale ? nil : packVoltageText
        let voltageNumber = activePackVoltageText ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let valueText: Text =
            if activePackVoltageText != nil {
                Text(
                    "\(Text(voltageNumber).font(.system(size: valueSize, weight: .semibold)).monospacedDigit().tracking(-valueSize * 0.045))\(Text(" \(RideUnits.voltageUnit)").font(.system(size: unitSize, weight: .medium)).tracking(-0.2 * s))"
                )
            } else {
                Text(voltageNumber)
                    .font(.system(size: valueSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-valueSize * 0.045)
            }

        return ZStack(alignment: .topLeading) {
            HorizonBaselineLayout(
                anchorX: metrics.x(24),
                baselineY: metrics.lowerY(493),
                horizontal: .leading,
                maxWidth: metrics.x(166)
            ) {
                Text("Pack voltage")
                    .font(.system(size: 16 * s, weight: .medium))
                    .tracking(-0.3 * s)
                    .foregroundStyle(Self.horizonMuted)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(23),
                baselineY: metrics.lowerY(550),
                horizontal: .leading,
                maxWidth: metrics.x(168)
            ) {
                valueText
                    .foregroundStyle(Self.horizonIvory)
                    .lineLimit(1)
                    .minimumScaleFactor(0.65)
            }
        }
        .frame(width: metrics.x(190), height: height, alignment: .topLeading)
        .accessibilityElement(children: .combine)
    }

    private func portraitChargeTrailingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        height: CGFloat
    ) -> some View {
        let s = metrics.lowerFontScale
        let valueSize = 47 * s
        let unitSize = (47 * 0.48).rounded() * s
        let activeChargePowerWattsText = commonStale ? nil : chargePowerWattsText
        let parts: (value: String, unit: String?) = {
            let text = activeChargePowerWattsText ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
            let pieces = text.split(separator: " ", maxSplits: 1).map { String($0) }
            return (pieces.first ?? text, pieces.count > 1 ? pieces[1] : nil)
        }()
        let valueText: Text =
            if let unit = parts.unit {
                Text(
                    "\(Text(parts.value).font(.system(size: valueSize, weight: .semibold)).monospacedDigit().tracking(-valueSize * 0.045))\(Text(" \(unit)").font(.system(size: unitSize, weight: .medium)).tracking(-0.2 * s))"
                )
            } else {
                Text(parts.value)
                    .font(.system(size: valueSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-valueSize * 0.045)
            }

        return ZStack(alignment: .topLeading) {
            HorizonBaselineLayout(
                anchorX: metrics.x(166),
                baselineY: metrics.lowerY(493),
                horizontal: .trailing,
                maxWidth: metrics.x(150)
            ) {
                Text("Charge power")
                    .font(.system(size: 16 * s, weight: .medium))
                    .tracking(-0.3 * s)
                    .foregroundStyle(Self.horizonMuted)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(166),
                baselineY: metrics.lowerY(550),
                horizontal: .trailing,
                maxWidth: metrics.x(150)
            ) {
                valueText
                    .foregroundStyle(Self.horizonIvory)
                    .lineLimit(1)
                    .minimumScaleFactor(0.65)
            }

            if activeChargePowerWattsText == nil {
                HorizonBaselineLayout(
                    anchorX: metrics.x(166),
                    baselineY: metrics.lowerY(583),
                    horizontal: .trailing,
                    maxWidth: metrics.x(150)
                ) {
                    Text("Unavailable")
                        .font(.system(size: 14 * s, weight: .medium))
                        .tracking(-0.3 * s)
                        .foregroundStyle(Self.horizonMuted)
                        .lineLimit(1)
                }
            }
        }
        .frame(width: metrics.x(190), height: height, alignment: .topLeading)
        .accessibilityElement(children: .combine)
    }

    private func portraitBatteryTrailingColumn(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        height: CGFloat,
        isMissing: Bool
    ) -> some View {
        let s = metrics.lowerFontScale
        let activeBattery = activeBatteryPercent
        let batteryPercentText =
            activeBattery.map { "\(RideUnits.percentText($0))%" }
            ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let valueSize = (isMissing ? 45 : 51) * s
        let batteryLabelText =
            (isBatteryEstimated && activeBattery != nil)
            ? "\(pevLocalizedText("ride.cockpit.estimated")) \(pevLocalizedText("ride.cockpit.battery.label").lowercased())"
            : pevLocalizedText("ride.cockpit.battery.label")
        let batteryAccessibilityValue = buildBatteryAccessibilityValue(activeBattery: activeBattery)

        let content = ZStack(alignment: .topLeading) {
            HorizonBaselineLayout(
                anchorX: metrics.x(166),
                baselineY: metrics.lowerY(493),
                horizontal: .trailing,
                maxWidth: metrics.x(150)
            ) {
                Text(batteryLabelText)
                    .font(.system(size: 16 * s, weight: .medium))
                    .tracking(-0.3 * s)
                    .foregroundStyle(Self.horizonMuted)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            }

            HorizonBaselineLayout(
                anchorX: metrics.x(166),
                baselineY: metrics.lowerY(550),
                horizontal: .trailing,
                maxWidth: metrics.x(150)
            ) {
                Text(batteryPercentText)
                    .font(.system(size: valueSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-valueSize * 0.045)
                    .foregroundStyle(Self.horizonIvory)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .contentTransition(.identity)
            }

            RideHorizonBatteryTrack(batteryPercent: activeBattery)
                .frame(width: metrics.x(150), height: 18)
                .offset(x: metrics.x(16), y: metrics.lowerY(577) - 9)
        }
        .frame(width: metrics.x(190), height: height, alignment: .topLeading)
        .contentShape(Rectangle())
        .transaction { $0.animation = nil }

        return Group {
            if let onOpenReadings {
                Button(action: onOpenReadings) {
                    content
                }
                .buttonStyle(.plain)
                .accessibilityElement(children: .ignore)
                .accessibilityAddTraits(.isButton)
                .accessibilityLabel(pevLocalizedText("ride.cockpit.battery.label"))
                .accessibilityValue(batteryAccessibilityValue)
                .accessibilityHint(pevLocalizedText("ride.readings.open"))
                .accessibilityIdentifier(batteryAccessibilityIdentifier)
            } else {
                content
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(pevLocalizedText("ride.cockpit.battery.label"))
                    .accessibilityValue(batteryAccessibilityValue)
                    .accessibilityIdentifier(batteryAccessibilityIdentifier)
            }
        }
    }

    private func portraitSummaryRow(
        metrics: HorizonPortraitLayout.PortraitMetrics,
        panelHeight: CGFloat
    ) -> some View {
        let summary = secondarySummary
        let balance = summary.balance
        let resolvedMetrics = summary.metrics
        let s = metrics.lowerFontScale
        let valueSize = 29 * s
        let driveUnitSize = (29 * 0.48).rounded() * s
        let rowTop = metrics.lowerY(610)
        let rowHeight = max(0, panelHeight - rowTop)

        let row = ZStack(alignment: .topLeading) {
            if balance {
                let slots: [(originX: CGFloat, width: CGFloat, anchorX: CGFloat, maxWidth: CGFloat)] = [
                    (0, 98, HorizonPortraitLayout.balanceSummaryX[0], 84),
                    (98, 93, HorizonPortraitLayout.balanceSummaryX[1] - 98, 86),
                    (191, 95, HorizonPortraitLayout.balanceSummaryX[2] - 191, 88),
                    (286, 104, HorizonPortraitLayout.balanceSummaryX[3] - 286, 84),
                ]
                ForEach(Array(resolvedMetrics.prefix(slots.count).enumerated()), id: \.offset) { index, metric in
                    let slot = slots[index]
                    let centerX = metrics.x(slot.anchorX)
                    let maxWidth = metrics.x(slot.maxWidth)
                    ZStack(alignment: .topLeading) {
                        HorizonBaselineLayout(
                            anchorX: centerX,
                            baselineY: metrics.lowerY(638) - rowTop,
                            horizontal: .center,
                            maxWidth: maxWidth
                        ) {
                            Text(metric.label)
                                .font(.system(size: 15 * s, weight: .medium))
                                .tracking(-0.3 * s)
                                .foregroundStyle(Self.horizonMuted)
                                .lineLimit(1)
                                .minimumScaleFactor(0.75)
                        }

                        HorizonBaselineLayout(
                            anchorX: centerX,
                            baselineY: metrics.lowerY(674) - rowTop,
                            horizontal: .center,
                            maxWidth: maxWidth
                        ) {
                            Text(metric.value)
                                .font(.system(size: valueSize, weight: .semibold))
                                .monospacedDigit()
                                .tracking(-valueSize * 0.045)
                                .foregroundStyle(Self.horizonIvory)
                                .lineLimit(1)
                                .minimumScaleFactor(0.7)
                        }

                        if !metric.unit.isEmpty {
                            HorizonBaselineLayout(
                                anchorX: centerX,
                                baselineY: metrics.lowerY(697) - rowTop,
                                horizontal: .center,
                                maxWidth: maxWidth
                            ) {
                                Text(metric.unit)
                                    .font(.system(size: 15 * s, weight: .medium))
                                    .tracking(-0.3 * s)
                                    .foregroundStyle(Self.horizonMuted)
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.8)
                            }
                        }
                    }
                    .frame(width: metrics.x(slot.width), height: rowHeight, alignment: .topLeading)
                    .offset(x: metrics.x(slot.originX))
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(metric.label)
                    .accessibilityValue(metric.accessibilityValue)
                    .accessibilityIdentifier("ride.horizon.metric.\(index)")
                }
            } else {
                let slots:
                    [(
                        originX: CGFloat,
                        width: CGFloat,
                        anchorX: CGFloat,
                        horizontal: HorizonPortraitLayout.ColumnAlignment,
                        maxWidth: CGFloat
                    )] = [
                        (0, 136, HorizonPortraitLayout.driveSummaryX[0], .leading, 110),
                        (136, 146, HorizonPortraitLayout.driveSummaryX[1] - 136, .leading, 144),
                        (282, 108, HorizonPortraitLayout.driveSummaryX[2] - 282, .trailing, 110),
                    ]
                ForEach(Array(resolvedMetrics.prefix(slots.count).enumerated()), id: \.offset) { index, metric in
                    let slot = slots[index]
                    let anchorX = metrics.x(slot.anchorX)
                    let maxWidth = metrics.x(slot.maxWidth)
                    let numberText = Text(metric.value)
                        .font(.system(size: valueSize, weight: .semibold))
                        .monospacedDigit()
                        .tracking(-valueSize * 0.045)
                        .foregroundStyle(Self.horizonIvory)
                    let unitText = Text(" \(metric.unit)")
                        .font(.system(size: driveUnitSize, weight: .medium))
                        .tracking(-0.2 * s)
                        .foregroundStyle(Self.horizonIvory)
                    let inlineValue: Text =
                        metric.unit.isEmpty ? numberText : Text("\(numberText)\(unitText)")

                    ZStack(alignment: .topLeading) {
                        HorizonBaselineLayout(
                            anchorX: anchorX,
                            baselineY: metrics.lowerY(647) - rowTop,
                            horizontal: slot.horizontal,
                            maxWidth: maxWidth
                        ) {
                            Text(metric.label)
                                .font(.system(size: 15 * s, weight: .medium))
                                .tracking(-0.3 * s)
                                .foregroundStyle(Self.horizonMuted)
                                .lineLimit(1)
                                .minimumScaleFactor(0.75)
                        }

                        HorizonBaselineLayout(
                            anchorX: anchorX,
                            baselineY: metrics.lowerY(687) - rowTop,
                            horizontal: slot.horizontal,
                            maxWidth: maxWidth
                        ) {
                            inlineValue
                                .lineLimit(1)
                                .minimumScaleFactor(0.7)
                        }
                    }
                    .frame(width: metrics.x(slot.width), height: rowHeight, alignment: .topLeading)
                    .offset(x: metrics.x(slot.originX))
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(metric.label)
                    .accessibilityValue(metric.accessibilityValue)
                    .accessibilityIdentifier("ride.horizon.metric.\(index)")
                }
            }
        }
        .frame(width: metrics.width, height: rowHeight, alignment: .topLeading)
        .offset(y: rowTop)

        return Group {
            if let onOpenReadings {
                row
                    .contentShape(Rectangle())
                    .onTapGesture(perform: onOpenReadings)
                    .accessibilityAction(named: pevLocalizedText("ride.readings.open"), onOpenReadings)
            } else {
                row
            }
        }
    }

    private func chargingHeroReadout(compact: Bool) -> some View {
        let palette = RideHorizonSceneColors.resolve(scenePreferences, isStale: commonStale)
        let heroInk = palette.ink
        let arcColor =
            palette.isDay
            ? Color(red: 0x07 / 255.0, green: 0x59 / 255.0, blue: 0x58 / 255.0)
            : Color(red: 0x86 / 255.0, green: 0xFF / 255.0, blue: 0xE1 / 255.0)
        let percent = batteryPercent.map { max(0, min(100, $0)) }
        let percentText = percent.map { "\($0)%" } ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let title = operatingProjection?.displayText ?? (percent == 100 ? "Battery full" : "Charging")
        let pointSize: CGFloat = dynamicTypeSize.isAccessibilitySize ? 52 : (compact ? 74 : (percent == 100 ? 86 : 98))
        let heroHeight: CGFloat = compact ? 150 : 185

        return ZStack(alignment: .top) {
            HorizonChargingArcView(
                percent: percent ?? 0,
                trackColor: heroInk.opacity(0.19),
                progressColor: arcColor
            )
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .accessibilityHidden(true)

            VStack(spacing: 0) {
                Text(percentText)
                    .font(.system(size: pointSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-pointSize * 0.05)
                    .foregroundStyle(heroInk)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .contentTransition(.identity)

                Text(title)
                    .font(.system(size: compact ? 17 : 22, weight: .semibold))
                    .tracking(-0.3)
                    .foregroundStyle(heroInk)
                    .shadow(
                        color: Color(red: 0x16 / 255.0, green: 0x10 / 255.0, blue: 0x23 / 255.0).opacity(0.6),
                        radius: 3,
                        y: 1
                    )
                    .lineLimit(1)
            }
            .padding(.top, compact ? 30 : 38)
        }
        .frame(maxWidth: .infinity, maxHeight: heroHeight)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(title)
        .accessibilityValue(percentText)
        .accessibilityIdentifier("ride.hero.speed")
    }

    private func speedHeroReadout(pointSize: CGFloat, compact: Bool) -> some View {
        let heroInk = RideHorizonSceneColors.resolve(scenePreferences).ink
        let missingText = isOperatingMissing ? operatingProjection?.displayText : nil
        let subtitleText: String =
            if let missingText {
                missingText
            } else if let statusLabel = operatingProjection?.displayText {
                "\(heroSpeed.unitText)  ·  \(statusLabel)"
            } else {
                heroSpeed.unitText
            }
        return VStack(spacing: 0) {
            Text(
                (isOperatingMissing || heroSpeed.isUnavailableOrStale || heroSpeed.valueText == "--")
                    ? "—"
                    : heroSpeed.valueText
            )
            .font(.system(size: pointSize, weight: .semibold))
            .monospacedDigit()
            .tracking(-pointSize * 0.05)
            .foregroundStyle(heroInk)
            .lineLimit(1)
            .minimumScaleFactor(0.65)
            .allowsTightening(true)
            .contentTransition(.identity)
            .padding(.horizontal, 12)
            .padding(.vertical, compact ? -10 : -16)

            Text(subtitleText)
                .font(.system(size: compact ? 18 : 21, weight: .semibold))
                .tracking(-0.3)
                .foregroundStyle(heroInk)
                .shadow(
                    color: Color(red: 0x16 / 255.0, green: 0x10 / 255.0, blue: 0x23 / 255.0).opacity(0.6), radius: 3,
                    y: 1
                )
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
        .frame(maxWidth: .infinity)
        .transaction { $0.animation = nil }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(heroSpeed.captionText)
        .accessibilityValue(heroSpeed.accessibilityValue)
        .accessibilityIdentifier("ride.hero.speed")
    }

    private func batteryColumnView(compact: Bool) -> some View {
        let activeBattery = activeBatteryPercent
        let batteryPercentText =
            activeBattery.map { "\(RideUnits.percentText($0))%" }
            ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let valuePointSize: CGFloat =
            usesLargeTextReflow ? horizonInstrumentValueSize : (compact ? 40 : 51)
        let labelPointSize = usesLargeTextReflow ? horizonInstrumentLabelSize : (compact ? 14 : 16)
        let effectiveLabelRowHeight = HorizonPortraitLayout.primaryLabelRowHeight(
            for: dynamicTypeSize,
            scaledLabelSize: labelPointSize,
            compact: compact
        )
        let effectiveValueRowHeight = HorizonPortraitLayout.primaryValueRowHeight(
            for: dynamicTypeSize,
            scaledValueSize: valuePointSize,
            scaledUnitSize: horizonInstrumentUnitSize,
            includesUnit: false,
            compact: compact
        )
        let readingAlignment = HorizonPortraitLayout.primaryTrailingColumnAlignment(for: dynamicTypeSize)
        let batteryLabelText =
            (isBatteryEstimated && activeBattery != nil)
            ? "\(pevLocalizedText("ride.cockpit.estimated")) \(pevLocalizedText("ride.cockpit.battery.label").lowercased())"
            : pevLocalizedText("ride.cockpit.battery.label")
        let batteryAccessibilityValue = buildBatteryAccessibilityValue(activeBattery: activeBattery)

        let column = VStack(alignment: readingAlignment.horizontal, spacing: compact ? 3 : 4) {
            Text(batteryLabelText)
                .font(.system(size: labelPointSize, weight: .medium))
                .tracking(-0.3)
                .foregroundStyle(Self.horizonMuted)
                .lineLimit(usesLargeTextReflow ? 2 : 1)
                .minimumScaleFactor(usesLargeTextReflow ? 1 : 0.75)
                .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                .frame(height: effectiveLabelRowHeight, alignment: readingAlignment.frame)

            Text(batteryPercentText)
                .font(.system(size: valuePointSize, weight: .semibold))
                .monospacedDigit()
                .tracking(-valuePointSize * 0.045)
                .foregroundStyle(Self.horizonIvory)
                .lineLimit(usesLargeTextReflow ? 2 : 1)
                .minimumScaleFactor(usesLargeTextReflow ? 1 : 0.6)
                .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                .contentTransition(.identity)
                .frame(height: effectiveValueRowHeight, alignment: readingAlignment.bottomFrame)

            RideHorizonBatteryTrack(batteryPercent: activeBattery)
                .padding(.top, 2)
        }
        .frame(maxWidth: .infinity, alignment: readingAlignment.frame)
        .contentShape(Rectangle())
        .transaction { $0.animation = nil }

        return Group {
            if let onOpenReadings {
                Button(action: onOpenReadings) {
                    column
                }
                .buttonStyle(.plain)
                .accessibilityElement(children: .ignore)
                .accessibilityAddTraits(.isButton)
                .accessibilityLabel(pevLocalizedText("ride.cockpit.battery.label"))
                .accessibilityValue(batteryAccessibilityValue)
                .accessibilityHint(pevLocalizedText("ride.readings.open"))
                .accessibilityIdentifier(batteryAccessibilityIdentifier)
            } else {
                column
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(pevLocalizedText("ride.cockpit.battery.label"))
                    .accessibilityValue(batteryAccessibilityValue)
                    .accessibilityIdentifier(batteryAccessibilityIdentifier)
            }
        }
    }

    private func headroomBatteryPair(compact: Bool) -> some View {
        let headroomPercentText =
            activeHeadroomPermille.map { RideUnits.permillePercentText($0) + "%" }
            ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let valuePointSize: CGFloat =
            usesLargeTextReflow ? horizonInstrumentValueSize : (compact ? 40 : 51)
        let labelPointSize = usesLargeTextReflow ? horizonInstrumentLabelSize : (compact ? 14 : 16)
        let labelRowHeight = HorizonPortraitLayout.primaryLabelRowHeight(
            for: dynamicTypeSize,
            scaledLabelSize: labelPointSize,
            compact: compact
        )
        let valueRowHeight = HorizonPortraitLayout.primaryValueRowHeight(
            for: dynamicTypeSize,
            scaledValueSize: valuePointSize,
            scaledUnitSize: horizonInstrumentUnitSize,
            includesUnit: false,
            compact: compact
        )

        let headroomColumn = VStack(alignment: .leading, spacing: compact ? 3 : 4) {
            Text(headroomLabel)
                .font(.system(size: labelPointSize, weight: .medium))
                .tracking(-0.3)
                .foregroundStyle(Self.horizonMuted)
                .lineLimit(usesLargeTextReflow ? 2 : 1)
                .minimumScaleFactor(usesLargeTextReflow ? 1 : 0.75)
                .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                .frame(height: labelRowHeight, alignment: .leading)

            Text(headroomPercentText)
                .font(.system(size: valuePointSize, weight: .semibold))
                .monospacedDigit()
                .tracking(-valuePointSize * 0.045)
                .foregroundStyle(headroomState.headroomColor)
                .lineLimit(usesLargeTextReflow ? 2 : 1)
                .minimumScaleFactor(usesLargeTextReflow ? 1 : 0.6)
                .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                .contentTransition(.identity)
                .frame(height: valueRowHeight, alignment: .bottomLeading)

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

        let headroomReading = Group {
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
            } else {
                headroomColumn
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(headroomLabel)
                    .accessibilityValue(headroomAccessibilityValue)
                    .accessibilityIdentifier(headroomAccessibilityIdentifier)
            }
        }

        return pairedInstrumentColumns(
            compact: compact,
            normalSpacing: compact ? 20 : 28,
            leading: headroomReading,
            trailing: batteryColumnView(compact: compact)
        )
    }

    @ViewBuilder
    private func primaryInstrumentPair(compact: Bool) -> some View {
        if rideMode == .unavailable {
            pairedInstrumentColumns(
                compact: compact,
                normalSpacing: compact ? 18 : 24,
                leading: unavailableVehicleInstrument(compact: compact),
                trailing: batteryColumnView(compact: compact)
            )
        } else if operatingProjection?.usesChargePanel == true && !commonStale {
            chargingInstrumentPair(compact: compact)
        } else {
            switch rideMode {
            case .drive:
                let labelRowHeight = instrumentLabelRowHeight(compact: compact)
                let valueRowHeight = instrumentValueRowHeight(compact: compact, includesUnit: true)
                let activeCharging = (operatingProjection?.usesChargeHero ?? isCharging) && !commonStale
                let powerColumn = HorizonPowerFlowInstrument(
                    projection: mobileProjectHorizonPowerFlow(
                        input: powerFlowInput(activeCharging: activeCharging)
                    ),
                    isStale: commonStale,
                    compact: compact,
                    labelRowHeight: labelRowHeight,
                    valueRowHeight: valueRowHeight
                )
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())

                let powerReading = Group {
                    if let onOpenReadings {
                        Button(action: onOpenReadings) {
                            powerColumn
                        }
                        .buttonStyle(.plain)
                        .accessibilityHint(pevLocalizedText("ride.readings.open"))
                    } else {
                        powerColumn
                    }
                }
                pairedInstrumentColumns(
                    compact: compact,
                    normalSpacing: compact ? 18 : 24,
                    leading: powerReading,
                    trailing: batteryColumnView(compact: compact)
                )
            case .unavailable:
                EmptyView()
            case .balance:
                headroomBatteryPair(compact: compact)
            }
        }
    }

    private func instrumentLabelRowHeight(compact: Bool) -> CGFloat {
        HorizonPortraitLayout.primaryLabelRowHeight(
            for: dynamicTypeSize,
            scaledLabelSize: horizonInstrumentLabelSize,
            compact: compact
        )
    }

    private func instrumentValueRowHeight(compact: Bool, includesUnit: Bool = false) -> CGFloat {
        HorizonPortraitLayout.primaryValueRowHeight(
            for: dynamicTypeSize,
            scaledValueSize: horizonInstrumentValueSize,
            scaledUnitSize: horizonInstrumentUnitSize,
            includesUnit: includesUnit,
            compact: compact
        )
    }

    @ViewBuilder
    private func pairedInstrumentColumns<Leading: View, Trailing: View>(
        compact: Bool,
        normalSpacing: CGFloat,
        leading: Leading,
        trailing: Trailing
    ) -> some View {
        if usesLargeTextReflow {
            VStack(alignment: .leading, spacing: compact ? 14 : 18) {
                leading.frame(maxWidth: .infinity, alignment: .leading)
                trailing.frame(maxWidth: .infinity, alignment: .leading)
            }
        } else {
            HStack(alignment: .top, spacing: normalSpacing) {
                leading
                trailing
            }
        }
    }

    private func unavailableVehicleInstrument(compact: Bool) -> some View {
        VStack(alignment: .leading, spacing: compact ? 2 : 4) {
            Text(pevLocalizedText("ride.horizon.controls"))
                .font(.system(size: compact ? 14 : 16, weight: .medium))
                .tracking(-0.3)
                .foregroundStyle(Self.horizonMuted)
                .lineLimit(1)
                .frame(height: compact ? 18 : 22, alignment: .leading)

            Text(pevLocalizedText("ride.horizon.unavailable"))
                .font(.system(size: compact ? 20 : 24, weight: .semibold))
                .tracking(-0.3)
                .foregroundStyle(Self.horizonIvory)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .padding(.top, compact ? 8 : 12)

            Text(pevLocalizedText("ride.horizon.vehicle_type_not_confirmed"))
                .font(.system(size: compact ? 12 : 14, weight: .medium))
                .tracking(-0.3)
                .foregroundStyle(Self.horizonMuted)
                .lineLimit(2)
                .minimumScaleFactor(0.75)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("ride.horizon.pending_vehicle")
    }

    private func chargingInstrumentPair(compact: Bool) -> some View {
        let labelRowHeight = instrumentLabelRowHeight(compact: compact)
        let valueRowHeight = instrumentValueRowHeight(compact: compact, includesUnit: true)
        let valuePointSize: CGFloat =
            usesLargeTextReflow ? horizonInstrumentValueSize * (47.0 / 51.0) : (compact ? 38 : 47)
        let labelPointSize = usesLargeTextReflow ? horizonInstrumentLabelSize : (compact ? 14 : 16)
        let unitPointSize = usesLargeTextReflow ? horizonInstrumentUnitSize : (compact ? 15 : 18)
        let readingAlignment = HorizonPortraitLayout.primaryTrailingColumnAlignment(for: dynamicTypeSize)
        let activePackVoltageText = commonStale ? nil : packVoltageText
        let activeChargePowerWattsText = commonStale ? nil : chargePowerWattsText
        let voltageNumber = activePackVoltageText ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let ended = operatingProjection?.label == .chargingStopped
        let activeBattery = activeBatteryPercent
        let batteryPercentText =
            activeBattery.map { "\(RideUnits.percentText($0))%" }
            ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
        let chargePowerParts: (value: String, unit: String?) = {
            let text = activeChargePowerWattsText ?? RideCockpitTelemetryFormatter.unavailablePlaceholder
            let parts = text.split(separator: " ", maxSplits: 1).map { String($0) }
            return (parts.first ?? text, parts.count > 1 ? parts[1] : nil)
        }()

        let packVoltageColumn = VStack(alignment: .leading, spacing: compact ? 3 : 4) {
            Text("Pack voltage")
                .font(.system(size: labelPointSize, weight: .medium))
                .tracking(-0.3)
                .foregroundStyle(Self.horizonMuted)
                .lineLimit(usesLargeTextReflow ? 2 : 1)
                .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                .frame(height: labelRowHeight, alignment: .leading)

            Group {
                if usesLargeTextReflow {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(voltageNumber)
                            .font(.system(size: valuePointSize, weight: .semibold))
                            .monospacedDigit()
                            .tracking(-valuePointSize * 0.045)
                            .foregroundStyle(Self.horizonIvory)
                        if activePackVoltageText != nil {
                            Text(RideUnits.voltageUnit)
                                .font(.system(size: unitPointSize, weight: .medium))
                                .foregroundStyle(Self.horizonMuted)
                        }
                    }
                    .fixedSize(horizontal: false, vertical: true)
                } else {
                    HStack(alignment: .firstTextBaseline, spacing: 3) {
                        Text(voltageNumber)
                            .font(.system(size: valuePointSize, weight: .semibold))
                            .monospacedDigit()
                            .tracking(-valuePointSize * 0.045)
                            .foregroundStyle(Self.horizonIvory)
                        if activePackVoltageText != nil {
                            Text(RideUnits.voltageUnit)
                                .font(.system(size: unitPointSize, weight: .medium))
                                .foregroundStyle(Self.horizonMuted)
                        }
                    }
                    .lineLimit(1)
                    .minimumScaleFactor(0.65)
                }
            }
            .frame(height: valueRowHeight, alignment: .bottomLeading)

            Spacer(minLength: 0).frame(height: 10)
        }
        .frame(maxWidth: .infinity, alignment: .leading)

        let chargeStatusColumn = VStack(alignment: readingAlignment.horizontal, spacing: compact ? 3 : 4) {
            if ended {
                Text(pevLocalizedText("ride.cockpit.battery.label"))
                    .font(.system(size: labelPointSize, weight: .medium))
                    .tracking(-0.3)
                    .foregroundStyle(Self.horizonMuted)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                    .frame(height: labelRowHeight, alignment: readingAlignment.frame)

                Text(batteryPercentText)
                    .font(.system(size: valuePointSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-valuePointSize * 0.045)
                    .foregroundStyle(Self.horizonIvory)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                    .frame(height: valueRowHeight, alignment: readingAlignment.bottomFrame)

                RideHorizonBatteryTrack(batteryPercent: activeBattery)
                    .padding(.top, 2)
            } else {
                Text("Charge power")
                    .font(.system(size: labelPointSize, weight: .medium))
                    .tracking(-0.3)
                    .foregroundStyle(Self.horizonMuted)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
                    .frame(height: labelRowHeight, alignment: readingAlignment.frame)

                Group {
                    if usesLargeTextReflow {
                        VStack(alignment: readingAlignment.horizontal, spacing: 1) {
                            Text(chargePowerParts.value)
                                .font(.system(size: valuePointSize, weight: .semibold))
                                .monospacedDigit()
                                .tracking(-valuePointSize * 0.045)
                                .foregroundStyle(Self.horizonIvory)
                            if let unit = chargePowerParts.unit {
                                Text(unit)
                                    .font(.system(size: unitPointSize, weight: .medium))
                                    .foregroundStyle(Self.horizonMuted)
                            }
                        }
                        .fixedSize(horizontal: false, vertical: true)
                    } else {
                        Text(activeChargePowerWattsText ?? RideCockpitTelemetryFormatter.unavailablePlaceholder)
                            .font(.system(size: valuePointSize, weight: .semibold))
                            .monospacedDigit()
                            .tracking(-valuePointSize * 0.045)
                            .foregroundStyle(Self.horizonIvory)
                            .lineLimit(1)
                            .minimumScaleFactor(0.65)
                    }
                }
                .frame(height: valueRowHeight, alignment: readingAlignment.bottomFrame)

                Text(activeChargePowerWattsText == nil ? "Unavailable" : "")
                    .font(
                        .system(
                            size: usesLargeTextReflow ? horizonInstrumentCaptionSize : (compact ? 12 : 14),
                            weight: .medium)
                    )
                    .foregroundStyle(Self.horizonMuted)
                    .lineLimit(usesLargeTextReflow ? 2 : 1)
                    .fixedSize(horizontal: false, vertical: usesLargeTextReflow)
            }
        }
        .frame(maxWidth: .infinity, alignment: readingAlignment.frame)

        return pairedInstrumentColumns(
            compact: compact,
            normalSpacing: compact ? 18 : 24,
            leading: packVoltageColumn,
            trailing: chargeStatusColumn
        )
    }

    private func buildBatteryAccessibilityValue(activeBattery: Int?) -> String {
        var parts: [String] = []
        if let activeBattery {
            parts.append("\(activeBattery)%")
            if isBatteryEstimated {
                parts.append(pevLocalizedText("ride.cockpit.estimated"))
            }
        }
        if let packVoltageText, !commonStale {
            parts.append("\(packVoltageText) \(RideUnits.voltageUnit)")
        }
        if let cellSpreadMillivolts, !commonStale {
            parts.append("\(cellSpreadMillivolts) mV")
        }
        guard !parts.isEmpty else {
            return pevLocalizedText("metric.availability.unavailable")
        }
        return rideAccessibilityValue(parts)
    }

    private var rangeSlotDecision: MobileHorizonRangeSlotDecisionDto {
        mobileResolveHorizonRangeSlotDecision(
            input: MobileHorizonRangeSlotInputDto(
                showEstimatedRange: showEstimatedRange,
                warning: hasThermalWarning ? .temperaturePushback : nil,
                learning: MobileHorizonRangeLearningInputDto(
                    isLive: !commonStale,
                    isStale: commonStale,
                    operatingState: nil,
                    chargeMode: nil,
                    packCapacityWh: rangeLearningEligible ? 1 : nil,
                    batteryReported: rangeLearningEligible
                        ? MobileHorizonBatteryReadingDto(
                            percent: UInt8(clamping: max(0, min(100, batteryPercent ?? 0))),
                            observedAtMs: 0
                        )
                        : nil,
                    batteryEstimated: nil,
                    nowMs: 0
                ),
                efficiencyStatus: efficiencyProjection?.status ?? .unavailable,
                estimatedRangeMeters: efficiencyProjection?.estimatedRangeMeters
            )
        )
    }

    static func resolveSecondaryMetrics(
        mode: MobileHorizonRideModeDto,
        isOperatingMissing: Bool,
        tripMetric: RideHorizonSummaryMetric,
        powerMetric: RideHorizonSummaryMetric,
        efficiencyMetric: RideHorizonSummaryMetric,
        lastMetric: RideHorizonSummaryMetric
    ) -> [RideHorizonSummaryMetric] {
        switch mode {
        case .unavailable:
            return [tripMetric]
        case .balance:
            if isOperatingMissing {
                let unavailableEfficiency = RideHorizonSummaryMetric(
                    label: efficiencyMetric.label, value: "—", unit: "", accessibilityValue: "—")
                let unavailableLast = RideHorizonSummaryMetric(
                    label: lastMetric.label, value: "—", unit: "", accessibilityValue: "—")
                return [tripMetric, unavailableEfficiency, unavailableLast]
            }
            return [tripMetric, powerMetric, efficiencyMetric, lastMetric]
        case .drive:
            if isOperatingMissing {
                let unavailableEfficiency = RideHorizonSummaryMetric(
                    label: efficiencyMetric.label, value: "—", unit: "", accessibilityValue: "—")
                let unavailableLast = RideHorizonSummaryMetric(
                    label: lastMetric.label, value: "—", unit: "", accessibilityValue: "—")
                return [tripMetric, unavailableEfficiency, unavailableLast]
            }
            return [tripMetric, efficiencyMetric, lastMetric]
        }
    }

    private var secondarySummary: (mode: MobileHorizonRideModeDto, balance: Bool, metrics: [RideHorizonSummaryMetric]) {
        let mode = rideMode
        let chargePanel = isChargePanelActive
        let balance = mode == .balance && !chargePanel && !isOperatingMissing
        let distanceUnit = RideUnits.distanceUnit(useMetricUnits: useMetricUnits)
        let efficiency = Self.resolveEfficiencyMetric(
            projection: efficiencyProjection,
            isStale: commonStale,
            useMetricUnits: useMetricUnits
        )
        let decision = rangeSlotDecision
        let range = rangeMetric(distanceUnit: distanceUnit, decision: decision)
        let lastMetric =
            (chargePanel && showEstimatedRange && !hasThermalWarning)
            ? RideHorizonSummaryMetric(
                label: pevLocalizedText("ride.horizon.range"),
                value: RideCockpitTelemetryFormatter.unavailablePlaceholder,
                unit: "",
                accessibilityValue: pevLocalizedText("ride.horizon.unavailable")
            )
            : RideHorizonSummaryMetric.rangeSlot(
                range: range,
                temperature: temperatureMetric,
                showEstimatedRange: showEstimatedRange,
                decision: decision
            )
        let summaryMode: MobileHorizonRideModeDto =
            (chargePanel || (isOperatingMissing && mode != .unavailable)) ? .drive : mode
        let metrics = Self.resolveSecondaryMetrics(
            mode: summaryMode,
            isOperatingMissing: isOperatingMissing,
            tripMetric: tripMetric,
            powerMetric: powerMetric,
            efficiencyMetric: efficiency,
            lastMetric: lastMetric
        )
        return (summaryMode, balance, metrics)
    }

    private func secondaryMetricsRow(compact: Bool) -> some View {
        let summary = secondarySummary
        let summaryMode = summary.mode
        let balance = summary.balance
        let metrics = summary.metrics
        let alignments = metrics.indices.map { index in
            HorizonPortraitLayout.summaryMetricAlignment(
                mode: summaryMode,
                index: index,
                dynamicTypeSize: dynamicTypeSize
            )
        }

        let row = secondaryMetricsContent(
            metrics: metrics,
            alignments: alignments,
            balance: balance,
            compact: compact
        )

        return Group {
            if let onOpenReadings {
                row
                    .contentShape(Rectangle())
                    .onTapGesture(perform: onOpenReadings)
                    .accessibilityAction(named: pevLocalizedText("ride.readings.open"), onOpenReadings)
            } else {
                row
            }
        }
    }

    @ViewBuilder
    private func secondaryMetricsContent(
        metrics: [RideHorizonSummaryMetric],
        alignments: [HorizonPortraitLayout.ColumnAlignment],
        balance: Bool,
        compact: Bool
    ) -> some View {
        if usesLargeTextReflow {
            let columnCount = HorizonPortraitLayout.summaryMetricColumnCount(for: dynamicTypeSize)
            LazyVGrid(
                columns: Array(repeating: GridItem(.flexible(), spacing: 16), count: columnCount),
                alignment: .leading,
                spacing: 16
            ) {
                ForEach(Array(metrics.enumerated()), id: \.offset) { index, metric in
                    summaryMetricColumn(
                        metric,
                        index: index,
                        alignment: alignments[index],
                        balance: balance,
                        compact: compact
                    )
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        } else {
            HStack(alignment: .top, spacing: balance ? 6 : 8) {
                ForEach(Array(metrics.enumerated()), id: \.offset) { index, metric in
                    summaryMetricColumn(
                        metric,
                        index: index,
                        alignment: alignments[index],
                        balance: balance,
                        compact: compact
                    )
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    @ViewBuilder
    private func summaryMetricColumn(
        _ metric: RideHorizonSummaryMetric,
        index: Int,
        alignment: HorizonPortraitLayout.ColumnAlignment,
        balance: Bool,
        compact: Bool
    ) -> some View {
        if balance {
            balanceMetricColumn(metric, alignment: alignment, compact: compact)
                .accessibilityIdentifier("ride.horizon.metric.\(index)")
        } else {
            driveMetricColumn(metric, alignment: alignment, compact: compact)
                .accessibilityIdentifier("ride.horizon.metric.\(index)")
        }
    }

    static func resolveEfficiencyMetric(
        projection: MobileRideEfficiencyProjectionDto?,
        isStale: Bool,
        useMetricUnits: Bool
    ) -> RideHorizonSummaryMetric {
        let value: String
        let accessible: String
        var unit = ""
        if isStale || projection == nil || projection?.status == .unavailable {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        } else if projection?.status == .recovering {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.recovering")
        } else if projection?.status == .learning {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        } else if let projection {
            let hasSelectedTenths =
                (useMetricUnits ? projection.whPerKmTenths : projection.whPerMileTenths) != nil
            if hasSelectedTenths {
                let display = RideUnits.efficiencyDisplay(
                    whPerMileTenths: projection.whPerMileTenths ?? 0,
                    whPerKmTenths: projection.whPerKmTenths ?? 0,
                    useMetricUnits: useMetricUnits
                )
                let formatted = display.text
                value = formatted
                unit = display.unitSymbol
                let spokenUnit =
                    useMetricUnits
                    ? pevLocalizedText("ride.horizon.efficiency.wh_per_kilometer")
                    : pevLocalizedText("ride.horizon.efficiency.wh_per_mile")
                accessible = "\(formatted) \(spokenUnit)"
            } else {
                value = "—"
                accessible = pevLocalizedText("ride.horizon.unavailable")
            }
        } else {
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        }
        return RideHorizonSummaryMetric(
            label: pevLocalizedText("ride.horizon.efficiency"),
            value: value,
            unit: unit,
            accessibilityValue: accessible
        )
    }

    private func rangeMetric(
        distanceUnit: String,
        decision: MobileHorizonRangeSlotDecisionDto
    ) -> RideHorizonSummaryMetric {
        if let learningMetric = RideHorizonSummaryMetric.learningRangeMetric(
            decision: decision,
            isLearning: efficiencyProjection?.status == .learning
        ) {
            return learningMetric
        }

        let value: String
        let accessible: String
        var showsEstimatedRange = false
        switch decision {
        case .showRange:
            if let meters = efficiencyProjection?.estimatedRangeMeters {
                let rounded = RideUnits.distanceText(
                    millimeters: Int64(meters) * 1_000,
                    unit: distanceUnit,
                    fractionDigits: 0
                )
                value = pevLocalizedText("ride.horizon.range.approximate_value", rounded)
                showsEstimatedRange = true
                let spokenUnit =
                    useMetricUnits
                    ? pevLocalizedText("ride.horizon.range.kilometers")
                    : pevLocalizedText("ride.horizon.range.miles")
                accessible = pevLocalizedText("ride.horizon.range.approximately", rounded, spokenUnit)
            } else {
                value = "—"
                accessible = pevLocalizedText("ride.horizon.unavailable")
            }
        case .hideForThermalWarning, .learningEligible, .unavailable:
            value = "—"
            accessible = pevLocalizedText("ride.horizon.unavailable")
        }
        return RideHorizonSummaryMetric(
            label: pevLocalizedText("ride.horizon.range"),
            value: value,
            unit: showsEstimatedRange ? distanceUnit : "",
            accessibilityValue: accessible
        )
    }

    private func balanceMetricColumn(
        _ metric: RideHorizonSummaryMetric,
        alignment: HorizonPortraitLayout.ColumnAlignment,
        compact: Bool
    ) -> some View {
        let labelSize = compact ? horizonMetricLabelSize * 0.8 : horizonMetricLabelSize
        let valueSize = compact ? horizonMetricValueSize * (22.0 / 28.0) : horizonMetricValueSize
        let unitSize = compact ? horizonMetricUnitSize * (12.0 / 14.0) : horizonMetricUnitSize
        let wrapsAtLargeText = HorizonPortraitLayout.summaryValueFlow(for: dynamicTypeSize) == .stacked
        return VStack(alignment: alignment.horizontal, spacing: compact ? 2 : 3) {
            Text(metric.label)
                .font(.system(size: labelSize, weight: .medium))
                .tracking(-0.3)
                .foregroundStyle(Self.horizonMuted)
                .lineLimit(wrapsAtLargeText ? 2 : 1)
                .minimumScaleFactor(wrapsAtLargeText ? 1 : 0.75)
                .fixedSize(horizontal: false, vertical: wrapsAtLargeText)

            Text(metric.value)
                .font(.system(size: valueSize, weight: .semibold))
                .monospacedDigit()
                .tracking(-1.0)
                .foregroundStyle(Self.horizonIvory)
                .lineLimit(wrapsAtLargeText ? nil : 1)
                .minimumScaleFactor(wrapsAtLargeText ? 1 : 0.75)
                .fixedSize(horizontal: false, vertical: wrapsAtLargeText)

            if !metric.unit.isEmpty {
                Text(metric.unit)
                    .font(.system(size: unitSize, weight: .medium))
                    .tracking(-0.2)
                    .foregroundStyle(Self.horizonMuted)
                    .lineLimit(wrapsAtLargeText ? nil : 1)
                    .minimumScaleFactor(wrapsAtLargeText ? 1 : 0.8)
                    .fixedSize(horizontal: false, vertical: wrapsAtLargeText)
            } else {
                Text(" ")
                    .font(.system(size: unitSize, weight: .medium))
                    .accessibilityHidden(true)
            }
        }
        .frame(maxWidth: .infinity, alignment: alignment.frame)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(metric.label)
        .accessibilityValue(metric.accessibilityValue)
    }

    private func driveMetricColumn(
        _ metric: RideHorizonSummaryMetric,
        alignment: HorizonPortraitLayout.ColumnAlignment,
        compact: Bool
    ) -> some View {
        let labelSize = compact ? horizonMetricLabelSize * 0.8 : horizonMetricLabelSize
        let valueSize = compact ? horizonMetricValueSize * (22.0 / 28.0) : horizonMetricValueSize
        let unitSize = compact ? horizonMetricUnitSize * (12.0 / 14.0) : horizonMetricUnitSize
        let wrapsAtLargeText = HorizonPortraitLayout.summaryValueFlow(for: dynamicTypeSize) == .stacked
        let numberText = Text(metric.value)
            .font(.system(size: valueSize, weight: .semibold))
            .monospacedDigit()
            .tracking(-valueSize * 0.045)
            .foregroundStyle(Self.horizonIvory)
        let unitText = Text(" \(metric.unit)")
            .font(.system(size: unitSize, weight: .medium))
            .tracking(-0.2)
            .foregroundStyle(Self.horizonIvory)
        let inlineValue: Text =
            metric.unit.isEmpty
            ? numberText
            : Text("\(numberText)\(unitText)")

        return VStack(alignment: alignment.horizontal, spacing: compact ? 3 : 5) {
            Text(metric.label)
                .font(.system(size: labelSize, weight: .medium))
                .tracking(-0.3)
                .foregroundStyle(Self.horizonMuted)
                .lineLimit(wrapsAtLargeText ? 2 : 1)
                .minimumScaleFactor(wrapsAtLargeText ? 1 : 0.75)
                .fixedSize(horizontal: false, vertical: wrapsAtLargeText)

            if wrapsAtLargeText {
                Text(metric.value)
                    .font(.system(size: valueSize, weight: .semibold))
                    .monospacedDigit()
                    .tracking(-valueSize * 0.045)
                    .foregroundStyle(Self.horizonIvory)
                    .lineLimit(nil)
                    .minimumScaleFactor(1)
                    .fixedSize(horizontal: false, vertical: true)

                if !metric.unit.isEmpty {
                    Text(metric.unit)
                        .font(.system(size: unitSize, weight: .medium))
                        .tracking(-0.2)
                        .foregroundStyle(Self.horizonMuted)
                        .lineLimit(nil)
                        .minimumScaleFactor(1)
                        .fixedSize(horizontal: false, vertical: true)
                }
            } else {
                inlineValue
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
            }
        }
        .frame(maxWidth: .infinity, alignment: alignment.frame)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(metric.label)
        .accessibilityValue(metric.accessibilityValue)
    }
}

private struct HorizonPowerFlowReferenceLayout: Layout {
    let metrics: HorizonPortraitLayout.PortraitMetrics

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        proposal.replacingUnspecifiedDimensions()
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (index, view) in subviews.enumerated() {
            let dims = view.dimensions(in: ProposedViewSize(width: bounds.width, height: nil))
            let y: CGFloat =
                index == 0
                ? metrics.lowerY(493) - dims[.firstTextBaseline]
                : index == 1
                    ? metrics.lowerY(550) - dims[.firstTextBaseline]
                    : metrics.lowerY(577) - dims.height / 2
            view.place(
                at: CGPoint(x: bounds.minX - (index == 1 ? metrics.x(1) : 0), y: bounds.minY + y),
                anchor: .topLeading, proposal: ProposedViewSize(width: dims.width, height: dims.height))
        }
    }
}

private struct HorizonBaselineLayout: Layout {
    let anchorX: CGFloat
    let baselineY: CGFloat
    let horizontal: HorizonPortraitLayout.ColumnAlignment
    let maxWidth: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        proposal.replacingUnspecifiedDimensions()
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        guard let subview = subviews.first else { return }
        let constrainedWidth = max(0, min(maxWidth, bounds.width))
        let dims = subview.dimensions(in: ProposedViewSize(width: constrainedWidth, height: nil))
        let size = CGSize(width: dims.width, height: dims.height)
        let baseline = dims[.firstTextBaseline]
        let x: CGFloat =
            switch horizontal {
            case .leading: bounds.minX + anchorX
            case .center: bounds.minX + anchorX - size.width / 2
            case .trailing: bounds.minX + anchorX - size.width
            }
        let y = bounds.minY + baselineY - baseline
        subview.place(at: CGPoint(x: x, y: y), anchor: .topLeading, proposal: ProposedViewSize(size))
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
        HStack(spacing: 0) {
            HStack(spacing: 12) {
                CutoutBrandMarkShape()
                    .fill(logoColor)
                    .frame(width: 27, height: 24)
                    .accessibilityHidden(true)
                Text(title)
                    .font(.system(size: 19, weight: .bold))
                    .tracking(-0.3)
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
                        .font(.system(size: 18, weight: .medium))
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
                        .font(.system(size: 18, weight: .medium))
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
                        .font(.system(size: 18, weight: .medium))
                        .foregroundStyle(inkColor)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(pevLocalizedText("ride.action.disconnect"))
                .accessibilityIdentifier("dashboard.disconnect")
            }
        }
        .padding(.leading, 23)
        .padding(.trailing, 11)
        .frame(minHeight: 44)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("dashboard.top.navigation")
    }
}

/// Horizon headroom track (`#40394C` track, fill, and `#FF7464` vertical alarm threshold tick).
struct RideHorizonHeadroomTrack: View {
    let headroomPermille: Int?
    let alarmThresholdPermille: UInt16
    let fillColor: Color

    private static let trackBase = Color(red: 0x40 / 255.0, green: 0x39 / 255.0, blue: 0x4C / 255.0)
    private static let alarmMarker = Color(red: 1.0, green: 0x74 / 255.0, blue: 0x64 / 255.0)

    var body: some View {
        GeometryReader { proxy in
            let width = proxy.size.width
            let alarmFraction = max(0.0, min(1.0, Double(alarmThresholdPermille) / 1_000.0))
            let tickX = max(1, min(width - 1, width * alarmFraction))

            ZStack(alignment: .leading) {
                Capsule()
                    .fill(Self.trackBase)
                    .frame(height: 8)

                if let headroomPermille {
                    let fraction = max(0.0, min(1.0, Double(headroomPermille) / 1_000.0))
                    Capsule()
                        .fill(fillColor)
                        .frame(width: max(0, width * fraction), height: 8)
                }

                RoundedRectangle(cornerRadius: 1, style: .continuous)
                    .fill(Self.alarmMarker)
                    .frame(width: 2, height: 18)
                    .position(x: tickX, y: proxy.size.height / 2)
            }
        }
        .frame(height: 18)
        .accessibilityHidden(true)
    }
}

/// Horizon battery track (`#40394C` track with `#FFF6EC` ivory fill).
struct RideHorizonBatteryTrack: View {
    let batteryPercent: Int?

    private static let trackBase = Color(red: 0x40 / 255.0, green: 0x39 / 255.0, blue: 0x4C / 255.0)
    private static let ivory = Color(red: 1.0, green: 0xF6 / 255.0, blue: 0xEC / 255.0)

    var body: some View {
        GeometryReader { proxy in
            let width = proxy.size.width
            ZStack(alignment: .leading) {
                Capsule()
                    .fill(Self.trackBase)
                    .frame(height: 8)

                if let batteryPercent {
                    let fraction = max(0.0, min(1.0, Double(max(0, min(100, batteryPercent))) / 100.0))
                    Capsule()
                        .fill(Self.ivory)
                        .frame(width: max(0, width * fraction), height: 8)
                }
            }
            .frame(maxHeight: .infinity, alignment: .center)
        }
        .frame(height: 18)
        .accessibilityHidden(true)
    }
}

extension RideHorizonCockpitView where Footer == EmptyView {
    public init(
        heroSpeed: RideCockpitHeroSpeed,
        vehicleKind: MobileVehicleKindDto = .unknown,
        rideLayoutProjection: MobileHorizonRideLayoutProjectionDto? = nil,
        vehicleContext: String? = nil,
        speedActionTitle: String? = nil,
        onSpeedAction: (() -> Void)? = nil,
        powerMilliwatts: Int64? = nil,
        telemetry: TelemetrySnapshot? = nil,
        now: MonotonicMilliseconds? = nil,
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
        useMetricUnits: Bool = false,
        footpad: FootpadTelemetry? = nil,
        showsFootpads: Bool = false,
        operatingProjection: MobileHorizonOperatingProjectionDto? = nil,
        chargePowerWattsText: String? = nil,
        tilesAccessibilityIdentifier: String? = nil,
        sessionStripAccessibilityIdentifier: String? = nil,
        onOpenReadings: (() -> Void)? = nil,
        @ViewBuilder topBar: () -> TopBar
    ) {
        self.init(
            heroSpeed: heroSpeed,
            vehicleKind: vehicleKind,
            rideLayoutProjection: rideLayoutProjection,
            vehicleContext: vehicleContext,
            speedActionTitle: speedActionTitle,
            onSpeedAction: onSpeedAction,
            powerMilliwatts: powerMilliwatts,
            telemetry: telemetry,
            now: now,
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
            useMetricUnits: useMetricUnits,
            footpad: footpad,
            showsFootpads: showsFootpads,
            operatingProjection: operatingProjection,
            chargePowerWattsText: chargePowerWattsText,
            tilesAccessibilityIdentifier: tilesAccessibilityIdentifier,
            sessionStripAccessibilityIdentifier: sessionStripAccessibilityIdentifier,
            onOpenReadings: onOpenReadings,
            topBar: topBar,
            footer: { EmptyView() }
        )
    }
}
