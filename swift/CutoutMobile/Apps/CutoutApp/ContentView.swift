import Accessibility
import CutoutMobile
import CutoutMobileFFI
import Foundation
import SwiftUI

#if os(iOS)
    import UIKit
#endif

struct ContentView: View {
    let model: CutoutAppModel
    let rideMapPresentation: RideMapPresentationState
    let lighting: LightingRouteModel
    @Binding private var navigationPath: [CutoutAppRoute]
    @AccessibilityFocusState private var focusedRoute: CutoutAppRoute?
    @State private var connectionAnnouncements = ConnectionAccessibilityAnnouncements()
    @State private var presentedSheet: Sheet?
    @State private var horizonVisualAlert: RideHorizonVisualAlert = .none
    @State private var moreSearchText = ""
    @State private var moreScrollPosition = ScrollPosition(idType: String.self)
    @State private var restoreMoreSearchFocus = false
    @Environment(\.openURL) private var openURL
    @Environment(\.locale) private var locale
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    private enum Sheet: Identifiable {
        case music(opensSettings: Bool)
        var id: Bool {
            switch self {
            case .music(let opensSettings): opensSettings
            }
        }
    }

    init(
        model: CutoutAppModel,
        rideMapPresentation: RideMapPresentationState,
        lighting: LightingRouteModel,
        navigationPath: Binding<[CutoutAppRoute]>
    ) {
        self.model = model
        self.rideMapPresentation = rideMapPresentation
        self.lighting = lighting
        _navigationPath = navigationPath
    }

    private var route: CutoutAppRoute {
        navigationPath.last ?? .devicePicker
    }

    private var rootRoute: CutoutAppRoute {
        CutoutAppRoute.navigationRoot(for: navigationPath)
    }

    private func stackNavigationPath(for tabRoute: CutoutAppRoute) -> Binding<[CutoutAppRoute]> {
        Binding(
            get: { CutoutAppRoute.stackNavigationPath(for: navigationPath, root: tabRoute) },
            set: {
                navigationPath = CutoutAppRoute.replacingStackNavigationPath($0, in: navigationPath, root: tabRoute)
            }
        )
    }

    var body: some View {
        primaryTabs
            .background { PhoneDriveWindowContactObservations(model: model.phoneDrive) }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(PevColors.pageBackground.ignoresSafeArea())
            .sheet(item: $presentedSheet) { destination in
                switch destination {
                case .music(let opensSettings):
                    AppMusicPlayerView(model: model, opensSettingsInitially: opensSettings)
                }
            }
            .safeAreaInset(edge: .top) {
                if let presentation = model.liveActivityError?.failurePresentation {
                    liveActivityFailureBanner(presentation)
                }
            }
            .safeAreaInset(edge: .bottom) {
                if chargingPromptBaseEligible,
                    model.chargingStops.isNativePresentationAvailable,
                    let candidate = model.chargingStops.prompt,
                    let generation = model.chargingStops.promptGeneration
                {
                    chargingStopPrompt(candidate: candidate, generation: generation)
                        .id(generation)
                }
            }
            .task(id: chargingPromptBaseEligible) {
                guard chargingPromptBaseEligible else {
                    model.chargingStops.setBatteryMonitoring(false)
                    model.chargingStops.dismiss()
                    return
                }
                while !Task.isCancelled {
                    let canPresent = !Self.nativePresentationUnavailable
                    model.chargingStops.setBatteryMonitoring(canPresent)
                    await model.chargingStops.refresh(
                        location: model.mapLocationSample,
                        canPresent: canPresent
                    )
                    do { try await Task.sleep(for: .seconds(2)) } catch { return }
                }
            }
            .onDisappear {
                model.chargingStops.setBatteryMonitoring(false)
                model.chargingStops.dismiss()
            }
            .onChange(of: route, initial: true) { _, route in
                model.phoneDrive.cancel(.navigation)
                focusedRoute = route
            }
            .onChange(of: presentedSheet?.id) { _, _ in model.phoneDrive.cancel(.navigation) }
            .onChange(of: model.capture.status) { _, status in
                if let announcement = status?.accessibilityAnnouncement {
                    AccessibilityNotification.Announcement(announcement).post()
                }
            }
            .onChange(of: model.device.phase) { _, phase in
                if let announcement = connectionAnnouncements.next(for: phase) {
                    AccessibilityNotification.Announcement(announcement).post()
                }
            }
            .onChange(of: model.device.connectionState, initial: true) { _, state in
                if let announcement = connectionAnnouncements.next(for: state) {
                    AccessibilityNotification.Announcement(announcement).post()
                }
                switch state.navigationIntent(isRecordOnlyCapture: model.isRecordOnlyCapture) {
                case .returnToPicker where !route.preservesNavigationOnConnectionLoss:
                    navigate(to: .devicePicker)
                case .returnToPicker:
                    break
                case .openRide(let connectionRoute):
                    let shell = CutoutAppRoute.rideShell(for: connectionRoute)
                    if route == .devicePicker || ((route == .eucRide || route == .vescRide) && route != shell) {
                        navigate(to: shell)
                    }
                case .stay, .openCapture:
                    break
                }
            }
            .onChange(of: model.device.scanState?.status) { _, _ in
                guard let scanState = model.device.scanState,
                    let announcement = connectionAnnouncements.next(for: scanState)
                else {
                    return
                }
                AccessibilityNotification.Announcement(announcement).post()
            }
            .onChange(of: model.device.bmsSnapshot?.accessibilityAlertLevel) { _, level in
                if let announcement = level?.accessibilityAnnouncement {
                    AccessibilityNotification.Announcement(announcement).post()
                }
            }
            .onChange(of: model.liveActivityError) { _, error in
                if let error {
                    AccessibilityNotification.Announcement(error.accessibilityAnnouncement).post()
                }
            }
    }

