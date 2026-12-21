import CutoutMobile
import CutoutMobileFFI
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

struct DevicePickerGarageSection: View {
    let vehicles: [MobileGarageVehicleDto]
    let connectionState: ConnectionState
    let scanStatus: DevicePickerScanStatus
    let lastAttemptedPlatformID: String?
    let onConnect: (MobileGarageVehicleDto) -> Void
    let onRename: (String, String?) -> Void
    let onRemove: (String) -> Void
    var onEdit: ((MobileGarageVehicleDto) -> Void)? = nil

    var body: some View {
        if !vehicles.isEmpty {
            VStack(alignment: .leading, spacing: 12) {
                HorizonSectionLabel(localizedAppText("garage.section.title"))
                    .accessibilityIdentifier("device-picker.garage-header")

                ForEach(Array(vehicles.enumerated()), id: \.element.platformIdentifier) { index, vehicle in
                    GarageVehicleCard(
                        vehicle: vehicle,
                        actionState: actionState(for: vehicle),
                        isPrimary: index == 0,
                        onConnect: { onConnect(vehicle) },
                        onRename: { nickname in onRename(vehicle.platformIdentifier, nickname) },
                        onRemove: { onRemove(vehicle.platformIdentifier) },
                        onEdit: onEdit.map { edit in { edit(vehicle) } }
                    )
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("device-picker.garage-section")
        }
    }

    func actionState(for vehicle: MobileGarageVehicleDto) -> GarageVehicleConnectionActionState {
        GarageRouteView.actionState(
            for: vehicle,
            connectionState: connectionState,
            scanStatus: scanStatus,
            lastAttemptedPlatformID: lastAttemptedPlatformID
        )
    }
}
