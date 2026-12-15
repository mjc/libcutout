import CutoutMobile
import CutoutMobileFFI
import SwiftUI

#if canImport(UIKit)
    import UIKit
#endif
#if os(iOS)
    import WatchConnectivity
#endif

struct AppSetupView: View {
    let model: CutoutAppModel
    let onAccountDeleted: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var showsSoundCloud = false
    @State private var confirmsAccountDeletion = false
    @State private var accountDeletion: ChargingCommunityAccountDeletion
    @State private var path: [Destination]

    private enum Destination: Hashable {
        case music
        case captures
        case rideDisplay
        #if os(iOS)
            case watch
        #endif
    }

    init(
        model: CutoutAppModel,
        opensMusic: Bool = false,
        accountDeletion: ChargingCommunityAccountDeletion = .shared,
        onAccountDeleted: @escaping () -> Void
    ) {
        self.model = model
        self.onAccountDeleted = onAccountDeleted
        _accountDeletion = State(initialValue: accountDeletion)
        _path = State(initialValue: opensMusic ? [.music] : [])
    }

    var body: some View {
        NavigationStack(path: $path) {
            Form {
                Section {
                    if let enabled = model.rideAutostartEnabled {
                        Toggle(
                            localizedAppText("setup.ride_autostart"),
                            isOn: Binding(
                                get: { model.rideAutostartEnabled ?? enabled },
                                set: { value in
                                    Task { await model.setRideAutostartEnabled(value) }
                                }
                            )
                        )
                        .disabled(model.rideAutostartSettingsBusy)
                        .accessibilityIdentifier("setup.ride-autostart")
                        .accessibilityHint(localizedAppText("setup.ride_autostart.hint"))
                    } else if !model.rideAutostartSettingsError {
                        LabeledContent(localizedAppText("setup.ride_autostart")) {
                            ProgressView()
                        }
                    }
                    if model.rideAutostartSettingsError {
                        Text(
                            localizedAppText(
                                model.rideAutostartEnabled == nil
                                    ? "setup.ride_autostart.load_failed"
                                    : "setup.ride_autostart.save_failed")
                        )
                        .foregroundStyle(.red)
                        .accessibilityIdentifier("setup.ride-autostart.error")
                        if model.rideAutostartEnabled == nil {
                            Button(localizedAppText("setup.ride_autostart.retry")) {
                                Task { await model.loadRideAutostartSetting() }
                            }
                            .disabled(model.rideAutostartSettingsBusy)
                        }
                    }
                }
                Section {
                    NavigationLink(value: Destination.rideDisplay) {
                        Label(pevLocalizedText("ride.display.title"), systemImage: "gauge.with.dots.needle.33percent")
                    }
                    .accessibilityIdentifier("setup.ride-display")
                    NavigationLink(value: Destination.music) {
                        Label(pevLocalizedText("music.settings.title"), systemImage: "music.note")
                    }
                    .accessibilityIdentifier("setup.music")
                    #if os(iOS)
                        NavigationLink(value: Destination.watch) {
                            Label("Apple Watch", systemImage: "applewatch")
                        }
                        .accessibilityIdentifier("setup.apple-watch")
                    #endif
                }
                if model.device.hasSavedDevice {
                    Section(localizedAppText("setup.device")) {
                        Button(localizedAppText("picker.saved_device.forget"), role: .destructive) {
                            Task { @MainActor in await model.forgetSavedDevice() }
                        }
                        .accessibilityIdentifier("setup.forget-saved-device")
                    }
                }
                Section(localizedAppText("captures.title")) {
                    NavigationLink(value: Destination.captures) {
                        Label(localizedAppText("captures.title"), systemImage: "waveform.path")
                    }
                    .accessibilityIdentifier("setup.captures")
                }
                Section {
                    Link(destination: URL(string: "https://cutout.lol/privacy-policy")!) {
                        Label(localizedAppText("setup.privacy_policy"), systemImage: "hand.raised")
                    }
                    .accessibilityIdentifier("setup.privacy-policy")
                    Link(destination: URL(string: "https://cutout.lol/support")!) {
                        Label(localizedAppText("setup.support"), systemImage: "envelope")
                    }
                    .accessibilityIdentifier("setup.support")
                }
                Section(localizedAppText("setup.account.section")) {
                    switch accountDeletion.state {
                    case .loading:
                        LabeledContent(localizedAppText("setup.account.status")) {
                            ProgressView()
                        }
                    case .noAccount:
                        Text(localizedAppText("setup.account.no_account"))
                            .foregroundStyle(.secondary)
                    case .active:
                        Text(localizedAppText("setup.account.active"))
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                        if let error = accountDeletion.lastError {
                            Text(error).font(.footnote).foregroundStyle(.red)
                        }
                    case .registrationUncertain:
                        Text(localizedAppText("setup.account.registration_uncertain"))
                            .foregroundStyle(.secondary)
                    case .deleting:
                        LabeledContent(localizedAppText("setup.account.deleting")) {
                            ProgressView()
                        }
                    case .deletionPending:
                        Text(localizedAppText("setup.account.retry_description"))
                            .foregroundStyle(.red)
                        if let error = accountDeletion.lastError {
                            Text(error).font(.footnote).foregroundStyle(.red)
                        }
                        Button(localizedAppText("setup.account.retry"), role: .destructive) {
                            submitAccountDeletion()
                        }
                        .accessibilityIdentifier("setup.account.retry")
                    case .deleted:
                        Label(
                            localizedAppText("setup.account.deleted"),
                            systemImage: "checkmark.circle.fill"
                        )
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("setup.account.deleted")
                    case .failed:
                        Text(localizedAppText("setup.account.load_failed"))
                            .foregroundStyle(.red)
                        if let error = accountDeletion.lastError {
                            Text(error).font(.footnote).foregroundStyle(.red)
                        }
                        Button(localizedAppText("setup.account.reload")) {
                            Task { await accountDeletion.refresh() }
                        }
                        .accessibilityIdentifier("setup.account.reload")
                    }
                    if accountDeletion.state == .active {
                        Button(localizedAppText("setup.account.delete"), role: .destructive) {
                            confirmsAccountDeletion = true
                        }
                        .accessibilityIdentifier("setup.account.delete")
                    }
                }
            }
            .task { await model.loadRideAutostartSetting() }
            .task { await model.loadDiagnosticRecordingSetting() }
            .task { model.loadRideDisplayPreferencesForSetup() }
            .task { await accountDeletion.refresh() }
            .formStyle(.grouped)
            .navigationTitle(localizedAppText("picker.section.setup"))
            .accessibilityIdentifier("setup.screen")
            .toolbar { doneToolbar }
            .navigationDestination(for: Destination.self) { destination in
                switch destination {
                case .rideDisplay:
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
                        }
                    )
                    .toolbar { doneToolbar }
                case .captures:
                    BluetoothCapturesView(model: model)
                        .toolbar { doneToolbar }
                #if os(iOS)
                    case .watch:
                        WatchCompanionSettingsView(model: model)
                            .toolbar { doneToolbar }
                #endif
                case .music:
                    let music = model.music
                    MusicSettingsView(
                        nowPlaying: music.selectedProvider == .soundCloud ? music.nowPlaying : music.settingsNowPlaying,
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
                        }
                    )
                    .toolbar { doneToolbar }
                }
            }
        }
        .sheet(isPresented: $showsSoundCloud) {
            NavigationStack {
                SoundCloudPlayerView(player: model.music.nativeSoundCloud)
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button(pevLocalizedText("music.done")) { showsSoundCloud = false }
                                .accessibilityIdentifier("music.soundcloud.done")
                        }
                    }
            }
        }
        .sheet(isPresented: $confirmsAccountDeletion) {
            NavigationStack {
                Form {
                    Section {
                        Text(localizedAppText("setup.account.confirm_message"))
                        Text(localizedAppText("setup.account.before_delete"))
                    }
                    Section {
                        Text(localizedAppText("setup.account.local_data"))
                        Text(localizedAppText("setup.account.retention"))
                    }
                    Section {
                        Button(localizedAppText("setup.account.confirm_delete"), role: .destructive) {
                            confirmsAccountDeletion = false
                            submitAccountDeletion()
                        }
                        .accessibilityIdentifier("setup.account.confirm-delete")
                    }
                }
                .navigationTitle(localizedAppText("setup.account.confirm_title"))
                .accessibilityIdentifier("setup.account.confirmation")
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(localizedAppText("common.cancel")) {
                            confirmsAccountDeletion = false
                        }
                        .accessibilityIdentifier("setup.account.cancel-delete")
                    }
                }
            }
        }
        .tint(PevDashboardColors.yellow)
    }

    @ToolbarContentBuilder
    private var doneToolbar: some ToolbarContent {
        ToolbarItem(placement: .confirmationAction) {
            Button {
                dismiss()
            } label: {
                Text(pevLocalizedText("music.done"))
                    .frame(minWidth: 44, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("setup.done")
        }
    }

    private func submitAccountDeletion() {
        Task {
            await accountDeletion.deleteAccount()
            if accountDeletion.state == .deleted {
                onAccountDeleted()
            }
        }
    }
}

struct PhoneRideAlarmSettingsView: View {
    let model: CutoutAppModel
    @Environment(\.openURL) private var openURL
    @State private var previewSentFeedback = false

    var body: some View {
        Form {
            if let settings = model.phoneAlarmSettings {
                let deviceIdentity = settings.deviceIdentity
                Section(
                    model.rideHistory.vehicleNames[deviceIdentity]
                        ?? model.device.rideMapVehicleName(for: deviceIdentity)
                        ?? localizedAppText("ride_map.vehicle_name_unavailable")
                ) {
                    Toggle(
                        localizedAppText("phone_alarm.enabled"),
                        isOn: Binding(
                            get: { settings.enabled },
                            set: { enabled in
                                Task {
                                    await model.setPhoneAlarmsEnabled(
                                        enabled,
                                        deviceIdentity: deviceIdentity
                                    )
                                }
                            }
                        )
                    )
                    .tint(RideMapHorizonColors.warmApricotFill)
                    .accessibilityIdentifier("phone-alarm.enabled")
                }

                Section {
                    Stepper(
                        value: Binding(
                            get: { Int(settings.pwmDutyPercent) },
                            set: {
                                model.setPhoneAlarmPwmDutyPercent(
                                    $0,
                                    deviceIdentity: deviceIdentity
                                )
                            }
                        ),
                        in: 1...100
                    ) {
                        LabeledContent(
                            localizedAppText("phone_alarm.pwm_duty"),
                            value: "\(settings.pwmDutyPercent)%"
                        )
                    }
                    .accessibilityIdentifier("phone-alarm.pwm-duty")

                    Slider(
                        value: Binding(
                            get: { Double(settings.pwmDutyPercent) },
                            set: { newValue in
                                model.setPhoneAlarmPwmDutyPercent(
                                    Int(newValue.rounded()),
                                    deviceIdentity: deviceIdentity
                                )
                            }
                        ),
                        in: 1...100,
                        step: 1
                    )
                    .tint(RideMapHorizonColors.warmApricotFill)
                    .accessibilityLabel(localizedAppText("phone_alarm.pwm_duty"))
                    .accessibilityValue("\(settings.pwmDutyPercent)%")
                    .accessibilityIdentifier("phone-alarm.pwm-slider")

                    LabeledContent(
                        localizedAppText("phone_alarm.pwm_headroom"),
                        value: "\(settings.pwmHeadroomPercent)%"
                    )
                    Text(
                        localizedAppText(
                            "phone_alarm.pwm_explanation",
                            Int64(settings.pwmDutyPercent),
                            Int64(settings.pwmHeadroomPercent)
                        )
                    )
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                } header: {
                    Text(localizedAppText("phone_alarm.pwm_section"))
                }

                Section(localizedAppText("phone_alarm.source_section")) {
                    Text(localizedAppText("phone_alarm.source_explanation"))
                }
            } else {
                ContentUnavailableView(
                    localizedAppText("phone_alarm.title"),
                    systemImage: "iphone.slash",
                    description: Text(localizedAppText("phone_alarm.no_device"))
                )
            }

            Section(localizedAppText("phone_alarm.notifications_section")) {
                LabeledContent(
                    localizedAppText("phone_alarm.notifications_section"),
                    value: model.phoneAlarmAuthorizationText
                )
                switch model.phoneAlarmAuthorization {
                case .notDetermined, .unavailable:
                    Button(localizedAppText("phone_alarm.request_permission")) {
                        Task { await model.requestPhoneAlarmAuthorization() }
                    }
                    .accessibilityIdentifier("phone-alarm.request-permission")
                case .denied, .permitted(alerts: false, sounds: _, quietly: _):
                    #if canImport(UIKit)
                        Button(localizedAppText("phone_alarm.open_settings")) {
                            openURL(URL(string: UIApplication.openSettingsURLString)!)
                        }
                        .accessibilityIdentifier("phone-alarm.open-settings")
                    #endif
                case .permitted:
                    EmptyView()
                }
                if let error = model.phoneAlarmDeliveryError {
                    Text(error)
                        .foregroundStyle(.red)
                }
            }

            Section {
                Button {
                    previewSentFeedback = false
                    Task {
                        previewSentFeedback = await model.previewPhoneAlarm()
                    }
                } label: {
                    Text(localizedAppText("phone_alarm.preview_cta"))
                        .font(.headline.weight(.bold))
                        .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                        .frame(maxWidth: .infinity, minHeight: 52)
                        .background(
                            RideMapHorizonColors.warmApricotFill,
                            in: RoundedRectangle(cornerRadius: 14, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
                .accessibilityIdentifier("phone-alarm.preview")

                if previewSentFeedback {
                    Text(localizedAppText("phone_alarm.preview_sent"))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("phone-alarm.preview-sent")
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle(localizedAppText("controls.alarms.title"))
        .navigationBarBackButtonHidden(false)
        #if os(iOS)
            .toolbarVisibility(.visible, for: .navigationBar)
        #endif
        .task { model.refreshPhoneAlarmAuthorization() }
        .accessibilityIdentifier("settings.screen.alarms")
    }
}

#if os(iOS)
    struct WatchCompanionSettingsView: View {
        let model: CutoutAppModel
        @Environment(\.scenePhase) private var scenePhase
        @Environment(\.openURL) private var openURL
        @State private var activation: WCSessionActivationState = .notActivated
        @State private var isPaired = false
        @State private var watchAppInstalled = false
        @State private var isReachable = false
        @State private var hasKnownAssociation = false
        @State private var isCheckingConnections = false
        @State private var refreshError: String?
        @State private var supported = WCSession.isSupported()

        var body: some View {
            Form {
                Section {
                    TimelineView(.periodic(from: .now, by: 0.5)) { clock in
                        let snapshot = model.watchFrame()
                        let face = snapshot.speedFace(at: clock.date)
                        VStack(spacing: 12) {
                            WatchSpeedPanel(
                                frame: face,
                                marginLabel: localizedAppText("watch.margin", face.marginName),
                                batteryLabel: localizedAppText("watch.battery")
                            )
                            .frame(width: 172, height: 196)
                            .padding(16)
                            .background(.black, in: RoundedRectangle(cornerRadius: 48))
                            .overlay(RoundedRectangle(cornerRadius: 48).strokeBorder(.gray.opacity(0.55), lineWidth: 5))
                            .environment(\.colorScheme, .dark)
                            .dynamicTypeSize(...DynamicTypeSize.large)
                            Text(localizedAppText(face.state == .live ? "watch.preview" : "watch.waiting"))
                                .font(.footnote).foregroundStyle(.secondary)
                                .multilineTextAlignment(.center)
                        }
                        .frame(maxWidth: .infinity)
                    }
                    .accessibilityIdentifier("setup.apple-watch.preview")
                }
                .listRowBackground(Color.clear)

                Section {
                    LabeledContent {
                        HStack(spacing: 8) {
                            if isCheckingConnections {
                                ProgressView()
                                    .controlSize(.small)
                            }
                            Text(connectionLabel).foregroundStyle(connectionColor)
                        }
                    } label: {
                        Label(localizedAppText("watch.connection"), systemImage: "applewatch")
                    }
                    .accessibilityIdentifier("watch.connection-status")

                    NavigationLink {
                        PhoneRideAlarmSettingsView(model: model)
                    } label: {
                        LabeledContent {
                            Text(alarmSummary)
                        } label: {
                            Label(localizedAppText("watch.wrist_alerts"), systemImage: "bell.badge")
                        }
                    }
                    .accessibilityIdentifier("setup.apple-watch.ride-alarms")

                    if let settings = model.phoneAlarmSettings, settings.enabled {
                        LabeledContent(localizedAppText("watch.duty"), value: "\(settings.pwmDutyPercent)%")
                    }
                } footer: {
                    Text(localizedAppText("watch.help"))
                }

                if needsPairingOrInstallGuidance || needsPermissionRecovery || refreshError != nil {
                    Section(localizedAppText("watch.recovery.section")) {
                        if let refreshError {
                            Text(refreshError)
                                .font(.footnote)
                                .foregroundStyle(.red)
                                .accessibilityIdentifier("watch.refresh-error")
                        }
                        if needsPairingOrInstallGuidance {
                            Text(localizedAppText("watch.recovery.pair_guidance"))
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                            if let watchAppURL = URL(string: "itms-watchs://") {
                                Button(localizedAppText("watch.recovery.pair_cta")) {
                                    openURL(watchAppURL)
                                }
                                .accessibilityIdentifier("watch.pair-in-watch-app")
                            }
                        }
                        if needsPermissionRecovery {
                            Text(localizedAppText("watch.recovery.alerts_guidance"))
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                            if model.phoneAlarmAuthorization == .notDetermined {
                                Button(localizedAppText("phone_alarm.request_permission")) {
                                    Task { await model.requestPhoneAlarmAuthorization() }
                                }
                            } else if let settingsURL = URL(string: UIApplication.openSettingsURLString) {
                                Button(localizedAppText("phone_alarm.open_settings")) {
                                    openURL(settingsURL)
                                }
                            }
                        }
                    }
                }

                Section {
                    Button {
                        Task { await checkConnections() }
                    } label: {
                        HStack(spacing: 8) {
                            if isCheckingConnections {
                                ProgressView()
                                    .tint(RideMapHorizonColors.warmApricotInk)
                            }
                            Text(localizedAppText("watch.check_connections"))
                                .font(.headline.weight(.bold))
                        }
                        .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                        .frame(maxWidth: .infinity, minHeight: 52)
                        .background(
                            RideMapHorizonColors.warmApricotFill,
                            in: RoundedRectangle(cornerRadius: 14, style: .continuous)
                        )
                    }
                    .buttonStyle(.plain)
                    .disabled(isCheckingConnections)
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(Color.clear)
                    .accessibilityIdentifier("watch.refresh")
                }
            }
            .navigationTitle(localizedAppText("more.watches.title"))
            .navigationBarBackButtonHidden(false)
            .toolbarVisibility(.visible, for: .navigationBar)
            .accessibilityIdentifier("setup.apple-watch.screen")
            .task { refresh() }
            .onChange(of: scenePhase) { _, phase in
                if phase == .active { refresh() }
            }
            .onReceive(Timer.publish(every: 2, on: .main, in: .common).autoconnect()) { _ in
                refresh()
            }
        }

        private var needsPairingOrInstallGuidance: Bool {
            supported && (!isPaired || !watchAppInstalled)
        }

        private var needsPermissionRecovery: Bool {
            !model.phoneAlarmAuthorization.capability.canSchedule
        }

        private var alarmSummary: String {
            guard let settings = model.phoneAlarmSettings else { return "—" }
            guard settings.enabled else { return localizedAppText("watch.off") }
            return localizedAppText(model.phoneAlarmAuthorization.capability.canSchedule ? "watch.on" : "watch.blocked")
        }

        private var connectionLabel: String {
            guard supported else { return localizedAppText("watch.unsupported") }
            if activation != .activated && !hasKnownAssociation {
                return localizedAppText("watch.activating")
            }
            guard isPaired else { return localizedAppText("watch.unpaired") }
            guard watchAppInstalled else { return localizedAppText("watch.install") }
            return localizedAppText(isReachable ? "watch.connected" : "watch.paired")
        }

        private var connectionColor: Color {
            guard supported, isPaired, watchAppInstalled,
                activation == .activated || hasKnownAssociation
            else { return .secondary }
            return isReachable ? .green : .orange
        }

        private func refresh() {
            guard WCSession.isSupported() else {
                supported = false
                return
            }
            supported = true
            let session = WCSession.default
            activation = session.activationState
            guard activation == .activated else {
                if !hasKnownAssociation {
                    isPaired = false
                    watchAppInstalled = false
                    isReachable = false
                }
                return
            }
            hasKnownAssociation = true
            isPaired = session.isPaired
            watchAppInstalled = session.isWatchAppInstalled
            isReachable = session.isReachable
            refreshError = nil
        }

        private func checkConnections() async {
            guard !isCheckingConnections else { return }
            isCheckingConnections = true
            defer { isCheckingConnections = false }
            refreshError = nil

            guard WCSession.isSupported() else {
                supported = false
                refreshError = localizedAppText("watch.refresh.unsupported")
                return
            }
            let session = WCSession.default
            if session.activationState != .activated, session.delegate != nil {
                session.activate()
            }
            await Task.yield()
            refresh()
            if activation != .activated {
                refreshError = localizedAppText("watch.refresh.unavailable")
            }
        }
    }
#else
    struct WatchCompanionSettingsView: View {
        let model: CutoutAppModel

        var body: some View {
            ContentUnavailableView(
                localizedAppText("more.watches.title"),
                systemImage: "applewatch",
                description: Text(localizedAppText("watch.unsupported"))
            )
            .navigationTitle(localizedAppText("more.watches.title"))
            .accessibilityIdentifier("setup.apple-watch.screen")
        }
    }
#endif

struct PermissionsView: View {
    let model: CutoutAppModel
    @Environment(\.openURL) private var openURL
    @Environment(\.scenePhase) private var scenePhase

    private var bluetoothStatusText: String {
        switch model.device.phase {
        case .bluetoothPermissionDenied:
            localizedAppText("permissions.status.denied")
        case .bluetoothUnavailable:
            localizedAppText("permissions.status.off")
        case .starting:
            localizedAppText("permissions.status.checking")
        case .scanning, .connecting, .discoveringServices, .subscribing, .live, .failed:
            localizedAppText("permissions.status.allowed")
        }
    }

    private var locationStatusText: String {
        switch model.liveRide.availability {
        case .ready:
            localizedAppText("permissions.status.allowed")
        case .permissionRequired:
            localizedAppText("permissions.status.not_requested")
        case .denied:
            localizedAppText("permissions.status.denied")
        case .restricted:
            localizedAppText("permissions.status.restricted")
        case .servicesDisabled:
            localizedAppText("permissions.status.off")
        case .checking, .locationUnavailable, .storageUnavailable:
            localizedAppText("permissions.status.checking")
        }
    }

    var body: some View {
        Form {
            Section {
                LabeledContent(localizedAppText("permissions.bluetooth"), value: bluetoothStatusText)
                    .accessibilityIdentifier("permissions.bluetooth")
                LabeledContent(localizedAppText("permissions.location"), value: locationStatusText)
                    .accessibilityIdentifier("permissions.location")
                LabeledContent(
                    localizedAppText("phone_alarm.notifications_section"),
                    value: model.phoneAlarmAuthorizationText
                )
                .accessibilityIdentifier("permissions.notifications")
            } header: {
                Text(localizedAppText("tune.section.on_this_phone"))
            } footer: {
                Text(localizedAppText("permissions.explanation"))
            }

            if model.phoneAlarmAuthorization == .notDetermined {
                Section {
                    Button(localizedAppText("phone_alarm.request_permission")) {
                        Task { await model.requestPhoneAlarmAuthorization() }
                    }
                    .accessibilityIdentifier("permissions.request-notifications")
                }
            }

            #if canImport(UIKit)
                Section {
                    Button {
                        if let settingsURL = URL(string: UIApplication.openSettingsURLString) {
                            openURL(settingsURL)
                        }
                    } label: {
                        Text(localizedAppText("permissions.open_settings"))
                            .font(.headline.weight(.bold))
                            .foregroundStyle(RideMapHorizonColors.warmApricotInk)
                            .frame(maxWidth: .infinity, minHeight: 52)
                            .background(
                                RideMapHorizonColors.warmApricotFill,
                                in: RoundedRectangle(cornerRadius: 14, style: .continuous)
                            )
                    }
                    .buttonStyle(.plain)
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(Color.clear)
                    .accessibilityIdentifier("permissions.open-settings")
                }
            #endif
        }
        .formStyle(.grouped)
        .navigationTitle(localizedAppText("more.permissions.title"))
        .navigationBarBackButtonHidden(false)
        #if os(iOS)
            .toolbarVisibility(.visible, for: .navigationBar)
        #endif
        .task { model.refreshPhoneAlarmAuthorization() }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { model.refreshPhoneAlarmAuthorization() }
        }
        .accessibilityIdentifier("permissions.screen")
    }
}

struct CommunityAccountView: View {
    @Bindable var charging: ChargingMapModel
    let onAccountDeleted: () -> Void
    let onOpenChargingMap: () -> Void
    @State private var accountDeletion: ChargingCommunityAccountDeletion
    @State private var confirmsAccountDeletion = false
    @State private var showsSyncIssues = false

    init(
        charging: ChargingMapModel,
        accountDeletion: ChargingCommunityAccountDeletion = .shared,
        onAccountDeleted: @escaping () -> Void,
        onOpenChargingMap: @escaping () -> Void
    ) {
        self._charging = Bindable(wrappedValue: charging)
        self._accountDeletion = State(initialValue: accountDeletion)
        self.onAccountDeleted = onAccountDeleted
        self.onOpenChargingMap = onOpenChargingMap
    }

    var body: some View {
        Form {
            Section(localizedAppText("setup.account.section")) {
                switch accountDeletion.state {
                case .loading:
                    LabeledContent(localizedAppText("setup.account.status")) {
                        ProgressView()
                    }
                case .noAccount:
                    Text(localizedAppText("setup.account.no_account"))
                        .foregroundStyle(.secondary)
                case .active:
                    Text(localizedAppText("setup.account.active"))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                    if let error = accountDeletion.lastError {
                        Text(error).font(.footnote).foregroundStyle(.red)
                    }
                case .registrationUncertain:
                    Text(localizedAppText("setup.account.registration_uncertain"))
                        .foregroundStyle(.secondary)
                case .deleting:
                    LabeledContent(localizedAppText("setup.account.deleting")) {
                        ProgressView()
                    }
                case .deletionPending:
                    Text(localizedAppText("setup.account.retry_description"))
                        .foregroundStyle(.red)
                    if let error = accountDeletion.lastError {
                        Text(error).font(.footnote).foregroundStyle(.red)
                    }
                    Button(localizedAppText("setup.account.retry"), role: .destructive) {
                        submitAccountDeletion()
                    }
                    .accessibilityIdentifier("setup.account.retry")
                case .deleted:
                    Label(
                        localizedAppText("setup.account.deleted"),
                        systemImage: "checkmark.circle.fill"
                    )
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("setup.account.deleted")
                case .failed:
                    Text(localizedAppText("setup.account.load_failed"))
                        .foregroundStyle(.red)
                    if let error = accountDeletion.lastError {
                        Text(error).font(.footnote).foregroundStyle(.red)
                    }
                    Button(localizedAppText("setup.account.reload")) {
                        Task { await accountDeletion.refresh() }
                    }
                    .accessibilityIdentifier("setup.account.reload")
                }

                if accountDeletion.state == .active {
                    Button(localizedAppText("setup.account.delete"), role: .destructive) {
                        confirmsAccountDeletion = true
                    }
                    .accessibilityIdentifier("setup.account.delete")
                }
            }

            Section(localizedAppText("charging.sync.review")) {
                Button {
                    showsSyncIssues = true
                } label: {
                    LabeledContent {
                        Text("\(charging.blockedChargingOperations.count)")
                            .foregroundStyle(
                                charging.blockedChargingOperations.isEmpty ? Color.secondary : Color.orange
                            )
                    } label: {
                        Label(localizedAppText("charging.sync.review"), systemImage: "arrow.triangle.2.circlepath")
                    }
                }
                .accessibilityIdentifier("more.account.sync-issues")
            }
        }
        .formStyle(.grouped)
        .navigationTitle(localizedAppText("setup.account.section"))
        .navigationBarBackButtonHidden(false)
        #if os(iOS)
            .toolbarVisibility(.visible, for: .navigationBar)
        #endif
        .task { await accountDeletion.refresh() }
        .sheet(isPresented: $showsSyncIssues) {
            ChargingSyncIssuesView(model: charging) { _ in
                showsSyncIssues = false
                onOpenChargingMap()
            }
        }
        .sheet(isPresented: $confirmsAccountDeletion) {
            NavigationStack {
                Form {
                    Section {
                        Text(localizedAppText("setup.account.confirm_message"))
                        Text(localizedAppText("setup.account.before_delete"))
                    }
                    Section {
                        Text(localizedAppText("setup.account.local_data"))
                        Text(localizedAppText("setup.account.retention"))
                    }
                    Section {
                        Button(localizedAppText("setup.account.confirm_delete"), role: .destructive) {
                            confirmsAccountDeletion = false
                            submitAccountDeletion()
                        }
                        .accessibilityIdentifier("setup.account.confirm-delete")
                    }
                }
                .navigationTitle(localizedAppText("setup.account.confirm_title"))
                .accessibilityIdentifier("setup.account.confirmation")
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(localizedAppText("common.cancel")) {
                            confirmsAccountDeletion = false
                        }
                        .accessibilityIdentifier("setup.account.cancel-delete")
                    }
                }
            }
        }
        .accessibilityIdentifier("more.account.screen")
    }

    private func submitAccountDeletion() {
        Task {
            await accountDeletion.deleteAccount()
            if accountDeletion.state == .deleted {
                onAccountDeleted()
            }
        }
    }
}

struct PrivacySupportView: View {
    var body: some View {
        Form {
            Section {
                Link(destination: URL(string: "https://cutout.lol/privacy-policy")!) {
                    Label(localizedAppText("setup.privacy_policy"), systemImage: "hand.raised")
                }
                .accessibilityIdentifier("setup.privacy-policy")

                Link(destination: URL(string: "https://cutout.lol/support")!) {
                    Label(localizedAppText("setup.support"), systemImage: "envelope")
                }
                .accessibilityIdentifier("setup.support")
            } footer: {
                Text(localizedAppText("more.help.privacy_summary"))
            }
        }
        .formStyle(.grouped)
        .navigationTitle(localizedAppText("more.help.title"))
        .navigationBarBackButtonHidden(false)
        #if os(iOS)
            .toolbarVisibility(.visible, for: .navigationBar)
        #endif
        .accessibilityIdentifier("more.help.screen")
    }
}
