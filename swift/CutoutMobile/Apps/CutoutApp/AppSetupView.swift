import CutoutMobile
import CutoutMobileFFI
import SwiftUI

#if canImport(UIKit)
    import UIKit
#endif
#if os(iOS)
    import WatchConnectivity
#endif

struct PhoneSettingsView: View {
    let model: CutoutAppModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: localizedAppText("tune.section.on_this_phone"),
                    subtitle: localizedAppText("more.phone_settings.subtitle")
                )
                .padding(.horizontal, -20)

                RecordOnConnectToggleRow(
                    enabled: model.rideAutostartEnabled,
                    busy: model.rideAutostartSettingsBusy,
                    error: model.rideAutostartSettingsError,
                    onLoad: { await model.loadRideAutostartSetting() },
                    onSet: { enabled in Task { await model.setRideAutostartEnabled(enabled) } },
                    onRetry: { Task { await model.loadRideAutostartSetting() } }
                )
                NavigationLink {
                    PhoneRideAlarmSettingsView(model: model)
                } label: {
                    phoneSettingsRow(title: localizedAppText("phone_alarm.title"), systemImage: "bell")
                }
                .accessibilityIdentifier("settings.open-alarms")
                NavigationLink(value: CutoutAppRoute.rideDisplay) {
                    phoneSettingsRow(title: pevLocalizedText("ride.display.title"), systemImage: "iphone")
                }
                .accessibilityIdentifier("setup.ride-display")
            }
            .buttonStyle(.plain)
            .padding(.horizontal, 20)
        }
        .horizonScreenCanvas()
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
        #endif
        .accessibilityIdentifier("more.phone-settings.screen")
    }
}

struct PhoneRideAlarmSettingsView: View {
    let model: CutoutAppModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var previewSentFeedback = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: "Phone alarms",
                    subtitle: model.phoneAlarmSettings.map { settings in
                        model.rideHistory.vehicleNames[settings.deviceIdentity]
                            ?? model.device.rideMapVehicleName(for: settings.deviceIdentity)
                            ?? localizedAppText("ride_map.vehicle_name_unavailable")
                    } ?? ""
                )
                .padding(.horizontal, -20)

                if let settings = model.phoneAlarmSettings {
                    let deviceIdentity = settings.deviceIdentity
                    HorizonFlatRow(title: localizedAppText("phone_alarm.enabled")) {
                        EmptyView()
                    } trailing: {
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
                        .labelsHidden()
                        .tint(RideHorizonTheme.peach)
                        .accessibilityIdentifier("phone-alarm.enabled")
                    }
                    .accessibilityIdentifier("phone-alarm.enabled")

                    VStack(alignment: .leading, spacing: 10) {
                        HorizonSectionLabel(localizedAppText("phone_alarm.pwm_section"))
                        Text("\(settings.pwmDutyPercent)%")
                            .font(.system(size: 44, weight: .bold, design: .rounded))
                            .monospacedDigit()
                            .foregroundStyle(RideHorizonTheme.ink)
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
                        .tint(RideHorizonTheme.peach)
                        .accessibilityLabel(localizedAppText("phone_alarm.pwm_duty"))
                        .accessibilityValue(
                            "\(settings.pwmDutyPercent)%, \(settings.pwmHeadroomPercent)% headroom remaining"
                        )
                        .accessibilityIdentifier("phone-alarm.pwm-slider")
                        Text("\(settings.pwmHeadroomPercent)% headroom remaining")
                            .font(.subheadline)
                            .foregroundStyle(RideHorizonTheme.mutedInk)
                            .accessibilityElement(children: .combine)
                    }
                    .padding(.vertical, 4)

                    HorizonInfoBox(localizedAppText("phone_alarm.source_explanation"))
                        .accessibilityIdentifier("phone-alarm.source")
                } else {
                    ContentUnavailableView(
                        localizedAppText("phone_alarm.title"),
                        systemImage: "iphone.slash",
                        description: Text(localizedAppText("phone_alarm.no_device"))
                    )
                }

                HorizonFlatRow(
                    title: localizedAppText("phone_alarm.notifications_section"),
                    subtitle: model.phoneAlarmAuthorizationText
                ) {
                    Image(systemName: "bell").foregroundStyle(RideHorizonTheme.peach)
                } trailing: {
                    switch model.phoneAlarmAuthorization {
                    case .notDetermined, .unavailable:
                        Button(localizedAppText("phone_alarm.request_permission")) {
                            Task { await model.requestPhoneAlarmAuthorization() }
                        }
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(RideHorizonTheme.peach)
                        .accessibilityIdentifier("phone-alarm.request-permission")
                    case .denied, .permitted(alerts: false, sounds: _, quietly: _):
                        #if canImport(UIKit)
                            Button(localizedAppText("phone_alarm.open_settings")) {
                                openURL(URL(string: UIApplication.openSettingsURLString)!)
                            }
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(RideHorizonTheme.peach)
                            .accessibilityIdentifier("phone-alarm.open-settings")
                        #endif
                    case .permitted:
                        Text(model.phoneAlarmAuthorizationText).foregroundStyle(RideHorizonTheme.peach)
                    }
                }
                .accessibilityIdentifier("phone-alarm.notifications")

                if let error = model.phoneAlarmDeliveryError {
                    Text(error).font(.footnote).foregroundStyle(.red)
                }
                if previewSentFeedback {
                    Text(localizedAppText("phone_alarm.preview_sent"))
                        .font(.footnote)
                        .foregroundStyle(RideHorizonTheme.mutedInk)
                        .accessibilityIdentifier("phone-alarm.preview-sent")
                }
                HorizonPrimaryButton(localizedAppText("phone_alarm.preview_cta")) {
                    previewSentFeedback = false
                    Task { previewSentFeedback = await model.previewPhoneAlarm() }
                }
                .accessibilityIdentifier("phone-alarm.preview")
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 28)
        }
        .horizonScreenCanvas()
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
        #endif
        .task { model.refreshPhoneAlarmAuthorization() }
        .accessibilityIdentifier("settings.screen.alarms")
    }
}

