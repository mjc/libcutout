import CutoutMobile
import SwiftUI

struct ManualPickerRow: View {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let row: DevicePickerRow
    var accessibilityLabelText: String { row.title }
    var accessibilityValueText: String { row.state.actionTitle }

    var body: some View {
        Group {
            if dynamicTypeSize.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 10) {
                    title
                    statusLabel
                }
            } else {
                HStack {
                    title
                    Spacer()
                    statusLabel
                }
            }
        }
        .padding(.horizontal, 4)
        .padding(.vertical, 10)
        .frame(minHeight: 64)
        .frame(maxWidth: .infinity)
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
        .padding(.top, 2)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilityLabelText)
        .accessibilityValue(accessibilityValueText)
    }

    private var title: some View {
        Text(row.title)
            .font(.body.weight(.semibold))
            .foregroundStyle(RideHorizonTheme.ink)
    }

    private var statusLabel: some View {
        Text(row.state.actionTitle)
            .font(.caption.weight(.semibold))
            .foregroundStyle(row.state.isSupported ? RideHorizonTheme.mint : RideHorizonTheme.peach)
    }
}
