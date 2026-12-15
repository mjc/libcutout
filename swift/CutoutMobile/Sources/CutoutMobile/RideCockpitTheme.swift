import CutoutMobileFFI
import SwiftUI

#if os(iOS)
    import UIKit
#elseif os(macOS)
    import AppKit
#endif

/// Concrete RGBA channel tuple for deterministic palette verification in unit tests.
public struct RideCockpitRgba: Equatable, Sendable {
    public let red: UInt8
    public let green: UInt8
    public let blue: UInt8
    public let alpha: Double

    public init(red: UInt8, green: UInt8, blue: UInt8, alpha: Double = 1) {
        self.red = red
        self.green = green
        self.blue = blue
        self.alpha = alpha
    }

    public var color: Color {
        Color(
            .sRGB,
            red: Double(red) / 255.0,
            green: Double(green) / 255.0,
            blue: Double(blue) / 255.0,
            opacity: alpha
        )
    }
}

/// High-contrast, solid, sunlight-legible Dark and Daylight color tokens for the Ride cockpit.
public struct RideCockpitPaletteTokens: Equatable, Sendable {
    public let palette: MobileRidePaletteDto
    public let colorScheme: ColorScheme
    public let contrast: ColorSchemeContrast

    public let canvas: Color
    public let card: Color
    public let elevatedCard: Color
    public let border: Color
    public let ink: Color
    public let mutedInk: Color
    public let accent: Color
    public let accentInk: Color
    public let safe: Color
    public let caution: Color
    public let alert: Color
    public let barTrack: Color

    public let staleFill: Color
    public let staleInk: Color
    public let staleBorder: Color

    public let warningFill: Color
    public let warningInk: Color
    public let warningBorder: Color

    public let controlFill: Color
    public let controlInk: Color

    public let borderWidth: CGFloat

    /// Concrete sRGB components when the palette defines explicit surface colors; nil for OS semantic colors.
    public let canvasRgba: RideCockpitRgba?
    public let cardRgba: RideCockpitRgba?
    public let inkRgba: RideCockpitRgba?
    public let safeRgba: RideCockpitRgba?
    public let cautionRgba: RideCockpitRgba?
    public let alertRgba: RideCockpitRgba?
    public let accentRgba: RideCockpitRgba?

