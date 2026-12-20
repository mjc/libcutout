import SwiftUI

enum WatchHorizonPalette {
    static let canvas = Color(red: 0x12 / 255, green: 0x10 / 255, blue: 0x19 / 255)
    static let valleyFloor = Color(red: 0x10 / 255, green: 0x0E / 255, blue: 0x18 / 255)
    static let padBank = Color(red: 0x11 / 255, green: 0x0F / 255, blue: 0x19 / 255)
    static let card = Color(red: 0x19 / 255, green: 0x19 / 255, blue: 0x1B / 255)
    static let circularCard = Color(red: 0x19 / 255, green: 0x16 / 255, blue: 0x22 / 255)
    static let ink = Color(red: 0xFF / 255, green: 0xF6 / 255, blue: 0xEC / 255)
    static let mutedInk = Color(red: 0xC4 / 255, green: 0xBC / 255, blue: 0xCF / 255)
    static let gold = Color(red: 0xFF / 255, green: 0xAC / 255, blue: 0x76 / 255)
    static let blue = Color(red: 0x91 / 255, green: 0xD9 / 255, blue: 0xFF / 255)
    static let green = Color(red: 0x69 / 255, green: 0xE7 / 255, blue: 0xD0 / 255)
    static let red = Color(red: 0xFF / 255, green: 0x77 / 255, blue: 0x6D / 255)
    static let amber = Color(red: 0xFF / 255, green: 0xC0 / 255, blue: 0x63 / 255)
    static let quietHero = Color(red: 0xC9 / 255, green: 0xD4 / 255, blue: 0xE4 / 255)
    static let quietSub = Color(red: 0x98 / 255, green: 0xA8 / 255, blue: 0xC2 / 255)
    static let alertInk = Color(red: 0x21 / 255, green: 0x15 / 255, blue: 0x22 / 255)
    static let recoveredPill = Color(red: 0x10 / 255, green: 0x10 / 255, blue: 0x1E / 255).opacity(0.93)
    static let barTrack = Color(red: 0x30 / 255, green: 0x30 / 255, blue: 0x34 / 255)
    static let chartBaseline = Color(red: 0x34 / 255, green: 0x34 / 255, blue: 0x38 / 255)
    static let roadBase = Color(red: 0x43 / 255, green: 0x39 / 255, blue: 0x55 / 255)
    static let padCrest = Color(red: 0x71 / 255, green: 0x67 / 255, blue: 0x7B / 255)
    static let padRingOff = Color(red: 0x6A / 255, green: 0x60 / 255, blue: 0x79 / 255)
    static let toggleOn = Color(red: 0x32 / 255, green: 0xBB / 255, blue: 0x57 / 255)
    static let toggleOff = Color(red: 0x38 / 255, green: 0x38 / 255, blue: 0x3D / 255)
    static let readoutShadow = Color(red: 0x16 / 255, green: 0x0D / 255, blue: 0x2C / 255).opacity(0.45)

    static func hex(_ value: UInt32, opacity: Double = 1.0) -> Color {
        Color(
            red: Double((value >> 16) & 0xFF) / 255,
            green: Double((value >> 8) & 0xFF) / 255,
            blue: Double(value & 0xFF) / 255
        ).opacity(opacity)
    }

    static func headroomColor(_ margin: Double?, criticalThreshold: Double = 10, warningThreshold: Double = 15) -> Color
    {
        guard let margin else { return mutedInk }
        if margin < criticalThreshold { return red }
        if margin < warningThreshold { return amber }
        return blue
    }

    static func headroomColor(for frame: WatchSnapshot?) -> Color {
        guard let frame, frame.rideMode == .balance, frame.margin != nil else { return mutedInk }
        switch frame.headroomSeverity() {
        case .critical: return red
        case .caution: return amber
        case .healthy: return blue
        }
    }
}

enum WatchHorizonSkyPreset: String, CaseIterable, Sendable {
    case sunset, dawn, dusk, night, alpine, amber

    struct Colors: Sendable {
        let sky: [Color]
        let glow: Color
        let far: Color
        let middle: Color
        let near: Color
        let trail: Color
        let sunX: CGFloat
        let sunY: CGFloat
        let starCount: Int
        let isMoon: Bool
    }