    private var chargingPromptBaseEligible: Bool {
        model.liveRide.isSceneActive && presentedSheet == nil && rideMapPresentation.chargingEditor == nil
    }

    @MainActor
    private static var nativePresentationUnavailable: Bool {
        #if os(iOS)
            let keyWindows = UIApplication.shared.connectedScenes
                .compactMap { $0 as? UIWindowScene }
                .filter { $0.activationState == .foregroundActive }
                .compactMap { $0.windows.first(where: \.isKeyWindow) }
            guard !keyWindows.isEmpty else { return true }
            return keyWindows.contains { window in
                guard let root = window.rootViewController else { return true }
                return hasPresentedViewController(root)
            }
        #else
            false
        #endif
    }

    #if os(iOS)
        @MainActor
        private static func hasPresentedViewController(_ controller: UIViewController) -> Bool {
            controller.presentedViewController != nil
                || controller.children.contains(where: hasPresentedViewController)
        }
    #endif

    private func chargingStopPrompt(
        candidate: MobileChargingStopPromptDto,
        generation: UInt64
    ) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(localizedAppText("charging.stop.title"))
                .font(.headline)
                .accessibilityAddTraits(.isHeader)
            HStack {
                Button {
                    model.chargingStops.dismiss()
                } label: {
                    Text(localizedAppText("charging.stop.dismiss"))
                        .frame(minHeight: 44)
                        .contentShape(Rectangle())
                }
                .accessibilityIdentifier("charging.stop.dismiss")
                Spacer()
                Button {
                    guard let prompt = model.chargingStops.prompt,
                        rideMapPresentation.beginChargingStop(prompt, locale: locale)
                    else { return }
                    model.chargingStops.dismiss()
                    navigate(to: .rideMap)
                } label: {
                    Text(localizedAppText("charging.add"))
                        .frame(minHeight: 44)
                }
                .buttonStyle(.borderedProminent)
                .accessibilityIdentifier("charging.stop.add")
            }
            .frame(minHeight: 44)
        }
        .padding(16)
        .background(PevColors.cardFill)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("charging.stop.prompt")
        .onAppear {
            Task { @MainActor in
                await Task.yield()
                let canPresent = chargingPromptBaseEligible && !Self.nativePresentationUnavailable
                guard
                    model.chargingStops.didPresent(
                        candidate,
                        generation: generation,
                        canPresent: canPresent
                    )
                else { return }
                AccessibilityNotification.Announcement(localizedAppText("charging.stop.title")).post()
            }
        }
    }

    private func liveActivityFailureBanner(_ presentation: LiveActivityFailurePresentation) -> some View {
        HStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(PevColors.warningText)
            Text(presentation.message)
                .font(.subheadline)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(presentation.actionTitle) {
                performLiveActivityRecovery(presentation.action)
            }
            .buttonStyle(.bordered)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(PevColors.warningFill)
        .overlay(alignment: .bottom) {
            Rectangle()
                .fill(PevColors.warningStroke)
                .frame(height: 1)
        }
        .accessibilityIdentifier("live-activity.failure")
    }

    private func performLiveActivityRecovery(_ action: LiveActivityFailureAction) {
        switch action {
        case .retry:
            model.retryLiveActivity()
        case .openSettings:
            #if os(iOS)
                if let settingsURL = URL(string: UIApplication.openSettingsURLString) {
                    openURL(settingsURL)
                }
            #else
                model.retryLiveActivity()
            #endif
        }
    }

    private func pair(_ row: DevicePickerRow) {
        guard row.isSupported || row.isProbeRecommended else { return }

        connectionAnnouncements.beginUserInitiatedAttempt()
        guard model.pair(platformIdentifier: row.id) else { return }
    }

    private func connectGarageVehicle(_ vehicle: MobileGarageVehicleDto) {
        connectionAnnouncements.beginUserInitiatedAttempt()
        _ = model.connectGarageVehicle(vehicle)
    }

    private func selectTarget(_ target: PevNavigationTarget) {
        navigate(
            to: route.destination(
                forNavigationTarget: target,
                connectionRoute: model.device.selectedConnectionRoute,
                protocolFamily: model.device.selectedProtocolFamily
            ))
    }

    private func openMusicPlayer() {
        model.music.restorePlayer()
        presentedSheet = .music(opensSettings: false)
    }

    private func pushRoute(_ route: CutoutAppRoute) {
        navigationPath.append(route)
    }

    private func navigate(to route: CutoutAppRoute) {
        navigationPath = CutoutAppRoute.navigationPath(for: route)
    }

    private func replaceTopEucPack(with route: CutoutAppRoute) {
        if let last = navigationPath.last, case .eucPack = last {
            navigationPath[navigationPath.count - 1] = route
        } else {
            navigationPath.append(route)
        }
    }

    private func closeRideMapDetail() {
        guard case .rideMapDetail = navigationPath.last else {
            navigate(to: .rideMap)
            return
        }
        navigationPath.removeLast()
    }

    private func closeNestedDestination() {
        guard !CutoutAppRoute.stackNavigationPath(for: navigationPath).isEmpty else { return }
        navigationPath.removeLast()
    }

    private func disconnectAndReturnToPicker() {
        Task { @MainActor in
            guard await model.disconnectTransport() else { return }
            navigate(to: .devicePicker)
        }
    }

    @ViewBuilder
    private var primaryTabs: some View {
        let activePaletteTokens = RideCockpitPaletteTokens.resolve(
            palette: model.rideDisplayPreferences.palette,
            colorScheme: colorScheme,
            contrast: colorSchemeContrast
        )
        let horizonTabActive = isHorizonRideTabActive
        let tabs = TabView(selection: tabSelection) {
            ForEach(availableTabs) { tab in
                if let tabRoute = rootRoute.destination(
                    for: tab,
                    connectionRoute: model.device.selectedConnectionRoute,
                    protocolFamily: model.device.selectedProtocolFamily
                ) {
                    Tab(value: tab.id) {
                        NavigationStack(path: stackNavigationPath(for: tabRoute)) {
                            destinationSurface(for: tabRoute)
                                .navigationDestination(for: CutoutAppRoute.self) { destination in
                                    destinationContent(for: destination)
                                        .navigationBarBackButtonHidden(!usesNativeNavigationBar(destination))
                                        #if os(iOS)
                                            .toolbarVisibility(
                                                usesNativeNavigationBar(destination) ? .visible : .hidden,
                                                for: .navigationBar
                                            )
                                        #endif
                                }
                                #if os(iOS)
                                    .toolbarVisibility(.hidden, for: .navigationBar)
                                #endif
                        }
                        #if os(iOS)
                            .toolbarVisibility(
                                isHorizonRideTabActive && route == rootRoute ? .hidden : .visible,
                                for: .tabBar
                            )
                            .toolbarBackground(activePaletteTokens.canvas, for: .tabBar)
                            .toolbarBackgroundVisibility(.visible, for: .tabBar)
                        #endif
                    } label: {
                        Label(tab.title, systemImage: tab.id.systemImage)
                    }
                    .accessibilityIdentifier(tab.accessibilityIdentifier)
                }
            }
        }
        let styledTabs =
            tabs
            .tint(horizonTabActive ? horizonVisualAlert.tabAccent : tabAccent)
            .environment(\.rideCockpitPaletteTokens, activePaletteTokens)
            .environment(\.horizonHostOwnsWarningEdge, horizonTabActive)
            .onPreferenceChange(RideHorizonAlertPreferenceKey.self) { horizonVisualAlert = $0 }
            .appMusicCompactPlayer(
                model: model,
                showsRidePhoneSettings: false,
                onOpenDetails: openMusicPlayer,
                onOpenSettings: {
                    model.music.restorePlayer()
                    presentedSheet = .music(opensSettings: true)
                }
            )
        #if os(iOS)
            VStack(spacing: 0) {
                styledTabs
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                if horizonTabActive && route == rootRoute {
                    horizonRideTabBar
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .overlay {
                if horizonTabActive {
                    RideHorizonWarningEdgeOverlay(alert: horizonVisualAlert)
                        .allowsHitTesting(false)
                }
            }
        #else
            styledTabs
                .overlay {
                    if horizonTabActive {
                        RideHorizonWarningEdgeOverlay(alert: horizonVisualAlert)
                            .allowsHitTesting(false)
                    }
                }
        #endif
    }

    #if os(iOS)
        private var horizonRideTabBar: some View {
            VStack(spacing: 0) {
                Rectangle()
                    .fill(RideHorizonTheme.mutedInk.opacity(0.25))
                    .frame(height: 1)
                    .padding(.horizontal, 22)

                HStack(spacing: 0) {
                    ForEach(availableTabs) { tab in
                        let selected = tab.isSelected
                        Button {
                            tabSelection.wrappedValue = tab.id
                        } label: {
                            VStack(spacing: 5) {
                                Image(systemName: horizonTabSystemImage(for: tab.id))
                                    .font(.system(size: 22, weight: .regular))
                                    .frame(height: 25)
                                    .accessibilityHidden(true)
                                Text(tab.title)
                                    .font(.system(size: 13, weight: .semibold))
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.75)
                            }
                            .foregroundStyle(
                                selected ? horizonVisualAlert.tabAccent : RideHorizonTheme.mutedInk
                            )
                            .frame(maxWidth: .infinity, minHeight: 65)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier(tab.accessibilityIdentifier)
                        .accessibilityAddTraits(selected ? .isSelected : [])
                    }
                }
                .padding(.horizontal, 8)
                .accessibilityElement(children: .contain)
                .accessibilityAddTraits(.isTabBar)
            }
            .background {
                RideHorizonTheme.canvas
                    .ignoresSafeArea(edges: .bottom)
            }
        }

        private func horizonTabSystemImage(for tab: PevScreenTabID) -> String {
            switch tab {
            case .ride: "gauge"
            case .map: "map"
            case .tune: "slider.vertical.3"
            case .more: "ellipsis"
            default: tab.systemImage
            }
        }
    #endif

    private func usesNativeNavigationBar(_ destination: CutoutAppRoute) -> Bool {
        switch destination {
        case .capture, .captures, .watches, .permissions, .account, .help:
            true
        default:
            false
        }
    }

    @ViewBuilder
    private func destinationContent(for destination: CutoutAppRoute) -> some View {
        if usesNativeNavigationBar(destination) {
            routedContent(for: destination)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .background(PevColors.pageBackground.ignoresSafeArea())
                .accessibilityFocused($focusedRoute, equals: destination)
        } else {
            destinationSurface(for: destination)
        }
    }

    private func isRideMapDetail(_ destination: CutoutAppRoute) -> Bool {
        if case .rideMapDetail = destination { return true }
        return false
    }

    private func usesOwnHorizonHeader(_ destination: CutoutAppRoute) -> Bool {
        switch destination {
        case .devicePicker, .more, .tune, .lighting, .camera, .eucPack, .vescDebug, .garage, .music:
            true
        case .rideMapDetail:
            true
        case .eucRide:
            !dynamicTypeSize.isAccessibilitySize
        case .vescRide:
            vescRideUsesOwnHeader
        default:
            false
        }
    }

    private func showsNestedHorizonBackBar(for destination: CutoutAppRoute) -> Bool {
        guard !CutoutAppRoute.stackNavigationPath(for: navigationPath).isEmpty else { return false }
        switch destination {
        case .lighting, .camera, .vescDebug:
            return true
        case .eucPack(let packScreen):
            switch packScreen {
            case .bmsCellDetail, .bmsCellMap:
                return false
            default:
                return true
            }
        default:
            return false
        }
    }

    private func disconnectAction(for destination: CutoutAppRoute) -> (() -> Void)? {
        guard
            CutoutNavigationCommands.canDisconnect(
                currentRoute: destination,
                hasConnection: model.device.connectionState.isConnected
            )
        else { return nil }
        return { disconnectAndReturnToPicker() }
    }

    private var vescRideUsesOwnHeader: Bool {
        let identity = model.device.deviceSessionSnapshot?.identity
        var application = identity?.vescApplication ?? model.vescRideSnapshot?.application
        #if DEBUG && targetEnvironment(simulator)
            if let fixture = CutoutUITestSecondaryRideFixture.vescRideSnapshot(at: model.currentMonotonicTime) {
                application = fixture.application
            }
        #endif
        return VescRideScreenPresentation.usesOwnHeader(
            application: application, classificationRequirement: identity?.classificationRequirement
        )
    }

    @ViewBuilder
    private func destinationSurface(for destination: CutoutAppRoute) -> some View {
        let back: (() -> Void)? =
            !CutoutAppRoute.stackNavigationPath(for: navigationPath).isEmpty
            ? { closeNestedDestination() }
            : nil
        Group {
            if usesOwnHorizonHeader(destination) {
                if showsNestedHorizonBackBar(for: destination) {
                    VStack(spacing: 0) {
                        HStack {
                            Button(action: { closeNestedDestination() }) {
                                Image(systemName: "chevron.left")
                                    .font(.body.weight(.semibold))
                                    .frame(minWidth: 44, minHeight: 44, alignment: .leading)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(localizedAppText("ride_map.detail_back"))
                            .accessibilityIdentifier("dashboard.back")
                            Spacer()
                        }
                        .padding(.horizontal, 24)

                        routedContent(for: destination)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                    }
                } else {
                    routedContent(for: destination)
                }
            } else {
                PevAppShell(
                    sectionTitle: appSectionTitle(for: destination),
                    isRideScreen: destination == .eucRide || destination == .vescRide,
                    disconnect: disconnectAction(for: destination),
                    back: back
                ) {
                    routedContent(for: destination)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(PevColors.pageBackground.ignoresSafeArea())
        .accessibilityElement(children: .contain)
        .accessibilityLabel(appSectionTitle(for: destination))
        .accessibilityFocused($focusedRoute, equals: destination)
    }

    @ViewBuilder
    private func routedContent(for destination: CutoutAppRoute) -> some View {
        switch destination {
        case .more:
            MoreToolsView(
                model: model,
                searchText: $moreSearchText,
                scrollPosition: $moreScrollPosition,
                restoreSearchFocus: $restoreMoreSearchFocus,
                onPush: { route in
                    pushRoute(route)
                },
                onOpenMusic: {
                    model.music.restorePlayer()
                    pushRoute(.music)
                },
                onOpenLighting: {
                    let lightingDestination = destination.destination(
                        forNavigationTarget: .lighting,
                        connectionRoute: model.device.selectedConnectionRoute,
                        protocolFamily: model.device.selectedProtocolFamily
                    )
                    pushRoute(lightingDestination)
                }
            )
        case .eucRide:
            EucRideRouteView(model: model, disconnect: disconnectAction(for: destination))
        case .lighting:
            LightingRouteView(model: lighting, rideModel: model)
        case .eucPack(let packScreen):
            EucPackRouteView(
                device: model.device,
                packScreen: packScreen,
                selectedGroupIndex: destination.selectedBmsGroupIndex,
                navigate: { next in
                    if case .eucPack = next {
                        replaceTopEucPack(with: next)
                    } else {
                        navigate(to: next)
                    }
                },
                returnToRide: {
                    let rideRoute = CutoutAppRoute.rideShell(for: model.device.selectedConnectionRoute)
                    navigate(to: rideRoute)
                }
            )
        case .tune:
            DeviceTuneRouteView(
                model: model,
                submitSetting: model.submitDeviceSetting,
                submitAction: model.submitDeviceAction,
                onOpenGarage: { pushRoute(.garage) }
            )
        case .vescRide:
            VescRideRouteView(
                model: model,
                disconnect: disconnectAction(for: destination),
                showsOwnHeaderDisconnect: vescRideUsesOwnHeader
            )
        case .vescDebug:
            VescDebugRouteView(device: model.device, capture: model.capture)
        case .capture:
            CaptureRouteView(capture: model.capture)
        case .camera:
            VStack(alignment: .leading, spacing: 0) {
                PevScreenTitleBlock(
                    title: localizedAppText("navigation.section.camera"),
                    subtitle: localizedAppText("camera.action_camera")
                )
                .padding(.horizontal, 20)
                .padding(.bottom, 4)

                CameraRouteContainerView(
                    showsHeader: false,
                    routeSession: model.cameraRouteSession()
                )
            }
        case .rideMap:
            RideMapRouteView(
                model: model, presentation: rideMapPresentation,
                { rideID in
                    rideMapPresentation.mode = .history
                    navigate(to: .rideMapDetail(rideID: rideID))
                })
        case .rideMapDetail(let rideID):
            RideMapRouteView(
                model: model,
                presentation: rideMapPresentation,
                initialHistoryID: rideID,
                detailOnly: true,
                closeDetail: closeRideMapDetail
            )
        case .garage:
            GarageRouteView(
                vehicles: model.garageVehicles,
                connectionState: model.device.connectionState,
                scanStatus: model.device.scanState?.status ?? .idle,
                onBack: { closeNestedDestination() },
                onConnect: { vehicle in
                    connectGarageVehicle(vehicle)
                },
                onRename: { id, nickname in
                    model.renameGarageVehicle(platformIdentifier: id, nickname: nickname)
                },
                onRemove: { id in
                    model.removeGarageVehicle(platformIdentifier: id)
                },
                onFindAnotherVehicle: {
                    navigate(to: .devicePicker)
                },
                startDemo: { profile in
                    model.startDemoSession(profile: profile)
                    navigate(to: CutoutAppRoute.rideShell(for: model.device.selectedConnectionRoute))
                }
            )
        case .watches:
            WatchCompanionSettingsView(model: model)
        case .music:
            AppMusicPlayerView(model: model)
        case .captures:
            BluetoothCapturesView(model: model)
        case .permissions:
            PermissionsView(model: model)
        case .account:
            CommunityAccountView(
                charging: rideMapPresentation.charging,
                onAccountDeleted: {
                    rideMapPresentation.charging.communityAccountDeletionCompleted()
                },
                onOpenChargingMap: {
                    rideMapPresentation.mode = .charging
                    navigate(to: .rideMap)
                }
            )
        case .help:
            PrivacySupportView()
        case .devicePicker:
            DevicePickerRouteView(
                device: model.device,
                pair: pair,
                navigate: navigate,
                garageVehicles: model.garageVehicles,
                connectGarageVehicle: connectGarageVehicle,
                renameGarageVehicle: { id, nickname in
                    model.renameGarageVehicle(platformIdentifier: id, nickname: nickname)
                },
                removeGarageVehicle: { id in
                    model.removeGarageVehicle(platformIdentifier: id)
                },
                startDemo: { profile in
                    model.startDemoSession(profile: profile)
                    navigate(to: CutoutAppRoute.rideShell(for: model.device.selectedConnectionRoute))
                },
                lastSavedRide: model.lastSavedRide,
                lastSavedRideThumbnails: model.lastSavedRide.flatMap {
                    model.rideHistory.routeThumbnailsByRideID[$0.rideID]
                },
                lastSavedRideVehicleName: { identity in
                    model.garageNickname(for: identity)
                        ?? model.rideHistory.vehicleNames[identity]
                        ?? model.device.rideMapVehicleName(for: identity)
                },
                rideAutostartEnabled: model.rideAutostartEnabled,
                rideAutostartBusy: model.rideAutostartSettingsBusy,
                rideAutostartError: model.rideAutostartSettingsError,
                onLoadDevicesData: { await model.loadDevicesTabState() },
                onSetRideAutostart: { enabled in
                    Task { await model.setRideAutostartEnabled(enabled) }
                },
                onRetryRideAutostart: {
                    Task { await model.loadRideAutostartSetting() }
                },
                onOpenGarage: { pushRoute(.garage) },
                onOpenLastRide: { rideID in
                    pushRoute(.rideMapDetail(rideID: rideID))
                },
                onOpenPermissions: {
                    pushRoute(.permissions)
                },
                onOpenMap: {
                    navigate(to: .rideMap)
                }
            )
            .accessibilityLabel(localizedAppText("picker.title"))
        }
    }

    private func appSectionTitle(for destination: CutoutAppRoute) -> String {
        switch destination {
        case .more:
            localizedAppText("navigation.section.more")
        case .eucRide, .vescRide:
            localizedAppText("navigation.section.ride")
        case .lighting:
            localizedAppText("navigation.section.lighting")
        case .eucPack:
            localizedAppText("navigation.section.pack")
        case .tune:
            localizedAppText("navigation.section.tune")
        case .vescDebug:
            localizedAppText("navigation.section.debug")
        case .capture:
            localizedAppText("navigation.section.capture")
        case .camera:
            localizedAppText("navigation.section.camera")
        case .rideMap, .rideMapDetail:
            localizedAppText("navigation.section.map")
        case .garage:
            pevLocalizedText("garage.section.title")
        case .watches:
            localizedAppText("more.watches.title")
        case .music:
            localizedAppText("more.music.title")
        case .captures:
            localizedAppText("captures.title")
        case .permissions:
            localizedAppText("more.permissions.title")
        case .account:
            localizedAppText("setup.account.section")
        case .help:
            localizedAppText("more.help.title")
        case .devicePicker:
            localizedAppText("picker.title")
        }
    }

    private var availableTabs: [PevScreenTab] {
        rootRoute.primaryNavigationTabs(
            for: model.device.selectedConnectionRoute,
            protocolFamily: model.device.selectedProtocolFamily
        )
    }

    private var tabSelection: Binding<PevScreenTabID> {
        Binding(
            get: {
                availableTabs.first(where: \.isSelected)?.id ?? .ride
            },
            set: { selectedID in
                guard selectedID != availableTabs.first(where: \.isSelected)?.id else { return }
                guard let target = availableTabs.first(where: { $0.id == selectedID })?.destinationTarget else {
                    return
                }
                selectTarget(target)
            }
        )
    }

    private var isHorizonRideTabActive: Bool {
        guard !dynamicTypeSize.isAccessibilitySize,
            let selectedTab = availableTabs.first(where: \.isSelected),
            selectedTab.id == .ride
        else { return false }
        let tabDestination = rootRoute.destination(
            for: selectedTab,
            connectionRoute: model.device.selectedConnectionRoute,
            protocolFamily: model.device.selectedProtocolFamily
        )
        switch tabDestination {
        case .eucRide:
            return true
        case .vescRide:
            return model.vescRideSnapshot?.application != .absent
        default:
            return false
        }
    }

    private var tabAccent: Color {
        #if os(iOS)
            switch model.rideDisplayPreferences.palette {
            case .trailPine:
                return RideCockpitPaletteTokens.resolve(
                    palette: .trailPine,
                    colorScheme: colorScheme,
                    contrast: colorSchemeContrast
                ).accent
            case .graphiteSignal:
                return RideCockpitPaletteTokens.resolve(
                    palette: .graphiteSignal,
                    colorScheme: colorScheme,
                    contrast: colorSchemeContrast
                ).accent
            case .systemAdaptive:
                break
            }
            switch Self.accentKind(
                selectedConnectionRoute: model.device.selectedConnectionRoute, route: route,
                vehicleKind: model.device.deviceSessionSnapshot?.identity?.vehicleKind
            ) {
            case .purple?:
                return Color(uiColor: TabAccentColors.purple)
            case .yellow?:
                return Color(uiColor: TabAccentColors.yellow)
            default:
                return .primary
            }
        #else
            .primary
        #endif
    }

    static func accentKind(
        selectedConnectionRoute: DevicePickerConnectionRoute?,
        route: CutoutAppRoute,
        vehicleKind: VehicleKind? = nil
    ) -> PevAccent? {
        switch vehicleKind {
        case .onewheel?: return .purple
        case .electricUnicycle?, .scooter?, .eskate?, .ebike?, .emoto?: return .yellow
        case .unknown?, nil: break
        }
        switch selectedConnectionRoute {
        case .onewheel:
            return .purple
        case .electricUnicycle, .eskate, .scooter:
            return .yellow
        case nil:
            return nil
        }
    }

}

extension PevScreenTabID {
    fileprivate var systemImage: String {
        switch self {
        case .devices:
            "bolt.horizontal.circle"
        case .more:
            "ellipsis"
        case .camera:
            "video"
        case .ride:
            "speedometer"
        case .lighting:
            "lightbulb.2"
        case .pack:
            "battery.100percent"
        case .debug:
            "wrench.and.screwdriver"
        case .map:
            "map"
        case .tune:
            "slider.horizontal.3"
        case .logs:
            "doc.text"
        }
    }
}

private struct MoreToolsView: View {
    let model: CutoutAppModel
    @Binding var searchText: String
    @Binding var scrollPosition: ScrollPosition
    @Binding var restoreSearchFocus: Bool
    let onPush: (CutoutAppRoute) -> Void
    let onOpenMusic: () -> Void
    let onOpenLighting: () -> Void

    @FocusState private var isSearchFieldFocused: Bool

    private enum ShortcutKind: String, Identifiable {
        case lighting
        case camera
        case watches

        var id: String { rawValue }
    }

    private enum RowKind: String, Identifiable {
        case garage
        case music
        case captures
        case permissions
        case account
        case help

        var id: String { rawValue }
    }

    private var vehicleSubtitle: String? {
        if let title = model.selectedRideTitle?.trimmingCharacters(in: .whitespacesAndNewlines), !title.isEmpty {
            return title
        }
        if let first = model.garageVehicles.first {
            let nickname = first.nickname?.trimmingCharacters(in: .whitespacesAndNewlines)
            return (nickname?.isEmpty == false ? nickname : nil) ?? first.displayName
        }
        return nil
    }

    private var normalizedQuery: String {
        searchText.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    private func matchesSearch(keywords: [String]) -> Bool {
        guard !normalizedQuery.isEmpty else { return true }
        return keywords.contains { $0.localizedCaseInsensitiveContains(normalizedQuery) }
    }

    private var visibleShortcuts: [ShortcutKind] {
        let all: [(ShortcutKind, [String])] = [
            (
                .lighting,
                [
                    localizedAppText("navigation.section.lighting"),
                    "lights", "led", "strip", "rgb", "color", "schedule",
                ]
            ),
            (
                .camera,
                [
                    localizedAppText("navigation.section.camera"),
                    "action cam", "video", "recording", "preview", "media", "clips",
                ]
            ),
            (
                .watches,
                [
                    localizedAppText("more.watches.title"),
                    "watch", "apple watch", "wearable", "wrist", "companion",
                ]
            ),
        ]
        return all.compactMap { kind, keywords in
            matchesSearch(keywords: keywords) ? kind : nil
        }
    }

    private var visibleRows: [RowKind] {
        let musicSubtitle = model.music.nowPlaying?.title ?? model.music.selectedProvider.title
        let all: [(RowKind, [String])] = [
            (
                .garage,
                [
                    pevLocalizedText("garage.section.title"),
                    localizedAppText("more.garage.subtitle"),
                    "wheel", "board", "vehicle", "vehicles", "switch", "manage", "nickname",
                ]
            ),
            (
                .music,
                [
                    localizedAppText("more.music.title"),
                    musicSubtitle,
                    "player", "spotify", "soundcloud", "apple music", "history", "audio", "now playing",
                ]
            ),
            (
                .captures,
                [
                    localizedAppText("captures.title"),
                    "bluetooth", "pcap", "logs", "diagnostics", "record",
                ]
            ),
            (
                .permissions,
                [
                    localizedAppText("more.permissions.title"),
                    "location", "bluetooth", "notifications", "access", "settings",
                ]
            ),
            (
                .account,
                [
                    localizedAppText("setup.account.section"),
                    "community", "delete", "charging", "sync", "issues",
                ]
            ),
            (
                .help,
                [
                    localizedAppText("more.help.title"),
                    "help", "privacy", "support", "policy", "contact",
                ]
            ),
        ]
        return all.compactMap { kind, keywords in
            matchesSearch(keywords: keywords) ? kind : nil
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HStack(alignment: .firstTextBaseline) {
                    PevDashboardBrand()
                    Spacer()
                }
                .id("more.brand")
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("dashboard.top.navigation")

                PevScreenTitleBlock(
                    title: localizedAppText("navigation.section.more"),
                    subtitle: vehicleSubtitle ?? ""
                )
                .id("more.header")

                searchBar
                    .id("more.search-bar")

                if visibleShortcuts.isEmpty && visibleRows.isEmpty {
                    noMatchesCard
                        .id("more.no-matches")
                } else {
                    if !visibleShortcuts.isEmpty {
                        HStack(spacing: 10) {
                            ForEach(visibleShortcuts) { shortcut in
                                shortcutCard(for: shortcut)
                            }
                        }
                        .id("more.shortcuts")
                    }

                    if !visibleRows.isEmpty {
                        VStack(spacing: 10) {
                            ForEach(visibleRows) { row in
                                listRow(for: row)
                            }
                        }
                        .id("more.rows")
                    }

                    if model.music.isPlayerHidden {
                        Button(action: model.music.restorePlayer) {
                            HStack(spacing: 12) {
                                Image(systemName: "play.rectangle")
                                    .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                                    .accessibilityHidden(true)
                                Text(pevLocalizedText("music.restore"))
                                    .font(.body.weight(.semibold))
                                    .foregroundStyle(PevColors.primaryText)
                                Spacer()
                            }
                            .padding(.horizontal, 16)
                            .frame(maxWidth: .infinity, minHeight: 52, alignment: .leading)
                            .background(PevDashboardCardBackground(cornerRadius: 18))
                        }
                        .buttonStyle(.plain)
                        .id("more.restore-music")
                        .accessibilityIdentifier("music.restore")
                    }
                }
            }
            .scrollTargetLayout()
            .padding(.horizontal, 24)
            .padding(.bottom, 28)
        }
        .scrollPosition($scrollPosition)
        .scrollDismissesKeyboard(.interactively)
        .background(PevColors.pageBackground.ignoresSafeArea())
        .foregroundStyle(PevColors.primaryText)
        .onAppear {
            guard restoreSearchFocus else { return }
            Task { @MainActor in
                await Task.yield()
                isSearchFieldFocused = true
                restoreSearchFocus = false
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("more.screen")
    }

    private var searchBar: some View {
        HStack(spacing: 10) {
            Image(systemName: "magnifyingglass")
                .foregroundStyle(PevColors.muted)
                .accessibilityHidden(true)

            TextField(localizedAppText("more.search.placeholder"), text: $searchText)
                .focused($isSearchFieldFocused)
                .autocorrectionDisabled()
                #if os(iOS)
                    .textInputAutocapitalization(.never)
                    .submitLabel(.search)
                #endif
                .onSubmit { isSearchFieldFocused = false }
                .accessibilityIdentifier("more.search")

            if !searchText.isEmpty {
                Button {
                    searchText = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(PevColors.muted)
                        .frame(minWidth: 32, minHeight: 32)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(localizedAppText("controls.search.clear"))
                .accessibilityIdentifier("more.search.inline-clear")
            }
        }
        .padding(.horizontal, 14)
        .frame(minHeight: 46)
        .background(PevDashboardCardBackground(cornerRadius: 14))
    }

    private var noMatchesCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(localizedAppText("more.search.no_match.title"))
                .font(.headline)
            Text(
                localizedAppText(
                    "more.search.no_match.body",
                    searchText.trimmingCharacters(in: .whitespacesAndNewlines)
                )
            )
            .font(.subheadline)
            .foregroundStyle(PevColors.muted)
            .fixedSize(horizontal: false, vertical: true)

            Button {
                searchText = ""
                isSearchFieldFocused = false
            } label: {
                Text(localizedAppText("controls.search.clear"))
                    .font(.headline.weight(.bold))
                    .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                    .frame(maxWidth: .infinity, minHeight: 52)
                    .background(
                        RideMapHorizonColors.warmApricotFill,
                        in: RoundedRectangle(cornerRadius: 14, style: .continuous)
                    )
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("more.search.clear")
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(PevDashboardCardBackground(cornerRadius: 20))
        .accessibilityIdentifier("more.search.empty")
    }

    private func shortcutCard(for kind: ShortcutKind) -> some View {
        let title: String
        let systemImage: String
        let identifier: String
        switch kind {
        case .lighting:
            title = localizedAppText("navigation.section.lighting")
            systemImage = "lightbulb.2"
            identifier = "dashboard.nav.lighting"
        case .camera:
            title = localizedAppText("navigation.section.camera")
            systemImage = "camera"
            identifier = "dashboard.nav.camera"
        case .watches:
            title = localizedAppText("more.watches.title")
            systemImage = "applewatch"
            identifier = "more.apple-watch"
        }

        return Button {
            restoreSearchFocus = isSearchFieldFocused
            switch kind {
            case .lighting: onOpenLighting()
            case .camera: onPush(.camera)
            case .watches: onPush(.watches)
            }
        } label: {
            VStack(spacing: 8) {
                Image(systemName: systemImage)
                    .font(.title3)
                    .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                    .accessibilityHidden(true)
                Text(title)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(PevColors.primaryText)
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
            }
            .padding(.vertical, 14)
            .padding(.horizontal, 8)
            .frame(maxWidth: .infinity, minHeight: 76)
            .background(PevDashboardCardBackground(cornerRadius: 18))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(identifier)
    }

    private func listRow(for kind: RowKind) -> some View {
        let title: String
        let subtitle: String?
        let systemImage: String
        let identifier: String

        switch kind {
        case .garage:
            title = pevLocalizedText("garage.section.title")
            subtitle = localizedAppText("more.garage.subtitle")
            systemImage = "door.garage.closed"
            identifier = "more.garage"
        case .music:
            title = localizedAppText("more.music.title")
            subtitle = model.music.nowPlaying?.title ?? model.music.selectedProvider.title
            systemImage = "music.note"
            identifier = "more.music"
        case .captures:
            title = localizedAppText("captures.title")
            subtitle = nil
            systemImage = "waveform.path"
            identifier = "more.captures"
        case .permissions:
            title = localizedAppText("more.permissions.title")
            subtitle = nil
            systemImage = "bell"
            identifier = "more.permissions"
        case .account:
            title = localizedAppText("setup.account.section")
            subtitle = nil
            systemImage = "bolt"
            identifier = "more.account"
        case .help:
            title = localizedAppText("more.help.title")
            subtitle = nil
            systemImage = "ellipsis"
            identifier = "more.help"
        }

        return Button {
            restoreSearchFocus = isSearchFieldFocused
            switch kind {
            case .garage: onPush(.garage)
            case .music: onOpenMusic()
            case .captures: onPush(.captures)
            case .permissions: onPush(.permissions)
            case .account: onPush(.account)
            case .help: onPush(.help)
            }
        } label: {
            HStack(spacing: 12) {
                Image(systemName: systemImage)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                    .frame(width: 24)
                    .accessibilityHidden(true)

                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.body.weight(.semibold))
                        .foregroundStyle(PevColors.primaryText)
                    if let subtitle {
                        Text(subtitle)
                            .font(.caption)
                            .foregroundStyle(PevColors.muted)
                            .lineLimit(1)
                    }
                }

                Spacer(minLength: 8)

                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(PevColors.muted)
                    .accessibilityHidden(true)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: 54, alignment: .leading)
            .background(PevDashboardCardBackground(cornerRadius: 18))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(identifier)
    }
}