#if os(iOS)
    struct WatchCompanionSettingsView: View {
        let model: CutoutAppModel
        @Environment(\.dismiss) private var dismiss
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
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    HorizonScreenHeader(
                        style: .detail(onBack: { dismiss() }),
                        title: localizedAppText("more.watches.title"),
                        subtitle: "Companion devices"
                    )
                    .padding(.horizontal, -20)

                    TimelineView(.periodic(from: .now, by: 0.5)) { clock in
                        let snapshot = model.watchFrame()
                        let face = snapshot.speedFace(at: clock.date)
                        VStack(spacing: 8) {
                            ZStack {
                                Capsule().fill(RideHorizonTheme.secondaryButtonFill)
                                    .frame(width: 34, height: 116)
                                VStack(spacing: 3) {
                                    Text(
                                        face.speedText
                                            ?? face.speed?.formatted(.number.precision(.fractionLength(1))) ?? "—"
                                    )
                                    .font(.system(size: 31, weight: .bold, design: .rounded))
                                    .monospacedDigit()
                                    Text(face.unit).font(.caption.weight(.semibold))
                                        .foregroundStyle(RideHorizonTheme.mutedInk)
                                    if face.state == .live && face.canShowHeadroomDetail {
                                        let headroomValue =
                                            face.marginText
                                            ?? face.margin.map {
                                                "\($0.formatted(.number.precision(.fractionLength(0))))%"
                                            }
                                            ?? "—"
                                        Text("\(headroomValue) headroom")
                                            .font(.caption.weight(.bold))
                                            .foregroundStyle(RideHorizonTheme.peach)
                                            .padding(.top, 7)
                                    }
                                }
                                .frame(width: 124, height: 124)
                                .background(RideHorizonTheme.canvas, in: RoundedRectangle(cornerRadius: 30))
                                .overlay(
                                    RoundedRectangle(cornerRadius: 30).stroke(
                                        Color(red: 0x5A / 255, green: 0x4F / 255, blue: 0x6B / 255), lineWidth: 4))
                            }
                            .frame(height: 132)
                            Text(localizedAppText(face.state == .live ? "watch.preview" : "watch.waiting"))
                                .font(.footnote).foregroundStyle(RideHorizonTheme.mutedInk)
                        }
                        .frame(maxWidth: .infinity)
                    }
                    .accessibilityIdentifier("setup.apple-watch.preview")

                    HorizonFlatRow(title: "Apple Watch") {
                        Image(systemName: "applewatch").foregroundStyle(RideHorizonTheme.peach)
                    } trailing: {
                        HStack(spacing: 8) {
                            if isCheckingConnections { ProgressView().controlSize(.small) }
                            Text(connectionLabel).foregroundStyle(connectionColor)
                        }
                    }
                    .accessibilityIdentifier("watch.connection-status")

                    NavigationLink {
                        PhoneRideAlarmSettingsView(model: model)
                    } label: {
                        HorizonFlatRow(title: localizedAppText("watch.wrist_alerts")) {
                            Image(systemName: "bell.badge").foregroundStyle(RideHorizonTheme.peach)
                        } trailing: {
                            Text(alarmSummary).foregroundStyle(RideHorizonTheme.peach)
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("setup.apple-watch.ride-alarms")

                    if let settings = model.phoneAlarmSettings, settings.enabled {
                        HorizonFlatRow(title: localizedAppText("watch.duty")) {
                            EmptyView()
                        } trailing: {
                            Text("\(settings.pwmDutyPercent)%").foregroundStyle(RideHorizonTheme.peach)
                        }
                    }

                    HorizonInfoBox(localizedAppText("watch.help"))

                    if needsPairingOrInstallGuidance || needsPermissionRecovery || refreshError != nil {
                        VStack(alignment: .leading, spacing: 10) {
                            HorizonSectionLabel(localizedAppText("watch.recovery.section"))
                            if let refreshError {
                                Text(refreshError).font(.footnote).foregroundStyle(.red)
                                    .accessibilityIdentifier("watch.refresh-error")
                            }
                            if needsPairingOrInstallGuidance {
                                Text(localizedAppText("watch.recovery.pair_guidance"))
                                    .font(.footnote).foregroundStyle(RideHorizonTheme.mutedInk)
                                if let watchAppURL = URL(string: "itms-watchs://") {
                                    Button(localizedAppText("watch.recovery.pair_cta")) { openURL(watchAppURL) }
                                        .foregroundStyle(RideHorizonTheme.peach)
                                        .accessibilityIdentifier("watch.pair-in-watch-app")
                                }
                            }
                            if needsPermissionRecovery {
                                Text(localizedAppText("watch.recovery.alerts_guidance"))
                                    .font(.footnote).foregroundStyle(RideHorizonTheme.mutedInk)
                                if model.phoneAlarmAuthorization == .notDetermined {
                                    Button(localizedAppText("phone_alarm.request_permission")) {
                                        Task { await model.requestPhoneAlarmAuthorization() }
                                    }
                                } else if let settingsURL = URL(string: UIApplication.openSettingsURLString) {
                                    Button(localizedAppText("phone_alarm.open_settings")) { openURL(settingsURL) }
                                }
                            }
                        }
                    }

                    HorizonPrimaryButton(localizedAppText("watch.check_connections"), isEnabled: !isCheckingConnections)
                    {
                        Task { await checkConnections() }
                    }
                    .overlay {
                        if isCheckingConnections { ProgressView().tint(RideHorizonTheme.bannerInk) }
                    }
                    .accessibilityIdentifier("watch.refresh")
                }
                .padding(.horizontal, 20)
                .padding(.bottom, 28)
            }
            .horizonScreenCanvas()
            .toolbar(.hidden, for: .navigationBar)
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
            return isReachable ? RideHorizonTheme.mint : RideHorizonTheme.peach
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

            .accessibilityIdentifier("setup.apple-watch.screen")
        }
    }
