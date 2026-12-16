import CutoutMobile
import CutoutMobileFFI
import SwiftUI

struct PickerDeviceRow: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    let row: DevicePickerRow
    var action: (() -> Void)? = nil
    @State private var showsDetails = false

    private var palette: RideCockpitPaletteTokens {
        environmentPalette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(alignment: .top, spacing: 14) {
                deviceSummary
                if action != nil {
                    Button {
                        showsDetails = true
                    } label: {
                        Image(systemName: "info.circle")
                            .font(.title3)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                            .frame(minWidth: 44, minHeight: 44)
                    }
                    .accessibilityLabel(localizedAppText("picker.details_for_device", row.title))
                    .accessibilityIdentifier("device-picker.details.\(row.id)")
                }
            }
            if let action, row.canConnect {
                HorizonPrimaryButton(localizedAppText("picker.connect"), action: action)
                    .accessibilityIdentifier("device-picker.use.\(row.id)")
                    .accessibilityLabel(localizedAppText("picker.connect_device", row.title))
                    .accessibilityValue(row.secondaryIdentity ?? String(row.id.suffix(4).uppercased()))
                    .accessibilityHint(localizedAppText("picker.use_action.hint"))
            } else {
                Text(row.subtitle)
                    .font(.subheadline)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                Text(row.detail)
                    .font(.subheadline)
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                Text(row.state.actionTitle)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(row.state.isSupported ? RideHorizonTheme.mint : RideHorizonTheme.peach)
            }
        }
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
        .buttonStyle(.plain)
        .sheet(isPresented: $showsDetails) {
            PickerDeviceDetails(row: row)
        }
    }

    private var deviceSummary: some View {
        HStack(spacing: 14) {
            DeviceGlyph(row: row)
                .frame(width: 56, height: 56)
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 4) {
                Text(row.title)
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(row.titleColor)
                if let identity = row.secondaryIdentity {
                    Text(identity)
                        .font(.subheadline)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                        .accessibilityIdentifier("device-picker.identity.\(row.id)")
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .layoutPriority(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}

private struct PickerDeviceDetails: View {
    let row: DevicePickerRow
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    VStack(spacing: 0) {
                        if let name = row.advertisedName {
                            detailPair(label: localizedAppText("picker.advertised_name"), value: name)
                        }
                        detailPair(label: localizedAppText("picker.device_identifier"), value: row.id)
                    }

                    VStack(alignment: .leading, spacing: 10) {
                        HorizonSectionLabel(localizedAppText("picker.detection_details"))
                        Text(row.subtitle)
                            .font(.body)
                            .foregroundStyle(RideHorizonTheme.ink)
                            .fixedSize(horizontal: false, vertical: true)
                        Text(row.detail)
                            .font(.subheadline)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 16)
            }
            .textSelection(.enabled)
            .scrollContentBackground(.hidden)
            .background(RideHorizonTheme.canvas.ignoresSafeArea())
            .foregroundStyle(RideHorizonTheme.ink)
            .horizonScreenCanvas()
            .navigationTitle(row.title)
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(localizedAppText("picker.capture_kind.done")) { dismiss() }
                        .accessibilityIdentifier("device-picker.device-details.done")
                }
            }
        }
        .tint(RideHorizonTheme.peach)
        .accessibilityIdentifier("device-picker.device-details")
    }

    private func detailPair(label: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label)
                .font(.subheadline)
                .foregroundStyle(RideHorizonTheme.mutedInk)
                .fixedSize(horizontal: false, vertical: true)
            Text(value)
                .font(.body.weight(.semibold))
                .foregroundStyle(RideHorizonTheme.peach)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.vertical, 13)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
    }
}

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
        if case .connected(let selected) = connectionState {
            return selected.platformIdentifier.caseInsensitiveCompare(vehicle.platformIdentifier) == .orderedSame
                ? .connected : .saved
        }
        if connectionState.selection?.platformIdentifier == vehicle.platformIdentifier {
            switch connectionState {
            case .identified, .connecting, .retrying:
                return .connecting
            case .failed:
                return .retry
            case .picker, .connected:
                break
            }
        }
        if case .failed = scanStatus, lastAttemptedPlatformID == vehicle.platformIdentifier {
            return .retry
        }
        return .connect
    }
}
