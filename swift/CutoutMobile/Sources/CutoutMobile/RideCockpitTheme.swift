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

/// High-contrast Horizon color tokens for the Ride cockpit.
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

    /// Concrete sRGB components for the fixed Horizon palette.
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
        let canvas = RideCockpitRgba(red: 0x12, green: 0x10, blue: 0x19)
        let card = RideCockpitRgba(red: 0x1C, green: 0x17, blue: 0x25)
        let elevatedCard = RideCockpitRgba(red: 0x24, green: 0x1D, blue: 0x2D)
        let border =
            contrast == .increased
            ? RideCockpitRgba(red: 0xFF, green: 0xAD, blue: 0x83)
            : elevatedCard
        let ink = RideCockpitRgba(red: 0xFF, green: 0xF5, blue: 0xE8)
        let mutedInk = RideCockpitRgba(red: 0x9C, green: 0x8F, blue: 0xA8)
        let accent = RideCockpitRgba(red: 0xFF, green: 0xAD, blue: 0x83)
        let safe = RideCockpitRgba(red: 0x7D, green: 0xE2, blue: 0xB8)
        let caution = RideCockpitRgba(red: 0xF5, green: 0xB7, blue: 0x31)
        let alert = RideCockpitRgba(red: 0xFF, green: 0x6B, blue: 0x6B)
        let warningFill = RideCockpitRgba(red: 0x2E, green: 0x1A, blue: 0x22)

        return RideCockpitPaletteTokens(
            palette: palette,
            colorScheme: colorScheme,
            contrast: contrast,
            canvas: canvas.color,
            card: card.color,
            elevatedCard: elevatedCard.color,
            border: border.color,
            ink: ink.color,
            mutedInk: mutedInk.color,
            accent: accent.color,
            accentInk: canvas.color,
            safe: safe.color,
            caution: caution.color,
            alert: alert.color,
            barTrack: elevatedCard.color,
            staleFill: card.color,
            staleInk: ink.color,
            staleBorder: border.color,
            warningFill: warningFill.color,
            warningInk: ink.color,
            warningBorder: alert.color,
            controlFill: card.color,
            controlInk: accent.color,
            borderWidth: contrast == .increased ? 2 : 1,
            canvasRgba: canvas,
            cardRgba: card,
            inkRgba: ink,
            safeRgba: safe,
            cautionRgba: caution,
            alertRgba: alert,
            accentRgba: accent
        )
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

/// Resolves the active `RideCockpitPaletteTokens` from the SwiftUI environment,
/// falling back to the default Horizon palette for the current scheme and contrast.
@propertyWrapper
public struct ResolvedRideCockpitPalette: DynamicProperty {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    public init() {}

    public var wrappedValue: RideCockpitPaletteTokens {
        environmentPalette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }
}

func rideAccessibilityValue(_ parts: [String]) -> String {
    parts.filter { !$0.isEmpty }.formatted(.list(type: .and))
}
