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
    @Environment(\.openURL) private var openURL
    @Environment(\.locale) private var locale
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    private enum Sheet: Identifiable {
        case garage, setup, music, musicSettings
        #if os(iOS)
            case watch
        #endif
        var id: Self { self }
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
                case .garage:
                    NavigationStack {
                        ScrollView {
                            DevicePickerGarageSection(
                                vehicles: model.garageVehicles,
                                connectionState: model.device.connectionState,
                                scanStatus: model.device.scanState?.status ?? .idle,
                                lastAttemptedPlatformID: nil,
                                onConnect: { vehicle in
                                    presentedSheet = nil
                                    connectGarageVehicle(vehicle)
                                },
                                onRename: { id, nickname in
                                    model.renameGarageVehicle(platformIdentifier: id, nickname: nickname)
                                },
                                onRemove: { id in
                                    model.removeGarageVehicle(platformIdentifier: id)
                                }
                            )
                            .padding()
                        }
                        .background(PevColors.pageBackground)
                        .onChange(of: model.garageVehicles.isEmpty) { _, empty in
                            if empty { presentedSheet = nil }
                        }
                        .toolbar {
                            ToolbarItem(placement: .confirmationAction) {
                                Button(pevLocalizedText("music.done")) { presentedSheet = nil }
                            }
                        }
                    }
                case .setup:
                    AppSetupView(model: model) {
                        rideMapPresentation.charging.communityAccountDeletionCompleted()
                    }
                #if os(iOS)
                    case .watch:
                        NavigationStack {
                            WatchCompanionSettingsView(model: model)
                                .toolbar {
                                    ToolbarItem(placement: .confirmationAction) {
                                        Button(role: .close) { presentedSheet = nil }
                                    }
                                }
                        }
                #endif
                case .music:
                    AppMusicPlayerView(model: model, onOpenSettings: { presentedSheet = .musicSettings })
                case .musicSettings:
                    AppSetupView(model: model, opensMusic: true) {
                        rideMapPresentation.charging.communityAccountDeletionCompleted()
                    }
                }
            }
            #if os(iOS)
                .fullScreenCover(item: demoSessionBinding) { demoModel in
                    DemoSessionView(model: demoModel, onExit: { model.exitDemoSession() })
                }
            #else
                .sheet(item: demoSessionBinding) { demoModel in
                    DemoSessionView(model: demoModel, onExit: { model.exitDemoSession() })
                }
            #endif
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

    private var demoSessionBinding: Binding<DemoSessionModel?> {
        Binding(
            get: { model.activeDemoSession },
            set: { updated in
                if updated == nil {
                    model.exitDemoSession()
                }
            }
        )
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
        presentedSheet = .music
    }

    private func navigate(to route: CutoutAppRoute) {
        navigationPath = CutoutAppRoute.navigationPath(for: route)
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
                                        .navigationBarBackButtonHidden(destination != .capture)
                                        #if os(iOS)
                                            .toolbarVisibility(
                                                destination == .capture ? .visible : .hidden, for: .navigationBar)
                                        #endif
                                }
                                #if os(iOS)
                                    .toolbarVisibility(.hidden, for: .navigationBar)
                                #endif
                        }
                    } label: {
                        Label(tab.title, systemImage: tab.id.systemImage)
                    }
                    .accessibilityIdentifier(tab.accessibilityIdentifier)
                }
            }
        }
        let activePaletteTokens = RideCockpitPaletteTokens.resolve(
            palette: model.rideDisplayPreferences.palette,
            colorScheme: colorScheme,
            contrast: colorSchemeContrast
        )
        let horizonTabActive = isHorizonRideTabActive
        let styledTabs =
            tabs
            .tint(horizonTabActive ? horizonVisualAlert.tabAccent : tabAccent)
            .environment(\.rideCockpitPaletteTokens, activePaletteTokens)
            .environment(\.horizonHostOwnsWarningEdge, horizonTabActive)
            .onPreferenceChange(RideHorizonAlertPreferenceKey.self) { horizonVisualAlert = $0 }
            .appMusicCompactPlayer(
                model: model,
                showsRidePhoneSettings: availableTabs.first(where: \.isSelected)?.id == .ride,
                onOpenDetails: openMusicPlayer,
                onOpenSettings: { presentedSheet = .musicSettings }
            )
            .overlay {
                if horizonTabActive {
                    RideHorizonWarningEdgeOverlay(alert: horizonVisualAlert)
                }
            }
        #if os(iOS)
            styledTabs
                .toolbarBackground(
                    horizonTabActive ? RideHorizonTheme.canvas : activePaletteTokens.canvas,
                    for: .tabBar
                )
                .toolbarBackgroundVisibility(.visible, for: .tabBar)
        #else
            styledTabs
        #endif
    }

    @ViewBuilder
    private func destinationContent(for destination: CutoutAppRoute) -> some View {
        if destination == .capture {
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
        let back: (() -> Void)? = destination.isMoreDestination ? { closeNestedDestination() } : nil
        Group {
            if destination == .devicePicker || isRideMapDetail(destination)
                || (destination == .eucRide && !dynamicTypeSize.isAccessibilitySize)
                || (destination == .vescRide && vescRideUsesOwnHeader)
            {
                routedContent(for: destination)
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
            List {
                if !model.garageVehicles.isEmpty {
                    Button(action: { presentedSheet = .garage }) {
                        Label(localizedAppText("garage.section.title"), systemImage: "house")
                            .frame(minHeight: 44)
                    }
                    .accessibilityIdentifier("more.garage")
                }
                ForEach(
                    destination.moreNavigationTabs(
                        for: model.device.selectedConnectionRoute,
                        protocolFamily: model.device.selectedProtocolFamily
                    )
                ) { tab in
                    if let target = tab.destinationTarget {
                        NavigationLink(
                            value: destination.destination(
                                forNavigationTarget: target,
                                connectionRoute: model.device.selectedConnectionRoute,
                                protocolFamily: model.device.selectedProtocolFamily
                            )
                        ) {
                            HStack(spacing: 12) {
                                Image(systemName: tab.id.systemImage)
                                    .foregroundStyle(.tint)
                                    .accessibilityHidden(true)
                                Text(tab.title)
                                    .lineLimit(nil)
                                    .fixedSize(horizontal: false, vertical: true)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            .frame(minHeight: 44)
                        }
                        .accessibilityIdentifier(tab.accessibilityIdentifier)
                    }
                }
                Section {
                    #if os(iOS)
                        Button(action: { presentedSheet = .watch }) {
                            Label("Apple Watch", systemImage: "applewatch")
                                .frame(minHeight: 44)
                        }
                        .accessibilityIdentifier("more.apple-watch")
                    #endif
                    Button(action: { presentedSheet = .setup }) {
                        Label(localizedAppText("picker.section.setup"), systemImage: "gearshape")
                            .frame(minHeight: 44)
                    }
                    .accessibilityIdentifier("more.setup")
                    Button(action: { presentedSheet = .musicSettings }) {
                        HStack(spacing: 12) {
                            Image(systemName: "music.note")
                                .accessibilityHidden(true)
                            Text(pevLocalizedText("music.settings.title"))
                                .lineLimit(nil)
                                .fixedSize(horizontal: false, vertical: true)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .frame(minHeight: 44)
                    }
                    .accessibilityIdentifier("more.music")
                    if model.music.isPlayerHidden {
                        Button(action: model.music.restorePlayer) {
                            HStack(spacing: 12) {
                                Image(systemName: "play.rectangle")
                                    .accessibilityHidden(true)
                                Text(pevLocalizedText("music.restore"))
                                    .lineLimit(nil)
                                    .fixedSize(horizontal: false, vertical: true)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            .frame(minHeight: 44)
                        }
                        .accessibilityIdentifier("music.restore")
                    }
                }
            }
            .scrollContentBackground(.hidden)
            .accessibilityIdentifier("more.screen")
        case .eucRide:
            EucRideRouteView(model: model, disconnect: disconnectAction(for: destination))
        case .lighting:
            LightingRouteView(model: lighting, rideModel: model)
        case .eucPack(let packScreen):
            EucPackRouteView(
                device: model.device,
                packScreen: packScreen,
                selectedGroupIndex: destination.selectedBmsGroupIndex,
                navigate: navigate
            )
        case .tune:
            DeviceTuneRouteView(
                model: model,
                submitSetting: model.submitDeviceSetting,
                submitAction: model.submitDeviceAction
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
            CameraRouteContainerView(
                showsHeader: false,
                recordMediaReference: { fileName, generation, provenance, localURL in
                    model.recordCameraMediaReference(
                        captureFileName: fileName,
                        captureGeneration: generation,
                        provenance: provenance,
                        localURL: localURL
                    )
                },
                currentCaptureIdentity: model.currentCameraCaptureIdentity,
                sessionState: model.cameraSessionStateHandle
            )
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
        case .devicePicker:
            DevicePickerRouteView(
                device: model.device,
                pair: pair,
                navigate: navigate,
                openSetup: { presentedSheet = .setup },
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