    var colors: Colors {
        switch self {
        case .sunset:
            Colors(
                sky: [
                    WatchHorizonPalette.hex(0x110F27), WatchHorizonPalette.hex(0x49305A),
                    WatchHorizonPalette.hex(0xFD885B), WatchHorizonPalette.hex(0xFFE2A4),
                ],
                glow: WatchHorizonPalette.hex(0xFFE2A4),
                far: WatchHorizonPalette.hex(0xBA5369),
                middle: WatchHorizonPalette.hex(0x743B58),
                near: WatchHorizonPalette.hex(0x402442),
                trail: WatchHorizonPalette.hex(0xFF9D66),
                sunX: 147, sunY: 144, starCount: 39, isMoon: false)
        case .dawn:
            Colors(
                sky: [
                    WatchHorizonPalette.hex(0x101333), WatchHorizonPalette.hex(0x444687),
                    WatchHorizonPalette.hex(0xEA8FA9), WatchHorizonPalette.hex(0xFFDDBA),
                ],
                glow: WatchHorizonPalette.hex(0xFFDDBA),
                far: WatchHorizonPalette.hex(0xA05887),
                middle: WatchHorizonPalette.hex(0x613D76),
                near: WatchHorizonPalette.hex(0x312C5E),
                trail: WatchHorizonPalette.hex(0xFFB17E),
                sunX: 61, sunY: 144, starCount: 39, isMoon: false)
        case .dusk:
            Colors(
                sky: [
                    WatchHorizonPalette.hex(0x0A102A), WatchHorizonPalette.hex(0x334077),
                    WatchHorizonPalette.hex(0x956DBB), WatchHorizonPalette.hex(0xFFBD9C),
                ],
                glow: WatchHorizonPalette.hex(0xFFBD9C),
                far: WatchHorizonPalette.hex(0x76569A),
                middle: WatchHorizonPalette.hex(0x453D7A),
                near: WatchHorizonPalette.hex(0x22244E),
                trail: WatchHorizonPalette.hex(0xFFBDA2),
                sunX: 160, sunY: 144, starCount: 39, isMoon: false)
        case .night:
            Colors(
                sky: [
                    WatchHorizonPalette.hex(0x050817), WatchHorizonPalette.hex(0x0C1737),
                    WatchHorizonPalette.hex(0x254572), WatchHorizonPalette.hex(0x5C82AB),
                ],
                glow: WatchHorizonPalette.hex(0x5C82AB),
                far: WatchHorizonPalette.hex(0x304B79),
                middle: WatchHorizonPalette.hex(0x202F58),
                near: WatchHorizonPalette.hex(0x161C3D),
                trail: WatchHorizonPalette.hex(0x84BBFF),
                sunX: 159, sunY: 124, starCount: 76, isMoon: true)
        case .alpine:
            Colors(
                sky: [
                    WatchHorizonPalette.hex(0x09213E), WatchHorizonPalette.hex(0x285675),
                    WatchHorizonPalette.hex(0x72C8DB), WatchHorizonPalette.hex(0xFFF1CF),
                ],
                glow: WatchHorizonPalette.hex(0xFFF1CF),
                far: WatchHorizonPalette.hex(0x417899),
                middle: WatchHorizonPalette.hex(0x28506D),
                near: WatchHorizonPalette.hex(0x183452),
                trail: WatchHorizonPalette.hex(0xFFB372),
                sunX: 55, sunY: 144, starCount: 0, isMoon: false)
        case .amber:
            Colors(
                sky: [
                    WatchHorizonPalette.hex(0x20142C), WatchHorizonPalette.hex(0x643049),
                    WatchHorizonPalette.hex(0xEE754B), WatchHorizonPalette.hex(0xFFDA7A),
                ],
                glow: WatchHorizonPalette.hex(0xFFDA7A),
                far: WatchHorizonPalette.hex(0xB85147),
                middle: WatchHorizonPalette.hex(0x6A3044),
                near: WatchHorizonPalette.hex(0x391E34),
                trail: WatchHorizonPalette.hex(0xFFBD60),
                sunX: 93, sunY: 144, starCount: 39, isMoon: false)
        }
    }

    static func resolve(for frame: WatchSnapshot, dimmed: Bool) -> WatchHorizonSkyPreset {
        if dimmed { return .night }
        if frame.state == .charging { return .dusk }
        if frame.isParked { return .amber }
        switch frame.rideMode {
        case .drive: return .alpine
        case .balance: return frame.hasPadSurface ? .dawn : .sunset
        case .unavailable: return .sunset
        }
    }
}

struct WatchHorizonGeometry: Sendable {
    struct Star: Sendable {
        let x: CGFloat
        let y: CGFloat
        let radius: CGFloat
        let warm: Bool
    }

    struct Pine: Sendable {
        let x: CGFloat
        let y: CGFloat
        let scale: CGFloat
    }

    struct ForegroundDot: Sendable {
        let x: CGFloat
        let y: CGFloat
        let radius: CGFloat
    }

    static let referenceSize = CGSize(width: 210, height: 248)
    static let shared = WatchHorizonGeometry()

    let stars76: [Star]
    let pines: [Pine]
    let foregroundDots: [ForegroundDot]

    private static func seed(_ index: Int) -> Double {
        let value = abs(sin(Double(index) * 19.37) * 71582.413)
        return value - floor(value)
    }

    private init() {
        stars76 = (0..<76).map { i in
            Star(
                x: 4 + Self.seed(i + 2) * 202,
                y: Self.seed(314 + i) * 125,
                radius: 0.28 + Self.seed(i + 101) * 0.69,
                warm: i % 4 == 0
            )
        }
        pines = (0..<38).map { i in
            let x = i % 2 != 0 ? Self.seed(i + 332) * 54 : 210 - Self.seed(i + 332) * 51
            let edge = min(x, 210 - x)
            let height = (6 + Self.seed(i + 891) * 19) * (1 - edge / 67)
            return Pine(x: x, y: 153 + edge * 0.3, scale: height / 26)
        }
        foregroundDots = (0..<19).map { i in
            ForegroundDot(
                x: 18 + Self.seed(i + 129) * 171,
                y: 153 + Self.seed(i + 44) * 11,
                radius: 0.36 + Self.seed(i + 75) * 0.47
            )
        }
    }

    static let farRidgePath: Path = closedRidge([
        (-2, 139), (13, 134), (18, 135), (37, 124), (53, 136), (59, 135), (81, 147), (105, 139),
        (110, 141), (133, 131), (148, 142), (157, 144), (176, 128), (182, 132), (206, 120), (212, 125),
    ])

