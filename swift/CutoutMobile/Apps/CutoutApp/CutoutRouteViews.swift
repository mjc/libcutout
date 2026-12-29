import CutoutMobile
import CutoutMobileFFI
import Foundation
import OSLog
import Observation
import SwiftUI

#if canImport(UIKit)
    import UIKit
#endif

#if DEBUG
    @MainActor
    private struct RideUITestEnvironmentReadback: ViewModifier {
        @Environment(\.dynamicTypeSize) private var dynamicTypeSize
        @Environment(\.accessibilityReduceMotion) private var reduceMotion
        @Environment(\.colorSchemeContrast) private var contrast
        @Environment(\.colorScheme) private var colorScheme
        private let isEnabled =
            CutoutUITestSessionFixture(arguments: ProcessInfo.processInfo.arguments) != nil
            && UserDefaults.standard.bool(forKey: "CUTOUT_UI_TEST_ENVIRONMENT_READBACK")

        func body(content: Content) -> some View {
            if isEnabled {
                content.accessibilityValue(readback)
            } else {
                content
            }
        }

        private var readback: String {
            let appearance = colorScheme == .dark ? "dark" : "light"
            #if canImport(UIKit)
                return "swiftui=\(categoryName);system=\(UIApplication.shared.preferredContentSizeCategory.rawValue);"
                    + "reduceMotion=\(reduceMotion);systemReduceMotion=\(UIAccessibility.isReduceMotionEnabled);"
                    + "contrast=\(contrast == .increased ? "increased" : "standard");"
                    + "systemContrast=\(UIAccessibility.isDarkerSystemColorsEnabled);colorScheme=\(appearance)"
            #else
                return "swiftui=\(categoryName);colorScheme=\(appearance)"
            #endif
        }

        private var categoryName: String {
            if dynamicTypeSize == .large { return "large" }
            if dynamicTypeSize == .xxxLarge { return "xxxLarge" }
            if dynamicTypeSize == .accessibility5 { return "accessibility5" }
            return String(describing: dynamicTypeSize)
        }
    }
#endif

extension View {
    @MainActor
    fileprivate func rideUITestEnvironmentReadback() -> some View {
        #if DEBUG
            modifier(RideUITestEnvironmentReadback())
        #else
            self
        #endif
    }
}

struct AppMusicPlayerView: View {
    let model: CutoutAppModel
    var opensSettingsInitially: Bool = false
    var usesOwnNavigationStack: Bool = true
    var onDone: (() -> Void)? = nil
    var onOpenSettings: () -> Void = {}
    @State private var showsSoundCloud = false

    var body: some View {
        let music = model.music
        MusicPlayerHostView(
            selectedProvider: music.selectedProvider,
            nowPlaying: music.selectedProvider == .soundCloud ? music.projectedNowPlaying() : music.settingsNowPlaying,
            timeline: music.timelineEvents,
            opensSettingsInitially: opensSettingsInitially,
            usesOwnNavigationStack: usesOwnNavigationStack,
            onCommand: perform,
            onDismissPlayer: music.dismissPlayer,
            onDone: onDone,
            soundCloudContent: {
                SoundCloudPlayerView(player: music.nativeSoundCloud)
            },
            settingsContent: { openPlayer in
                MusicSettingsView(
                    nowPlaying: music.selectedProvider == .soundCloud
                        ? music.projectedNowPlaying() : music.settingsNowPlaying,
                    selectedProvider: Binding(
                        get: { music.selectedProvider },
                        set: music.selectProvider
                    ),
                    historyPolicy: Binding(
                        get: { music.preferredHistoryPolicy },
                        set: { policy in
                            Task { @MainActor in
                                _ = await music.setHistoryPolicyAsync(policy)
                            }
                        }
                    ),
                    historyUnavailable: music.historyUnavailable,
                    historySaveError: music.historySaveError,
                    historyFailureContext: music.historyFailureContext,
                    onConnect: music.connect,
                    onAuthorizeSpotify: music.authorizeSpotify,
                    onDisconnectSpotify: { await music.disconnectSpotify() },
                    onPlaySoundCloud: { showsSoundCloud = true },
                    onOpenProvider: {
                        Task { @MainActor in
                            _ = await music.handleCommand(.openProvider)
                        }
                    },
                    onOpenPlayer: openPlayer
                )
            }
        )
        .sheet(isPresented: $showsSoundCloud) {
            NavigationStack {
                SoundCloudPlayerView(player: music.nativeSoundCloud)
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button(pevLocalizedText("music.done")) { showsSoundCloud = false }
                                .accessibilityIdentifier("music.soundcloud.done")
                        }
                    }
            }
        }
        .accessibilityIdentifier("music.player.screen")
    }

    private func perform(_ command: MobileMusicCommandDto) {
        Task { @MainActor in _ = await model.music.handleCommand(command) }
    }
}

extension View {
    func appMusicCompactPlayer(
        model: CutoutAppModel,
        showsRidePhoneSettings: Bool = false,
        onOpenDetails: @escaping () -> Void,
        onOpenSettings: @escaping () -> Void
    ) -> some View {
        _ = showsRidePhoneSettings
        return musicCompactPlayer(
            nowPlaying: model.music.nowPlaying,
            isHidden: model.music.isPlayerHidden,
            onCommand: { command in Task { @MainActor in _ = await model.music.handleCommand(command) } },
            onOpenDetails: onOpenDetails,
            onOpenSettings: onOpenSettings,
            onDismiss: model.music.dismissPlayer,
            showsTrailingAccessory: false,
            trailingAccessory: { EmptyView() }
        )
    }
}

func lightingPresetSaveEligibility(
    platformIdentifier: String?,
    commandStatus: MelkLightingCommandStatus
) -> Bool {
    guard let platformIdentifier, !platformIdentifier.isEmpty else { return false }
    return commandStatus != .idle
}

func shouldAutoStartLightingSession(platformIdentifier: String?) -> Bool {
    guard let platformIdentifier else { return false }
    return UUID(uuidString: platformIdentifier) != nil
}
func lightingColorSelection(
    red: UInt8,
    green: UInt8,
    blue: UInt8
) -> (hue: Double, saturation: Double) {
    let red = Double(red) / 255
    let green = Double(green) / 255
    let blue = Double(blue) / 255
    let maximum = max(red, green, blue)
    let minimum = min(red, green, blue)
    let delta = maximum - minimum
    guard delta > 0, maximum > 0 else {
        return (hue: 0, saturation: 0)
    }

    let hue: Double
    if maximum == red {
        hue = ((green - blue) / delta).truncatingRemainder(dividingBy: 6) / 6
    } else if maximum == green {
        hue = ((blue - red) / delta + 2) / 6
    } else {
        hue = ((red - green) / delta + 4) / 6
    }
    return (hue: hue < 0 ? hue + 1 : hue, saturation: delta / maximum)
}

struct DevicePickerRouteView: View {
    let device: DevicePresentationModel
    let pair: (DevicePickerRow) -> Void
    let navigate: (CutoutAppRoute) -> Void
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
    var onSetRideAutostart: @MainActor @Sendable (Bool) -> Void = { _ in }
    var onRetryRideAutostart: () -> Void = {}
    var onLoadDevicesData: () async -> Void = {}
    var onSetAutoConnect: (Bool) -> Void = { _ in }
    var onOpenGarage: () -> Void = {}
    var onFindAnotherVehicle: () -> Void = {}
    var onOpenLastRide: (String) -> Void = { _ in }
    var onOpenPermissions: () -> Void = {}
    var onOpenMap: () -> Void = {}

    var body: some View {
        DevicePickerView(
            scanState: device.scanState,
            connectionPhase: device.phase,
            pair: pair,
            connectionState: device.connectionState,
            garageActionState: device.garageActionState(for:),
            garageVehicles: garageVehicles,
            connectGarageVehicle: connectGarageVehicle,
            startDemo: startDemo,
            lastSavedRide: lastSavedRide,
            lastSavedRideThumbnails: lastSavedRideThumbnails,
            lastSavedRideVehicleName: lastSavedRideVehicleName,
            autoConnectEnabled: autoConnectEnabled,
            rideAutostartEnabled: rideAutostartEnabled,
            rideAutostartSettingsBusy: rideAutostartSettingsBusy,
            rideAutostartSettingsError: rideAutostartSettingsError,
            onLoadRideAutostart: onLoadRideAutostart,
            onSetRideAutostart: onSetRideAutostart,
            onRetryRideAutostart: onRetryRideAutostart,
            onLoadDevicesData: onLoadDevicesData,
            onSetAutoConnect: onSetAutoConnect,
            onOpenGarage: onOpenGarage,
            onFindAnotherVehicle: onFindAnotherVehicle,
            onOpenLastRide: onOpenLastRide,
            onOpenPermissions: onOpenPermissions,
            onOpenMap: onOpenMap
        )

    }
}

private struct HorizonCockpitIdentityKey: Hashable {
    let connectionGeneration: UInt64?
    let vehicleIdentifier: String?
    let resolvedVehicleKind: MobileVehicleKindDto
    let rideMode: MobileHorizonRideModeDto
    let isDemo: Bool
}

struct EucRideRouteView: View {
    let model: CutoutAppModel
    var disconnect: (() -> Void)? = nil

    private func rideState(at now: MonotonicMilliseconds) -> EucRideScreenState? {
        #if DEBUG && targetEnvironment(simulator)
            if let telemetry = CutoutWebsiteScreenshotFixture.eucRideTelemetry(at: now) {
                return EucRideScreenState(
                    phase: .live,
                    displayState: RideDisplayState(
                        speed: SpeedReadout(snapshot: telemetry), telemetry: telemetry, lastUpdate: now
                    )
                )
            }
            if let fixture = CutoutUITestSecondaryRideFixture.eucRideState(at: now) { return fixture }
        #endif
        return model.device.eucRidePresentationState
    }

