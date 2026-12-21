import CutoutMobile
import SwiftUI

struct BmsAlertIndicator: View {
    @Environment(\.accessibilityDifferentiateWithoutColor) private var differentiateWithoutColor

    let alertLevel: BmsAlertLevel

    static func systemImageName(
        for alertLevel: BmsAlertLevel,
        differentiateWithoutColor: Bool
    ) -> String? {
        return switch alertLevel {
        case .critical:
            differentiateWithoutColor ? "exclamationmark.triangle.fill" : "exclamationmark.triangle"
        case .warning:
            "exclamationmark.triangle"
        case .unknown:
            "questionmark.circle"
        case .nominal:
            nil
        }
    }

    @ViewBuilder
    var body: some View {
        if let systemImageName = Self.systemImageName(
            for: alertLevel,
            differentiateWithoutColor: differentiateWithoutColor
        ) {
            Image(systemName: systemImageName)
                .foregroundStyle(alertColor)
                .accessibilityHidden(true)
        }
    }

    private var alertColor: Color {
        switch alertLevel {
        case .critical: RideHorizonTheme.coral
        case .warning: RideHorizonTheme.amber
        case .unknown: RideHorizonTheme.mutedInk
        case .nominal: RideHorizonTheme.mint
        }
    }
}