    static let cliffHighlightPath: Path = {
        var path = Path()
        for poly in [
            [(13.0, 134.0), (37, 124), (30, 132), (24, 131), (21, 135)],
            [(112, 141), (133, 131), (129, 136), (124, 136), (121, 140)],
            [(158, 144), (176, 128), (172, 138), (169, 136)],
        ] {
            guard let first = poly.first else { continue }
            path.move(to: CGPoint(x: first.0, y: first.1))
            for pt in poly.dropFirst() { path.addLine(to: CGPoint(x: pt.0, y: pt.1)) }
            path.closeSubpath()
        }
        return path
    }()

    static let middleRidgePath: Path = closedRidge([
        (-2, 129), (18, 141), (26, 138), (57, 148), (71, 145), (97, 154), (125, 148),
        (138, 151), (161, 147), (194, 137), (212, 143),
    ])

    static let nearRidgePath: Path = closedRidge([
        (-2, 144), (25, 151), (51, 150), (73, 157), (98, 160), (139, 155), (157, 155),
        (193, 145), (213, 138),
    ])

    static let valleyPath: Path = {
        // M-2 148 Q42 153 65 160 T138 161 Q174 161 212 146 V249 H-2 Z
        var p = Path()
        p.move(to: CGPoint(x: -2, y: 148))
        p.addQuadCurve(to: CGPoint(x: 65, y: 160), control: CGPoint(x: 42, y: 153))
        p.addQuadCurve(to: CGPoint(x: 138, y: 161), control: CGPoint(x: 88, y: 167))
        p.addQuadCurve(to: CGPoint(x: 212, y: 146), control: CGPoint(x: 174, y: 161))
        p.addLine(to: CGPoint(x: 212, y: 249))
        p.addLine(to: CGPoint(x: -2, y: 249))
        p.closeSubpath()
        return p
    }()

    static let pineShape: Path = {
        // M0 -26L-4 -15H-2L-6 -10H-3L-8 -3H-5L-9 2H9L5 -3H8L3 -10H6L2 -15H4Z
        var p = Path()
        let pts: [(CGFloat, CGFloat)] = [
            (0, -26), (-4, -15), (-2, -15), (-6, -10), (-3, -10), (-8, -3), (-5, -3),
            (-9, 2), (9, 2), (5, -3), (8, -3), (3, -10), (6, -10), (2, -15), (4, -15),
        ]
        p.move(to: CGPoint(x: pts[0].0, y: pts[0].1))
        for pt in pts.dropFirst() { p.addLine(to: CGPoint(x: pt.0, y: pt.1)) }
        p.closeSubpath()
        return p
    }()

    static let cloudStreaksPath: Path = {
        // M16 119h49l-17 1.7z M108 131h70l-28 2z M140 112h62l-43 1.5z M-10 130h55l-18 1.5z
        var p = Path()
        for (x, y, w, tipOffset, h) in [
            (16.0, 119.0, 49.0, -17.0, 1.7),
            (108.0, 131.0, 70.0, -28.0, 2.0),
            (140.0, 112.0, 62.0, -43.0, 1.5),
            (-10.0, 130.0, 55.0, -18.0, 1.5),
        ] {
            p.move(to: CGPoint(x: x, y: y))
            p.addLine(to: CGPoint(x: x + w, y: y))
            p.addLine(to: CGPoint(x: x + w + tipOffset, y: y + h))
            p.closeSubpath()
        }
        return p
    }()

    static let roadPath: Path = {
        // M58 196 C191 176 141 178 98 174 S82 168 115 166 S113 162 126 158
        var p = Path()
        p.move(to: CGPoint(x: 58, y: 196))
        p.addCurve(to: CGPoint(x: 98, y: 174), control1: CGPoint(x: 191, y: 176), control2: CGPoint(x: 141, y: 178))
        p.addCurve(to: CGPoint(x: 115, y: 166), control1: CGPoint(x: 55, y: 170), control2: CGPoint(x: 82, y: 168))
        p.addCurve(to: CGPoint(x: 126, y: 158), control1: CGPoint(x: 148, y: 164), control2: CGPoint(x: 113, y: 162))
        return p
    }()

    static let padCurveLeft: Path = {
        // M-1 153 Q18 158 35 171 T92 191
        var p = Path()
        p.move(to: CGPoint(x: -1, y: 153))
        p.addQuadCurve(to: CGPoint(x: 35, y: 171), control: CGPoint(x: 18, y: 158))
        p.addQuadCurve(to: CGPoint(x: 92, y: 191), control: CGPoint(x: 52, y: 184))
        return p
    }()

    static let padBankLeft: Path = {
        var p = padCurveLeft
        p.addLine(to: CGPoint(x: 94, y: 198))
        p.addLine(to: CGPoint(x: -2, y: 198))
        p.closeSubpath()
        return p
    }()

    static let chargeArcPath: Path = {
        // M23 101 A88 88 0 0 1 187 101
        var p = Path()
        p.move(to: CGPoint(x: 23, y: 101))
        p.addSvgArc(to: CGPoint(x: 187, y: 101), rx: 88, ry: 88, largeArc: false, sweep: true)
        return p
    }()

