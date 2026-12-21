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
    var connectionState: ConnectionState = .picker
    var garageVehicles: [MobileGarageVehicleDto] = []
    var connectGarageVehicle: (MobileGarageVehicleDto) -> Void = { _ in }
    var startDemo: (MobileDemoVehicleProfileDto) -> Void = { _ in }
    var lastSavedRide: MobileRideMapHistorySummaryDto? = nil
    var lastSavedRideThumbnails: [MobileRouteThumbnailPointDto]? = nil
    var lastSavedRideVehicleName: (String) -> String? = { _ in nil }
    var autoConnectEnabled: Bool = true
    var rideAutostartEnabled: Bool? = nil
    var rideAutostartSettingsBusy: Bool = false
    var rideAutostartSettingsError: Bool = false
    var onLoadRideAutostart: () async -> Void = {}
    var onSetRideAutostart: (Bool) -> Void = { _ in }
    var onRetryRideAutostart: () -> Void = {}
    var onLoadDevicesData: () async -> Void = {}
    var onSetAutoConnect: (Bool) -> Void = { _ in }
    var onOpenGarage: () -> Void = {}
    var onFindAnotherVehicle: () -> Void = {}
    var onOpenLastRide: (String) -> Void = { _ in }
    var onOpenPermissions: () -> Void = {}
    var onOpenMap: () -> Void = {}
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

    private var isBluetoothBlocked: Bool {
        switch connectionPhase {
        case .bluetoothPermissionDenied, .bluetoothUnavailable:
            true
        case .starting, .scanning, .connecting, .discoveringServices, .subscribing, .live, .failed, nil:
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
        return "Bluetooth on"
    }

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    HorizonScreenHeader(
                        style: .root(brandTitle: "Cutout"), title: localizedAppText("navigation.tab.devices"),
                        subtitle: headerSubtitle
                    )
                    .padding(.horizontal, -20)
                    .accessibilityIdentifier("dashboard.top.navigation")

                    if isBluetoothBlocked {
                        bluetoothRecoveryCard
                    }

                    if let primaryVehicle = garageVehicles.first {
                        lastConnectedHeroCard(vehicle: primaryVehicle)
                    }

                    RecordOnConnectToggleRow(
                        enabled: rideAutostartEnabled,
                        busy: rideAutostartSettingsBusy,
                        error: rideAutostartSettingsError,
                        onLoad: onLoadRideAutostart,
                        onSet: onSetRideAutostart,
                        onRetry: onRetryRideAutostart
                    )

                    if !garageVehicles.isEmpty {
                        autoConnectCard
                    }

                    garageNavigationRow
                    findAnotherVehicleRow

                    if garageVehicles.isEmpty {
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
                                    .foregroundStyle(RideHorizonTheme.peach)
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
                            .background(RideHorizonTheme.canvas)
                            .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("picker.open-map")
                    }
                }
                .padding(.horizontal, 20)
                .padding(.bottom, 28)
            }
            .horizonScreenCanvas()
            .onChange(of: connectionPhase) { _, phase in
                if case .connecting = phase {
                    let targetID =
                        garageVehicles.isEmpty ? "device-picker.connection-status" : "picker.last-vehicle.card"
                    proxy.scrollTo(targetID, anchor: .top)
                }
            }
        }
        .foregroundStyle(RideHorizonTheme.ink)
        .buttonStyle(.plain)
        .tint(RideHorizonTheme.peach)
        .task {
            await onLoadDevicesData()
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("device-picker.screen")
    }

    private var bluetoothRecoveryCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            HorizonSectionLabel("Bluetooth access")
            HorizonInfoBox(
                localizedAppText(
                    connectionPhase == .bluetoothPermissionDenied
                        ? "picker.announcement.bluetooth_permission_denied"
                        : "picker.announcement.bluetooth_unavailable"
                )
            )
            HorizonPrimaryButton(localizedAppText("ride_map.review_permissions"), action: onOpenPermissions)
                .accessibilityIdentifier("picker.bluetooth.review-permissions")
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func lastConnectedHeroCard(vehicle: MobileGarageVehicleDto) -> some View {
        let actionState = garageActionState(for: vehicle)
        let title = trimmedNickname(vehicle) ?? vehicle.displayName
        let isNearby = isVehicleNearby(vehicle)
        let vehicleKindLabel = vehicle.vehicleKind == .unknown ? nil : vescVehicleKindText(vehicle.vehicleKind)
        let statusMessage = heroStatusMessage(for: actionState, isNearby: isNearby, vehicleTitle: title)

        return VStack(alignment: .leading, spacing: 14) {
            HorizonSectionLabel(localizedAppText("picker.last_connected"))
            HStack(alignment: .center, spacing: 14) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(title)
                        .font(.title2.weight(.bold))
                        .foregroundStyle(palette.ink)
                        .lineLimit(dynamicTypeSize.isAccessibilitySize ? 2 : 1)

                    if let vehicleKindLabel {
                        Text(vehicleKindLabel)
                            .font(.subheadline)
                            .foregroundStyle(palette.mutedInk)
                            .lineLimit(1)
                            .accessibilityIdentifier("picker.last-vehicle.kind")
                    }

                    HStack(spacing: 6) {
                        Circle()
                            .fill(isNearby ? RideHorizonTheme.mint : palette.mutedInk.opacity(0.55))
                            .frame(width: 8, height: 8)
                            .accessibilityHidden(true)
                        Text(
                            localizedAppText(
                                isNearby ? "picker.presence.nearby" : "picker.presence.out_of_reach"
                            )
                        )
                        .font(.caption.weight(.medium))
                        .foregroundStyle(isNearby ? RideHorizonTheme.mint : palette.mutedInk)
                    }
                    .padding(.top, 2)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                GarageVehicleSilhouette(vehicleKind: vehicle.vehicleKind)
                    .frame(width: 88, height: 88)
            }

            HStack(spacing: 8) {
                if actionState == .connecting {
                    ProgressView()
                        .controlSize(.small)
                        .tint(RideHorizonTheme.peach)
                        .accessibilityHidden(true)
                } else if actionState == .retry {
                    Image(systemName: "exclamationmark.circle.fill")
                        .foregroundStyle(RideHorizonTheme.peach)
                        .accessibilityHidden(true)
                }
                Text(statusMessage)
                    .font(.footnote)
                    .foregroundStyle(actionState == .retry ? RideHorizonTheme.ink : palette.mutedInk)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, minHeight: 24, alignment: .leading)
            .id("device-picker.connection-status")
            .accessibilityIdentifier("device-picker.connection-status")

            HorizonPrimaryButton(actionState.title, isEnabled: actionState.isActionable) {
                lastAttemptedGaragePlatformID = vehicle.platformIdentifier
                connectGarageVehicle(vehicle)
            }
            .frame(minHeight: 56)
            .accessibilityLabel("\(actionState.title), \(title)")
            .accessibilityIdentifier("picker.last-vehicle.connect")
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("picker.last-vehicle.card")
    }

    private func heroStatusMessage(
        for actionState: GarageVehicleConnectionActionState,
        isNearby: Bool,
        vehicleTitle: String
    ) -> String {
        switch actionState {
        case .connecting:
            return localizedAppText("picker.announcement.connecting", vehicleTitle)
        case .retry:
            if case .failed(let failure) = connectionPhase {
                return failure.displayText
            }
            if case .failed(let message) = renderedScanState.status {
                return message
            }
            return "Couldn’t connect to \(vehicleTitle). Check that it’s awake and nearby."
        case .connected:
            return localizedAppText("picker.status.live")
        case .connect, .saved:
            return localizedAppText(isNearby ? "picker.presence.nearby" : "picker.presence.out_of_reach")
        }
    }

    private var autoConnectCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            Toggle(
                localizedAppText("picker.auto_connect"),
                isOn: Binding(get: { autoConnectEnabled }, set: { onSetAutoConnect($0) })
            )
            .font(.body.weight(.semibold))
            .tint(RideHorizonTheme.peach)
            .accessibilityIdentifier("picker.auto-connect")
            .accessibilityHint(localizedAppText("picker.auto_connect.hint"))
        }
        .padding(.vertical, 8)
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
    }

    private var garageNavigationRow: some View {
        Button(action: onOpenGarage) {
            HorizonFlatRow(
                title: pevLocalizedText("garage.section.title"),
                subtitle: localizedAppText("picker.garage.manage_subtitle")
            ) {
                Image(systemName: "door.garage.closed").foregroundStyle(RideHorizonTheme.peach)
            } trailing: {
                Image(systemName: "chevron.right").foregroundStyle(RideHorizonTheme.mutedInk)
            }
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("picker.garage")
    }

    private var findAnotherVehicleRow: some View {
        Button(action: onFindAnotherVehicle) {
            HorizonFlatRow(title: localizedAppText("picker.find_another_vehicle")) {
                Image(systemName: "antenna.radiowaves.left.and.right").foregroundStyle(RideHorizonTheme.peach)
            } trailing: {
                Image(systemName: "chevron.right").foregroundStyle(RideHorizonTheme.mutedInk)
            }
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("picker.find-another-vehicle")
    }

    @ViewBuilder
    private var nearbyScanSection: some View {
        let nearbyRows = visibleNearbyRows

        VStack(spacing: 0) {
            HStack(spacing: 10) {
                if connectionPresentation.showsActivity {
                    ProgressView().tint(RideHorizonTheme.peach).accessibilityHidden(true)
                } else if let symbol = connectionPresentation.symbolName {
                    Image(systemName: symbol).foregroundStyle(RideHorizonTheme.peach).accessibilityHidden(true)
                }
                Text(connectionPresentation.title)
                    .font(.subheadline)
                    .foregroundStyle(palette.mutedInk)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.vertical, 8)
            .id("device-picker.connection-status")
            .accessibilityIdentifier("device-picker.connection-status")

            ForEach(nearbyRows) { row in
                Button {
                    pair(row)
                } label: {
                    HorizonFlatRow(
                        title: row.title,
                        subtitle: localizedAppText("picker.nearby.tap_to_connect")
                    ) {
                        DeviceGlyph(row: row).frame(width: 48, height: 48)
                    } trailing: {
                        Image(systemName: "chevron.right")
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                }
                .buttonStyle(.plain)
                .disabled(!(row.isSupported || row.isProbeRecommended))
                .accessibilityIdentifier("device-picker.use.\(row.id)")
            }
        }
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
            HorizonSectionLabel(localizedAppText("picker.last_ride.title"))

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
                            .foregroundStyle(RideHorizonTheme.peach)
                            .frame(width: 48, height: 48)
                            .background(
                                RoundedRectangle(cornerRadius: 10).fill(RideHorizonTheme.secondaryButtonFill)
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
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("picker.last-ride")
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

    func garageActionState(for vehicle: MobileGarageVehicleDto) -> GarageVehicleConnectionActionState {
        GarageRouteView.actionState(
            for: vehicle,
            connectionState: connectionState,
            scanStatus: renderedScanState.status,
            lastAttemptedPlatformID: lastAttemptedGaragePlatformID,
            connectionPhase: connectionPhase
        )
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
    var onEditVehicle: (String) -> Void = { _ in }
    @State private var lastAttemptedPlatformID: String?

    private var subtitleText: String {
        if vehicles.count == 1 {
            return localizedAppText("garage.subtitle.one")
        }
        return localizedAppText("garage.subtitle.other", Int64(vehicles.count))
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                HorizonScreenHeader(
                    style: .detail(onBack: onBack), title: pevLocalizedText("garage.section.title"),
                    subtitle: subtitleText
                )
                .padding(.horizontal, -20)
                .accessibilityIdentifier("dashboard.back")

                if vehicles.isEmpty {
                    HorizonInfoBox(localizedAppText("garage.empty"))
                } else {
                    VStack(spacing: 0) {
                        ForEach(Array(vehicles.enumerated()), id: \.element.platformIdentifier) { index, vehicle in
                            GarageVehicleCard(
                                vehicle: vehicle,
                                actionState: actionState(for: vehicle),
                                isPrimary: index == 0,
                                showsActionStatus: true,
                                subtitleOverride: vescVehicleKindText(vehicle.vehicleKind),
                                onConnect: {
                                    lastAttemptedPlatformID = vehicle.platformIdentifier
                                    onConnect(vehicle)
                                },
                                onRename: { nickname in onRename(vehicle.platformIdentifier, nickname) },
                                onRemove: { onRemove(vehicle.platformIdentifier) },
                                onEdit: { onEditVehicle(vehicle.platformIdentifier) }
                            )
                        }
                    }

                    Text(localizedAppText("garage.tap_to_connect"))
                        .font(.caption)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                }

                HorizonPrimaryButton(localizedAppText("picker.find_another_vehicle"), action: onFindAnotherVehicle)
                    .accessibilityIdentifier("garage.find-another")

                DevicePickerDemoSection(onSelectProfile: startDemo)
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 28)
        }
        .horizonScreenCanvas()
        .foregroundStyle(RideHorizonTheme.ink)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("garage.screen")
    }

    static func actionState(
        for vehicle: MobileGarageVehicleDto,
        connectionState: ConnectionState,
        scanStatus: DevicePickerScanStatus,
        lastAttemptedPlatformID: String? = nil,
        connectionPhase: SessionConnectionPhase? = nil
    ) -> GarageVehicleConnectionActionState {
        let matchesID: (String?) -> Bool = { candidate in
            guard let candidate else { return false }
            return candidate.caseInsensitiveCompare(vehicle.platformIdentifier) == .orderedSame
        }
        if case .connected(let selected) = connectionState {
            return matchesID(selected.platformIdentifier) ? .connected : .saved
        }
        if matchesID(connectionState.selection?.platformIdentifier) {
            switch connectionState {
            case .identified, .connecting, .retrying:
                return .connecting
            case .failed:
                return .retry
            case .picker, .connected:
                break
            }
        }
        if matchesID(lastAttemptedPlatformID) {
            if case .failed = connectionPhase {
                return .retry
            }
            if case .failed = scanStatus {
                return .retry
            }
        }
        return .connect
    }

    private func actionState(for vehicle: MobileGarageVehicleDto) -> GarageVehicleConnectionActionState {
        Self.actionState(
            for: vehicle,
            connectionState: connectionState,
            scanStatus: scanStatus,
            lastAttemptedPlatformID: lastAttemptedPlatformID
        )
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
    @State private var statusMessage: String?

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

    static func normalizedNickname(draft: String, displayName: String) -> String? {
        let cleaned = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        return cleaned.isEmpty || cleaned == displayName ? nil : cleaned
    }

    private var trimmedCurrentNickname: String? {
        let cleaned = vehicle.nickname?.trimmingCharacters(in: .whitespacesAndNewlines)
        return cleaned?.isEmpty == false ? cleaned : nil
    }

    private var canSaveNickname: Bool {
        Self.normalizedNickname(draft: draftNickname, displayName: vehicle.displayName) != trimmedCurrentNickname
    }

    private var titleText: String {
        trimmedCurrentNickname ?? vehicle.displayName
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HorizonScreenHeader(
                    style: .detail(onBack: onBack), title: titleText,
                    subtitle: localizedAppText("garage.detail.subtitle")
                )
                .padding(.horizontal, -20)
                .accessibilityIdentifier("garage.detail.back")

                HStack {
                    Spacer()
                    GarageVehicleSilhouette(vehicleKind: vehicle.vehicleKind).frame(width: 88, height: 88)
                    Spacer()
                }
                .padding(.vertical, 6)

                VStack(alignment: .leading, spacing: 8) {
                    Text(localizedAppText("garage.detail.nickname_label"))
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                    HorizonInputBox {
                        TextField(vehicle.displayName, text: $draftNickname).textFieldStyle(HorizonTextFieldStyle())
                    }
                    .accessibilityIdentifier("garage.detail.nickname")
                }

                HorizonFlatRow(title: localizedAppText("garage.detail.type_label")) {
                    EmptyView()
                } trailing: {
                    Text(vescVehicleKindText(vehicle.vehicleKind)).foregroundStyle(RideHorizonTheme.peach).fontWeight(
                        .semibold)
                }
                .accessibilityIdentifier("garage.detail.type")

                HorizonPrimaryButton(actionState.title, isEnabled: actionState.isActionable, action: onConnect)
                    .accessibilityIdentifier("garage.detail.connect")

                HorizonSecondaryButton(localizedAppText("garage.detail.save_nickname"), isEnabled: canSaveNickname) {
                    let normalized = Self.normalizedNickname(draft: draftNickname, displayName: vehicle.displayName)
                    onSaveNickname(normalized)
                    draftNickname = normalized ?? vehicle.displayName
                    statusMessage = normalized == nil ? "Using default vehicle name." : "Nickname saved."
                }
                .accessibilityIdentifier("garage.detail.save-nickname")

                if let statusMessage {
                    Text(statusMessage)
                        .font(.footnote)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                        .accessibilityIdentifier("garage.detail.status")
                }

                Button(role: .destructive) {
                    confirmsRemoval = true
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: "xmark")
                            .foregroundStyle(RideHorizonTheme.peach)
                            .accessibilityHidden(true)
                        Text(localizedAppText("garage.detail.remove"))
                            .font(.body.weight(.semibold))
                            .foregroundStyle(RideHorizonTheme.ink)
                        Spacer()
                        Image(systemName: "chevron.right")
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                            .accessibilityHidden(true)
                    }
                    .padding(.vertical, 12)
                    .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
                .accessibilityIdentifier("garage.detail.remove")
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 28)
        }
        .horizonScreenCanvas()
        .foregroundStyle(RideHorizonTheme.ink)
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

struct NearbyVehicleScanView: View {
    @Environment(\.rideCockpitPaletteTokens) private var environmentPalette
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    let scanState: DevicePickerScanState?
    var connectionPhase: SessionConnectionPhase? = nil
    let pair: (DevicePickerRow) -> Void
    var onStartScan: () -> Void = {}
    var onBack: () -> Void = {}
    var onOpenPermissions: () -> Void = {}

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

    private var isBluetoothBlocked: Bool {
        switch connectionPhase {
        case .bluetoothPermissionDenied, .bluetoothUnavailable:
            true
        case .starting, .scanning, .connecting, .discoveringServices, .subscribing, .live, .failed, nil:
            false
        }
    }

    private var connectionPresentation: DevicePickerConnectionPresentation {
        DevicePickerConnectionPresentation(scanState: scanState, phase: connectionPhase)
    }

    private var scanSubtitle: String {
        if connectionPhase == .bluetoothPermissionDenied {
            return localizedAppText("picker.status.bluetooth_permission_denied")
        }
        if case .bluetoothUnavailable = connectionPhase {
            return localizedAppText("picker.status.bluetooth_unavailable")
        }
        if renderedScanState.status == .scanning || connectionPhase == .scanning {
            return localizedAppText("picker.nearby.scanning")
        }
        return connectionPresentation.title
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                HorizonScreenHeader(
                    style: .detail(onBack: onBack),
                    title: localizedAppText("picker.nearby.title"),
                    subtitle: scanSubtitle
                )
                .padding(.horizontal, -20)
                .accessibilityIdentifier("dashboard.back")

                if isBluetoothBlocked {
                    bluetoothRecoveryCard
                } else {
                    VStack(spacing: 0) {
                        HStack(spacing: 10) {
                            if connectionPresentation.showsActivity {
                                ProgressView().tint(RideHorizonTheme.peach).accessibilityHidden(true)
                            } else if let symbol = connectionPresentation.symbolName {
                                Image(systemName: symbol).foregroundStyle(RideHorizonTheme.peach)
                                    .accessibilityHidden(true)
                            }
                            Text(connectionPresentation.title)
                                .font(.subheadline)
                                .foregroundStyle(palette.mutedInk)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.vertical, 8)
                        .id("device-picker.connection-status")
                        .accessibilityIdentifier("device-picker.connection-status")

                        ForEach(renderedScanState.rows) { row in
                            let canConnect = row.isSupported || row.isProbeRecommended
                            Button {
                                pair(row)
                            } label: {
                                HorizonFlatRow(
                                    title: row.title,
                                    subtitle: canConnect
                                        ? localizedAppText("picker.nearby.tap_to_connect")
                                        : row.state.actionTitle
                                ) {
                                    DeviceGlyph(row: row).frame(width: 48, height: 48)
                                } trailing: {
                                    Image(systemName: "chevron.right")
                                        .font(.footnote.weight(.semibold))
                                        .foregroundStyle(RideHorizonTheme.mutedInk)
                                }
                            }
                            .buttonStyle(.plain)
                            .disabled(!canConnect)
                            .accessibilityIdentifier("device-picker.use.\(row.id)")
                        }
                    }
                }

                HorizonSecondaryButton(localizedAppText("picker.nearby.stop_scan"), action: onBack)
                    .accessibilityIdentifier("picker.nearby.stop-scan")

                Button(action: onOpenPermissions) {
                    HorizonFlatRow(title: localizedAppText("picker.nearby.cant_find")) {
                        Image(systemName: "antenna.radiowaves.left.and.right").foregroundStyle(RideHorizonTheme.peach)
                    } trailing: {
                        Image(systemName: "chevron.right").foregroundStyle(RideHorizonTheme.mutedInk)
                    }
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("picker.nearby.cant-find")
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 28)
        }
        .horizonScreenCanvas()
        .foregroundStyle(RideHorizonTheme.ink)
        .buttonStyle(.plain)
        .tint(RideHorizonTheme.peach)
        .onAppear {
            onStartScan()
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("nearby-scan.screen")
    }

    private var bluetoothRecoveryCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            HorizonSectionLabel("Bluetooth access")
            HorizonInfoBox(
                localizedAppText(
                    connectionPhase == .bluetoothPermissionDenied
                        ? "picker.announcement.bluetooth_permission_denied"
                        : "picker.announcement.bluetooth_unavailable"
                )
            )
            HorizonPrimaryButton(localizedAppText("ride_map.review_permissions"), action: onOpenPermissions)
                .accessibilityIdentifier("picker.bluetooth.review-permissions")
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct RecordOnConnectToggleRow: View {
    let enabled: Bool?
    let busy: Bool
    let error: Bool
    let onLoad: () async -> Void
    let onSet: (Bool) -> Void
    let onRetry: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let enabled {
                Toggle(
                    localizedAppText("setup.record_on_connect"),
                    isOn: Binding(get: { enabled }, set: onSet)
                )
                .font(.body.weight(.semibold))
                .tint(RideHorizonTheme.peach)
                .disabled(busy)
                .accessibilityIdentifier("setup.ride-autostart")
                .accessibilityHint(localizedAppText("setup.ride_autostart.hint"))
            } else if !error {
                HStack {
                    Text(localizedAppText("setup.record_on_connect"))
                        .font(.body.weight(.semibold))
                    Spacer()
                    ProgressView()
                }
            }
            if error {
                Text(
                    localizedAppText(
                        enabled == nil
                            ? "setup.ride_autostart.load_failed"
                            : "setup.ride_autostart.save_failed"
                    )
                )
                .font(.footnote)
                .foregroundStyle(RideHorizonTheme.peach)
                .accessibilityIdentifier("setup.ride-autostart.error")
                if enabled == nil {
                    Button(localizedAppText("setup.ride_autostart.retry"), action: onRetry)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.peach)
                        .disabled(busy)
                }
            }
        }
        .padding(.vertical, 8)
        .overlay(alignment: .bottom) { RideHorizonTheme.divider.frame(height: 1) }
        .task {
            if enabled == nil && !busy && !error {
                await onLoad()
            }
        }
    }
}