    private func phoneLocationReadback(at now: MonotonicMilliseconds) -> PhoneLocationReadback {
        #if DEBUG && targetEnvironment(simulator)
            if let fixture = CutoutWebsiteScreenshotFixture.phoneLocationReadback(at: now) { return fixture }
            if let fixture = CutoutUITestSecondaryRideFixture.phoneLocationReadback(at: now) { return fixture }
        #endif
        return model.device.phoneLocationReadback
    }

    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { _ in
            let now = model.currentMonotonicTime
            let currentState = rideState(at: now)
            let projection = resolvedProjection(for: currentState, at: now)
            let session = model.device.deviceSessionSnapshot
            let identity = session?.identity
            let telemetryFresh =
                !model.isDemoTelemetryLost
                && currentState?.phase == .live
                && currentState.map {
                    $0.updateAge(at: now, staleAfter: RideTelemetryFreshnessPolicy.staleAfter).freshness == .fresh
                } == true
            let rideLayoutProjection = mobileResolveHorizonRideLayout(
                input: MobileHorizonRideLayoutInputDto(
                    connectionGeneration: session?.connection.token?.generation ?? 0,
                    vehicleKind: identity?.vehicleKind ?? .unknown,
                    isRefloatPackage: identity?.vescApplication == .refloat || identity?.vescApplication == .float,
                    speedAvailable: HorizonRideRouteProjection.eucSpeedAvailable(
                        state: currentState,
                        aggregateIsFresh: telemetryFresh,
                        now: now
                    ),
                    batteryAvailable: telemetryFresh
                        && RideCockpitTelemetryFormatter.horizonBatteryReading(
                            telemetry: currentState?.telemetry,
                            now: now
                        ) != nil,
                    headroomAvailable: telemetryFresh && projection.latestHeadroomPermille != nil
                        && !projection.isStale,
                    powerAvailable: telemetryFresh && currentState?.telemetry?.power != nil,
                    footpadAvailable: telemetryFresh && currentState?.telemetry?.footpad != nil,
                    accelerationGuidance: currentState?.telemetry?.riderDashboardProjection.accelerationGuidance
                )
            )
            VStack(spacing: 0) {
                if model.isDemoActive {
                    DemoSessionHeaderStrip(
                        isParked: model.isDemoParked,
                        onToggleParked: { model.setDemoParked(!model.isDemoParked) },
                        isCharging: model.isDemoCharging,
                        onToggleCharging: model.demoSupportsCharging
                            ? { model.setDemoCharging(!model.isDemoCharging) } : nil,
                        onInjectDropout: { model.demoInjectDropout() },
                        onExit: { model.exitDemoSession() }
                    )
                }
                EucRideScreenView(
                    rideState: currentState,
                    rideTitle: model.selectedRideTitle,
                    now: now,
                    captureStatusText: model.capture.status.flatMap { $0.isRecording ? $0.rideDisplayText : nil },
                    connectionStatusText: model.device.connectionStatusText,
                    phoneLocationReadback: phoneLocationReadback(at: now),
                    disconnect: disconnect,
                    bmsSnapshot: model.bmsSnapshot,
                    displayPreferences: model.rideDisplayPreferences,
                    scenePreferences: model.horizonScenePreferences,
                    rideLayoutProjection: rideLayoutProjection,
                    efficiencyProjection: model.rideEfficiencyTracker.rideProjection(
                        nowMs: now.rawValue,
                        isStale: !telemetryFresh
                    ),
                    operatingProjection: HorizonRideRouteProjection.eucOperatingProjection(
                        model: model,
                        state: currentState,
                        vehicleKind: rideLayoutProjection.resolvedVehicleKind,
                        isRefloatPackage: identity?.vescApplication == .refloat || identity?.vescApplication == .float,
                        isStale: !telemetryFresh,
                        now: now
                    ),
                    headroomProjection: projection,
                    sessionPeaks: model.cockpitSessionPeaks,
                    rideDistanceMillimetres: model.cockpitRideDistanceMillimetres,
                    isLoadingDisplayPreferences: model.isRideDisplayPreferencesLoading,
                    displayPreferencesLoadError: model.rideDisplayPreferencesLoadError,
                    displayPreferencesError: model.rideDisplayPreferencesError,
                    forceTelemetryStale: model.isDemoTelemetryLost,
                    onRetryLoadDisplayPreferences: model.loadRideDisplayPreferencesForSetup,
                    onSaveDisplayPreferences: { [targetIdentity = model.effectiveRideDisplayDeviceIdentity] updated in
                        model.saveRideDisplayPreferences(
                            updated,
                            expectedDeviceIdentity: targetIdentity
                        )
                    },
                    onSaveScenePreferences: { [targetIdentity = model.effectiveRideDisplayDeviceIdentity] updated in
                        model.saveHorizonScenePreferences(updated, expectedDeviceIdentity: targetIdentity)
                    }
                )
                .id(
                    HorizonCockpitIdentityKey(
                        connectionGeneration: model.device.deviceSessionSnapshot?.connection.token?.generation,
                        vehicleIdentifier: model.currentCockpitDeviceIdentity,
                        resolvedVehicleKind: rideLayoutProjection.resolvedVehicleKind,
                        rideMode: rideLayoutProjection.mode,
                        isDemo: model.isDemoActive
                    )
                )
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("dashboard.screen.eucRide")
            .rideUITestEnvironmentReadback()
        }
    }

    private func resolvedProjection(
        for state: EucRideScreenState?,
        at now: MonotonicMilliseconds
    ) -> MobileHeadroomTraceProjectionDto {
        let trackerProjection = model.cockpitHeadroomProjection(at: now)
        if !trackerProjection.points.isEmpty || trackerProjection.isStale {
            if state?.pwmHeadroomPermille == nil && !trackerProjection.isStale {
                return MobileHeadroomTraceProjectionDto(
                    windowMs: trackerProjection.windowMs,
                    points: trackerProjection.points,
                    latestHeadroomPermille: nil,
                    trailingGapMs: trackerProjection.trailingGapMs,
                    isStale: false,
                    trend: .unavailable,
                    alarmThresholdPermille: trackerProjection.alarmThresholdPermille
                )
            }
            return trackerProjection
        }
        return RideCockpitTelemetryFormatter.singleSampleProjection(
            headroomPermille: state?.pwmHeadroomPermille,
            isStale: false,
            alarmThresholdPermille: model.rideDisplayPreferences.alarmHeadroomPermille
        )
    }
}

enum HorizonRideRouteProjection {
    static func eucSpeedAvailable(
        state: EucRideScreenState?,
        aggregateIsFresh: Bool,
        now: MonotonicMilliseconds
    ) -> Bool {
        speedAvailable(
            speed: state?.telemetry?.speed,
            observedAt: state?.telemetry?.speedObservedAt,
            aggregateIsFresh: aggregateIsFresh,
            now: now
        )
    }

    static func vescSpeedAvailable(
        snapshot: VescRideSnapshot?,
        telemetry: TelemetrySnapshot?,
        aggregateIsFresh: Bool,
        now: MonotonicMilliseconds
    ) -> Bool {
        let speed = snapshot?.boardSpeed ?? telemetry?.speed
        let observedAt = snapshot?.boardSpeed != nil ? snapshot?.speedObservedAt : telemetry?.speedObservedAt
        return speedAvailable(speed: speed, observedAt: observedAt, aggregateIsFresh: aggregateIsFresh, now: now)
    }

    @MainActor
    static func eucOperatingProjection(
        model: CutoutAppModel,
        state: EucRideScreenState?,
        vehicleKind: MobileVehicleKindDto,
        isRefloatPackage: Bool,
        isStale: Bool,
        now: MonotonicMilliseconds
    ) -> MobileHorizonOperatingProjectionDto {
        let telemetry = state?.telemetry
        let batteryPercent = RideCockpitTelemetryFormatter.horizonBatteryReading(
            telemetry: telemetry,
            now: now
        )?.percent
        return model.resolveHorizonOperatingProjection(
            vehicleKind: vehicleKind,
            telemetry: telemetry,
            batteryPercent: batteryPercent,
            footpad: nil,
            isRefloatPackage: isRefloatPackage,
            isStale: isStale,
            linkStage: model.device.link.stage,
            freshReadingsAt: now
        )
    }

    @MainActor
    static func rideDisplayVehicleTitle(model: CutoutAppModel) -> String? {
        if let title = model.selectedRideTitle?.trimmingCharacters(in: .whitespacesAndNewlines),
            !title.isEmpty
        {
            return title
        }
        let kind = model.currentCockpitVehicleKind
        return kind == .unknown ? nil : vescVehicleKindText(kind)
    }

    @MainActor
    static func ridePreviewDestination(model: CutoutAppModel) -> CutoutAppRoute? {
        if let route = model.device.selectedConnectionRoute {
            return CutoutAppRoute.rideShell(for: route)
        }
        switch model.currentCockpitVehicleKind {
        case .electricUnicycle:
            return .eucRide
        case .onewheel, .eskate, .scooter, .ebike, .emoto:
            return .vescRide
        case .unknown:
            return nil
        }
    }

    @MainActor
    static func rideDisplayPreviewSpeedReading(
        model: CutoutAppModel,
        now: MonotonicMilliseconds
    ) -> RideDisplayPreviewSpeedReading? {
        guard !model.isDemoTelemetryLost, model.device.phase == .live else { return nil }
        let identity = model.device.deviceSessionSnapshot?.identity
        let isBoard =
            identity?.protocol == .vesc
            || identity?.protocol == .backfire
            || identity?.protocol == .catalog
            || opensBoardRideShell(
                route: model.device.selectedConnectionRoute,
                protocolFamily: model.device.selectedProtocolFamily
            )
        if isBoard {
            let snapshot = model.vescRideSnapshot
            let telemetry = model.displayState.telemetry
            let aggregateObservedAt = telemetry?.at ?? model.displayState.lastUpdate
            let aggregateFresh = RideDisplayPolicy.telemetryIsFresh(
                observedAt: aggregateObservedAt,
                now: now
            )
            let speedObservedAt = snapshot?.boardSpeed != nil ? snapshot?.speedObservedAt : telemetry?.speedObservedAt
            guard
                vescSpeedAvailable(
                    snapshot: snapshot,
                    telemetry: telemetry,
                    aggregateIsFresh: aggregateFresh,
                    now: now
                ),
                let speed = snapshot?.boardSpeed ?? telemetry?.speed,
                let aggregateObservedAt,
                let speedObservedAt
            else { return nil }
            let isRefloat =
                (snapshot?.application ?? identity?.vescApplication) == .refloat
                || (snapshot?.application ?? identity?.vescApplication) == .float
            let value = isRefloat ? Int32(clamping: speed.value.magnitude) : speed.value
            return makePreviewSpeedReading(
                millimetersPerSecond: value,
                aggregateObservedAt: aggregateObservedAt,
                speedObservedAt: speedObservedAt,
                now: now
            )
        }
        let state = model.device.eucRidePresentationState
        let aggregateFresh =
            state.map {
                $0.updateAge(at: now, staleAfter: RideTelemetryFreshnessPolicy.staleAfter).freshness == .fresh
            } == true
        guard eucSpeedAvailable(state: state, aggregateIsFresh: aggregateFresh, now: now),
            let speed = state?.telemetry?.speed,
            let aggregateObservedAt = state?.telemetry?.at ?? state?.displayState.lastUpdate,
            let speedObservedAt = state?.telemetry?.speedObservedAt
        else { return nil }
        return makePreviewSpeedReading(
            millimetersPerSecond: speed.value,
            aggregateObservedAt: aggregateObservedAt,
            speedObservedAt: speedObservedAt,
            now: now
        )
    }

