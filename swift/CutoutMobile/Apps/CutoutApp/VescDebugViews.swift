import CutoutMobile
import SwiftUI

struct VescDebugScreenView: View {
    let snapshot: VescRideSnapshot?
    let phase: SessionConnectionPhase
    let notificationCount: UInt64
    let captureStatusText: String?
    let connectionStatusText: String?

    private var rows: [RideKeyValueRow] {
        vescDebugRows(snapshot, phase: phase, notificationCount: notificationCount)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                HorizonScreenHeader(
                    style: .detail(onBack: nil), title: snapshot?.title ?? localizedAppText("vesc.debug.title"),
                    subtitle: captureStatusText ?? connectionStatusText ?? phase.displayText
                )
                VStack(spacing: 0) {
                    ForEach(rows) { row in
                        HStack(alignment: .firstTextBaseline, spacing: 12) {
                            Text(row.label).foregroundStyle(RideHorizonTheme.mutedInk)
                            Spacer(minLength: 8)
                            Text(row.value).foregroundStyle(RideHorizonTheme.peach).monospacedDigit()
                        }
                        .font(.subheadline)
                        .padding(.vertical, 13)
                        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(row.label)
                        .accessibilityValue(row.accessibilityValueText)
                        .accessibilityIdentifier("dashboard.key-value.\(row.id)")
                    }
                }
                .padding(.horizontal, 20)
                HorizonInfoBox("Live ride and controller diagnostics for this connection.")
                    .padding(.horizontal, 20)
                    .padding(.top, 16)
            }
        }
        .horizonScreenCanvas()
        .accessibilityElement(children: .contain)
    }
}