#endif

struct PermissionsView: View {
    let model: CutoutAppModel
    @Environment(\.dismiss) private var dismiss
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
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: localizedAppText("more.permissions.title"),
                    subtitle: localizedAppText("tune.section.on_this_phone")
                )
                .padding(.horizontal, -20)
                HorizonFlatRow(title: localizedAppText("permissions.bluetooth")) {
                    Image(systemName: "wave.3.right").foregroundStyle(RideHorizonTheme.peach)
                } trailing: {
                    Text(bluetoothStatusText).foregroundStyle(RideHorizonTheme.peach)
                }
                .accessibilityIdentifier("permissions.bluetooth")
                HorizonFlatRow(title: localizedAppText("permissions.location")) {
                    Image(systemName: "location").foregroundStyle(RideHorizonTheme.peach)
                } trailing: {
                    Text(locationStatusText).foregroundStyle(RideHorizonTheme.peach)
                }
                .accessibilityIdentifier("permissions.location")
                HorizonFlatRow(title: localizedAppText("phone_alarm.notifications_section")) {
                    Image(systemName: "bell").foregroundStyle(RideHorizonTheme.peach)
                } trailing: {
                    Text(model.phoneAlarmAuthorizationText).foregroundStyle(RideHorizonTheme.peach)
                }
                .accessibilityIdentifier("permissions.notifications")
                HorizonInfoBox(localizedAppText("permissions.explanation"))

                if model.phoneAlarmAuthorization == .notDetermined {
                    HorizonPrimaryButton(localizedAppText("phone_alarm.request_permission")) {
                        Task { await model.requestPhoneAlarmAuthorization() }
                    }
                    .accessibilityIdentifier("permissions.request-notifications")
                }

                #if canImport(UIKit)
                    HorizonPrimaryButton(localizedAppText("permissions.open_settings")) {
                        if let settingsURL = URL(string: UIApplication.openSettingsURLString) {
                            openURL(settingsURL)
                        }
                    }
                    .accessibilityIdentifier("permissions.open-settings")
                #endif
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 28)
        }
        .horizonScreenCanvas()
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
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
    @Environment(\.dismiss) private var dismiss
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
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: localizedAppText("setup.account.section"),
                    subtitle: "Community"
                )
                .padding(.horizontal, -20)

                VStack(alignment: .leading, spacing: 10) {
                    HorizonSectionLabel(localizedAppText("setup.account.section"))
                    switch accountDeletion.state {
                    case .loading:
                        HorizonFlatRow(title: localizedAppText("setup.account.status")) {
                            EmptyView()
                        } trailing: {
                            ProgressView().tint(RideHorizonTheme.peach)
                        }
                    case .noAccount:
                        HorizonInfoBox(localizedAppText("setup.account.no_account"))
                    case .active:
                        HorizonInfoBox(localizedAppText("setup.account.active"))
                        if let error = accountDeletion.lastError {
                            Text(error).font(.footnote).foregroundStyle(RideHorizonTheme.coral)
                        }
                    case .registrationUncertain:
                        HorizonInfoBox(localizedAppText("setup.account.registration_uncertain"))
                    case .deleting:
                        HorizonFlatRow(title: localizedAppText("setup.account.deleting")) {
                            EmptyView()
                        } trailing: {
                            ProgressView().tint(RideHorizonTheme.peach)
                        }
                    case .deletionPending:
                        Text(localizedAppText("setup.account.retry_description"))
                            .font(.subheadline)
                            .foregroundStyle(RideHorizonTheme.coral)
                        if let error = accountDeletion.lastError {
                            Text(error).font(.footnote).foregroundStyle(RideHorizonTheme.coral)
                        }
                        Button {
                            submitAccountDeletion()
                        } label: {
                            Text(localizedAppText("setup.account.retry"))
                                .font(.headline.weight(.semibold))
                                .foregroundStyle(RideHorizonTheme.coral)
                                .frame(maxWidth: .infinity, minHeight: 48)
                                .background(
                                    RideHorizonTheme.secondaryButtonFill,
                                    in: RoundedRectangle(cornerRadius: 14)
                                )
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("setup.account.retry")
                    case .deleted:
                        HorizonFlatRow(title: localizedAppText("setup.account.deleted")) {
                            Image(systemName: "checkmark.circle.fill")
                                .foregroundStyle(RideHorizonTheme.mint)
                        } trailing: {
                            EmptyView()
                        }
                        .accessibilityIdentifier("setup.account.deleted")
                    case .failed:
                        Text(localizedAppText("setup.account.load_failed"))
                            .font(.subheadline)
                            .foregroundStyle(RideHorizonTheme.coral)
                        if let error = accountDeletion.lastError {
                            Text(error).font(.footnote).foregroundStyle(RideHorizonTheme.coral)
                        }
                        HorizonSecondaryButton(localizedAppText("setup.account.reload")) {
                            Task { await accountDeletion.refresh() }
                        }
                        .accessibilityIdentifier("setup.account.reload")
                    }

                    if accountDeletion.state == .active {
                        Button {
                            confirmsAccountDeletion = true
                        } label: {
                            Text(localizedAppText("setup.account.delete"))
                                .font(.headline.weight(.semibold))
                                .foregroundStyle(RideHorizonTheme.coral)
                                .frame(maxWidth: .infinity, minHeight: 48)
                                .background(
                                    RideHorizonTheme.secondaryButtonFill,
                                    in: RoundedRectangle(cornerRadius: 14)
                                )
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("setup.account.delete")
                    }
                }

                VStack(alignment: .leading, spacing: 6) {
                    HorizonSectionLabel(localizedAppText("charging.sync.review"))
                    Button {
                        showsSyncIssues = true
                    } label: {
                        HorizonFlatRow(title: localizedAppText("charging.sync.review")) {
                            Image(systemName: "arrow.triangle.2.circlepath")
                                .foregroundStyle(RideHorizonTheme.peach)
                        } trailing: {
                            HStack(spacing: 6) {
                                Text("\(charging.blockedChargingOperations.count)")
                                    .foregroundStyle(
                                        charging.blockedChargingOperations.isEmpty
                                            ? RideHorizonTheme.mutedInk : RideHorizonTheme.peach
                                    )
                                    .monospacedDigit()
                                Image(systemName: "chevron.right")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(RideHorizonTheme.mutedInk)
                            }
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("more.account.sync-issues")
                }
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 28)
        }
        .horizonScreenCanvas()
        .tint(RideHorizonTheme.peach)

        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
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
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        HorizonInfoBox(localizedAppText("setup.account.confirm_message"))
                        HorizonInfoBox(localizedAppText("setup.account.before_delete"))
                        HorizonInfoBox(localizedAppText("setup.account.local_data"))
                        HorizonInfoBox(localizedAppText("setup.account.retention"))
                        Button {
                            confirmsAccountDeletion = false
                            submitAccountDeletion()
                        } label: {
                            Text(localizedAppText("setup.account.confirm_delete"))
                                .font(.headline.weight(.bold))
                                .foregroundStyle(RideHorizonTheme.coral)
                                .frame(maxWidth: .infinity, minHeight: 54)
                                .background(
                                    RideHorizonTheme.secondaryButtonFill,
                                    in: RoundedRectangle(cornerRadius: 14)
                                )
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("setup.account.confirm-delete")
                    }
                    .padding(20)
                }
                .horizonScreenCanvas()
                .tint(RideHorizonTheme.peach)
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
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HorizonScreenHeader(
                    style: .detail(onBack: { dismiss() }),
                    title: localizedAppText("more.help.title"),
                    subtitle: "Cutout"
                )
                .padding(.horizontal, -20)

                VStack(spacing: 0) {
                    Link(destination: URL(string: "https://cutout.lol/privacy-policy")!) {
                        HorizonFlatRow(title: localizedAppText("setup.privacy_policy")) {
                            Image(systemName: "hand.raised")
                                .foregroundStyle(RideHorizonTheme.peach)
                        } trailing: {
                            Image(systemName: "arrow.up.right")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                        }
                    }
                    .accessibilityIdentifier("setup.privacy-policy")

                    Link(destination: URL(string: "https://cutout.lol/support")!) {
                        HorizonFlatRow(title: localizedAppText("setup.support")) {
                            Image(systemName: "envelope")
                                .foregroundStyle(RideHorizonTheme.peach)
                        } trailing: {
                            Image(systemName: "arrow.up.right")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(RideHorizonTheme.mutedInk)
                        }
                    }
                    .accessibilityIdentifier("setup.support")
                }

                HorizonInfoBox(localizedAppText("more.help.privacy_summary"))
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 28)
        }
        .horizonScreenCanvas()
        .tint(RideHorizonTheme.peach)
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar)
        #endif
        .accessibilityIdentifier("more.help.screen")
    }
}