    static func moonPath(sunX: CGFloat, sunY: CGFloat) -> Path {
        // M${sunX+4} ${sunY-12}a13 13 0 1 0 9 20a15 15 0 0 1 -9 -20
        var p = Path()
        let start = CGPoint(x: sunX + 4, y: sunY - 12)
        let mid = CGPoint(x: start.x + 9, y: start.y + 20)
        p.move(to: start)
        p.addSvgArc(to: mid, rx: 13, ry: 13, largeArc: true, sweep: false)
        p.addSvgArc(to: start, rx: 15, ry: 15, largeArc: false, sweep: true)
        p.closeSubpath()
        return p
    }

    private static func closedRidge(_ points: [(CGFloat, CGFloat)]) -> Path {
        var p = Path()
        guard let first = points.first else { return p }
        p.move(to: CGPoint(x: first.0, y: first.1))
        for pt in points.dropFirst() { p.addLine(to: CGPoint(x: pt.0, y: pt.1)) }
        p.addLine(to: CGPoint(x: points.last?.0 ?? 212, y: 249))
        p.addLine(to: CGPoint(x: -2, y: 249))
        p.closeSubpath()
        return p
    }
}

extension Path {
    /// Converts SVG endpoint-parameterized elliptical arc (`A`/`a`) to `Path` curves.
    mutating func addSvgArc(
        to end: CGPoint,
        rx rawRx: CGFloat,
        ry rawRy: CGFloat,
        largeArc: Bool,
        sweep: Bool
    ) {
        let start = currentPoint ?? .zero
        guard start != end, rawRx > 0, rawRy > 0 else {
            addLine(to: end)
            return
        }
        var rx = rawRx
        var ry = rawRy
        let dx2 = (start.x - end.x) / 2
        let dy2 = (start.y - end.y) / 2
        let lambda = (dx2 * dx2) / (rx * rx) + (dy2 * dy2) / (ry * ry)
        if lambda > 1 {
            let root = sqrt(lambda)
            rx *= root
            ry *= root
        }
        let rx2 = rx * rx
        let ry2 = ry * ry
        let x1p2 = dx2 * dx2
        let y1p2 = dy2 * dy2
        let num = max(0, rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2)
        let den = rx2 * y1p2 + ry2 * x1p2
        let factor = (largeArc == sweep ? -1.0 : 1.0) * sqrt(den > 0 ? num / den : 0)
        let cxp = factor * ((rx * dy2) / ry)
        let cyp = factor * (-(ry * dx2) / rx)
        let cx = cxp + (start.x + end.x) / 2
        let cy = cyp + (start.y + end.y) / 2
        let startAngle = atan2((dy2 - cyp) / ry, (dx2 - cxp) / rx)
        var delta = atan2((-dy2 - cyp) / ry, (-dx2 - cxp) / rx) - startAngle
        if !sweep && delta > 0 { delta -= 2 * .pi }
        if sweep && delta < 0 { delta += 2 * .pi }
        if abs(rx - ry) < 0.001 {
            addArc(
                center: CGPoint(x: cx, y: cy),
                radius: rx,
                startAngle: .radians(startAngle),
                endAngle: .radians(startAngle + delta),
                clockwise: !sweep)
        } else {
            let steps = max(8, Int(ceil(abs(delta) / (.pi / 12))))
            for i in 1...steps {
                let theta = startAngle + delta * Double(i) / Double(steps)
                addLine(to: CGPoint(x: cx + rx * cos(theta), y: cy + ry * sin(theta)))
            }
        }
    }
}

enum WatchHorizonMotion {
    static func alternateEaseInOut(elapsed: TimeInterval, duration: TimeInterval) -> Double {
        guard duration > 0 else { return 0 }
        let phase = (elapsed / duration).truncatingRemainder(dividingBy: 2)
        let normalized = phase < 0 ? phase + 2 : phase
        let linear = normalized <= 1 ? normalized : 2 - normalized
        // Cubic ease-in-out approximating CSS ease-in-out.
        return linear < 0.5 ? 4 * linear * linear * linear : 1 - pow(-2 * linear + 2, 3) / 2
    }
}

struct WatchHorizonMountainView: View {
    let preset: WatchHorizonSkyPreset
    let sunRadius: CGFloat
    let litAmount: Double
    let trailColorOverride: Color?
    let isFlowing: Bool
    let isNightMode: Bool
    let isOffline: Bool
    let footpad: WatchSnapshot.Footpad?
    var reduceMotion = false

    @State private var motionStart = Date()

