import CutoutMobile
import CutoutMobileFFI
import SwiftUI

struct DevicePickerView: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    let scanState: DevicePickerScanState?
    var connectionPhase: SessionConnectionPhase? = nil
    let pair: (DevicePickerRow) -> Void
    let openSetup: () -> Void
    var connectionState: ConnectionState = .picker
    var garageVehicles: [MobileGarageVehicleDto] = []
    var connectGarageVehicle: (MobileGarageVehicleDto) -> Void = { _ in }
    var renameGarageVehicle: (String, String?) -> Void = { _, _ in }
    var removeGarageVehicle: (String) -> Void = { _ in }
    var startDemo: (MobileDemoVehicleProfileDto) -> Void = { _ in }
    @State private var lastAttemptedGaragePlatformID: String?

    private var renderedScanState: DevicePickerScanState {
        scanState ?? DevicePickerScanState(status: .idle, rows: [])
    }

    private var palette: RideCockpitPaletteTokens {
        environmentPalette
            ?? RideCockpitPaletteTokens.resolve(
                palette: .systemAdaptive,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
    }

    private var sections: DevicePickerSections {
        renderedScanState.sections
    }

    var visibleNearbyRows: [DevicePickerRow] {
        let garagePlatformIDs = Set(garageVehicles.map { $0.platformIdentifier.lowercased() })
        return (sections.supported + sections.probeRecommended).filter {
            !garagePlatformIDs.contains($0.id.lowercased())
        }
    }

    var body: some View {
        ScrollViewReader { proxy in
            PevDashboardScaffold(
                sectionTitle: localizedAppText("picker.section.setup"),
                bottomPadding: 24,
                allowsVerticalScroll: true,
                contentSpacing: 20,
                horizontalPadding: 24,
                showsHeader: false
            ) {
                HStack(alignment: .firstTextBaseline) {
                    PevDashboardBrand()
                    Spacer()
                    Button(action: openSetup) {
                        Image(systemName: "gearshape")
                            .font(.title3)
                            .frame(minWidth: 44, minHeight: 44)
                    }
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(PevColors.primaryText)
                    .accessibilityIdentifier("device-picker.open-setup")
                    .accessibilityLabel(localizedAppText("picker.section.setup"))
                    .accessibilityHint(localizedAppText("setup.open.hint"))
                }
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("dashboard.top.navigation")

                PevScreenTitleBlock(
                    title: localizedAppText("picker.title"),
                    subtitle: garageVehicles.isEmpty ? localizedAppText("picker.subtitle.nearby_devices") : ""
                )

                VStack(alignment: .leading, spacing: 18) {
                    DevicePickerGarageSection(
                        vehicles: garageVehicles,
                        connectionState: connectionState,
                        scanStatus: renderedScanState.status,
                        lastAttemptedPlatformID: lastAttemptedGaragePlatformID,
                        onConnect: { vehicle in
                            lastAttemptedGaragePlatformID = vehicle.platformIdentifier
                            connectGarageVehicle(vehicle)
                        },
                        onRename: renameGarageVehicle,
                        onRemove: removeGarageVehicle
                    )

                    let nearbyRows = visibleNearbyRows
                    if !garageVehicles.isEmpty {
                        PevDashboardSectionLabel(
                            title: localizedAppText("picker.subtitle.nearby_devices"),
                            font: .headline.weight(.semibold)
                        )
                    }

                    HStack(spacing: 10) {
                        if connectionPresentation.showsActivity {
                            ProgressView()
                                .tint(palette.accent)
                                .accessibilityHidden(true)
                        } else if let symbol = connectionPresentation.symbolName {
                            Image(systemName: symbol)
                                .foregroundStyle(palette.accent)
                                .accessibilityHidden(true)
                        }
                        Text(connectionPresentation.title)
                            .font(.subheadline)
                            .foregroundStyle(palette.mutedInk)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityElement(children: .combine)
                    .id("device-picker.connection-status")
                    .accessibilityIdentifier("device-picker.connection-status")

                    deviceSection(
                        rows: nearbyRows,
                        action: pair
                    )

                    DevicePickerDemoSection(onSelectProfile: startDemo)

                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .onChange(of: connectionPhase) {
                proxy.scrollTo("device-picker.connection-status", anchor: .top)
            }
        }
        .foregroundStyle(palette.ink)
        .buttonStyle(.plain)
        .tint(palette.accent)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("device-picker.screen")
    }

    @ViewBuilder
    private func deviceSection(
        rows: [DevicePickerRow],
        action: @escaping (DevicePickerRow) -> Void
    ) -> some View {
        if !rows.isEmpty {
            VStack(spacing: 12) {
                ForEach(rows) { row in
                    PickerDeviceRow(row: row, action: { action(row) })
                }
            }
        }
    }

    private var connectionPresentation: DevicePickerConnectionPresentation {
        DevicePickerConnectionPresentation(scanState: scanState, phase: connectionPhase)
    }
}