    private static func makePreviewSpeedReading(
        millimetersPerSecond: Int32,
        aggregateObservedAt: MonotonicMilliseconds,
        speedObservedAt: MonotonicMilliseconds,
        now: MonotonicMilliseconds
    ) -> RideDisplayPreviewSpeedReading {
        let limitingObservedAt = min(aggregateObservedAt.rawValue, speedObservedAt.rawValue)
        let (staleBoundary, staleOverflow) = limitingObservedAt.addingReportingOverflow(
            RideTelemetryFreshnessPolicy.staleAfter.rawValue
        )
        let expiresAtMs: UInt64
        if staleOverflow {
            expiresAtMs = UInt64.max
        } else {
            let (firstInvalidAt, invalidOverflow) = staleBoundary.addingReportingOverflow(1)
            expiresAtMs = invalidOverflow ? UInt64.max : firstInvalidAt
        }
        let remainingMs = expiresAtMs > now.rawValue ? expiresAtMs - now.rawValue : 1
        return RideDisplayPreviewSpeedReading(
            millimetersPerSecond: millimetersPerSecond,
            expiresAtMilliseconds: expiresAtMs,
            remainingMilliseconds: remainingMs
        )
    }

    private static func speedAvailable(
        speed: Speed?,
        observedAt: MonotonicMilliseconds?,
        aggregateIsFresh: Bool,
        now: MonotonicMilliseconds
    ) -> Bool {
        guard aggregateIsFresh, speed != nil else { return false }
        guard let observedAt else { return false }
        return RideDisplayPolicy.telemetryIsFresh(observedAt: observedAt, now: now)
    }
}

struct CaptureRouteView: View {
    let capture: CaptureFeatureModel
    var onBack: (() -> Void)? = nil

    var body: some View {
        if capture.activeGeneration == nil, capture.status != nil,
            let artifact = capture.completed.first(where: { $0.id == capture.latestGeneration })
        {
            CaptureArtifactDetailView(artifact: artifact)
        } else {
            recording
        }
    }

    private var recording: some View {
        CaptureRecordingScreen(
            onBack: onBack,
            deviceKind: capture.device?.title ?? capture.deviceKind,
            advertisedName: capture.device?.advertisedName,
            captureStatusText: capture.recordingSummary,
            captureStatusTone: capture.status?.statusStripTone ?? .nominal,
            captureProgress: capture.progress,
            activeLabels: capture.activeLabels,
            annotationErrorText: capture.annotationErrorText,
            dismissAnnotationError: capture.dismissAnnotationError,
            isFinishing: capture.isFinishing,
            canFinish: capture.isManualCapture,
            canAnnotate: capture.canAnnotate,
            finishCapture: finish,
            startCaptureLabel: capture.startLabel,
            stopCaptureLabel: capture.stopLabel,
            researchDraft: capture.researchDraft,
            settingsObservations: capture.settingsObservations,
            settingsError: capture.settingsError,
            refreshSettingsObservations: capture.refreshSettingsObservations,
            recordSettingsObservation: capture.recordSettingsObservation,
            readSettingsReadback: capture.settingsReadback
        )
    }

    private func finish() {
        Task { @MainActor in _ = await capture.finish() }
    }
}

struct EucPackRouteView: View {
    let device: DevicePresentationModel
    let packScreen: EucPackScreen
    let selectedGroupIndex: Int?
    let navigate: (CutoutAppRoute) -> Void
    var returnToRide: (() -> Void)? = nil
    @State private var rootScreenID: PevScreenID?

    private let catalog = PevScreenCatalog.live

    var body: some View {
        if let screen = bmsScreen {
            BmsScreenView(
                screen: screen,
                rideState: Self.rideState(for: screen, device: device),
                bmsSnapshot: device.bmsSnapshot,
                selectedGroupIndex: selectedGroupIndex,
                showGroupDetail: { groupIndex in
                    navigate(.eucPack(.bmsCellDetail(groupIndex)))
                },
                showCellMap: {
                    navigate(.eucPack(.bmsCellMap))
                },
                showOverview: {
                    navigate(.eucPack(.bmsOverview))
                },
                exploreCellMap: {
                    navigate(.eucPack(.bmsCellMap))
                },
                returnToRide: returnToRide ?? {
                    navigate(.eucRide)
                }
            )
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("dashboard.screen.\(screen.id.rawValue)")
            .onChange(of: device.bmsSnapshot?.availability, initial: true) { _, availability in
                guard packScreen == .root else { return }
                guard availability == .available, rootScreenID == nil,
                    let snapshot = device.bmsSnapshot
                else {
                    if availability == nil || availability == .unavailable || availability == .unsupported {
                        rootScreenID = nil
                    }
                    return
                }
                rootScreenID = catalog.presentedBmsScreen(liveBmsSnapshot: snapshot).id
            }
        }
    }

    static func rideState(for screen: PevScreen, device: DevicePresentationModel) -> EucRideScreenState? {
        screen.bmsContentOrUnavailable.kind == .noData ? device.rideState : nil
    }

    private var bmsScreen: PevScreen? {
        if let screenID = packScreen.screenID {
            catalog.screen(id: screenID).map {
                catalog.presentedScreen(for: $0, liveBmsSnapshot: device.bmsSnapshot)
            }
        } else if let rootScreenID,
            let rootScreen = catalog.screen(id: rootScreenID)
        {
            catalog.presentedScreen(for: rootScreen, liveBmsSnapshot: device.bmsSnapshot)
        } else {
            catalog.presentedBmsScreen(liveBmsSnapshot: device.bmsSnapshot)
        }
    }
}

struct DeviceTuneRouteView: View {
    let model: CutoutAppModel
    let submitSetting: (ConnectionAttemptToken, DeviceSettingID, DeviceSettingValue) throws -> Void
    let submitAction: (ConnectionAttemptToken, DeviceActionID) throws -> Void
    var onOpenGarage: (() -> Void)? = nil
    var reviewBeforeSubmit: Bool = false
    @State private var drivetrainEditor: VescDrivetrainEditor?
    @State private var vehicleKindChoice: VehicleKindChoice?
    @State private var showsPhoneDriveSettings = false
    @State private var batterySetupToken: ConnectionAttemptToken?

    struct VehicleKindChoice: Identifiable {
        let id = UUID()
        let token: ConnectionAttemptToken
        let kind: VehicleKind

        func dismiss(from current: inout Self?) {
            guard current?.id == id else { return }
            current = nil
        }
    }

    private var vehicleSubtitle: String? {
        DeviceControlPresentation.vehicleContextSubtitle(
            name: model.selectedRideTitle,
            kind: model.currentCockpitVehicleKind
        )
    }