    var body: some View {
        let motionPaused = reduceMotion || isNightMode || isOffline
        let interval = isFlowing ? (1.0 / 30.0) : (1.0 / 10.0)
        TimelineView(.animation(minimumInterval: interval, paused: motionPaused)) { timeline in
            let elapsed = motionPaused ? 0 : max(0, timeline.date.timeIntervalSince(motionStart))
            Canvas { context, size in
                let scaleX = size.width / WatchHorizonGeometry.referenceSize.width
                let scaleY = size.height / WatchHorizonGeometry.referenceSize.height
                let u = min(scaleX, scaleY)
                let mapTransform = CGAffineTransform(scaleX: scaleX, y: scaleY)
                let colors = preset.colors
                let geometry = WatchHorizonGeometry.shared

                // 1. Sky
                let skyRect = CGRect(x: 0, y: 0, width: size.width, height: 177 * scaleY)
                context.fill(
                    Path(skyRect),
                    with: .linearGradient(
                        Gradient(colors: colors.sky),
                        startPoint: CGPoint(x: 0, y: 0),
                        endPoint: CGPoint(x: 0, y: skyRect.maxY)
                    )
                )

                // 2. Twinkling stars
                if colors.starCount > 0 {
                    let twinkle =
                        motionPaused
                        ? 1.0 : 1.0 - 0.58 * WatchHorizonMotion.alternateEaseInOut(elapsed: elapsed, duration: 5.0)
                    for star in geometry.stars76.prefix(colors.starCount) {
                        let r = max(0.35, star.radius * u)
                        let rect = CGRect(x: star.x * scaleX - r, y: star.y * scaleY - r, width: r * 2, height: r * 2)
                        let starColor =
                            star.warm
                            ? WatchHorizonPalette.hex(0xFFDFAB, opacity: twinkle)
                            : WatchHorizonPalette.hex(0xFFF5ED, opacity: 0.6 * twinkle)
                        context.fill(Path(ellipseIn: rect), with: .color(starColor))
                    }
                }

                // 3. Halo + Celestial body
                let haloCenter = CGPoint(x: colors.sunX * scaleX, y: colors.sunY * scaleY)
                let haloR = (colors.isMoon ? 25.0 : 67.0) * u
                context.fill(
                    Path(
                        ellipseIn: CGRect(
                            x: haloCenter.x - haloR, y: haloCenter.y - haloR, width: haloR * 2, height: haloR * 2)),
                    with: .radialGradient(
                        Gradient(colors: [colors.glow.opacity(0.85), colors.glow.opacity(0)]),
                        center: haloCenter,
                        startRadius: 0,
                        endRadius: haloR
                    )
                )
                if colors.isMoon {
                    context.fill(
                        WatchHorizonGeometry.moonPath(sunX: colors.sunX, sunY: colors.sunY).applying(mapTransform),
                        with: .color(WatchHorizonPalette.hex(0xCEE5FF))
                    )
                } else {
                    let r = sunRadius * u
                    context.fill(
                        Path(ellipseIn: CGRect(x: haloCenter.x - r, y: haloCenter.y - r, width: r * 2, height: r * 2)),
                        with: .color(WatchHorizonPalette.hex(0xFFF3BF))
                    )
                }

                // 4. Drifting cloud streaks
                let driftX =
                    motionPaused
                    ? 0.0 : (-14.0 + 28.0 * WatchHorizonMotion.alternateEaseInOut(elapsed: elapsed, duration: 13.0))
                let cloudTransform = CGAffineTransform(translationX: driftX, y: 0).concatenating(mapTransform)
                context.fill(
                    WatchHorizonGeometry.cloudStreaksPath.applying(cloudTransform),
                    with: .color(WatchHorizonPalette.hex(0xFFEBCF, opacity: 0.26))
                )

                // 5. Mountain ridges & valley
                context.fill(WatchHorizonGeometry.farRidgePath.applying(mapTransform), with: .color(colors.far))
                context.fill(
                    WatchHorizonGeometry.cliffHighlightPath.applying(mapTransform),
                    with: .color(colors.glow.opacity(0.46)))
                context.fill(WatchHorizonGeometry.middleRidgePath.applying(mapTransform), with: .color(colors.middle))
                context.fill(WatchHorizonGeometry.nearRidgePath.applying(mapTransform), with: .color(colors.near))

                let valleyRect = CGRect(x: 0, y: 146 * scaleY, width: size.width, height: 103 * scaleY)
                context.fill(
                    WatchHorizonGeometry.valleyPath.applying(mapTransform),
                    with: .linearGradient(
                        Gradient(colors: [colors.near, WatchHorizonPalette.canvas, WatchHorizonPalette.valleyFloor]),
                        startPoint: CGPoint(x: 0, y: valleyRect.minY),
                        endPoint: CGPoint(x: 0, y: size.height)
                    )
                )

                // 6. Pines
                let pineFill = WatchHorizonPalette.hex(0x111124)
                for pine in geometry.pines {
                    let pt = CGAffineTransform(translationX: pine.x, y: pine.y)
                        .scaledBy(x: pine.scale, y: pine.scale)
                        .concatenating(mapTransform)
                    context.fill(WatchHorizonGeometry.pineShape.applying(pt), with: .color(pineFill))
                }

                // 7. Foreground dots
                let dotColor = WatchHorizonPalette.hex(0xFFDB98, opacity: 0.74)
                for d in geometry.foregroundDots {
                    let r = max(0.35, d.radius * u)
                    context.fill(
                        Path(ellipseIn: CGRect(x: d.x * scaleX - r, y: d.y * scaleY - r, width: r * 2, height: r * 2)),
                        with: .color(dotColor)
                    )
                }

                // 8. Winding road & charge/ride trail
                let road = WatchHorizonGeometry.roadPath.applying(mapTransform)
                context.stroke(
                    road,
                    with: .color(WatchHorizonPalette.roadBase),
                    style: StrokeStyle(lineWidth: 2.9 * u, lineCap: .round, lineJoin: .round)
                )
                let clampedAmount = min(1, max(0, isOffline ? 0 : litAmount))
                let activeTrailColor = trailColorOverride ?? colors.trail
                if clampedAmount > 0 {
                    let litRoad = WatchHorizonGeometry.roadPath.trimmedPath(from: 0, to: clampedAmount).applying(
                        mapTransform)
                    context.drawLayer { layer in
                        layer.opacity = 0.76
                        layer.addFilter(.blur(radius: 2.6 * u))
                        layer.stroke(
                            litRoad,
                            with: .color(activeTrailColor),
                            style: StrokeStyle(lineWidth: 7.0 * u, lineCap: .round, lineJoin: .round)
                        )
                    }
                    context.stroke(
                        litRoad,
                        with: .color(activeTrailColor),
                        style: StrokeStyle(lineWidth: 2.4 * u, lineCap: .round, lineJoin: .round)
                    )
                    context.stroke(
                        litRoad,
                        with: .color(WatchHorizonPalette.hex(0xFFF9D9)),
                        style: StrokeStyle(lineWidth: 0.86 * u, lineCap: .round, lineJoin: .round)
                    )
                }

                if isFlowing && !motionPaused && clampedAmount > 0 {
                    let t = (elapsed / 4.0).truncatingRemainder(dividingBy: 1.0)
                    let lead = t * (clampedAmount + 0.06)
                    let segStart = max(0, lead - 0.06)
                    let segEnd = min(clampedAmount, lead)
                    if segEnd > segStart {
                        let sparkOpacity: Double = t < 0.12 ? t / 0.12 : (t > 0.85 ? max(0, (1 - t) / 0.15) : 1.0)
                        let sparkPath = WatchHorizonGeometry.roadPath
                            .trimmedPath(from: segStart, to: segEnd)
                            .applying(mapTransform)
                        context.stroke(
                            sparkPath,
                            with: .color(WatchHorizonPalette.hex(0xFFFDF7, opacity: sparkOpacity)),
                            style: StrokeStyle(lineWidth: 2.7 * u, lineCap: .round, lineJoin: .round)
                        )
                    }
                }

                // 9. Bottom shade
                context.fill(
                    Path(CGRect(x: 0, y: 182 * scaleY, width: size.width, height: 66 * scaleY)),
                    with: .linearGradient(
                        Gradient(colors: [
                            WatchHorizonPalette.valleyFloor.opacity(0),
                            WatchHorizonPalette.valleyFloor,
                            WatchHorizonPalette.valleyFloor,
                        ]),
                        startPoint: CGPoint(x: 0, y: 182 * scaleY),
                        endPoint: CGPoint(x: 0, y: size.height)
                    )
                )

                // 10. Optional Refloat footpad ridges & independent contact badges
                if !isOffline && !isNightMode, let footpad, footpad.mode != .hidden {
                    drawFootpads(in: &context, size: size, footpad: footpad, scaleX: scaleX, scaleY: scaleY, u: u)
                }
            }
        }
        .opacity(isNightMode ? 0.48 : (isOffline ? 0.65 : 1.0))
        .saturation(isOffline ? 0.1 : 1.0)
        .background(WatchHorizonPalette.canvas)
    }

