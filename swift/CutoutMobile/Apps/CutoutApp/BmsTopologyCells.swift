import CutoutMobile
import SwiftUI

func bmsGroupAccessibilityValue(_ value: String, isHighlighted: Bool) -> String {
    isHighlighted
        ? localizedAppText("bms.group.accessibility.highlighted", value)
        : value
}

extension View {
    fileprivate func bmsGroupAccessibility(
        _ group: BmsGroupSnapshot,
        isHighlighted: Bool
    ) -> some View {
        accessibilityElement(children: .combine)
            .accessibilityLabel(group.accessibilityLabel)
            .accessibilityValue(
                bmsGroupAccessibilityValue(group.accessibilityValue, isHighlighted: isHighlighted)
            )
            .accessibilityHint(group.detailSelectionAccessibilityHint)
            .accessibilityIdentifier("bms.group.\(group.index)")
            .accessibilityAddTraits(isHighlighted ? .isSelected : [])
    }
}

struct BmsStripCell: View {
    @ScaledMetric(relativeTo: .caption) private var minimumHeight = 60.0

    let group: BmsGroupSnapshot
    let isHighlighted: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 2) {
                HStack(spacing: 2) {
                    if let pack = group.packNumber, let reading = group.packReadingIndex {
                        Text("P\(pack) · \(reading.formatted(.number.precision(.integerLength(2...))))")
                    } else {
                        Text(group.index, format: .number.precision(.integerLength(2...)))
                    }
                    BmsAlertIndicator(alertLevel: group.alertLevel)
                }
                .font(.caption2)
                .foregroundStyle(RideHorizonTheme.mutedInk)
                Text(group.voltageMetricValue.displayText)
                    .font(.callout.weight(.semibold))
                    .monospacedDigit()
            }
            .frame(maxWidth: .infinity, minHeight: minimumHeight)
            .background(RideHorizonTheme.inputFill, in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(strokeColor, lineWidth: 1))
            .overlay(alignment: .topTrailing) {
                if isHighlighted {
                    Image(systemName: "scope")
                        .font(.caption2.weight(.bold))
                        .padding(4)
                        .accessibilityHidden(true)
                }
            }
        }
        .buttonStyle(.plain)
        .bmsGroupAccessibility(group, isHighlighted: isHighlighted)
    }

    private var strokeColor: Color {
        if isHighlighted { return RideHorizonTheme.peach }
        return switch group.alertLevel {
        case .critical:
            Color(red: 0xFF / 255, green: 0x7D / 255, blue: 0x74 / 255)
        case .warning:
            Color(red: 0xFF / 255, green: 0xC0 / 255, blue: 0x72 / 255)
        case .nominal, .unknown:
            RideHorizonTheme.inputBorder.opacity(0.5)
        }
    }
}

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
        case .critical: Color(red: 0xFF / 255, green: 0x7D / 255, blue: 0x74 / 255)
        case .warning: Color(red: 0xFF / 255, green: 0xC0 / 255, blue: 0x72 / 255)
        case .unknown: RideHorizonTheme.mutedInk
        case .nominal: RideHorizonTheme.mint
        }
    }
}
