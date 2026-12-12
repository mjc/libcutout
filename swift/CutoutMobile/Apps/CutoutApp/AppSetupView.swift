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
                    case .denied, .permitted(alerts: false, sounds: _, quietly: _):
                        #if canImport(UIKit)
                            Button(localizedAppText("phone_alarm.open_settings")) {
                                openURL(URL(string: UIApplication.openSettingsURLString)!)
                            }
                        #endif
                    case .permitted:
                        EmptyView()
                    }
                    if let error = model.phoneAlarmDeliveryError {
                        Text(error)
                            .foregroundStyle(.red)
                    }
                }
            } else {
                ContentUnavailableView(
                    localizedAppText("phone_alarm.title"),
                    systemImage: "iphone.slash",
                    description: Text(localizedAppText("phone_alarm.no_device"))
                )
                if let error = model.phoneAlarmDeliveryError {
                    Text(error)
                        .foregroundStyle(.red)
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle(localizedAppText("controls.alarms.title"))
        .accessibilityIdentifier("settings.screen.alarms")
    }
}

#if os(iOS)
    struct WatchCompanionSettingsView: View {
        let model: CutoutAppModel
        @Environment(\.scenePhase) private var scenePhase
        @State private var activation: WCSessionActivationState = .notActivated
        @State private var isPaired = false
        @State private var watchAppInstalled = false
        @State private var isReachable = false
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
                        Text(connectionLabel).foregroundStyle(connectionColor)
                    } label: {
                        Label(localizedAppText("watch.connection"), systemImage: "applewatch")
                    }
                    NavigationLink {
                        PhoneRideAlarmSettingsView(model: model)
                    } label: {
                        LabeledContent {
                            Text(alarmSummary)
                        } label: {
                            Label(localizedAppText("controls.alarms.title"), systemImage: "bell.badge")
                        }
                    }
                    .accessibilityIdentifier("setup.apple-watch.ride-alarms")
                    if let settings = model.phoneAlarmSettings, settings.enabled {
                        LabeledContent(localizedAppText("watch.duty"), value: "\(settings.pwmDutyPercent)%")
                    }
                } footer: {
                    Text(localizedAppText("watch.help"))
                }
            }
            .navigationTitle("Apple Watch")
            .accessibilityIdentifier("setup.apple-watch.screen")
            .task { refresh() }
            .onChange(of: scenePhase) { _, phase in
                if phase == .active { refresh() }
            }
            .onReceive(Timer.publish(every: 2, on: .main, in: .common).autoconnect()) { _ in
                refresh()
            }
        }

        private var alarmSummary: String {
            guard let settings = model.phoneAlarmSettings else { return "—" }
            guard settings.enabled else { return localizedAppText("watch.off") }
            return localizedAppText(model.phoneAlarmAuthorization.capability.canSchedule ? "watch.on" : "watch.blocked")
        }

        private var connectionLabel: String {
            guard supported else { return localizedAppText("watch.unsupported") }
            guard activation == .activated else { return localizedAppText("watch.activating") }
            guard isPaired else { return localizedAppText("watch.unpaired") }
            guard watchAppInstalled else { return localizedAppText("watch.install") }
            return localizedAppText(isReachable ? "watch.connected" : "watch.paired")
        }

        private var connectionColor: Color {
            guard supported, activation == .activated, isPaired, watchAppInstalled else { return .secondary }
            return isReachable ? .green : .orange
        }

        private func refresh() {
            guard WCSession.isSupported() else {
                supported = false
                return
            }
            let session = WCSession.default
            activation = session.activationState
            guard activation == .activated else {
                isPaired = false
                watchAppInstalled = false
                isReachable = false
                return
            }
            isPaired = session.isPaired
            watchAppInstalled = session.isWatchAppInstalled
            isReachable = session.isReachable
        }
    }

#endif