    private func drawFootpads(
        in context: inout GraphicsContext,
        size: CGSize,
        footpad: WatchSnapshot.Footpad,
        scaleX: CGFloat,
        scaleY: CGFloat,
        u: CGFloat
    ) {
        let leftMap = CGAffineTransform(scaleX: scaleX, y: scaleY)
        let rightMap = CGAffineTransform(translationX: 210, y: 0)
            .scaledBy(x: -1, y: 1)
            .concatenating(leftMap)
        let unknownPad = footpad.mode == .unavailable
        let ridgeGradient = Gradient(colors: [
            WatchHorizonPalette.hex(0xEC5D46),
            WatchHorizonPalette.gold,
            WatchHorizonPalette.hex(0xFFF6CB),
        ])

        let sides:
            [(transform: CGAffineTransform, badgeX: CGFloat, label: String, contact: Bool?, intensity: Double?)] = [
                (
                    leftMap, 20, unknownPad || footpad.leftContact == nil ? "?" : "L", footpad.leftContact,
                    footpad.leftIntensity
                ),
                (
                    rightMap, 190, unknownPad || footpad.rightContact == nil ? "?" : "R", footpad.rightContact,
                    footpad.rightIntensity
                ),
            ]

        for side in sides {
            context.fill(
                WatchHorizonGeometry.padBankLeft.applying(side.transform),
                with: .color(WatchHorizonPalette.padBank)
            )
            context.stroke(
                WatchHorizonGeometry.padCurveLeft.applying(side.transform),
                with: .color(WatchHorizonPalette.padCrest),
                style: StrokeStyle(
                    lineWidth: 1.5 * u,
                    lineCap: .round,
                    lineJoin: .round,
                    dash: unknownPad ? [4 * u, 5 * u] : []
                )
            )
            if footpad.mode == .analog, let intensity = side.intensity, intensity > 0 {
                let clamped = min(1, max(0, intensity))
                let rawGlow = WatchHorizonGeometry.padCurveLeft.trimmedPath(from: 0, to: clamped)
                let rawRect = rawGlow.boundingRect
                let startPt = CGPoint(x: rawRect.minX, y: rawRect.midY).applying(side.transform)
                let endPt = CGPoint(x: max(rawRect.minX + 1, rawRect.maxX), y: rawRect.midY).applying(side.transform)
                let glowPath = rawGlow.applying(side.transform)
                context.drawLayer { layer in
                    layer.opacity = 0.2 + 0.6 * clamped
                    layer.addFilter(.blur(radius: 2.6 * u))
                    layer.stroke(
                        glowPath,
                        with: .linearGradient(ridgeGradient, startPoint: startPt, endPoint: endPt),
                        style: StrokeStyle(lineWidth: (8 + 10 * clamped) * u, lineCap: .round)
                    )
                }
                context.drawLayer { layer in
                    layer.opacity = 0.54 + 0.46 * clamped
                    layer.stroke(
                        glowPath,
                        with: .linearGradient(ridgeGradient, startPoint: startPt, endPoint: endPt),
                        style: StrokeStyle(lineWidth: (1 + 6 * clamped) * u, lineCap: .round)
                    )
                }
            }

            let center = CGPoint(x: side.badgeX * scaleX, y: 178 * scaleY)
            let outerR = 10.0 * u
            let innerR = 8.5 * u
            let active = side.contact == true
            context.fill(
                Path(
                    ellipseIn: CGRect(x: center.x - outerR, y: center.y - outerR, width: outerR * 2, height: outerR * 2)
                ),
                with: .color(active ? WatchHorizonPalette.ink : WatchHorizonPalette.padRingOff)
            )
            context.fill(
                Path(
                    ellipseIn: CGRect(x: center.x - innerR, y: center.y - innerR, width: innerR * 2, height: innerR * 2)
                ),
                with: .color(active ? WatchHorizonPalette.ink : WatchHorizonPalette.canvas)
            )
            let badgeText = Text(side.label)
                .font(.system(size: 11 * u, weight: .semibold))
                .foregroundColor(active ? WatchHorizonPalette.canvas : WatchHorizonPalette.ink)
            context.draw(badgeText, at: center)
        }
    }
}