    public static func resolve(
        palette: MobileRidePaletteDto,
        colorScheme: ColorScheme,
        contrast: ColorSchemeContrast = .standard
    ) -> RideCockpitPaletteTokens {
        let borderWidth: CGFloat = contrast == .increased ? 2 : 1
        let isDark = colorScheme == .dark

        switch palette {
        case .trailPine:
            if isDark {
                let canvas = RideCockpitRgba(red: 0x0C, green: 0x12, blue: 0x0F)
                let card = RideCockpitRgba(red: 0x14, green: 0x1D, blue: 0x18)
                let elevated = RideCockpitRgba(red: 0x1A, green: 0x26, blue: 0x20)
                let border =
                    contrast == .increased
                    ? RideCockpitRgba(red: 0x73, green: 0x8E, blue: 0x7E)
                    : RideCockpitRgba(red: 0x2B, green: 0x3B, blue: 0x32)
                let ink =
                    contrast == .increased
                    ? RideCockpitRgba(red: 0xFF, green: 0xFF, blue: 0xFF)
                    : RideCockpitRgba(red: 0xF3, green: 0xF0, blue: 0xE6)
                let muted =
                    contrast == .increased
                    ? RideCockpitRgba(red: 0xD2, green: 0xD9, blue: 0xD1)
                    : RideCockpitRgba(red: 0xAF, green: 0xBA, blue: 0xB2)
                let safe = RideCockpitRgba(red: 0x5B, green: 0xE3, blue: 0x8A)
                let caution = RideCockpitRgba(red: 0xF5, green: 0xB7, blue: 0x31)
                let alert = RideCockpitRgba(red: 0xF0, green: 0x52, blue: 0x52)
                let track = RideCockpitRgba(red: 0x23, green: 0x31, blue: 0x29)
                let staleFill = RideCockpitRgba(red: 0x24, green: 0x2A, blue: 0x27)
                let warningFill = RideCockpitRgba(red: 0x3A, green: 0x16, blue: 0x16)
                let controlFill = RideCockpitRgba(red: 0x23, green: 0x33, blue: 0x29)

                return RideCockpitPaletteTokens(
                    palette: palette,
                    colorScheme: colorScheme,
                    contrast: contrast,
                    canvas: canvas.color,
                    card: card.color,
                    elevatedCard: elevated.color,
                    border: border.color,
                    ink: ink.color,
                    mutedInk: muted.color,
                    accent: safe.color,
                    accentInk: canvas.color,
                    safe: safe.color,
                    caution: caution.color,
                    alert: alert.color,
                    barTrack: track.color,
                    staleFill: staleFill.color,
                    staleInk: ink.color,
                    staleBorder: border.color,
                    warningFill: warningFill.color,
                    warningInk: ink.color,
                    warningBorder: alert.color,
                    controlFill: controlFill.color,
                    controlInk: safe.color,
                    borderWidth: borderWidth,
                    canvasRgba: canvas,
                    cardRgba: card,
                    inkRgba: ink,
                    safeRgba: safe,
                    cautionRgba: caution,
                    alertRgba: alert,
                    accentRgba: safe
                )
            } else {
                let canvas = RideCockpitRgba(red: 0xF6, green: 0xF5, blue: 0xF0)
                let card = RideCockpitRgba(red: 0xFF, green: 0xFF, blue: 0xFF)
                let elevated = RideCockpitRgba(red: 0xEE, green: 0xED, blue: 0xE6)
                let border =
                    contrast == .increased
                    ? RideCockpitRgba(red: 0x38, green: 0x4A, blue: 0x40)
                    : RideCockpitRgba(red: 0xC6, green: 0xCC, blue: 0xC3)
                let ink = RideCockpitRgba(red: 0x0F, green: 0x1F, blue: 0x17)
                let muted =
                    contrast == .increased
                    ? RideCockpitRgba(red: 0x22, green: 0x36, blue: 0x2C)
                    : RideCockpitRgba(red: 0x41, green: 0x54, blue: 0x4A)
                let safe = RideCockpitRgba(red: 0x12, green: 0x6B, blue: 0x36)
                let caution = RideCockpitRgba(red: 0xB4, green: 0x69, blue: 0x00)
                let alert = RideCockpitRgba(red: 0xB8, green: 0x1D, blue: 0x24)
                let track = RideCockpitRgba(red: 0xDE, green: 0xE1, blue: 0xD8)
                let staleFill = RideCockpitRgba(red: 0xE8, green: 0xE8, blue: 0xE2)
                let warningFill = RideCockpitRgba(red: 0xFC, green: 0xE8, blue: 0xE8)
                let controlFill = RideCockpitRgba(red: 0x0F, green: 0x1F, blue: 0x17)

                return RideCockpitPaletteTokens(
                    palette: palette,
                    colorScheme: colorScheme,
                    contrast: contrast,
                    canvas: canvas.color,
                    card: card.color,
                    elevatedCard: elevated.color,
                    border: border.color,
                    ink: ink.color,
                    mutedInk: muted.color,
                    accent: safe.color,
                    accentInk: card.color,
                    safe: safe.color,
                    caution: caution.color,
                    alert: alert.color,
                    barTrack: track.color,
                    staleFill: staleFill.color,
                    staleInk: ink.color,
                    staleBorder: border.color,
                    warningFill: warningFill.color,
                    warningInk: alert.color,
                    warningBorder: alert.color,
                    controlFill: controlFill.color,
                    controlInk: card.color,
                    borderWidth: borderWidth,
                    canvasRgba: canvas,
                    cardRgba: card,
                    inkRgba: ink,
                    safeRgba: safe,
                    cautionRgba: caution,
                    alertRgba: alert,
                    accentRgba: safe
                )
            }

        case .graphiteSignal:
            if isDark {
                let canvas = RideCockpitRgba(red: 0x11, green: 0x13, blue: 0x12)
                let card = RideCockpitRgba(red: 0x1B, green: 0x1F, blue: 0x1D)
                let elevated = RideCockpitRgba(red: 0x24, green: 0x2A, blue: 0x27)
                let border =
                    contrast == .increased
                    ? RideCockpitRgba(red: 0x7A, green: 0x82, blue: 0x7D)
                    : RideCockpitRgba(red: 0x33, green: 0x39, blue: 0x36)
                let ink =
                    contrast == .increased
                    ? RideCockpitRgba(red: 0xFF, green: 0xFF, blue: 0xFF)
                    : RideCockpitRgba(red: 0xF8, green: 0xF7, blue: 0xEF)
                let muted =
                    contrast == .increased
                    ? RideCockpitRgba(red: 0xD5, green: 0xDA, blue: 0xD6)
                    : RideCockpitRgba(red: 0xAD, green: 0xB3, blue: 0xAF)
                let signalYellow = RideCockpitRgba(red: 0xFF, green: 0xDF, blue: 0x58)
                let safe = RideCockpitRgba(red: 0x5B, green: 0xE3, blue: 0x8A)
                let alert = RideCockpitRgba(red: 0xF0, green: 0x52, blue: 0x52)
                let track = RideCockpitRgba(red: 0x2B, green: 0x31, blue: 0x2E)
                let staleFill = RideCockpitRgba(red: 0x25, green: 0x29, blue: 0x27)
                let warningFill = RideCockpitRgba(red: 0x3B, green: 0x18, blue: 0x18)
                let controlFill = RideCockpitRgba(red: 0x32, green: 0x37, blue: 0x2A)

                return RideCockpitPaletteTokens(
                    palette: palette,
                    colorScheme: colorScheme,
                    contrast: contrast,
                    canvas: canvas.color,
                    card: card.color,
                    elevatedCard: elevated.color,
                    border: border.color,
                    ink: ink.color,
                    mutedInk: muted.color,
                    accent: signalYellow.color,
                    accentInk: canvas.color,
                    safe: safe.color,
                    caution: signalYellow.color,
                    alert: alert.color,
                    barTrack: track.color,
                    staleFill: staleFill.color,
                    staleInk: ink.color,
                    staleBorder: border.color,
                    warningFill: warningFill.color,
                    warningInk: ink.color,
                    warningBorder: alert.color,
                    controlFill: controlFill.color,
                    controlInk: signalYellow.color,
                    borderWidth: borderWidth,
                    canvasRgba: canvas,
                    cardRgba: card,
                    inkRgba: ink,
                    safeRgba: safe,
                    cautionRgba: signalYellow,
                    alertRgba: alert,
                    accentRgba: signalYellow
                )
            } else {
                let canvas = RideCockpitRgba(red: 0xFA, green: 0xF9, blue: 0xF4)
                let card = RideCockpitRgba(red: 0xFF, green: 0xFF, blue: 0xFF)
                let elevated = RideCockpitRgba(red: 0xF0, green: 0xEF, blue: 0xE8)
                let border =
                    contrast == .increased
                    ? RideCockpitRgba(red: 0x3A, green: 0x3E, blue: 0x3C)
                    : RideCockpitRgba(red: 0xCA, green: 0xCC, blue: 0xC6)
                let ink = RideCockpitRgba(red: 0x11, green: 0x13, blue: 0x12)
                let muted =
                    contrast == .increased
                    ? RideCockpitRgba(red: 0x2B, green: 0x2F, blue: 0x2D)
                    : RideCockpitRgba(red: 0x4D, green: 0x52, blue: 0x4F)
                let accent = RideCockpitRgba(red: 0xB4, green: 0x69, blue: 0x00)
                let safe = RideCockpitRgba(red: 0x12, green: 0x6B, blue: 0x36)
                let alert = RideCockpitRgba(red: 0xB8, green: 0x1D, blue: 0x24)
                let track = RideCockpitRgba(red: 0xE2, green: 0xE3, blue: 0xDC)
                let staleFill = RideCockpitRgba(red: 0xEA, green: 0xE9, blue: 0xE3)
                let warningFill = RideCockpitRgba(red: 0xFC, green: 0xE8, blue: 0xE8)

                return RideCockpitPaletteTokens(
                    palette: palette,
                    colorScheme: colorScheme,
                    contrast: contrast,
                    canvas: canvas.color,
                    card: card.color,
                    elevatedCard: elevated.color,
                    border: border.color,
                    ink: ink.color,
                    mutedInk: muted.color,
                    accent: accent.color,
                    accentInk: card.color,
                    safe: safe.color,
                    caution: accent.color,
                    alert: alert.color,
                    barTrack: track.color,
                    staleFill: staleFill.color,
                    staleInk: ink.color,
                    staleBorder: border.color,
                    warningFill: warningFill.color,
                    warningInk: alert.color,
                    warningBorder: alert.color,
                    controlFill: ink.color,
                    controlInk: card.color,
                    borderWidth: borderWidth,
                    canvasRgba: canvas,
                    cardRgba: card,
                    inkRgba: ink,
                    safeRgba: safe,
                    cautionRgba: accent,
                    alertRgba: alert,
                    accentRgba: accent
                )
            }

        case .systemAdaptive:
            let adaptiveBorder: Color
            #if os(iOS)
                let semanticCanvas = Color(uiColor: .systemBackground)
                let semanticCard = Color(uiColor: .secondarySystemBackground)
                let semanticElevated = Color(uiColor: .tertiarySystemBackground)
                let semanticInk = Color(uiColor: .label)
                let semanticMuted = contrast == .increased ? Color(uiColor: .label) : Color(uiColor: .secondaryLabel)
                let semanticSafe = isDark ? Color(uiColor: .systemGreen) : Color(red: 0.0, green: 0.42, blue: 0.18)
                let semanticCaution = isDark ? Color(uiColor: .systemOrange) : Color(red: 0.70, green: 0.36, blue: 0.0)
                let semanticAlert = Color(uiColor: .systemRed)
                let semanticTrack = Color(uiColor: .systemGray4)
                adaptiveBorder =
                    contrast == .increased
                    ? semanticInk.opacity(0.85)
                    : Color(uiColor: .separator)
            #else
                let semanticCanvas = RideHorizonTheme.canvas
                let semanticCard = RideHorizonTheme.cardSurface
                let semanticElevated = RideHorizonTheme.cardSurface
                let semanticInk = RideHorizonTheme.ink
                let semanticMuted = contrast == .increased ? semanticInk : Color.secondary
                let semanticSafe = isDark ? RideHorizonTheme.mint : Color(red: 0.0, green: 0.42, blue: 0.18)
                let semanticCaution = isDark ? RideHorizonTheme.amber : Color(red: 0.70, green: 0.36, blue: 0.0)
                let semanticAlert = RideHorizonTheme.coral
                let semanticTrack = Color.secondary.opacity(0.28)
                adaptiveBorder =
                    contrast == .increased
                    ? semanticInk.opacity(0.85)
                    : Color.secondary.opacity(0.5)
            #endif

            return RideCockpitPaletteTokens(
                palette: palette,
                colorScheme: colorScheme,
                contrast: contrast,
                canvas: semanticCanvas,
                card: semanticCard,
                elevatedCard: semanticElevated,
                border: adaptiveBorder,
                ink: semanticInk,
                mutedInk: semanticMuted,
                accent: isDark ? RideHorizonTheme.amber : semanticInk,
                accentInk: isDark ? .black : semanticCanvas,
                safe: semanticSafe,
                caution: semanticCaution,
                alert: semanticAlert,
                barTrack: semanticTrack,
                staleFill: semanticElevated,
                staleInk: semanticInk,
                staleBorder: adaptiveBorder,
                warningFill: isDark
                    ? Color(red: 0.28, green: 0.08, blue: 0.08) : Color(red: 0.99, green: 0.90, blue: 0.90),
                warningInk: isDark ? .white : semanticAlert,
                warningBorder: semanticAlert,
                controlFill: Color.white.opacity(0.14),
                controlInk: isDark ? RideHorizonTheme.peach : semanticCanvas,
                borderWidth: contrast == .increased ? 2.5 : 1.5,
                canvasRgba: nil,
                cardRgba: nil,
                inkRgba: nil,
                safeRgba: nil,
                cautionRgba: nil,
                alertRgba: nil,
                accentRgba: nil
            )
        }
    }

    public func headroomColor(permille: Int?, alarmThresholdPermille: UInt16) -> Color {
        guard let permille else { return mutedInk }
        let alarm = Int(alarmThresholdPermille)
        if permille <= alarm {
            return alert
        }
        let cautionCeiling = max(alarm + 150, 350)
        if permille <= cautionCeiling {
            return caution
        }
        return safe
    }
}

private struct RideCockpitPaletteTokensEnvironmentKey: EnvironmentKey {
    static let defaultValue: RideCockpitPaletteTokens? = nil
}

extension EnvironmentValues {
    public var rideCockpitPaletteTokens: RideCockpitPaletteTokens? {
        get { self[RideCockpitPaletteTokensEnvironmentKey.self] }
        set { self[RideCockpitPaletteTokensEnvironmentKey.self] = newValue }
    }
}

func rideAccessibilityValue(_ parts: [String]) -> String {
    parts.filter { !$0.isEmpty }.formatted(.list(type: .and))
}