    var body: some View {
        VStack(spacing: 0) {
            if model.isDemoActive {
                DemoSessionHeaderStrip(
                    isParked: model.isDemoParked,
                    onToggleParked: { model.setDemoParked(!model.isDemoParked) },
                    isCharging: model.isDemoCharging,
                    onToggleCharging: model.demoSupportsCharging
                        ? { model.setDemoCharging(!model.isDemoCharging) } : nil,
                    onInjectDropout: { model.demoInjectDropout() },
                    onExit: { model.exitDemoSession() }
                )
            }
            HorizonScreenHeader(
                style: .root(brandTitle: "Cutout"),
                title: localizedAppText("controls.tune.title"),
                subtitle: vehicleSubtitle ?? ""
            ) {
                if let onOpenGarage {
                    Button(action: onOpenGarage) {
                        Image(systemName: "door.garage.closed")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(RideHorizonTheme.ink)
                            .frame(width: 44, height: 44)
                            .background(RideHorizonTheme.inputFill.opacity(0.78), in: Circle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(pevLocalizedText("garage.section.title"))
                    .accessibilityIdentifier("tune.open-garage")
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("dashboard.top.navigation")

            if let snapshot = model.device.settings {
                DeviceControlsForm(
                    snapshot: snapshot,
                    vehicleName: model.selectedRideTitle,
                    vehicleKind: model.currentCockpitVehicleKind,
                    showsHeaderTitle: false,
                    reviewBeforeSubmit: reviewBeforeSubmit,
                    submitSetting: submitSetting,
                    submitAction: submitAction
                ) { additionalControlsView }
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 20) {
                        if let vehicleSubtitle {
                            Text(vehicleSubtitle)
                                .font(.subheadline)
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                                .accessibilityIdentifier("settings.vehicle.subtitle")
                        }
                        HorizonInfoBox(localizedAppText("controls.empty.explanation"))
                            .accessibilityIdentifier("settings.empty")
                        additionalControlsView
                    }
                    .padding(24)
                }
            }
        }
        .horizonScreenCanvas()
        .foregroundStyle(RideHorizonTheme.ink)
        .tint(RideHorizonTheme.peach)
        .accessibilityIdentifier("settings.screen.tune")
        .sheet(item: $drivetrainEditor) { editor in
            VescDrivetrainEditorView(
                editor: editor,
                vehicleKind: model.currentCockpitVehicleKind,
                allowsVehicleKindEdit: model.device.editableVehicleKindToken != nil,
                currentConnectionToken: {
                    model.device.editableVehicleKindToken ?? model.device.deviceSessionSnapshot?.connection.token
                },
                onSelectVehicleKind: { kind, token in
                    try await model.selectVehicleKind(kind, token: token)
                }
            )
        }
        .sheet(item: $vehicleKindChoice) { choice in
            DeviceVehicleKindChoiceView(token: choice.token, currentKind: choice.kind) { kind, token in
                try await model.selectVehicleKind(kind, token: token)
                choice.dismiss(from: &vehicleKindChoice)
            }
        }
        .sheet(
            item: Binding(
                get: { batterySetupToken.map(BatterySetupSheetToken.init(token:)) },
                set: { batterySetupToken = $0?.token }
            )
        ) { presentation in
            BatteryCapacitySetupView(model: model, token: presentation.token)
        }
        .sheet(
            isPresented: $showsPhoneDriveSettings,
            onDismiss: {
                guard let request = model.phoneDrive.dismissSettings() else { return }
                guard !model.phoneDrive.activateAfterSettingsDismissal(request) else { return }
                guard model.phoneDrive.presentSettings(for: request.token, activationFailed: true) else { return }
                showsPhoneDriveSettings = true
            }
        ) {
            PhoneDriveSettingsSheet(model: model.phoneDrive) { request in
                guard model.phoneDrive.claimActivationDismissal(request) else { return }
                showsPhoneDriveSettings = false
            }
        }
    }

    private var additionalControlsView: some View {
        TuneAdditionalControlsView(
            model: model,
            onOpenDrivetrainEditor: { drivetrainEditor = $0 },
            onOpenVehicleKindChoice: { vehicleKindChoice = $0 },
            onOpenBatterySetup: { batterySetupToken = $0 },
            onOpenPhoneDriveSettings: { showsPhoneDriveSettings = true }
        )
    }
}

struct RideDisplayRouteView: View {
    let model: CutoutAppModel
    let onPreviewRide: (CutoutAppRoute) -> Void

    var body: some View {
        let targetIdentity = model.effectiveRideDisplayDeviceIdentity
        RideDisplaySettingsView(
            vehicleKind: model.currentCockpitVehicleKind,
            preferences: model.rideDisplayPreferences,
            isLoading: model.isRideDisplayPreferencesLoading,
            loadError: model.rideDisplayPreferencesLoadError,
            saveError: model.rideDisplayPreferencesError,
            onRetryLoad: model.loadRideDisplayPreferencesForSetup,
            onUpdate: { updated in
                model.saveRideDisplayPreferences(
                    updated,
                    expectedDeviceIdentity: targetIdentity
                )
            },
            scenePreferences: model.horizonScenePreferences,
            onUpdateScene: { updated in
                model.saveHorizonScenePreferences(updated, expectedDeviceIdentity: targetIdentity)
            },
            onPreviewRide: HorizonRideRouteProjection.ridePreviewDestination(model: model).map { destination in
                { onPreviewRide(destination) }
            },
            vehicleTitle: HorizonRideRouteProjection.rideDisplayVehicleTitle(model: model),
            previewSpeedReadingProvider: { [model] in
                HorizonRideRouteProjection.rideDisplayPreviewSpeedReading(
                    model: model,
                    now: model.currentMonotonicTime
                )
            }
        )
    }
}

private struct TuneAdditionalControlsView: View {
    let model: CutoutAppModel
    let onOpenDrivetrainEditor: (VescDrivetrainEditor) -> Void
    let onOpenVehicleKindChoice: (DeviceTuneRouteView.VehicleKindChoice) -> Void
    let onOpenBatterySetup: (ConnectionAttemptToken) -> Void
    let onOpenPhoneDriveSettings: () -> Void

    private var isBoardVehicle: Bool {
        opensBoardRideShell(
            route: model.device.selectedConnectionRoute,
            protocolFamily: model.device.selectedProtocolFamily
        )
    }

    private var showsBatteryPackRow: Bool {
        !isBoardVehicle || model.bmsSnapshot != nil
    }

    private var showsVescDebugRow: Bool {
        isBoardVehicle
    }

    private var batteryPackSummary: String {
        guard let snapshot = model.bmsSnapshot else {
            return localizedAppText("bms.pack.waiting.title")
        }
        var parts = [String]()
        if let energy = snapshot.energyPercent {
            parts.append("\(energy.value)%")
        }
        if !snapshot.groups.isEmpty {
            parts.append(localizedAppText("tune.pack.group_voltages"))
        } else if let voltage = snapshot.voltage {
            parts.append(
                "\(RideUnits.voltageText(millivolts: voltage.value, fractionDigits: 1)) \(RideUnits.voltageUnit)")
        }
        return parts.isEmpty ? localizedAppText("bms.pack.waiting.title") : parts.joined(separator: " · ")
    }

    private var phoneAlarmSummary: String {
        guard let settings = model.phoneAlarmSettings else {
            return localizedAppText("phone_alarm.summary_unavailable")
        }
        guard settings.enabled else {
            return localizedAppText("watch.off")
        }
        guard mobileHorizonRideMode(vehicleKind: model.currentCockpitVehicleKind) == .balance else {
            return localizedAppText("watch.on")
        }
        return localizedAppText(
            "phone_alarm.summary_duty_headroom",
            Int64(settings.pwmDutyPercent),
            Int64(settings.pwmHeadroomPercent)
        )
    }

    private var rideDisplaySummary: String {
        let style = RideDisplayPreferencesCatalog.title(for: model.rideDisplayPreferences.faceStyle)
        switch mobileHorizonRideMode(vehicleKind: model.currentCockpitVehicleKind) {
        case .drive:
            return localizedAppText("tune.ride_display.summary_power_flow", style)
        case .unavailable:
            return style
        case .balance:
            let thresholdPercent = RideDisplayPreferencesCatalog.headroomIndicatorPercent(
                permille: model.rideDisplayPreferences.alarmHeadroomPermille
            )
            return localizedAppText("tune.ride_display.summary", style, Int64(thresholdPercent))
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if showsBatteryPackRow {
                NavigationLink(value: CutoutAppRoute.eucPack(.root)) {
                    phoneSettingsRow(
                        title: localizedAppText("bms.pack.screen_title"),
                        subtitle: batteryPackSummary,
                        systemImage: "battery.100percent"
                    )
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tune.open-pack")
            }

            if model.phase == .live, let editor = model.makeVescDrivetrainEditor() {
                Button {
                    onOpenDrivetrainEditor(editor)
                } label: {
                    phoneSettingsRow(
                        title: localizedAppText("vesc.drivetrain.title"),
                        subtitle: nil,
                        systemImage: "gearshape"
                    )
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("vesc.drivetrain.open")
            }

            if let token = model.device.editableVehicleKindToken,
                let kind = model.device.deviceSessionSnapshot?.identity?.vehicleKind
            {
                Button {
                    onOpenVehicleKindChoice(DeviceTuneRouteView.VehicleKindChoice(token: token, kind: kind))
                } label: {
                    phoneSettingsRow(
                        title: localizedAppText("device.type.edit"),
                        subtitle: vescVehicleKindText(kind),
                        systemImage: "tag")
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("device.type.edit")
            }

            if model.phoneDrive.canPresentSettings {
                Button {
                    if model.phoneDrive.presentSettings() {
                        onOpenPhoneDriveSettings()
                    }
                } label: {
                    phoneSettingsRow(
                        title: localizedAppText("phone_control.title"),
                        subtitle: nil,
                        systemImage: "iphone"
                    )
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tune.open-phone-control")
            }

            if showsVescDebugRow {
                NavigationLink(value: CutoutAppRoute.vescDebug) {
                    phoneSettingsRow(
                        title: localizedAppText("vesc.debug.title"),
                        subtitle: nil,
                        systemImage: "waveform.path.ecg"
                    )
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tune.open-vesc-debug")
            }

            onThisPhoneSection
        }
    }

    private var onThisPhoneSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HorizonSectionLabel(localizedAppText("tune.section.on_this_phone"))

            if let token = model.device.deviceSessionSnapshot?.connection.token,
                model.device.deviceSessionSnapshot?.connection.readiness == .verified,
                model.device.deviceSessionSnapshot?.identity != nil
            {
                Button {
                    onOpenBatterySetup(token)
                } label: {
                    phoneSettingsRow(
                        title: localizedAppText("battery.setup.title"),
                        subtitle: model.batteryCapacitySummary,
                        systemImage: "battery.100percent"
                    )
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tune.open-battery-setup")
            }

            NavigationLink {
                PhoneRideAlarmSettingsView(model: model)
            } label: {
                phoneSettingsRow(
                    title: localizedAppText("controls.alarms.title"),
                    subtitle: phoneAlarmSummary,
                    systemImage: "bell.badge"
                )
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("settings.open-alarms")

            NavigationLink(value: CutoutAppRoute.rideDisplay) {
                phoneSettingsRow(
                    title: pevLocalizedText("ride.display.title"),
                    subtitle: rideDisplaySummary,
                    systemImage: "iphone"
                )
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("tune.open-ride-display")
        }
    }

}

@MainActor
func phoneSettingsRow(title: String, subtitle: String? = nil, systemImage: String) -> some View {
    HorizonFlatRow(title: title, subtitle: subtitle) {
        Image(systemName: systemImage)
            .font(.body.weight(.semibold))
            .foregroundStyle(RideHorizonTheme.peach)
            .frame(width: 24)
            .accessibilityHidden(true)
    } trailing: {
        Image(systemName: "chevron.right")
            .font(.footnote.weight(.semibold))
            .foregroundStyle(RideHorizonTheme.mutedInk)
            .accessibilityHidden(true)
    }
    .contentShape(Rectangle())
}

private struct BatterySetupSheetToken: Identifiable {
    let token: ConnectionAttemptToken
    var id: String { token.platformIdentifier }
    init(token: ConnectionAttemptToken) { self.token = token }
}

struct VescRideRouteView: View {
    let model: CutoutAppModel
    var disconnect: (() -> Void)? = nil
    var showsOwnHeaderDisconnect: Bool = true
    var isPreview: Bool = false
    @State private var showsVehicleKindChoice = false

    private var previewSafeDrivetrainEditor: (() -> VescDrivetrainEditor?)? {
        guard !isPreview else { return nil }
        return { model.makeVescDrivetrainEditor() }
    }

    private var previewSafeConnectionToken: (@MainActor () -> ConnectionAttemptToken?)? {
        guard !isPreview else { return nil }
        return {
            model.device.editableVehicleKindToken
                ?? model.device.deviceSessionSnapshot?.connection.token
        }
    }

    private var previewSafeVehicleSelection: (@MainActor (VehicleKind, ConnectionAttemptToken) async throws -> Void)? {
        guard !isPreview else { return nil }
        return { kind, token in try await model.selectVehicleKind(kind, token: token) }
    }

    private func rideSnapshot(at now: MonotonicMilliseconds) -> VescRideSnapshot? {
        #if DEBUG && targetEnvironment(simulator)
            if let fixture = CutoutUITestSecondaryRideFixture.vescRideSnapshot(at: now) { return fixture }
        #endif
        return model.vescRideSnapshot
    }

    private var applicationDiscoveryFailed: Bool {
        switch model.device.deviceSessionSnapshot?.identity?.vescApplicationQuery {
        case .knownUnsent?, .partialUncertain?: true
        case .notRequested?, .queued?, .awaitingResponse?, .responseExpired?, .resolved?, nil: false
        }
    }

    private var applicationDiscoveryBanner: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                if applicationDiscoveryFailed {
                    Image(systemName: "exclamationmark.circle")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.amber)
                    Text(localizedAppText("device.type.discovery_failed"))
                        .font(.footnote.weight(.medium))
                        .foregroundStyle(RideHorizonTheme.ink)
                } else {
                    ProgressView()
                        .controlSize(.small)
                    Text(localizedAppText("device.type.discovery_pending"))
                        .font(.footnote.weight(.medium))
                        .foregroundStyle(RideHorizonTheme.ink)
                }
                Spacer(minLength: 0)
            }
            if applicationDiscoveryFailed, let disconnect {
                HorizonPrimaryButton(localizedAppText("device.type.back_to_connect"), action: disconnect)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RideHorizonTheme.elevatedSurface)
        .foregroundStyle(RideHorizonTheme.ink)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("device.type.application-check")
    }

    private var classificationActionBanner: some View {
        Button {
            showsVehicleKindChoice = true
        } label: {
            HStack(spacing: 10) {
                Image(systemName: "tag")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.peach)
                Text(localizedAppText("device.type.choose"))
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.ink)
                Spacer(minLength: 0)
                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(RideHorizonTheme.mutedInk)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RideHorizonTheme.elevatedSurface)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("device.type.choose")
    }

    var body: some View {
        let sessionSnapshot = model.device.deviceSessionSnapshot
        let classification = sessionSnapshot?.identity?.classificationRequirement
        let connectionGeneration = sessionSnapshot?.connection.token?.generation
        return TimelineView(.periodic(from: .now, by: 1)) { _ in
            VStack(spacing: 0) {
                if model.isDemoActive {
                    DemoSessionHeaderStrip(
                        isParked: model.isDemoParked,
                        onToggleParked: { model.setDemoParked(!model.isDemoParked) },
                        isCharging: model.isDemoCharging,
                        onToggleCharging: model.demoSupportsCharging
                            ? { model.setDemoCharging(!model.isDemoCharging) } : nil,
                        onInjectDropout: { model.demoInjectDropout() },
                        onExit: { model.exitDemoSession() }
                    )
                }
                Group {
                    let now = model.currentMonotonicTime
                    let snapshot = rideSnapshot(at: now)
                    let identity = sessionSnapshot?.identity
                    let telemetry = model.displayState.telemetry
                    let telemetryFresh =
                        !model.isDemoTelemetryLost
                        && model.device.phase == .live
                        && RideDisplayPolicy.telemetryIsFresh(
                            observedAt: telemetry?.at ?? model.displayState.lastUpdate,
                            now: now
                        )
                    let rideLayoutProjection = mobileResolveHorizonRideLayout(
                        input: MobileHorizonRideLayoutInputDto(
                            connectionGeneration: connectionGeneration ?? 0,
                            vehicleKind: identity?.vehicleKind ?? .unknown,
                            isRefloatPackage: identity?.vescApplication == .refloat
                                || identity?.vescApplication == .float,
                            speedAvailable: HorizonRideRouteProjection.vescSpeedAvailable(
                                snapshot: snapshot,
                                telemetry: telemetry,
                                aggregateIsFresh: telemetryFresh,
                                now: now
                            ),
                            batteryAvailable: telemetryFresh
                                && RideCockpitTelemetryFormatter.horizonBatteryReading(
                                    telemetry: telemetry,
                                    now: now
                                ) != nil,
                            headroomAvailable: snapshot?.dutyHeadroom != nil && telemetryFresh,
                            powerAvailable: telemetryFresh
                                && RideCockpitTelemetryFormatter.powerIsFresh(telemetry: telemetry, now: now),
                            footpadAvailable: snapshot?.footpad != nil && telemetryFresh,
                            accelerationGuidance: telemetry?.riderDashboardProjection.accelerationGuidance
                        )
                    )
                    let resolvedVehicleKind = rideLayoutProjection.resolvedVehicleKind
                    VStack(spacing: 0) {
                        VescRideScreenView(
                            liveSnapshot: snapshot,
                            phase: model.device.phase,
                            now: now,
                            captureStatusText: model.capture.status.flatMap {
                                $0.isRecording ? $0.rideDisplayText : nil
                            },
                            connectionStatusText: model.device.connectionStatusText,
                            classificationRequirement: identity?.classificationRequirement,
                            disconnect: !isPreview && showsOwnHeaderDisconnect ? disconnect : nil,
                            makeDrivetrainEditor: previewSafeDrivetrainEditor,
                            allowsVehicleKindEdit: !isPreview && model.device.editableVehicleKindToken != nil,
                            currentConnectionToken: previewSafeConnectionToken,
                            onSelectVehicleKind: previewSafeVehicleSelection,
                            phoneDrive: isPreview ? nil : model.phoneDrive,
                            telemetry: telemetry,
                            bmsSnapshot: model.bmsSnapshot,
                            phoneLocationReadback: model.device.phoneLocationReadback,
                            displayPreferences: model.rideDisplayPreferences,
                            scenePreferences: model.horizonScenePreferences,
                            rideLayoutProjection: rideLayoutProjection,
                            efficiencyProjection: model.rideEfficiencyTracker.rideProjection(
                                nowMs: now.rawValue,
                                isStale: !telemetryFresh
                            ),
                            operatingProjection: {
                                let stale = !telemetryFresh
                                let battery = RideCockpitTelemetryFormatter.horizonBatteryReading(
                                    telemetry: telemetry,
                                    now: now
                                )?.percent
                                return model.resolveHorizonOperatingProjection(
                                    vehicleKind: resolvedVehicleKind,
                                    telemetry: telemetry,
                                    batteryPercent: battery,
                                    footpad: rideLayoutProjection.footpadAvailable && telemetryFresh
                                        ? snapshot?.footpad : nil,
                                    isRefloatPackage: snapshot?.application == .refloat
                                        || snapshot?.application == .float,
                                    isStale: stale,
                                    linkStage: model.device.link.stage,
                                    freshReadingsAt: now
                                )
                            }(),
                            vescMotorConfiguration: model.device.vescMotorConfiguration,
                            headroomProjection: resolvedVescProjection(for: snapshot, at: now),
                            sessionPeaks: model.cockpitSessionPeaks,
                            rideDistanceMillimetres: model.cockpitRideDistanceMillimetres,
                            isLoadingDisplayPreferences: model.isRideDisplayPreferencesLoading,
                            displayPreferencesLoadError: model.rideDisplayPreferencesLoadError,
                            displayPreferencesError: model.rideDisplayPreferencesError,
                            forceTelemetryStale: model.isDemoTelemetryLost,
                            onRetryLoadDisplayPreferences: model.loadRideDisplayPreferencesForSetup,
                            onSaveDisplayPreferences: {
                                [targetIdentity = model.effectiveRideDisplayDeviceIdentity] updated in
                                model.saveRideDisplayPreferences(
                                    updated,
                                    expectedDeviceIdentity: targetIdentity
                                )
                            },
                            onSaveScenePreferences: {
                                [targetIdentity = model.effectiveRideDisplayDeviceIdentity] updated in
                                model.saveHorizonScenePreferences(updated, expectedDeviceIdentity: targetIdentity)
                            }
                        )
                        .id(
                            HorizonCockpitIdentityKey(
                                connectionGeneration: connectionGeneration,
                                vehicleIdentifier: model.currentCockpitDeviceIdentity,
                                resolvedVehicleKind: rideLayoutProjection.resolvedVehicleKind,
                                rideMode: rideLayoutProjection.mode,
                                isDemo: model.isDemoActive
                            )
                        )

                        if classification == .pending {
                            applicationDiscoveryBanner
                        } else if classification == .userSelectionRequired,
                            sessionSnapshot?.connection.token != nil
                        {
                            classificationActionBanner
                        }
                    }
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("dashboard.screen.vescRide")
            .rideUITestEnvironmentReadback()
        }
        .sheet(isPresented: $showsVehicleKindChoice) {
            if let token = model.device.deviceSessionSnapshot?.connection.token {
                DeviceVehicleKindChoiceView(token: token) { kind, selectedToken in
                    try await model.selectVehicleKind(kind, token: selectedToken)
                    showsVehicleKindChoice = false
                }
                .id(token.generation)
            }
        }
        .onChange(of: connectionGeneration) { _, _ in
            showsVehicleKindChoice = false
        }
        .onChange(of: classification) { _, updated in
            if updated != .userSelectionRequired {
                showsVehicleKindChoice = false
            }
        }
    }

    private func resolvedVescProjection(
        for snapshot: VescRideSnapshot?,
        at now: MonotonicMilliseconds
    ) -> MobileHeadroomTraceProjectionDto {
        let trackerProjection = model.cockpitHeadroomProjection(at: now)
        if !trackerProjection.points.isEmpty || trackerProjection.isStale {
            if snapshot?.dutyHeadroom == nil && !trackerProjection.isStale {
                return MobileHeadroomTraceProjectionDto(
                    windowMs: trackerProjection.windowMs,
                    points: trackerProjection.points,
                    latestHeadroomPermille: nil,
                    trailingGapMs: trackerProjection.trailingGapMs,
                    isStale: false,
                    trend: .unavailable,
                    alarmThresholdPermille: trackerProjection.alarmThresholdPermille
                )
            }
            return trackerProjection
        }
        let permille = snapshot?.dutyHeadroom.map { Int($0.value) * 10 }
        return RideCockpitTelemetryFormatter.singleSampleProjection(
            headroomPermille: permille,
            isStale: false,
            alarmThresholdPermille: model.rideDisplayPreferences.alarmHeadroomPermille
        )
    }
}

/// A device association only; Rust keeps protocol and command capabilities independent.
private struct DeviceVehicleKindChoiceView: View {
    let token: ConnectionAttemptToken
    var currentKind: VehicleKind? = nil
    let select: (VehicleKind, ConnectionAttemptToken) async throws -> Void
    @State private var isSaving = false
    @State private var saveFailed = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                HorizonScreenHeader(
                    style: .detail(onBack: nil),
                    title: localizedAppText("device.type.choose"),
                    subtitle: localizedAppText("device.type.choose.explanation"))
                HorizonSectionLabel(localizedAppText("picker.section.setup"))
                ForEach(userSelectableVehicleKinds(), id: \.self) { kind in
                    Button {
                        isSaving = true
                        saveFailed = false
                        Task {
                            defer { isSaving = false }
                            do { try await select(kind, token) } catch { saveFailed = true }
                        }
                    } label: {
                        HorizonFlatRow(title: vescVehicleKindText(kind)) {
                            Image(systemName: "speedometer")
                                .font(.body.weight(.semibold))
                                .foregroundStyle(RideHorizonTheme.peach)
                                .frame(width: 24)
                        } trailing: {
                            Image(systemName: currentKind == kind ? "checkmark" : "chevron.right")
                                .foregroundStyle(
                                    currentKind == kind ? RideHorizonTheme.peach : RideHorizonTheme.mutedInk
                                )
                                .accessibilityHidden(true)
                        }
                    }
                    .disabled(isSaving)
                    .accessibilityAddTraits(currentKind == kind ? .isSelected : [])
                    .accessibilityIdentifier("device.type.choice.\(kind)")
                }
                HorizonInfoBox("This choice stays with this vehicle. It does not change the controller.")
                    .accessibilityIdentifier("device.type.explanation")
                if isSaving { ProgressView().tint(RideHorizonTheme.peach) }
                if saveFailed {
                    HorizonInfoBox(localizedAppText("device.type.save_failed"))
                        .accessibilityIdentifier("device.type.save-failed")
                }
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 24)
        }
        .foregroundStyle(RideHorizonTheme.ink)
        .horizonScreenCanvas()
        .buttonStyle(.plain)
        .accessibilityIdentifier("device.type.selection")
    }
}

struct VescDebugRouteView: View {
    let device: DevicePresentationModel
    let capture: CaptureFeatureModel

    var body: some View {
        VescDebugScreenView(
            snapshot: device.vescRideSnapshot,
            phase: device.phase,
            notificationCount: device.displayState.notificationCount,
            captureStatusText: capture.status?.displayText,
            connectionStatusText: device.connectionStatusText
        )
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("dashboard.screen.vescDebug")
    }
}

extension MelkLightingPeripheralState {
    fileprivate var persistedConnectionState: MobileRgbLightingConnectionStateDto? {
        switch self {
        case .idle:
            nil
        case .disconnected:
            .disconnected
        case .ready:
            .ready
        case .scanning, .connecting, .discovering, .retrying, .failed:
            .unknown
        }
    }

    fileprivate var invalidatesPendingCommand: Bool {
        switch self {
        case .retrying, .disconnected, .failed:
            true
        case .idle, .scanning, .connecting, .discovering, .ready:
            false
        }
    }
}

@MainActor
@Observable
final class LightingRouteModel {
    private static let logger = Logger(subsystem: "lol.cutout.app", category: "lighting")

    private let session: any MelkLightingPeripheralSessionProtocol
    private let persistence: LightingAccessoryPersistence

    private(set) var connectionState: MelkLightingPeripheralState = .idle
    private(set) var peripheralName: String?
    private(set) var peripheralIdentifier: String?
    private(set) var candidates: [MelkLightingPeripheralCandidate] = []
    private(set) var commandStatus: MelkLightingCommandStatus = .idle
    private(set) var restoreEnabled: Bool
    private(set) var accessoryAlias: String?
    private(set) var vehicleIdentifier: String?
    private(set) var presets: [MobileRgbLightingPresetDto] = []
    private(set) var records: [MelkLightingLogEntry] = []
    private(set) var notificationCount = 0
    private(set) var controlError: String?
    private var isRunning = false
    private var currentVehicleIdentifier: String?
    private var requestedState = MobileMelkLightingRestoreStateDto(
        powerOn: false,
        red: 255,
        green: 0,
        blue: 0,
        brightness: 100
    )
    private var restoreAttempted = false
    private var lastColorPreviewAt: TimeInterval = 0
    private var callbackGeneration = 0
    private enum PendingCommandScope: Equatable {
        case none
        case power
        case color
        case brightness
        case effectSpeed
        case schedule
        case completeState
    }
    private var pendingCommandScope: PendingCommandScope = .none

    init(
        session: any MelkLightingPeripheralSessionProtocol = MelkLightingPeripheralSession(),
        persistence: LightingAccessoryPersistence = LightingAccessoryPersistence()
    ) {
        self.session = session
        self.persistence = persistence
        restoreEnabled = persistence.restoreEnabled
        accessoryAlias = persistence.alias
        vehicleIdentifier = persistence.vehicleIdentifier
        refreshPresets()
        if let requested = persistence.requestedState {
            requestedState = requested
        } else if let confirmed = persistence.confirmedState {
            requestedState = confirmed
        }
        installSessionCallbacks(for: callbackGeneration)
    }

    func start() {
        if !isRunning {
            isRunning = true
            callbackGeneration &+= 1
            installSessionCallbacks(for: callbackGeneration)
            candidates.removeAll()
        }
        session.start(preferredPlatformIdentifier: persistence.platformIdentifier)
    }

    func startIfRemembered() {
        guard shouldAutoStartLightingSession(platformIdentifier: persistence.platformIdentifier) else {
            return
        }
        start()
    }

    func stop() {
        guard isRunning else { return }
        isRunning = false
        callbackGeneration &+= 1
        candidates.removeAll()
        session.stop()
    }

    /// A first-pairing scan is owned by the Lighting route. Remembered accessories are
    /// intentionally kept alive so reconnect and restore can continue outside the route.
    func stopIfUnpaired() {
        guard persistence.platformIdentifier == nil else { return }
        stop()
    }

    func forgetAccessory() {
        stop()
        persistence.forget()
        connectionState = .idle
        peripheralName = nil
        peripheralIdentifier = nil
        accessoryAlias = nil
        vehicleIdentifier = nil
        refreshPresets()
        restoreEnabled = false
        requestedState = MobileMelkLightingRestoreStateDto(
            powerOn: false,
            red: 255,
            green: 0,
            blue: 0,
            brightness: 100
        )
        commandStatus = .idle
        pendingCommandScope = .none
        candidates.removeAll()
        restoreAttempted = true
    }

    private func installSessionCallbacks(for generation: Int) {
        session.onStateChange = { [weak self] state in
            Task { @MainActor [weak self] in
                guard let self, self.isRunning, self.callbackGeneration == generation else { return }
                self.handleStateChange(state)
            }
        }
        session.onIdentity = { [weak self] identity in
            Task { @MainActor [weak self] in
                guard let self, self.isRunning, self.callbackGeneration == generation else { return }
                self.handleIdentity(identity)
            }
        }
        session.onRecord = { [weak self] record in
            Task { @MainActor [weak self] in
                guard let self, self.isRunning, self.callbackGeneration == generation else { return }
                self.handleRecord(record)
            }
        }
        session.onNotification = { [weak self] data in
            Task { @MainActor [weak self] in
                guard let self, self.isRunning, self.callbackGeneration == generation else { return }
                self.append("notification=FFF4 (\(data.count) bytes)")
            }
        }
        session.onCandidate = { [weak self] candidate in
            Task { @MainActor [weak self] in
                guard let self, self.isRunning, self.callbackGeneration == generation else { return }
                self.candidates.removeAll { $0.id == candidate.id }
                self.candidates.append(candidate)
                self.candidates.sort { $0.rssi > $1.rssi }
            }
        }
        session.onCandidateRemoved = { [weak self] identifier in
            Task { @MainActor [weak self] in
                guard let self, self.isRunning, self.callbackGeneration == generation else { return }
                self.candidates.removeAll { $0.id == identifier }
            }
        }
    }

    func reconnect() {
        stop()
        start()
    }

    func selectCandidate(_ candidate: MelkLightingPeripheralCandidate) {
        guard isRunning else { return }
        session.selectCandidate(platformIdentifier: candidate.id)
    }

    @discardableResult
    func setPower(_ on: Bool) -> Bool {
        var state = requestedState
        state.powerOn = on
        guard session.setPower(on) else {
            controlError = localizedAppText("lighting.error.power_not_ready")
            return false
        }
        controlError = nil
        requestedState = state
        updatePersistedRequestedState()
        commandStatus = .requested
        pendingCommandScope = .power
        return true
    }

    @discardableResult
    func setSolidColor(red: UInt8, green: UInt8, blue: UInt8) -> Bool {
        let wasSolid = requestedPlayback == .solid
        var state = requestedState
        state.playback = nil
        state.red = red
        state.green = green
        state.blue = blue
        let sent: Bool
        if !wasSolid {
            sent = sendSessionCommand("applyState(solidColor)") { try session.applyState(state) }
        } else {
            sent = session.setSolidColor(red: red, green: green, blue: blue)
        }
        guard sent else {
            controlError = localizedAppText("lighting.error.color_not_ready")
            return false
        }
        controlError = nil
        requestedState = state
        updatePersistedRequestedState()
        commandStatus = .requested
        pendingCommandScope = !wasSolid ? .completeState : .color
        return true
    }

    func previewSolidColor(red: UInt8, green: UInt8, blue: UInt8) {
        let now = ProcessInfo.processInfo.systemUptime
        guard now - lastColorPreviewAt >= 1.0 / 30.0 else { return }
        let wasSolid = requestedPlayback == .solid
        guard sendSolidColor(red: red, green: green, blue: blue) else { return }
        controlError = nil
        requestedState.playback = nil
        lastColorPreviewAt = now
        requestedState.red = red
        requestedState.green = green
        requestedState.blue = blue
        commandStatus = .requested
        pendingCommandScope = wasSolid ? .color : .completeState
    }

    @discardableResult
    func setBrightness(_ percentage: UInt8) -> Bool {
        var state = requestedState
        state.brightness = percentage
        guard sendSessionCommand("setBrightness", { try session.setBrightness(percentage) }) else {
            controlError = localizedAppText("lighting.error.brightness_not_ready")
            return false
        }
        controlError = nil
        requestedState = state
        updatePersistedRequestedState()
        commandStatus = .requested
        pendingCommandScope = .brightness
        return true
    }

    var requestedPlayback: MobileLightingPlaybackDto { requestedState.playback ?? .solid }

    private func sendSolidColor(red: UInt8, green: UInt8, blue: UInt8) -> Bool {
        if requestedPlayback == .solid {
            return session.setSolidColor(red: red, green: green, blue: blue)
        }
        var state = requestedState
        state.red = red
        state.green = green
        state.blue = blue
        state.playback = .solid
        guard sendSessionCommand("applyState(previewSolidColor)", { try session.applyState(state) }) else {
            controlError = localizedAppText("lighting.error.color_not_ready")
            return false
        }
        return true
    }

    func setPlayback(_ playback: MobileLightingPlaybackDto) {
        var state = requestedState
        state.playback = playback
        if playback != .solid { state.powerOn = true }
        applyState(state)
    }

    func stopMusic() {
        guard case .music = requestedPlayback else { return }
        var state = requestedState
        state.playback = .solid
        applyState(state)
    }

    @discardableResult
    func setEffectSpeed(_ speed: UInt8) -> Bool {
        guard case .effect(let pattern, _) = requestedPlayback else { return false }
        var state = requestedState
        state.playback = .effect(pattern: pattern, speed: speed)
        guard session.setEffectSpeed(speed) else {
            controlError = localizedAppText("lighting.error.effect_speed_failed")
            return false
        }
        controlError = nil
        requestedState = state
        updatePersistedRequestedState()
        commandStatus = .requested
        pendingCommandScope = .effectSpeed
        return true
    }

    private func applyState(_ state: MobileMelkLightingRestoreStateDto) {
        guard sendSessionCommand("applyState", { try session.applyState(state) }) else {
            controlError = localizedAppText("lighting.error.state_failed")
            return
        }
        controlError = nil
        requestedState = state
        updatePersistedRequestedState()
        commandStatus = .requested
        pendingCommandScope = .completeState
    }

    @discardableResult
    func setSchedule(_ schedule: MobileMelkScheduleDto, now: Date = Date(), calendar: Calendar = .current) -> Bool {
        let parts = calendar.dateComponents([.hour, .minute, .second, .weekday], from: now)
        guard let hour = parts.hour, let minute = parts.minute, let second = parts.second,
            let weekday = parts.weekday
        else { return false }
        let clock = MobileMelkClockDto(
            hour: UInt8(hour), minute: UInt8(minute), second: UInt8(second),
            weekday: UInt8((weekday + 5) % 7 + 1)
        )
        guard sendSessionCommand("setSchedule", { try session.setSchedule(schedule, clock: clock) }) else {
            controlError = localizedAppText("lighting.error.schedule_failed")
            return false
        }
        controlError = nil
        commandStatus = .requested
        pendingCommandScope = .schedule
        return true
    }

    func markConfirmed() {
        guard commandStatus == .requested, pendingCommandScope != .none else { return }
        guard session.markLastCommandConfirmed() else { return }
        switch pendingCommandScope {
        case .none:
            break
        case .power:
            commandStatus = confirmPartialState(field: .power) ? .confirmed : .unconfirmed
        case .color:
            commandStatus = confirmPartialState(field: .color) ? .confirmed : .unconfirmed
        case .brightness:
            commandStatus = confirmPartialState(field: .brightness) ? .confirmed : .unconfirmed
        case .effectSpeed:
            commandStatus = confirmPartialState(field: .effectSpeed) ? .confirmed : .unconfirmed
        case .schedule:
            persistence.markScheduleConfirmed()
            commandStatus = .confirmed
        case .completeState:
            do {
                try persistence.confirm(requestedState)
                commandStatus = .confirmed
            } catch {
                Self.logger.error(
                    "Failed to persist lighting confirmation: \(String(describing: error), privacy: .public)"
                )
                persistence.markUnconfirmed()
                commandStatus = .unconfirmed
                controlError = localizedAppText("lighting.error.state_failed")
            }
        }
        pendingCommandScope = .none
        restoreAttempted = true
    }

    private func confirmPartialState(field: MobileRgbLightingPartialStateDto) -> Bool {
        do {
            guard try persistence.confirmPartialState(requestedState, field: field) else {
                persistence.markUnconfirmed()
                return true
            }
            return true
        } catch {
            Self.logger.error(
                "Failed to confirm partial lighting state (\(String(describing: field), privacy: .public)): \(String(describing: error), privacy: .public)"
            )
            persistence.markUnconfirmed()
            controlError = localizedAppText("lighting.error.state_failed")
            return false
        }
    }

    private func markPendingCommandUnconfirmed() {
        switch pendingCommandScope {
        case .power, .color, .brightness, .effectSpeed, .completeState:
            persistence.markUnconfirmed()
        case .none:
            break
        case .schedule:
            persistence.markScheduleUnconfirmed()
        }
    }

    func markUnconfirmed() {
        guard commandStatus == .requested else { return }
        session.markLastCommandUnconfirmed()
        markPendingCommandUnconfirmed()
        commandStatus = .unconfirmed
        pendingCommandScope = .none
    }

    var isReady: Bool { connectionState == .ready }

    /// Candidates are only selectable while the session is scanning. Once CoreBluetooth has a
    /// connection attempt in flight, selecting a stale row cannot change the active peripheral.
    var canSelectCandidate: Bool {
        connectionState == .idle || connectionState == .scanning
    }

    var requestedPowerOn: Bool { requestedState.powerOn }
    var requestedRed: UInt8 { requestedState.red }
    var requestedGreen: UInt8 { requestedState.green }
    var requestedBlue: UInt8 { requestedState.blue }
    var requestedBrightness: UInt8 { requestedState.brightness }

    var canSavePreset: Bool {
        lightingPresetSaveEligibility(
            platformIdentifier: persistence.platformIdentifier,
            commandStatus: commandStatus
        )
    }

    var canEditMetadata: Bool { persistence.platformIdentifier != nil }

    @discardableResult
    func savePreset(named name: String) -> Bool {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard canSavePreset, !trimmed.isEmpty else { return false }
        do {
            try persistence.addPreset(name: trimmed, requested: requestedState)
            refreshPresets()
            controlError = nil
            return true
        } catch {
            controlError = localizedAppText("lighting.error.preset_save")
            return false
        }
    }

    @discardableResult
    func deletePreset(named name: String) -> Bool {
        guard persistence.removePreset(named: name) else { return false }
        refreshPresets()
        return true
    }

    @discardableResult
    func replacePreset(named name: String) -> Bool {
        guard canSavePreset else { return false }
        do {
            guard try persistence.replacePreset(named: name, requested: requestedState) else {
                return false
            }
            refreshPresets()
            controlError = nil
            return true
        } catch {
            controlError = localizedAppText("lighting.error.preset_update")
            return false
        }
    }

    func saveAccessoryName(_ alias: String) {
        guard canEditMetadata else { return }
        let trimmed = alias.trimmingCharacters(in: .whitespacesAndNewlines)
        do {
            try persistence.setAlias(trimmed.isEmpty ? nil : trimmed)
            accessoryAlias = persistence.alias
            controlError = nil
        } catch {
            Self.logger.error(
                "Failed to save lighting accessory alias: \(String(describing: error), privacy: .public)"
            )
            controlError = localizedAppText("lighting.error.state_failed")
        }
    }

    func selectVehicle(_ identifier: String?) {
        guard currentVehicleIdentifier != identifier else { return }
        let wasRunning = isRunning
        stop()
        currentVehicleIdentifier = identifier
        persistence.selectVehicle(identifier)
        connectionState = .idle
        peripheralName = nil
        peripheralIdentifier = nil
        accessoryAlias = persistence.alias
        vehicleIdentifier = persistence.vehicleIdentifier
        restoreEnabled = persistence.restoreEnabled
        restoreAttempted = false
        commandStatus = .idle
        pendingCommandScope = .none
        controlError = nil
        requestedState =
            persistence.requestedState ?? persistence.confirmedState
            ?? MobileMelkLightingRestoreStateDto(powerOn: false, red: 255, green: 0, blue: 0, brightness: 100)
        refreshPresets()
        if wasRunning || persistence.platformIdentifier != nil { start() }
    }

    func applyPreset(_ preset: MobileRgbLightingPresetDto) {
        applyState(preset.requested)
    }

    func setRestoreEnabled(_ enabled: Bool) {
        guard canEditMetadata else { return }
        restoreEnabled = enabled
        persistence.setRestoreEnabled(enabled)
        if enabled {
            restoreIfEligible()
        }
    }

    var canReconnect: Bool {
        switch connectionState {
        case .disconnected, .failed:
            true
        case .idle, .scanning, .connecting, .retrying, .discovering, .ready:
            false
        }
    }

    private func handleIdentity(_ identity: MelkLightingPeripheralIdentity) {
        peripheralName = identity.name
        peripheralIdentifier = identity.platformIdentifier
        guard connectionState == .ready else { return }
        ensureRecordForConnectedAccessory()
        restoreIfEligible()
    }

    private func handleStateChange(_ state: MelkLightingPeripheralState) {
        if state.resetsRestoreEligibility {
            restoreAttempted = false
        }
        if state == .scanning {
            peripheralName = nil
            peripheralIdentifier = nil
        }
        connectionState = state
        if state.invalidatesPendingCommand, commandStatus == .requested {
            commandStatus = .unconfirmed
            markPendingCommandUnconfirmed()
            pendingCommandScope = .none
        }
        if state == .ready {
            ensureRecordForConnectedAccessory()
            restoreIfEligible()
        }
        if let persistedConnectionState = state.persistedConnectionState {
            persistence.setConnection(persistedConnectionState)
        }
    }

    private func handleRecord(_ record: String) {
        append(record)
    }

    private func append(_ record: String) {
        if record.hasPrefix("notification=") {
            notificationCount += 1
            records = Array((records + [MelkLightingLogEntry(text: "FFF4 notification received")]).suffix(12))
        } else if record.hasPrefix("requested=") {
            records = Array((records + [MelkLightingLogEntry(text: "command requested")]).suffix(12))
        } else {
            records = Array((records + [MelkLightingLogEntry(text: record)]).suffix(12))
        }
    }

    private func ensureRecordForConnectedAccessory() {
        guard let identifier = peripheralIdentifier else { return }
        if persistence.ensureRecord(platformIdentifier: identifier) {
            restoreEnabled = persistence.restoreEnabled
        }
        accessoryAlias = persistence.alias
        vehicleIdentifier = persistence.vehicleIdentifier
        refreshPresets()
    }

    private func refreshPresets() {
        presets = persistence.presets
    }

    private func sendSessionCommand(_ operation: String, _ body: () throws -> Bool) -> Bool {
        do {
            return try body()
        } catch {
            Self.logger.error(
                "Lighting command '\(operation, privacy: .public)' failed: \(String(describing: error), privacy: .public)"
            )
            return false
        }
    }

    private func updatePersistedRequestedState() {
        do {
            try persistence.updateRequestedState(requestedState)
        } catch {
            Self.logger.error(
                "Failed to persist requested lighting state: \(String(describing: error), privacy: .public)"
            )
            persistence.markUnconfirmed()
            controlError = localizedAppText("lighting.error.state_failed")
        }
    }

    private func restoreIfEligible() {
        guard restoreEnabled, !restoreAttempted,
            let peripheralIdentifier,
            persistence.platformIdentifier == peripheralIdentifier
        else {
            return
        }
        guard let candidate = persistence.restoreCandidate(),
            candidate.platformIdentifier == peripheralIdentifier
        else {
            if !persistence.isCompatibleWithCurrentProfile {
                restoreAttempted = true
                controlError = localizedAppText("lighting.error.restore_incompatible")
                append("restore=skipped incompatible-profile")
            }
            return
        }
        restoreAttempted = true
        let sent: Bool
        do {
            sent = try session.applyState(candidate.requestedState)
        } catch {
            Self.logger.error(
                "Failed to apply restored lighting state: \(String(describing: error), privacy: .public)"
            )
            controlError = localizedAppText("lighting.error.state_failed")
            sent = false
        }
        guard sent else {
            restoreAttempted = false
            return
        }
        requestedState = candidate.requestedState
        commandStatus = .requested
        pendingCommandScope = .completeState
        records = Array((records + [MelkLightingLogEntry(text: "restore=requested")]).suffix(12))
    }
}

struct MelkLightingLogEntry: Identifiable {
    let id = UUID()
    let text: String
}

extension MelkLightingPeripheralState {
    var displayText: String {
        switch self {
        case .idle: localizedAppText("lighting.state.idle")
        case .scanning: localizedAppText("lighting.state.scanning")
        case .connecting: localizedAppText("lighting.state.connecting")
        case .retrying(_, let delayMilliseconds):
            localizedAppText(
                "lighting.state.retrying", Int64(max(1, Int((delayMilliseconds + 999) / 1000))))
        case .discovering: localizedAppText("lighting.state.discovering")
        case .ready: localizedAppText("lighting.state.ready")
        case .disconnected: localizedAppText("lighting.state.disconnected")
        case .failed(let reason): localizedAppText("lighting.state.failed", reason)
        }
    }

    var symbolName: String {
        switch self {
        case .ready: "checkmark.circle"
        case .failed: "exclamationmark.triangle"
        case .disconnected: "bolt.horizontal.circle"
        case .idle, .scanning, .connecting, .retrying, .discovering:
            "antenna.radiowaves.left.and.right"
        }
    }
}

#if DEBUG && targetEnvironment(simulator)
    // Supplies only native transport facts. Rust verifies the profile, admits
    // commands, and produces the exact write captured by this Simulator fixture.
    @Observable
    private final class CutoutUITestLightingSession: MelkLightingPeripheralSessionProtocol {
        static let identifier = "11111111-1111-1111-1111-111111111111"
        private let core = MobileMelkLightingSessionCore()
        private(set) var brightnessWriteCount = 0
        private(set) var writtenBrightness: UInt8?
        private(set) var lastBrightnessWrite: MobileMelkLightingWriteDto?
        var onIdentity: ((MelkLightingPeripheralIdentity) -> Void)?
        var onStateChange: ((MelkLightingPeripheralState) -> Void)?
        var onNotification: ((Data) -> Void)?
        var onRecord: ((String) -> Void)?
        var onCandidate: ((MelkLightingPeripheralCandidate) -> Void)?
        var onCandidateRemoved: ((String) -> Void)?

        var commandStatus: MelkLightingCommandStatus {
            switch core.snapshot().commandStatus {
            case 0: .idle
            case 1: .requested
            case 2: .confirmed
            default: .unconfirmed
            }
        }

        private static func channel(_ short: UInt64) -> MobileBluetoothUuid {
            MobileBluetoothUuid(
                mostSignificantBits: (short << 32) | 0x0000_1000,
                leastSignificantBits: 0x8000_0080_5f9b_34fb
            )
        }

        func start(preferredPlatformIdentifier: String?) {
            if case .ready = core.snapshot().state {
                publishReadyIfVerified()
                return
            }
            let name = "MELK-OC21  6A"
            core.start(preferredPlatformIdentifier: Self.identifier)
            core.handle(event: .bluetoothState(poweredOn: true, stateCode: 5))
            core.handle(event: .restoreUnavailable)
            core.handle(event: .discovered(name: name, platformIdentifier: Self.identifier, rssi: -40))
            _ = core.drainActions()
            core.handle(event: .connected(name: name, platformIdentifier: Self.identifier))
            _ = core.drainActions()
            core.handle(event: .servicesDiscovered(serviceUuids: [Self.channel(0xfff0)], error: nil))
            _ = core.drainActions()
            core.handle(
                event: .characteristicsDiscovered(
                    name: name, serviceUuid: Self.channel(0xfff0),
                    characteristics: [
                        MobileMelkLightingCharacteristicEvidenceDto(
                            uuid: Self.channel(0xfff3), writeWithoutResponse: true, notifyOrIndicate: false),
                        MobileMelkLightingCharacteristicEvidenceDto(
                            uuid: Self.channel(0xfff4), writeWithoutResponse: false, notifyOrIndicate: true),
                    ], error: nil))
            _ = core.drainActions()
            core.handle(
                event: .notificationState(
                    characteristic: Self.channel(0xfff4), ready: true, canSend: true, error: nil))
            _ = core.drainActions()
            for _ in 0..<2 {
                core.handle(event: .timerFired(timer: .initialization, canSend: true))
                _ = core.drainActions()
            }
            publishReadyIfVerified()
        }

        private func publishReadyIfVerified() {
            guard case .ready = core.snapshot().state else {
                onStateChange?(.failed("Simulator Lighting profile verification failed"))
                return
            }
            onIdentity?(
                MelkLightingPeripheralIdentity(
                    name: "MELK-OC21  6A", platformIdentifier: Self.identifier, rssi: -40))
            onStateChange?(.ready)
        }

        func stop() {
            core.stop()
            onStateChange?(.disconnected)
        }
        func selectCandidate(platformIdentifier: String) {
            core.selectCandidate(platformIdentifier: platformIdentifier)
        }
        func setPower(_ on: Bool) -> Bool { core.setPower(on: on) }
        func setSolidColor(red: UInt8, green: UInt8, blue: UInt8) -> Bool {
            core.setSolidColor(red: red, green: green, blue: blue)
        }
        func setBrightness(_ percentage: UInt8) throws -> Bool {
            guard try core.setBrightness(percentage: percentage) else { return false }
            core.flushWrites(canSend: true)
            for action in core.drainActions() {
                guard case .write(let identifier, let write) = action, identifier == Self.identifier else { continue }
                writtenBrightness = percentage
                lastBrightnessWrite = write
                brightnessWriteCount += 1
            }
            return true
        }
        func setEffectSpeed(_ speed: UInt8) -> Bool { core.setEffectSpeed(speed: speed) }
        func applyState(_ state: MobileMelkLightingRestoreStateDto) throws -> Bool { try core.applyState(state: state) }
        func setSchedule(_ schedule: MobileMelkScheduleDto, clock: MobileMelkClockDto) throws -> Bool {
            try core.setSchedule(schedule: schedule, clock: clock)
        }
        func markLastCommandConfirmed() -> Bool { false }
        func markLastCommandUnconfirmed() { core.markLastCommandUnconfirmed() }
    }

    extension LightingRouteModel {
        static func uiTestConnectedLightingModel() -> LightingRouteModel? {
            let screenshotDatabaseID = CutoutWebsiteScreenshotFixture.databaseIdentifier
            guard screenshotDatabaseID != nil || CommandLine.arguments.contains("--ui-test-connected-lighting") else {
                return nil
            }
            let suiteName =
                screenshotDatabaseID.map {
                    "io.cutout.ui-test.connected-lighting.\($0.uuidString)"
                } ?? "io.cutout.ui-test.connected-lighting"
            guard let defaults = UserDefaults(suiteName: suiteName) else { return nil }
            defaults.removePersistentDomain(forName: suiteName)
            return LightingRouteModel(
                session: CutoutUITestLightingSession(), persistence: LightingAccessoryPersistence(defaults: defaults))
        }

        var uiTestBrightnessWriteReceipt: String? {
            guard let session = session as? CutoutUITestLightingSession else { return nil }
            let brightness = session.writtenBrightness.map(String.init) ?? "none"
            let payload = session.lastBrightnessWrite?.payload.map { String(format: "%02x", $0) }.joined() ?? "none"
            let channel = session.lastBrightnessWrite?.characteristic.mostSignificantBits ?? 0
            let mode = session.lastBrightnessWrite?.mode == .withoutResponse ? "without-response" : "none"
            return "requested=\(requestedBrightness);written=\(brightness);writes=\(session.brightnessWriteCount);"
                + "payload=\(payload);channel=\(channel);mode=\(mode)"
        }
    }
#endif
