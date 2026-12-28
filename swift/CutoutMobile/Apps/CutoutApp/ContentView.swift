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
        case report
        var id: String {
            switch self {
            case .music(let opensSettings): "music-\(opensSettings)"
            case .report: "report"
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
        projectedNavigationPath.last ?? .devicePicker
    }

    private var rootRoute: CutoutAppRoute {
        CutoutAppRoute.navigationRoot(for: projectedNavigationPath)
    }

    private var projectedNavigationPath: [CutoutAppRoute] {
        CutoutAppRoute.projectedNavigationPath(
            from: navigationPath,
            connectionState: model.device.connectionState,
            isRecordOnlyCapture: model.isRecordOnlyCapture
        )
    }

    private func reconcileNavigationPath() {
        let projection = projectedNavigationPath
        guard navigationPath != projection else { return }
        navigationPath = projection
    }

    private func stackNavigationPath(for tabRoute: CutoutAppRoute) -> Binding<[CutoutAppRoute]> {
        Binding(
            get: { CutoutAppRoute.stackNavigationPath(for: projectedNavigationPath, root: tabRoute) },
            set: {
                navigationPath = CutoutAppRoute.projectedNavigationPath(
                    from: CutoutAppRoute.replacingStackNavigationPath($0, in: projectedNavigationPath, root: tabRoute),
                    connectionState: model.device.connectionState,
                    isRecordOnlyCapture: model.isRecordOnlyCapture
                )
            }
        )
    }

    var body: some View {
        primaryTabs
            .background { PhoneDriveWindowContactObservations(model: model.phoneDrive) }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(RideHorizonTheme.canvas.ignoresSafeArea())
            .sheet(item: $presentedSheet) { destination in
                switch destination {
                case .music(let opensSettings):
                    AppMusicPlayerView(model: model, opensSettingsInitially: opensSettings)
                case .report:
                    NavigationStack { BluetoothReportFlowView(model: model) }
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
                reconcileNavigationPath()
            }
            .onChange(of: navigationPath, initial: true) { _, _ in reconcileNavigationPath() }
            .onChange(of: model.isRecordOnlyCapture) { _, _ in reconcileNavigationPath() }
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
                .foregroundStyle(RideHorizonTheme.ink)
                .accessibilityAddTraits(.isHeader)
            HStack {
                Button {
                    model.chargingStops.dismiss()
                } label: {
                    Text(localizedAppText("charging.stop.dismiss"))
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                        .frame(minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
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
                }
                .buttonStyle(HorizonPeachActionStyle())
                .accessibilityIdentifier("charging.stop.add")
            }
            .frame(minHeight: 44)
        }
        .padding(16)
        .background(RideHorizonTheme.cardSurface)
        .overlay(alignment: .top) { RideHorizonTheme.divider.frame(height: 1) }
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
                .foregroundStyle(RideHorizonTheme.coral)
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
        .background(RideHorizonTheme.coral.opacity(0.18))
        .overlay(alignment: .bottom) {
            Rectangle()
                .fill(RideHorizonTheme.coral.opacity(0.55))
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
        guard model.connectGarageVehicle(vehicle) else { return }
        navigate(to: .devicePicker)
    }

    private func selectTarget(_ target: PevNavigationTarget) {
        let connected = model.device.connectionState.connectedSelection
        navigate(
            to: route.destination(
                forNavigationTarget: target,
                connectionRoute: connected?.route,
                protocolFamily: connected?.protocolFamily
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
        navigationPath = CutoutAppRoute.projectedNavigationPath(
            from: CutoutAppRoute.navigationPath(for: route),
            connectionState: model.device.connectionState,
            isRecordOnlyCapture: model.isRecordOnlyCapture
        )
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

    private var ridePreviewDestination: CutoutAppRoute? {
        CutoutAppRoute.ridePreview(in: projectedNavigationPath)
    }

    private func closeRidePreview() {
        guard ridePreviewDestination != nil else { return }
        closeNestedDestination()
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
        let connected = model.device.connectionState.connectedSelection
        let tabs = TabView(selection: tabSelection) {
            ForEach(availableTabs) { tab in
                if let tabRoute = rootRoute.destination(
                    for: tab,
                    connectionRoute: connected?.route,
                    protocolFamily: connected?.protocolFamily
                ) {
                    Tab(value: tab.id) {
                        NavigationStack(path: stackNavigationPath(for: tabRoute)) {
                            destinationSurface(for: tabRoute)
                                .navigationDestination(for: CutoutAppRoute.self) { destination in
                                    destinationContent(for: destination)
                                        .navigationBarBackButtonHidden(!Self.usesNativeNavigationBar(destination))
                                        #if os(iOS)
                                            .toolbarVisibility(
                                                Self.usesNativeNavigationBar(destination) ? .visible : .hidden,
                                                for: .navigationBar
                                            )
                                        #endif
                                }
                                #if os(iOS)
                                    .toolbarVisibility(.hidden, for: .navigationBar)
                                #endif
                        }
                        #if os(iOS)
                            .toolbarVisibility(.hidden, for: .tabBar)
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
                if ridePreviewDestination == route {
                    ridePreviewCloseBar
                } else {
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
            let useRideParity = isHorizonRideTabActive
            let inactiveInk =
                useRideParity
                ? Color(red: 0xC4 / 255, green: 0xBC / 255, blue: 0xCF / 255)
                : Color(red: 0x9C / 255, green: 0x8F / 255, blue: 0xA8 / 255)
            let activeInk =
                useRideParity
                ? RideHorizonSceneColors.resolve(model.horizonScenePreferences).accent
                : RideHorizonTheme.peach
            let dividerColor =
                useRideParity
                ? inactiveInk.opacity(0.25)
                : Color(red: 0x24 / 255, green: 0x1D / 255, blue: 0x2D / 255)

            return VStack(spacing: 0) {
                Rectangle()
                    .fill(dividerColor)
                    .frame(height: 1)
                    .padding(.horizontal, useRideParity ? 22 : 0)

                HStack(spacing: 0) {
                    ForEach(availableTabs) { tab in
                        let selected = tab.isSelected
                        Button {
                            tabSelection.wrappedValue = tab.id
                        } label: {
                            horizonTabLabel(
                                for: tab,
                                useRideParity: useRideParity,
                                tint: selected ? activeInk : inactiveInk
                            )
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier(tab.accessibilityIdentifier)
                        .accessibilityAddTraits(selected ? .isSelected : [])
                    }
                    if availableTabs.contains(where: { $0.id == .ride && $0.isSelected }),
                        model.phoneDrive.canPresentSettings
                    {
                        RidePhoneSettingsGearButton {
                            _ = model.phoneDrive.requestSettingsFromRideNavigation()
                        }
                        .foregroundStyle(activeInk)
                        .frame(width: 54, height: 65)
                    }
                }
                .padding(.leading, useRideParity ? 9.5 : 8)
                .padding(.trailing, useRideParity ? 8.5 : 8)
                .accessibilityElement(children: .contain)
                .accessibilityAddTraits(.isTabBar)
            }
            .background {
                RideHorizonTheme.canvas
                    .ignoresSafeArea(edges: .bottom)
            }
        }

        @ViewBuilder
        private func horizonTabLabel(
            for tab: PevScreenTab,
            useRideParity: Bool,
            tint: Color
        ) -> some View {
            if useRideParity, let iconKind = RideHorizonTabIconKind(tab: tab.id) {
                // Match horizon-drive.html tabs() relative to the 1pt divider centerline (y = 722):
                // icon top at y = 741 (+18.5pt below divider bottom), label baseline at y = 784 (+61.5pt).
                ZStack(alignment: .top) {
                    RideHorizonTabIconShape(kind: iconKind)
                        .stroke(
                            tint,
                            style: StrokeStyle(
                                lineWidth: iconKind.strokeWidth,
                                lineCap: .round,
                                lineJoin: .round
                            )
                        )
                        .frame(width: 24, height: 24)
                        .padding(.top, 18.5)
                        .accessibilityHidden(true)
                    Text(tab.title)
                        .font(.system(size: 13, weight: .semibold))
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)
                        .foregroundStyle(tint)
                        .alignmentGuide(.top) { $0[.firstTextBaseline] - 61.5 }
                }
                .frame(maxWidth: .infinity, minHeight: 65, alignment: .top)
                .contentShape(Rectangle())
            } else {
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
                .foregroundStyle(tint)
                .frame(maxWidth: .infinity, minHeight: 65)
                .contentShape(Rectangle())
            }
        }

        private var ridePreviewCloseBar: some View {
            VStack(spacing: 0) {
                Rectangle()
                    .fill(Color(red: 0x24 / 255, green: 0x1D / 255, blue: 0x2D / 255))
                    .frame(height: 1)
                Button(action: closeRidePreview) {
                    Text(localizedAppText("ride.display.close_preview"))
                        .font(.system(size: 17, weight: .semibold))
                        .foregroundStyle(RideHorizonTheme.peach)
                        .frame(maxWidth: .infinity, minHeight: 65)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("ride.display.close-preview")
            }
            .background {
                RideHorizonTheme.canvas
                    .ignoresSafeArea(edges: .bottom)
            }
        }

        private func horizonTabSystemImage(for tab: PevScreenTabID) -> String {
            switch tab {
            case .devices: "antenna.radiowaves.left.and.right"
            case .ride: "gauge"
            case .map: "map"
            case .tune: "slider.vertical.3"
            case .more: "ellipsis"
            case .camera, .lighting, .pack, .debug, .logs: tab.systemImage
            }
        }

        private enum RideHorizonTabIconKind {
            case ride
            case map
            case tune
            case more

            init?(tab: PevScreenTabID) {
                switch tab {
                case .ride: self = .ride
                case .map: self = .map
                case .tune: self = .tune
                case .more: self = .more
                case .devices, .camera, .lighting, .pack, .debug, .logs: return nil
                }
            }

            var strokeWidth: CGFloat {
                switch self {
                case .more: 4.0
                case .ride, .map, .tune: 1.9
                }
            }
        }

        /// Exact 24x24 vector outlines from `horizon-drive.html` `icons[0..3]`.
        private struct RideHorizonTabIconShape: Shape {
            let kind: RideHorizonTabIconKind

            func path(in rect: CGRect) -> Path {
                let scale = min(rect.width, rect.height) / 24
                let originX = rect.midX - 12 * scale
                let originY = rect.midY - 12 * scale
                func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
                    CGPoint(x: originX + x * scale, y: originY + y * scale)
                }

                var path = Path()
                switch kind {
                case .ride:
                    // M3 18a10 10 0 1 1 18 0H3ZM12 13l5-6M5 12h1m6-7v1m6 6h1
                    let dy = 19.0.squareRoot()
                    let centerY = 18.0 - dy
                    path.addArc(
                        center: pt(12, CGFloat(centerY)),
                        radius: 10 * scale,
                        startAngle: .radians(atan2(dy, -9.0)),
                        endAngle: .radians(atan2(dy, 9.0)),
                        clockwise: false
                    )
                    path.addLine(to: pt(3, 18))
                    path.closeSubpath()

                    path.move(to: pt(12, 13))
                    path.addLine(to: pt(17, 7))
                    path.move(to: pt(5, 12))
                    path.addLine(to: pt(6, 12))
                    path.move(to: pt(12, 5))
                    path.addLine(to: pt(12, 6))
                    path.move(to: pt(18, 12))
                    path.addLine(to: pt(19, 12))
                case .map:
                    // M2 5l7-3 6 3 7-3v17l-7 3-6-3-7 3zM9 2v17m6-14v17
                    path.move(to: pt(2, 5))
                    path.addLine(to: pt(9, 2))
                    path.addLine(to: pt(15, 5))
                    path.addLine(to: pt(22, 2))
                    path.addLine(to: pt(22, 19))
                    path.addLine(to: pt(15, 22))
                    path.addLine(to: pt(9, 19))
                    path.addLine(to: pt(2, 22))
                    path.closeSubpath()

                    path.move(to: pt(9, 2))
                    path.addLine(to: pt(9, 19))
                    path.move(to: pt(15, 5))
                    path.addLine(to: pt(15, 22))
                case .tune:
                    // M4 2v6m0 5v9M12 2v11m0 5v4M20 2v3m0 5v12M2 8h4v5H2zM10 13h4v5h-4zM18 5h4v5h-4z
                    path.move(to: pt(4, 2))
                    path.addLine(to: pt(4, 8))
                    path.move(to: pt(4, 13))
                    path.addLine(to: pt(4, 22))
                    path.move(to: pt(12, 2))
                    path.addLine(to: pt(12, 13))
                    path.move(to: pt(12, 18))
                    path.addLine(to: pt(12, 22))
                    path.move(to: pt(20, 2))
                    path.addLine(to: pt(20, 5))
                    path.move(to: pt(20, 10))
                    path.addLine(to: pt(20, 22))

                    for (x, y) in [(CGFloat(2), CGFloat(8)), (10, 13), (18, 5)] {
                        path.move(to: pt(x, y))
                        path.addLine(to: pt(x + 4, y))
                        path.addLine(to: pt(x + 4, y + 5))
                        path.addLine(to: pt(x, y + 5))
                        path.closeSubpath()
                    }
                case .more:
                    // M4 12h.1m7.9 0h.1m7.9 0h.1
                    path.move(to: pt(4, 12))
                    path.addLine(to: pt(4.1, 12))
                    path.move(to: pt(12, 12))
                    path.addLine(to: pt(12.1, 12))
                    path.move(to: pt(20, 12))
                    path.addLine(to: pt(20.1, 12))
                }
                return path
            }
        }
    #endif

    static func usesNativeNavigationBar(_ destination: CutoutAppRoute) -> Bool {
        switch destination {
        case .capture, .music:
            true
        case .devicePicker, .nearbyScan, .more, .eucRide, .lighting, .eucPack, .tune, .vescRide, .vescDebug, .camera,
            .rideMap, .rideMapDetail, .garage, .garageVehicle, .watches, .captures, .permissions, .phoneSettings,
            .rideDisplay, .account, .help:
            false
        }
    }

    @ViewBuilder
    private func destinationContent(for destination: CutoutAppRoute) -> some View {
        if Self.usesNativeNavigationBar(destination) {
            routedContent(for: destination)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .background(RideHorizonTheme.canvas.ignoresSafeArea())
                .accessibilityFocused($focusedRoute, equals: destination)
        } else {
            destinationSurface(for: destination)
        }
    }

    private func usesOwnHorizonHeader(_ destination: CutoutAppRoute) -> Bool {
        switch destination {
        case .devicePicker, .nearbyScan, .more, .tune, .rideMap, .rideMapDetail, .lighting, .camera, .eucPack,
            .vescDebug, .garage, .garageVehicle, .music, .watches, .captures, .permissions, .phoneSettings,
            .rideDisplay, .account, .help, .capture:
            true
        case .eucRide:
            !dynamicTypeSize.isAccessibilitySize
        case .vescRide:
            vescRideUsesOwnHeader
        }
    }

    private func showsNestedHorizonBackBar(for destination: CutoutAppRoute) -> Bool {
        guard !CutoutAppRoute.stackNavigationPath(for: projectedNavigationPath).isEmpty else { return false }
        switch destination {
        case .vescDebug:
            return true
        case .eucPack(let packScreen):
            switch packScreen {
            case .bmsCellDetail, .bmsCellMap:
                return false
            case .root, .bmsOverview, .bmsUnknownTopology, .bmsNoData:
                return true
            }
        case .devicePicker, .nearbyScan, .more, .eucRide, .lighting, .camera, .tune, .vescRide, .rideMap,
            .rideMapDetail,
            .garage,
            .garageVehicle, .watches, .music, .captures, .permissions, .phoneSettings, .rideDisplay, .account, .help,
            .capture:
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
            !CutoutAppRoute.stackNavigationPath(for: projectedNavigationPath).isEmpty
            ? { closeNestedDestination() }
            : nil
        Group {
            if ridePreviewDestination == destination {
                routedContent(for: destination, isRidePreview: true)
            } else if usesOwnHorizonHeader(destination) {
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

                        routedContent(for: destination, back: back)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                    }
                } else {
                    routedContent(for: destination, back: back)
                }
            } else {
                PevAppShell(
                    sectionTitle: appSectionTitle(for: destination),
                    isRideScreen: destination == .eucRide || destination == .vescRide,
                    disconnect: disconnectAction(for: destination),
                    back: back
                ) {
                    routedContent(for: destination, back: back)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(RideHorizonTheme.canvas.ignoresSafeArea())
        .accessibilityElement(children: .contain)
        .accessibilityLabel(appSectionTitle(for: destination))
        .accessibilityFocused($focusedRoute, equals: destination)
    }

    @ViewBuilder
    private func routedContent(
        for destination: CutoutAppRoute,
        back: (() -> Void)? = nil,
        isRidePreview: Bool = false
    ) -> some View {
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
                    let connected = model.device.connectionState.connectedSelection
                    let lightingDestination = destination.destination(
                        forNavigationTarget: .lighting,
                        connectionRoute: connected?.route,
                        protocolFamily: connected?.protocolFamily
                    )
                    pushRoute(lightingDestination)
                },
                onOpenReport: {
                    presentedSheet = .report
                }
            )
        case .eucRide:
            EucRideRouteView(
                model: model,
                disconnect: isRidePreview ? nil : disconnectAction(for: destination)
            )
        case .lighting:
            LightingRouteView(model: lighting, rideModel: model, onBack: { closeNestedDestination() })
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
                    let rideRoute = CutoutAppRoute.rideShell(
                        for: model.device.connectionState.connectedSelection?.route)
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
        case .phoneSettings:
            PhoneSettingsView(model: model)
        case .rideDisplay:
            RideDisplayRouteView(model: model) { destination in
                guard route == .rideDisplay else { return }
                pushRoute(destination)
            }
        case .vescRide:
            VescRideRouteView(
                model: model,
                disconnect: isRidePreview ? nil : disconnectAction(for: destination),
                showsOwnHeaderDisconnect: !isRidePreview && vescRideUsesOwnHeader,
                isPreview: isRidePreview
            )
        case .vescDebug:
            VescDebugRouteView(device: model.device, capture: model.capture)
        case .capture:
            CaptureRouteView(capture: model.capture, onBack: back)
        case .camera:
            VStack(alignment: .leading, spacing: 0) {
                HorizonScreenHeader(
                    style: .detail(onBack: back),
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
                    pushRoute(.nearbyScan)
                },
                startDemo: { profile in
                    model.startDemoSession(profile: profile)
                    navigate(to: CutoutAppRoute.rideShell(for: model.device.connectionState.connectedSelection?.route))
                },
                onEditVehicle: { id in
                    pushRoute(.garageVehicle(platformIdentifier: id))
                }
            )
        case .garageVehicle(let platformIdentifier):
            if let vehicle = model.garageVehicles.first(where: { $0.platformIdentifier == platformIdentifier }) {
                GarageVehicleDetailView(
                    vehicle: vehicle,
                    actionState: GarageRouteView.actionState(
                        for: vehicle,
                        connectionState: model.device.connectionState
                    ),
                    onBack: { closeNestedDestination() },
                    onConnect: {
                        connectGarageVehicle(vehicle)
                    },
                    onSaveNickname: { nickname in
                        model.renameGarageVehicle(platformIdentifier: platformIdentifier, nickname: nickname)
                    },
                    onRemove: {
                        model.removeGarageVehicle(platformIdentifier: platformIdentifier)
                        closeNestedDestination()
                    }
                )
            } else {
                RideHorizonTheme.canvas.ignoresSafeArea()
                    .onAppear { closeNestedDestination() }
            }
        case .watches:
            WatchCompanionSettingsView(model: model)
        case .music:
            AppMusicPlayerView(
                model: model,
                usesOwnNavigationStack: false,
                onDone: { closeNestedDestination() }
            )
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
        case .nearbyScan:
            NearbyVehicleScanView(
                scanState: model.device.scanState,
                connectionPhase: model.device.phase,
                pair: pair,
                onStartScan: { model.startScanningForNearbyVehicles() },
                onBack: { closeNestedDestination() },
                onOpenPermissions: { pushRoute(.permissions) }
            )
            .accessibilityLabel(localizedAppText("picker.nearby.title"))
        case .devicePicker:
            DevicePickerRouteView(
                device: model.device,
                pair: pair,
                navigate: navigate,
                garageVehicles: model.garageVehicles,
                connectGarageVehicle: connectGarageVehicle,
                startDemo: { profile in
                    model.startDemoSession(profile: profile)
                    navigate(to: CutoutAppRoute.rideShell(for: model.device.connectionState.connectedSelection?.route))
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
                autoConnectEnabled: model.autoConnectEnabled,
                rideAutostartEnabled: model.rideAutostartEnabled,
                rideAutostartSettingsBusy: model.rideAutostartSettingsBusy,
                rideAutostartSettingsError: model.rideAutostartSettingsError,
                onLoadRideAutostart: { await model.loadRideAutostartSetting() },
                onSetRideAutostart: { enabled in Task { await model.setRideAutostartEnabled(enabled) } },
                onRetryRideAutostart: { Task { await model.loadRideAutostartSetting() } },
                onLoadDevicesData: { await model.loadDevicesTabState() },
                onSetAutoConnect: { enabled in
                    model.setAutoConnectEnabled(enabled)
                },
                onOpenGarage: { pushRoute(.garage) },
                onFindAnotherVehicle: { pushRoute(.nearbyScan) },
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
        case .garage, .garageVehicle:
            pevLocalizedText("garage.section.title")
        case .watches:
            localizedAppText("more.watches.title")
        case .music:
            localizedAppText("more.music.title")
        case .captures:
            localizedAppText("captures.title")
        case .phoneSettings:
            localizedAppText("tune.section.on_this_phone")
        case .rideDisplay:
            pevLocalizedText("ride.display.title")
        case .permissions:
            localizedAppText("more.permissions.title")
        case .account:
            localizedAppText("setup.account.section")
        case .help:
            localizedAppText("more.help.title")
        case .nearbyScan:
            localizedAppText("picker.nearby.title")
        case .devicePicker:
            localizedAppText("picker.title")
        }
    }

    private var availableTabs: [PevScreenTab] {
        let connected = model.device.connectionState.connectedSelection
        return rootRoute.primaryNavigationTabs(
            for: connected?.route,
            protocolFamily: connected?.protocolFamily
        )
    }

    private var tabSelection: Binding<PevScreenTabID> {
        Binding(
            get: {
                availableTabs.first(where: \.isSelected)?.id ?? availableTabs.first?.id ?? .devices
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
        let connected = model.device.connectionState.connectedSelection
        let tabDestination = rootRoute.destination(
            for: selectedTab,
            connectionRoute: connected?.route,
            protocolFamily: connected?.protocolFamily
        )
        switch tabDestination {
        case .eucRide:
            return true
        case .vescRide:
            return model.vescRideSnapshot?.application != .absent
        case nil, .some(.devicePicker), .some(.nearbyScan), .some(.more), .some(.lighting), .some(.eucPack),
            .some(.tune), .some(.vescDebug), .some(.capture), .some(.camera), .some(.rideMap), .some(.rideMapDetail),
            .some(.garage), .some(.garageVehicle), .some(.watches), .some(.music), .some(.captures),
            .some(.permissions), .some(.phoneSettings), .some(.rideDisplay), .some(.account), .some(.help):
            return false
        }
    }

    private var tabAccent: Color {
        #if os(iOS)
            RideHorizonTheme.peach
        #else
            .primary
        #endif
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

struct MoreToolsView: View {
    let model: CutoutAppModel
    @Binding var searchText: String
    @Binding var scrollPosition: ScrollPosition
    @Binding var restoreSearchFocus: Bool
    let onPush: (CutoutAppRoute) -> Void
    let onOpenMusic: () -> Void
    let onOpenLighting: () -> Void
    let onOpenReport: () -> Void

    @FocusState private var isSearchFieldFocused: Bool

    enum ShortcutKind: String, Identifiable, Equatable {
        case lighting
        case camera
        case watches

        var id: String { rawValue }
    }

    enum RowKind: String, Identifiable, Equatable {
        case garage
        case music
        case captures
        case permissions
        case account
        case report
        case help

        var id: String { rawValue }
    }

    static func normalizedSearchQuery(_ query: String) -> String {
        query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    static func matchesSearch(query: String, keywords: [String]) -> Bool {
        let normalized = normalizedSearchQuery(query)
        guard !normalized.isEmpty else { return true }
        return keywords.contains { $0.localizedCaseInsensitiveContains(normalized) }
    }

    static func filteredShortcuts(for query: String) -> [ShortcutKind] {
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
            matchesSearch(query: query, keywords: keywords) ? kind : nil
        }
    }

    static func filteredRows(for query: String, musicSubtitle: String) -> [RowKind] {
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
                    "player", "playback", "spotify", "soundcloud", "apple music", "history", "audio", "now playing",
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
                .report,
                [
                    "report a bug", "bug", "issue", "feedback", "support",
                    "unknown device", "device support", "add device",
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
            matchesSearch(query: query, keywords: keywords) ? kind : nil
        }
    }

    static func matchesPhoneSettings(query: String) -> Bool {
        matchesSearch(
            query: query,
            keywords: [
                localizedAppText("setup.record_on_connect"),
                localizedAppText("tune.section.on_this_phone"),
                localizedAppText("phone_alarm.title"), pevLocalizedText("ride.display.title"),
                "record", "connect", "autostart", "ride", "alarms", "display", "settings",
            ]
        )
    }

    static func vehicleSubtitle(
        connectionState: ConnectionState,
        nickname: (String) -> String?
    ) -> String {
        guard let connected = connectionState.connectedSelection else {
            return localizedAppText("more.vehicle.none")
        }
        if let nickname = nickname(connected.platformIdentifier)?.trimmingCharacters(in: .whitespacesAndNewlines),
            !nickname.isEmpty
        {
            return nickname
        }
        let title = connected.title.trimmingCharacters(in: .whitespacesAndNewlines)
        return title.isEmpty ? localizedAppText("more.vehicle.none") : title
    }

    private var vehicleSubtitle: String {
        Self.vehicleSubtitle(
            connectionState: model.device.connectionState,
            nickname: { model.garageNickname(for: $0) }
        )
    }

    private var visibleShortcuts: [ShortcutKind] {
        Self.filteredShortcuts(for: searchText)
    }

    private var visibleRows: [RowKind] {
        let musicSubtitle = model.music.nowPlaying?.title ?? model.music.selectedProvider.title
        return Self.filteredRows(for: searchText, musicSubtitle: musicSubtitle)
    }

    private var showsPhoneSettings: Bool {
        Self.matchesPhoneSettings(query: searchText)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HorizonScreenHeader(
                    style: .root(brandTitle: "Cutout"),
                    title: localizedAppText("navigation.section.more"),
                    subtitle: vehicleSubtitle
                )
                .id("more.header")
                .accessibilityIdentifier("dashboard.top.navigation")
                .padding(.horizontal, -20)

                searchBar
                    .id("more.search-bar")

                if visibleShortcuts.isEmpty && visibleRows.isEmpty && !showsPhoneSettings {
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
                        VStack(spacing: 0) {
                            ForEach(visibleRows) { row in listRow(for: row) }
                        }
                        .id("more.rows")
                    }

                    if showsPhoneSettings {
                        VStack(alignment: .leading, spacing: 8) {
                            HorizonSectionLabel(localizedAppText("tune.section.on_this_phone"))
                            Button {
                                restoreSearchFocus = isSearchFieldFocused
                                onPush(.phoneSettings)
                            } label: {
                                phoneSettingsRow(
                                    title: localizedAppText("tune.section.on_this_phone"),
                                    subtitle: localizedAppText("more.phone_settings.summary"),
                                    systemImage: "gearshape"
                                )
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("more.phone-settings")
                        }
                        .id("more.on-this-phone")
                    }

                    if model.music.isPlayerHidden {
                        Button(action: model.music.restorePlayer) {
                            HStack(spacing: 12) {
                                Image(systemName: "play.rectangle")
                                    .foregroundStyle(RideMapHorizonColors.warmApricotFill)
                                    .accessibilityHidden(true)
                                Text(pevLocalizedText("music.restore"))
                                    .font(.body.weight(.semibold))
                                    .foregroundStyle(RideHorizonTheme.ink)
                                Spacer()
                            }
                            .padding(.horizontal, 16)
                            .frame(maxWidth: .infinity, minHeight: 52, alignment: .leading)
                            .background(RoundedRectangle(cornerRadius: 18).fill(RideHorizonTheme.cardSurface))
                        }
                        .buttonStyle(.plain)
                        .id("more.restore-music")
                        .accessibilityIdentifier("music.restore")
                    }
                }
            }
            .scrollTargetLayout()
            .padding(.horizontal, 20)
            .padding(.bottom, 28)
        }
        .scrollPosition($scrollPosition)
        .scrollDismissesKeyboard(.interactively)
        .background(RideHorizonTheme.canvas.ignoresSafeArea())
        .foregroundStyle(RideHorizonTheme.ink)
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
        HorizonInputBox {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass")
                    .foregroundStyle(RideHorizonTheme.mutedInk)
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
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(localizedAppText("controls.search.clear"))
                    .accessibilityIdentifier("more.search.inline-clear")
                }
            }
        }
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
            .foregroundStyle(RideHorizonTheme.mutedInk)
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
        .background(RideHorizonTheme.infoCardFill, in: RoundedRectangle(cornerRadius: 16))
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
                    .foregroundStyle(RideHorizonTheme.peach)
                    .accessibilityHidden(true)
                Text(title)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.ink)
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
            }
            .padding(.vertical, 12)
            .padding(.horizontal, 8)
            .frame(maxWidth: .infinity, minHeight: 66)
            .background(
                RideHorizonTheme.infoCardFill, in: RoundedRectangle(cornerRadius: 14)
            )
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
        case .report:
            title = "Report a bug"
            subtitle = nil
            systemImage = "ladybug"
            identifier = "more.report-bug"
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
            case .report: onOpenReport()
            }
        } label: {
            HorizonFlatRow(title: title, subtitle: subtitle) {
                Image(systemName: systemImage)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.peach)
                    .frame(width: 22)
                    .accessibilityHidden(true)
            } trailing: {
                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.mutedInk)
                    .accessibilityHidden(true)
            }
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(identifier)
    }
}