/// Static Horizon valley backdrop for WidgetKit rectangular and Smart Stack accessories.
struct WatchHorizonValleyCardBackdrop: View {
    let quiet: Bool
    let night: Bool

    var body: some View {
        Canvas { context, size in
            let sx = size.width / 188.0
            let sy = size.height / 98.0
            let u = min(sx, sy)
            let m = CGAffineTransform(scaleX: sx, y: sy)

            let skyColors: [Color] =
                quiet
                ? [
                    WatchHorizonPalette.hex(0x111019), WatchHorizonPalette.hex(0x242330),
                    WatchHorizonPalette.hex(0x393843),
                ]
                : night
                    ? [
                        WatchHorizonPalette.hex(0x111631), WatchHorizonPalette.hex(0x39376B),
                        WatchHorizonPalette.hex(0xB580A6),
                    ]
                    : [
                        WatchHorizonPalette.hex(0x242039), WatchHorizonPalette.hex(0x8A415E),
                        WatchHorizonPalette.hex(0xFFAB70),
                    ]

            context.fill(
                Path(CGRect(x: 0, y: 0, width: size.width, height: 60 * sy)),
                with: .linearGradient(
                    Gradient(stops: [
                        .init(color: skyColors[0], location: 0),
                        .init(color: skyColors[1], location: 0.56),
                        .init(color: skyColors[2], location: 1.0),
                    ]),
                    startPoint: .zero,
                    endPoint: CGPoint(x: 0, y: 60 * sy)
                )
            )

            if !quiet {
                let sunCenter = CGPoint(x: 146 * sx, y: 49 * sy)
                let haloR = 23 * u
                let discR = 13 * u
                context.fill(
                    Path(
                        ellipseIn: CGRect(
                            x: sunCenter.x - haloR, y: sunCenter.y - haloR, width: haloR * 2, height: haloR * 2)),
                    with: .color(WatchHorizonPalette.hex(0xFFDA9E, opacity: 0.145))
                )
                context.fill(
                    Path(
                        ellipseIn: CGRect(
                            x: sunCenter.x - discR, y: sunCenter.y - discR, width: discR * 2, height: discR * 2)),
                    with: .color(night ? WatchHorizonPalette.hex(0xECE4FF) : WatchHorizonPalette.hex(0xFFF1BF))
                )
                for (dx, dy, r) in [(104.0, 21.0, 0.8), (125.0, 32.0, 0.75), (174.0, 29.0, 1.0)] {
                    let sr = r * u
                    context.fill(
                        Path(ellipseIn: CGRect(x: dx * sx - sr, y: dy * sy - sr, width: sr * 2, height: sr * 2)),
                        with: .color(WatchHorizonPalette.ink)
                    )
                }
            }

            let ridge1Color =
                quiet
                ? WatchHorizonPalette.hex(0x2A2936)
                : night ? WatchHorizonPalette.hex(0x715C90) : WatchHorizonPalette.hex(0xB55F68)
            let ridge2Color =
                quiet
                ? WatchHorizonPalette.hex(0x22202C)
                : night ? WatchHorizonPalette.hex(0x453568) : WatchHorizonPalette.hex(0x723957)
            let ridge3Color = WatchHorizonPalette.hex(0x312443)
            let ridge4Color = WatchHorizonPalette.hex(0x191624)

            context.fill(
                ridge([(0, 46), (69, 40), (89, 49), (112, 37), (140, 53), (155, 50), (174, 39), (188, 46)]).applying(m),
                with: .color(ridge1Color))
            context.fill(
                ridge([(0, 52), (58, 40), (87, 55), (118, 48), (143, 57), (167, 54), (188, 43)]).applying(m),
                with: .color(ridge2Color))
            context.fill(
                ridge([(0, 47), (40, 54), (81, 50), (109, 56), (144, 58), (164, 56), (188, 50)]).applying(m),
                with: .color(ridge3Color))

            var front = Path()
            front.move(to: CGPoint(x: 0, y: 52))
            front.addQuadCurve(to: CGPoint(x: 129, y: 65), control: CGPoint(x: 64, y: 45))
            front.addQuadCurve(to: CGPoint(x: 188, y: 55), control: CGPoint(x: 174, y: 59))
            front.addLine(to: CGPoint(x: 188, y: 98))
            front.addLine(to: CGPoint(x: 0, y: 98))
            front.closeSubpath()
            context.fill(front.applying(m), with: .color(ridge4Color))

            var trail = Path()
            trail.move(to: CGPoint(x: 145, y: 58))
            trail.addCurve(
                to: CGPoint(x: 129, y: 66), control1: CGPoint(x: 129, y: 61), control2: CGPoint(x: 166, y: 62))
            trail.addCurve(to: CGPoint(x: 117, y: 75), control1: CGPoint(x: 92, y: 70), control2: CGPoint(x: 95, y: 73))
            trail.addCurve(
                to: CGPoint(x: 81, y: 98), control1: CGPoint(x: 139, y: 77), control2: CGPoint(x: 142, y: 83))
            let mappedTrail = trail.applying(m)

            if !quiet {
                context.stroke(
                    mappedTrail,
                    with: .color(WatchHorizonPalette.hex(0xFFB376, opacity: 0.2)),
                    style: StrokeStyle(lineWidth: 6 * u, lineCap: .round, lineJoin: .round)
                )
            }
            let trailColor =
                quiet
                ? WatchHorizonPalette.hex(0x908B9D)
                : night ? WatchHorizonPalette.hex(0xDDC8FF) : WatchHorizonPalette.gold
            context.stroke(
                mappedTrail,
                with: .color(trailColor),
                style: StrokeStyle(lineWidth: 1.75 * u, lineCap: .round, lineJoin: .round)
            )

            // Left-to-right readability shade
            context.fill(
                Path(CGRect(origin: .zero, size: size)),
                with: .linearGradient(
                    Gradient(stops: [
                        .init(color: WatchHorizonPalette.hex(0x0E0B19, opacity: 0.9), location: 0),
                        .init(color: WatchHorizonPalette.hex(0x0E0B19, opacity: 0), location: 0.72),
                    ]),
                    startPoint: .zero,
                    endPoint: CGPoint(x: size.width, y: 0)
                )
            )
        }
    }

