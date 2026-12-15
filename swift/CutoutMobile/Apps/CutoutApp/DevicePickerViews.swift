import CutoutMobile
import CutoutMobileFFI
import SwiftUI

struct DevicePickerView: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    let scanState: DevicePickerScanState?
    var connectionPhase: SessionConnectionPhase? = nil
    let pair: (DevicePickerRow) -> Void
    var openSetup: () -> Void = {}
    var connectionState: ConnectionState = .picker
    var garageVehicles: [MobileGarageVehicleDto] = []
    var connectGarageVehicle: (MobileGarageVehicleDto) -> Void = { _ in }
    var renameGarageVehicle: (String, String?) -> Void = { _, _ in }
    var removeGarageVehicle: (String) -> Void = { _ in }
    var startDemo: (MobileDemoVehicleProfileDto) -> Void = { _ in }
    var lastSavedRide: MobileRideMapHistorySummaryDto? = nil
    var lastSavedRideThumbnails: [MobileRouteThumbnailPointDto]? = nil
    var lastSavedRideVehicleName: (String) -> String? = { _ in nil }
    var rideAutostartEnabled: Bool? = nil
    var rideAutostartBusy: Bool = false
    var rideAutostartError: Bool = false
    var onLoadDevicesData: () async -> Void = {}
    var onSetRideAutostart: (Bool) -> Void = { _ in }
    var onRetryRideAutostart: () -> Void = {}
    var onOpenGarage: () -> Void = {}
    var onOpenLastRide: (String) -> Void = { _ in }
    var onOpenPermissions: () -> Void = {}
    var onOpenMap: () -> Void = {}
    @State private var lastAttemptedGaragePlatformID: String?
    @State private var showsNearbyVehicles = false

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

    private var isBluetoothBlocked: Bool {
        switch connectionPhase {
        case .bluetoothPermissionDenied, .bluetoothUnavailable:
            true
        default:
            false
        }
    }

    private var headerSubtitle: String {
        if connectionPhase == .bluetoothPermissionDenied {
            return localizedAppText("picker.status.bluetooth_permission_denied")
        }
        if case .bluetoothUnavailable = connectionPhase {
            return localizedAppText("picker.status.bluetooth_unavailable")
        }
        if garageVehicles.isEmpty {
            return localizedAppText("picker.subtitle.nearby_devices")
        }
        return connectionPresentation.title
    }

    var body: some View {
        ScrollViewReader { proxy in
            PevDashboardScaffold(
                sectionTitle: localizedAppText("navigation.tab.devices"),
                bottomPadding: 24,
                allowsVerticalScroll: true,
                contentSpacing: 18,
                horizontalPadding: 24,
                showsHeader: false
            ) {
                HStack(alignment: .firstTextBaseline) {
                    PevDashboardBrand()
                    Spacer()
                }
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("dashboard.top.navigation")

                PevScreenTitleBlock(
                    title: localizedAppText("navigation.tab.devices"),
                    subtitle: headerSubtitle
                )

                VStack(alignment: .leading, spacing: 16) {
                    if isBluetoothBlocked {
                        bluetoothRecoveryCard
                    }

                    if let primaryVehicle = garageVehicles.first {
                        lastConnectedHeroCard(vehicle: primaryVehicle)
                    }

                    if rideAutostartEnabled != nil || rideAutostartError || !garageVehicles.isEmpty {
                        recordOnConnectCard
                    }

                    if !garageVehicles.isEmpty {
                        garageNavigationRow
                        findAnotherVehicleToggle
                    }

                    if garageVehicles.isEmpty || showsNearbyVehicles {
                        nearbyScanSection
                    }

                    if let lastSavedRide {
                        lastRideShortcutSection(ride: lastSavedRide)
                    }

                    DevicePickerDemoSection(onSelectProfile: startDemo)

                    if isBluetoothBlocked {
                        Button(action: onOpenMap) {
                            HStack(spacing: 12) {
                                Image(systemName: "map")
                                    .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                                    .accessibilityHidden(true)
                                Text(localizedAppText("picker.open_map"))
                                    .font(.body.weight(.semibold))
                                Spacer()
                                Image(systemName: "chevron.right")
                                    .font(.footnote.weight(.semibold))
                                    .foregroundStyle(palette.mutedInk)
                                    .accessibilityHidden(true)
                            }
                            .padding(.horizontal, 16)
                            .frame(maxWidth: .infinity, minHeight: 54, alignment: .leading)
                            .background(PevDashboardCardBackground(cornerRadius: 18))
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("picker.open-map")
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .onChange(of: connectionPhase) { _, phase in
                if case .connecting = phase {
                    proxy.scrollTo("device-picker.connection-status", anchor: .top)
                }
            }
        }
        .foregroundStyle(palette.ink)
        .buttonStyle(.plain)
        .tint(palette.accent)
        .task {
            await onLoadDevicesData()
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("device-picker.screen")
    }

    private var bluetoothRecoveryCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(
                localizedAppText(
                    connectionPhase == .bluetoothPermissionDenied
                        ? "picker.announcement.bluetooth_permission_denied"
                        : "picker.announcement.bluetooth_unavailable"
                )
            )
            .font(.subheadline)
            .foregroundStyle(palette.ink)
            .fixedSize(horizontal: false, vertical: true)

            Button(action: onOpenPermissions) {
                Text(localizedAppText("ride_map.review_permissions"))
                    .font(.headline.weight(.bold))
                    .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                    .frame(maxWidth: .infinity, minHeight: 56)
                    .background(
                        RideMapHorizonColors.warmApricotFill,
                        in: RoundedRectangle(cornerRadius: 16, style: .continuous)
                    )
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("picker.bluetooth.review-permissions")
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(PevDashboardCardBackground(cornerRadius: 20))
    }

    private func lastConnectedHeroCard(vehicle: MobileGarageVehicleDto) -> some View {
        let actionState = garageActionState(for: vehicle)
        let title = trimmedNickname(vehicle) ?? vehicle.displayName
        let isNearby = isVehicleNearby(vehicle)

        return VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .center, spacing: 14) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(localizedAppText("picker.last_connected"))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(RideMapHorizonColors.warmApricotFill)

                    Text(title)
                        .font(.title2.weight(.bold))
                        .foregroundStyle(palette.ink)
                        .lineLimit(dynamicTypeSize.isAccessibilitySize ? 2 : 1)

                    Text(vescVehicleKindText(vehicle.vehicleKind))
                        .font(.subheadline)
                        .foregroundStyle(palette.mutedInk)

                    HStack(spacing: 6) {
                        Circle()
                            .fill(isNearby ? PevColors.green : palette.mutedInk.opacity(0.55))
                            .frame(width: 8, height: 8)
                            .accessibilityHidden(true)
                        Text(
                            localizedAppText(
                                isNearby ? "picker.presence.nearby" : "picker.presence.out_of_reach"
                            )
                        )
                        .font(.caption.weight(.medium))
                        .foregroundStyle(isNearby ? PevColors.green : palette.mutedInk)
                    }
                    .padding(.top, 2)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                GarageVehicleSilhouette(vehicleKind: vehicle.vehicleKind)
                    .frame(width: 60, height: 60)
            }

            Button {
                lastAttemptedGaragePlatformID = vehicle.platformIdentifier
                connectGarageVehicle(vehicle)
            } label: {
                HStack(spacing: 8) {
                    if actionState == .connecting {
                        ProgressView()
                            .tint(RideMapHorizonColors.warmApricotInk)
                            .accessibilityHidden(true)
                    }
                    Text(actionState.title)
                        .font(.headline.weight(.bold))
                }
                .foregroundStyle(
                    actionState.isActionable ? RideMapHorizonColors.warmApricotInk : palette.ink
                )
                .frame(maxWidth: .infinity, minHeight: 56)
                .background(
                    actionState.isActionable ? RideMapHorizonColors.warmApricotFill : palette.elevatedCard,
                    in: RoundedRectangle(cornerRadius: 16, style: .continuous)
                )
            }
            .buttonStyle(.plain)
            .disabled(!actionState.isActionable)
            .accessibilityLabel("\(actionState.title), \(title)")
            .accessibilityIdentifier("picker.last-vehicle.connect")
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(PevDashboardCardBackground(cornerRadius: 22))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("picker.last-vehicle.card")
    }

    private var recordOnConnectCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let enabled = rideAutostartEnabled {
                Toggle(
                    localizedAppText("setup.record_on_connect"),
                    isOn: Binding(
                        get: { enabled },
                        set: { onSetRideAutostart($0) }
                    )
                )
                .font(.body.weight(.semibold))
                .tint(RideMapHorizonColors.warmApricotFill)
                .disabled(rideAutostartBusy)
                .accessibilityIdentifier("setup.ride-autostart")
                .accessibilityHint(localizedAppText("setup.ride_autostart.hint"))
            } else if !rideAutostartError {
                HStack {
                    Text(localizedAppText("setup.record_on_connect"))
                        .font(.body.weight(.semibold))
                    Spacer()
                    ProgressView()
                }
            }
            if rideAutostartError {
                Text(
                    localizedAppText(
                        rideAutostartEnabled == nil
                            ? "setup.ride_autostart.load_failed"
                            : "setup.ride_autostart.save_failed"
                    )
                )
                .font(.footnote)
                .foregroundStyle(.red)
                .accessibilityIdentifier("setup.ride-autostart.error")
                if rideAutostartEnabled == nil {
                    Button(localizedAppText("setup.ride_autostart.retry"), action: onRetryRideAutostart)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                        .disabled(rideAutostartBusy)
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(PevDashboardCardBackground(cornerRadius: 18))
    }

    private var garageNavigationRow: some View {
        Button(action: onOpenGarage) {
            HStack(spacing: 12) {
                Image(systemName: "door.garage.closed")
                    .font(.title3)
                    .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                    .frame(width: 28)
                    .accessibilityHidden(true)

                VStack(alignment: .leading, spacing: 2) {
                    Text(pevLocalizedText("garage.section.title"))
                        .font(.body.weight(.semibold))
                        .foregroundStyle(palette.ink)
                    Text(localizedAppText("picker.garage.manage_subtitle"))
                        .font(.caption)
                        .foregroundStyle(palette.mutedInk)
                }

                Spacer(minLength: 8)

                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(palette.mutedInk)
                    .accessibilityHidden(true)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: 56, alignment: .leading)
            .background(PevDashboardCardBackground(cornerRadius: 18))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("picker.garage")
    }

    private var findAnotherVehicleToggle: some View {
        Button {
            showsNearbyVehicles.toggle()
        } label: {
            HStack(spacing: 12) {
                Image(systemName: "antenna.radiowaves.left.and.right")
                    .font(.title3)
                    .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                    .frame(width: 28)
                    .accessibilityHidden(true)

                Text(localizedAppText("picker.find_another_vehicle"))
                    .font(.body.weight(.semibold))
                    .foregroundStyle(palette.ink)

                Spacer(minLength: 8)

                Image(systemName: showsNearbyVehicles ? "chevron.down" : "chevron.right")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(palette.mutedInk)
                    .accessibilityHidden(true)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: 56, alignment: .leading)
            .background(PevDashboardCardBackground(cornerRadius: 18))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("picker.find-another-vehicle")
    }

    @ViewBuilder
    private var nearbyScanSection: some View {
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

        deviceSection(rows: nearbyRows, action: pair)
    }

    private func lastRideShortcutSection(ride: MobileRideMapHistorySummaryDto) -> some View {
        let title = RideMapMetricFormatting.vehicleLabel(
            identity: ride.associatedVehicle ?? ride.candidateVehicle,
            resolve: { lastSavedRideVehicleName($0) ?? ride.vehicleDisplayName },
            noIdentityFallback: RideMapMetricFormatting.recordedAtText(for: ride.createdAtMilliseconds)
        )
        let subtitle =
            "\(RideMapMetricFormatting.distanceText(for: ride.summary)) · \(RideMapMetricFormatting.elapsedTimeText(for: ride.summary))"

        return VStack(alignment: .leading, spacing: 10) {
            PevDashboardSectionLabel(
                title: localizedAppText("picker.last_ride.title"),
                font: .headline.weight(.semibold)
            )

            Button {
                onOpenLastRide(ride.rideID)
            } label: {
                HStack(spacing: 12) {
                    if let lastSavedRideThumbnails, !lastSavedRideThumbnails.isEmpty {
                        RideRouteThumbnailView(points: lastSavedRideThumbnails)
                            .frame(width: 48, height: 48)
                            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                    } else {
                        Image(systemName: "map")
                            .font(.title3)
                            .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                            .frame(width: 48, height: 48)
                            .background(
                                PevDashboardCardBackground(cornerRadius: 10)
                            )
                            .accessibilityHidden(true)
                    }

                    VStack(alignment: .leading, spacing: 2) {
                        Text(title)
                            .font(.body.weight(.semibold))
                            .foregroundStyle(palette.ink)
                            .lineLimit(1)
                        Text(subtitle)
                            .font(.caption)
                            .foregroundStyle(palette.mutedInk)
                            .lineLimit(1)
                    }

                    Spacer(minLength: 8)

                    Image(systemName: "chevron.right")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(palette.mutedInk)
                        .accessibilityHidden(true)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 12)
                .frame(maxWidth: .infinity, minHeight: 64, alignment: .leading)
                .background(PevDashboardCardBackground(cornerRadius: 18))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("picker.last-ride")
        }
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

    private func trimmedNickname(_ vehicle: MobileGarageVehicleDto) -> String? {
        guard let raw = vehicle.nickname?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty else {
            return nil
        }
        return raw
    }

    private func isVehicleNearby(_ vehicle: MobileGarageVehicleDto) -> Bool {
        renderedScanState.rows.contains {
            $0.id.caseInsensitiveCompare(vehicle.platformIdentifier) == .orderedSame
        }
    }

    private func garageActionState(for vehicle: MobileGarageVehicleDto) -> GarageVehicleConnectionActionState {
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
        if case .failed = renderedScanState.status, lastAttemptedGaragePlatformID == vehicle.platformIdentifier {
            return .retry
        }
        return .connect
    }

    private var connectionPresentation: DevicePickerConnectionPresentation {
        DevicePickerConnectionPresentation(scanState: scanState, phase: connectionPhase)
    }
}

struct GarageRouteView: View {
    let vehicles: [MobileGarageVehicleDto]
    let connectionState: ConnectionState
    let scanStatus: DevicePickerScanStatus
    let onBack: () -> Void
    let onConnect: (MobileGarageVehicleDto) -> Void
    let onRename: (String, String?) -> Void
    let onRemove: (String) -> Void
    let onFindAnotherVehicle: () -> Void
    let startDemo: (MobileDemoVehicleProfileDto) -> Void
    @State private var editingVehicleID: String?
    @State private var lastAttemptedPlatformID: String?

    private var editingVehicle: MobileGarageVehicleDto? {
        guard let editingVehicleID else { return nil }
        return vehicles.first { $0.platformIdentifier == editingVehicleID }
    }

    private var subtitleText: String {
        if vehicles.count == 1 {
            return localizedAppText("garage.subtitle.one")
        }
        return localizedAppText("garage.subtitle.other", Int64(vehicles.count))
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                Button(action: onBack) {
                    Image(systemName: "chevron.left")
                        .font(.body.weight(.semibold))
                        .frame(minWidth: 44, minHeight: 44, alignment: .leading)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(localizedAppText("ride_map.detail_back"))
                .accessibilityIdentifier("dashboard.back")

                PevScreenTitleBlock(
                    title: pevLocalizedText("garage.section.title"),
                    subtitle: subtitleText
                )

                if vehicles.isEmpty {
                    Text(localizedAppText("garage.empty"))
                        .font(.subheadline)
                        .foregroundStyle(PevColors.muted)
                        .padding(16)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(PevDashboardCardBackground(cornerRadius: 18))
                } else {
                    VStack(spacing: 12) {
                        ForEach(Array(vehicles.enumerated()), id: \.element.platformIdentifier) { index, vehicle in
                            GarageVehicleCard(
                                vehicle: vehicle,
                                actionState: actionState(for: vehicle),
                                isPrimary: index == 0,
                                onConnect: {
                                    lastAttemptedPlatformID = vehicle.platformIdentifier
                                    onConnect(vehicle)
                                },
                                onRename: { nickname in onRename(vehicle.platformIdentifier, nickname) },
                                onRemove: { onRemove(vehicle.platformIdentifier) },
                                onEdit: { editingVehicleID = vehicle.platformIdentifier }
                            )
                        }
                    }

                    Text(localizedAppText("garage.tap_to_connect"))
                        .font(.caption)
                        .foregroundStyle(PevColors.muted)
                }

                Button(action: onFindAnotherVehicle) {
                    Text(localizedAppText("picker.find_another_vehicle"))
                        .font(.headline.weight(.bold))
                        .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                        .frame(maxWidth: .infinity, minHeight: 56)
                        .background(
                            RideMapHorizonColors.warmApricotFill,
                            in: RoundedRectangle(cornerRadius: 16, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("garage.find-another")

                DevicePickerDemoSection(onSelectProfile: startDemo)
            }
            .padding(.horizontal, 24)
            .padding(.bottom, 28)
        }
        .background(PevColors.pageBackground.ignoresSafeArea())
        .foregroundStyle(PevColors.primaryText)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("garage.screen")
        .navigationDestination(
            isPresented: Binding(
                get: { editingVehicle != nil },
                set: { presented in
                    if !presented { editingVehicleID = nil }
                }
            )
        ) {
            if let vehicle = editingVehicle {
                GarageVehicleDetailView(
                    vehicle: vehicle,
                    actionState: actionState(for: vehicle),
                    onBack: { editingVehicleID = nil },
                    onConnect: {
                        lastAttemptedPlatformID = vehicle.platformIdentifier
                        editingVehicleID = nil
                        onConnect(vehicle)
                    },
                    onSaveNickname: { nickname in
                        onRename(vehicle.platformIdentifier, nickname)
                    },
                    onRemove: {
                        editingVehicleID = nil
                        onRemove(vehicle.platformIdentifier)
                    }
                )
            }
        }
    }

    private func actionState(for vehicle: MobileGarageVehicleDto) -> GarageVehicleConnectionActionState {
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

struct GarageVehicleDetailView: View {
    let vehicle: MobileGarageVehicleDto
    let actionState: GarageVehicleConnectionActionState
    let onBack: () -> Void
    let onConnect: () -> Void
    let onSaveNickname: (String?) -> Void
    let onRemove: () -> Void

    @State private var draftNickname: String
    @State private var confirmsRemoval = false

    init(
        vehicle: MobileGarageVehicleDto,
        actionState: GarageVehicleConnectionActionState,
        onBack: @escaping () -> Void,
        onConnect: @escaping () -> Void,
        onSaveNickname: @escaping (String?) -> Void,
        onRemove: @escaping () -> Void
    ) {
        self.vehicle = vehicle
        self.actionState = actionState
        self.onBack = onBack
        self.onConnect = onConnect
        self.onSaveNickname = onSaveNickname
        self.onRemove = onRemove
        let existing = vehicle.nickname?.trimmingCharacters(in: .whitespacesAndNewlines)
        _draftNickname = State(initialValue: (existing?.isEmpty == false ? existing : nil) ?? vehicle.displayName)
    }

    private var titleText: String {
        let trimmed = vehicle.nickname?.trimmingCharacters(in: .whitespacesAndNewlines)
        return (trimmed?.isEmpty == false ? trimmed : nil) ?? vehicle.displayName
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                Button(action: onBack) {
                    Image(systemName: "chevron.left")
                        .font(.body.weight(.semibold))
                        .frame(minWidth: 44, minHeight: 44, alignment: .leading)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(localizedAppText("ride_map.detail_back"))
                .accessibilityIdentifier("garage.detail.back")

                PevScreenTitleBlock(
                    title: titleText,
                    subtitle: localizedAppText("garage.detail.subtitle")
                )

                HStack {
                    Spacer()
                    GarageVehicleSilhouette(vehicleKind: vehicle.vehicleKind)
                        .frame(width: 84, height: 84)
                    Spacer()
                }
                .padding(.vertical, 6)

                VStack(alignment: .leading, spacing: 8) {
                    Text(localizedAppText("garage.detail.nickname_label"))
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(PevColors.muted)
                    TextField(vehicle.displayName, text: $draftNickname)
                        .padding(.horizontal, 14)
                        .frame(minHeight: 48)
                        .background(PevDashboardCardBackground(cornerRadius: 14))
                        .accessibilityIdentifier("garage.detail.nickname")
                }

                HStack {
                    Text(localizedAppText("garage.detail.type_label"))
                        .foregroundStyle(PevColors.primaryText)
                    Spacer()
                    Text(vescVehicleKindText(vehicle.vehicleKind))
                        .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                        .fontWeight(.semibold)
                }
                .padding(.vertical, 10)
                .overlay(alignment: .bottom) {
                    Rectangle().fill(PevColors.cardStroke.opacity(0.4)).frame(height: 1)
                }
                .accessibilityIdentifier("garage.detail.type")

                Button(action: onConnect) {
                    Text(actionState.title)
                        .font(.headline.weight(.bold))
                        .foregroundStyle(
                            actionState.isActionable ? RideMapHorizonColors.warmApricotInk : PevColors.primaryText
                        )
                        .frame(maxWidth: .infinity, minHeight: 56)
                        .background(
                            actionState.isActionable
                                ? RideMapHorizonColors.warmApricotFill
                                : PevColors.cardFill,
                            in: RoundedRectangle(cornerRadius: 16, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
                .disabled(!actionState.isActionable)
                .accessibilityIdentifier("garage.detail.connect")

                Button {
                    let cleaned = draftNickname.trimmingCharacters(in: .whitespacesAndNewlines)
                    onSaveNickname(cleaned.isEmpty || cleaned == vehicle.displayName ? nil : cleaned)
                } label: {
                    Text(localizedAppText("garage.detail.save_nickname"))
                        .font(.headline.weight(.semibold))
                        .foregroundStyle(PevColors.primaryText)
                        .frame(maxWidth: .infinity, minHeight: 52)
                        .background(PevDashboardCardBackground(cornerRadius: 16))
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("garage.detail.save-nickname")

                Button(role: .destructive) {
                    confirmsRemoval = true
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: "xmark")
                            .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                            .accessibilityHidden(true)
                        Text(localizedAppText("garage.detail.remove"))
                            .font(.body.weight(.semibold))
                            .foregroundStyle(PevColors.primaryText)
                        Spacer()
                        Image(systemName: "chevron.right")
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(PevColors.muted)
                            .accessibilityHidden(true)
                    }
                    .padding(.vertical, 12)
                    .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("garage.detail.remove")
            }
            .padding(.horizontal, 24)
            .padding(.bottom, 28)
        }
        .background(PevColors.pageBackground.ignoresSafeArea())
        .foregroundStyle(PevColors.primaryText)
        .navigationBarBackButtonHidden(true)
        #if os(iOS)
            .toolbarVisibility(.hidden, for: .navigationBar)
        #endif
        .confirmationDialog(
            localizedAppText("garage.remove.confirm_title"),
            isPresented: $confirmsRemoval,
            titleVisibility: .visible
        ) {
            Button(localizedAppText("garage.remove.keep"), role: .cancel) {}
                .accessibilityIdentifier("garage.remove.keep")
            Button(localizedAppText("garage.detail.remove"), role: .destructive, action: onRemove)
                .accessibilityIdentifier("garage.remove.confirm")
        } message: {
            Text(localizedAppText("garage.remove.confirm_message"))
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("garage.detail.screen")
    }
}