    private func ridge(_ points: [(CGFloat, CGFloat)]) -> Path {
        var p = Path()
        guard let first = points.first else { return p }
        p.move(to: CGPoint(x: first.0, y: first.1))
        for pt in points.dropFirst() { p.addLine(to: CGPoint(x: pt.0, y: pt.1)) }
        p.addLine(to: CGPoint(x: 188, y: 98))
        p.addLine(to: CGPoint(x: 0, y: 98))
        p.closeSubpath()
        return p
    }
}

/// Static miniature mountain and trail outline for circular WidgetKit complications.
struct WatchHorizonCircularBackdrop: View {
    let showScenery: Bool
    let progress: Double?
    let accent: Color

    var body: some View {
        Canvas { context, size in
            let side = min(size.width, size.height)
            let center = CGPoint(x: size.width / 2, y: size.height / 2)
            let s = side / 58.0

            let discR = 29 * s
            context.fill(
                Path(ellipseIn: CGRect(x: center.x - discR, y: center.y - discR, width: discR * 2, height: discR * 2)),
                with: .color(WatchHorizonPalette.circularCard)
            )

            if let progress {
                let r = 27 * s
                let start = Angle.radians(-2.15 - .pi / 2)
                let end = Angle.radians(-2.15 + 4.3 - .pi / 2)
                let activeEnd = Angle.radians(-2.15 + 4.3 * min(1, max(0, progress)) - .pi / 2)

                var track = Path()
                track.addArc(center: center, radius: r, startAngle: start, endAngle: end, clockwise: false)
                context.stroke(
                    track, with: .color(accent.opacity(0.22)), style: StrokeStyle(lineWidth: 3.3 * s, lineCap: .round))

                if progress > 0 {
                    var fill = Path()
                    fill.addArc(center: center, radius: r, startAngle: start, endAngle: activeEnd, clockwise: false)
                    context.stroke(fill, with: .color(accent), style: StrokeStyle(lineWidth: 3.3 * s, lineCap: .round))
                }
            }

            if showScenery {
                let t = CGAffineTransform(translationX: center.x, y: center.y).scaledBy(x: s, y: s)
                var mountain = Path()
                mountain.move(to: CGPoint(x: -18, y: 8))
                mountain.addLine(to: CGPoint(x: -11, y: 5))
                mountain.addLine(to: CGPoint(x: -3, y: 9))
                mountain.addLine(to: CGPoint(x: 7, y: 5))
                mountain.addLine(to: CGPoint(x: 18, y: 8))
                context.stroke(
                    mountain.applying(t),
                    with: .color(WatchHorizonPalette.hex(0x6B4962)),
                    style: StrokeStyle(lineWidth: 1.5 * s, lineCap: .round, lineJoin: .round)
                )

                var trail = Path()
                trail.move(to: CGPoint(x: -13, y: 10))
                trail.addQuadCurve(to: CGPoint(x: 3, y: 11), control: CGPoint(x: -5, y: 8))
                trail.addQuadCurve(to: CGPoint(x: 13, y: 10), control: CGPoint(x: 11, y: 14))
                context.stroke(
                    trail.applying(t),
                    with: .color(WatchHorizonPalette.gold),
                    style: StrokeStyle(lineWidth: 1.3 * s, lineCap: .round, lineJoin: .round)
                )
            }
        }
    }
}
