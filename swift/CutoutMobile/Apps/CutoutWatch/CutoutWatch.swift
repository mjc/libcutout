import SwiftUI

@main
struct CutoutWatch: App {
    @State private var link = WatchLink()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            WristDashboard(link: link)
                .onChange(of: phase, initial: true) { _, value in
                    if value == .active {
                        link.start()
                    } else {
                        link.suspend(clearNotice: value == .background)
                    }
                }
        }
    }
}

private struct WristDashboard: View {
    @Bindable var link: WatchLink
    @Environment(\.isLuminanceReduced) private var dimmed
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var settings = false
    @State private var opened = false
    @State private var page = 0

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.5)) { clock in
            Group {
                if let notice = link.notice, let frame = link.frame, notice.visible(on: frame, at: clock.date) {
                    noticeView(notice, frame: frame)
                } else if let frame = link.frame, frame.fresh(at: clock.date) {
                    content(frame, at: clock.date)
                } else if let frame = link.frame {
                    offlineContent(frame)
                } else {
                    HorizonStatusScreen(
                        icon: "iphone",
                        title: "Set up CutOut",
                        detail: "Open CutOut on\nyour iPhone.",
                        accent: WatchHorizonPalette.gold,
                        actionTitle: "Check again",
                        action: link.start,
                        onAlerts: { settings = true }
                    )
                }
            }
            .monospacedDigit()
            .background(WatchHorizonPalette.canvas.ignoresSafeArea())
            .onChange(of: displayModeKey(at: clock.date)) { _, _ in
                page = 0
                if link.frame == nil || link.frame?.fresh(at: clock.date) != true
                    || (link.frame?.state != .live && link.frame?.state != .charging)
                {
                    opened = false
                }
            }
        }
        .sheet(isPresented: $settings) { AlertSettings(link: link) }
    }

    private func displayModeKey(at date: Date) -> String {
        guard let frame = link.frame else { return "none" }
        return "\(frame.state.rawValue)-\(frame.rideMode.rawValue)-\(frame.fresh(at: date))"
    }

    @ViewBuilder
    private func noticeView(_ notice: WatchSnapshot.Notice, frame: WatchSnapshot) -> some View {
        if notice.saved {
            ScrollView {
                VStack(spacing: 6) {
                    HStack {
                        Text("Ride saved")
                            .font(.system(size: 14, weight: .bold, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.green)
                        Spacer()
                    }
                    Text(notice.distance ?? notice.body)
                        .font(.system(size: 32, weight: .bold, design: .rounded))
                        .foregroundStyle(WatchHorizonPalette.ink)
                        .minimumScaleFactor(0.55)
                        .lineLimit(1)
                    if let duration = notice.duration {
                        HorizonMetricRow("Duration", duration)
                    }
                    if let average = notice.average {
                        HorizonMetricRow("Average", average)
                    }
                    if let peak = notice.peak {
                        HorizonMetricRow("Top speed", peak)
                    }
                    Button("Dismiss") { link.notice = nil }
                        .buttonStyle(.borderedProminent)
                        .tint(WatchHorizonPalette.green)
                        .foregroundStyle(WatchHorizonPalette.alertInk)
                }
                .padding(.horizontal, 8)
            }
        } else {
            let accent = notice.critical ? WatchHorizonPalette.red : WatchHorizonPalette.amber
            ScrollView {
                VStack(spacing: 8) {
                    HStack {
                        Text("Ride alert")
                            .font(.system(size: 14, weight: .bold, design: .rounded))
                            .foregroundStyle(accent)
                        Spacer()
                    }
                    Text(notice.title)
                        .font(.system(size: 17, weight: .semibold, design: .rounded))
                        .foregroundStyle(accent)
                        .multilineTextAlignment(.center)
                    Text(notice.body)
                        .font(.system(size: 14, weight: .medium, design: .rounded))
                        .foregroundStyle(WatchHorizonPalette.ink)
                        .multilineTextAlignment(.center)
                    Button("Dismiss") { link.notice = nil }
                        .buttonStyle(.borderedProminent)
                        .tint(accent)
                        .foregroundStyle(WatchHorizonPalette.alertInk)
                }
                .padding(.horizontal, 8)
            }
        }
    }

    @ViewBuilder
    private func offlineContent(_ frame: WatchSnapshot) -> some View {
        if dimmed {
            WatchHorizonQuietView(frame: frame, isOffline: true)
        } else {
            TabView(selection: $page) {
                WatchHorizonOfflineView(
                    subtitle: link.reachable ? "Data delayed" : "iPhone offline",
                    reduceMotion: reduceMotion,
                    onRetry: link.start
                )
                .tag(0)
                AlertSettings(link: link).tag(1)
            }
            .tabViewStyle(.page)
        }
    }

    @ViewBuilder
    private func content(_ frame: WatchSnapshot, at date: Date) -> some View {
        switch frame.state {
        case .idle:
            HorizonStatusScreen(
                icon: "link",
                title: "No vehicle",
                detail: "Connect a vehicle\non your iPhone.",
                accent: WatchHorizonPalette.blue,
                actionTitle: "Check again",
                action: link.start,
                onAlerts: { settings = true }
            )
        case .connecting:
            HorizonStatusScreen(
                icon: "antenna.radiowaves.left.and.right",
                title: "Connecting",
                detail: "Waiting for data\nfrom your vehicle.",
                accent: WatchHorizonPalette.blue,
                actionTitle: "Retry",
                action: link.start,
                onAlerts: { settings = true }
            )
        case .disconnected:
            HorizonStatusScreen(
                icon: "antenna.radiowaves.left.and.right",
                title: "Vehicle offline",
                detail: "Reconnect your vehicle\non your iPhone.",
                accent: WatchHorizonPalette.amber,
                actionTitle: "Retry",
                action: link.start,
                onAlerts: { settings = true }
            )
        case .delayed:
            offlineContent(frame)
        case .charging:
            if dimmed {
                WatchHorizonQuietView(frame: frame)
            } else {
                TabView(selection: $page) {
                    WatchHorizonChargeView(frame: frame, reduceMotion: reduceMotion).tag(0)
                    ScrollView {
                        WatchHorizonBatteryDetailView(frame: frame)
                    }.tag(1)
                    AlertSettings(link: link).tag(2)
                }
                .tabViewStyle(.page)
            }
        case .live:
            if dimmed {
                WatchHorizonQuietView(frame: frame)
            } else if !opened
                && frame.duration == nil
                && frame.speed == 0
                && !frame.isParked
                && !frame.isBalancing
                && frame.activeWarning == nil
            {
                HorizonStatusScreen(
                    icon: "checkmark",
                    title: "Connected",
                    detail: frame.battery.map { "Battery \($0)%\nNo active recording" } ?? "No active recording",
                    accent: WatchHorizonPalette.green,
                    actionTitle: "View gauges",
                    action: { opened = true },
                    onAlerts: { settings = true }
                )
            } else {
                TabView(selection: $page) {
                    WatchHorizonRideView(
                        frame: frame,
                        reconnected: date < link.reconnectedUntil,
                        reduceMotion: reduceMotion
                    )
                    .tag(0)
                    if frame.canShowHeadroomDetail {
                        ScrollView { WatchHorizonHeadroomDetailView(frame: frame) }.tag(1)
                    }
                    ScrollView { WatchHorizonBatteryDetailView(frame: frame) }.tag(2)
                    ScrollView {
                        WatchHorizonRecordingDetailView(
                            frame: frame,
                            samples: link.samples.compactMap(\.speed)
                        )
                    }.tag(3)
                    if frame.canShowPowerDetail {
                        ScrollView {
                            WatchHorizonPowerDetailView(
                                frame: frame,
                                samples: link.samples.compactMap(\.watts),
                                onAlerts: { settings = true }
                            )
                        }.tag(4)
                    }
                    AlertSettings(link: link).tag(5)
                }
                .tabViewStyle(.page)
            }
        }
    }
}

struct WatchHorizonRideView: View {
    let frame: WatchSnapshot
    var reconnected = false
    var reduceMotion = false

    private var activeAlert: (title: String, critical: Bool)? {
        frame.activeWarning
    }

    private var preset: WatchHorizonSkyPreset {
        WatchHorizonSkyPreset.resolve(for: frame, dimmed: false)
    }

    private var marginColor: Color {
        WatchHorizonPalette.headroomColor(for: frame)
    }

    var body: some View {
        GeometryReader { geometry in
            let w = max(1, geometry.size.width)
            let h = max(1, geometry.size.height)
            let u = w / 210.0
            let v = min(u, h / 190.0)

            VStack(spacing: 0) {
                headerRow(u: max(0.76, u))
                    .padding(.top, 0)
                    .padding(.horizontal, 10 * u)

                heroBlock(u: u, v: v)
                    .padding(.top, 2 * v)

                if let alert = activeAlert {
                    badgePill(
                        alert.title, fill: alert.critical ? WatchHorizonPalette.red : WatchHorizonPalette.amber,
                        textColor: WatchHorizonPalette.alertInk, u: max(0.76, v)
                    )
                    .padding(.top, 3 * v)
                } else if reconnected {
                    badgePill(
                        "Back online", fill: WatchHorizonPalette.recoveredPill, textColor: WatchHorizonPalette.ink,
                        u: max(0.76, v)
                    )
                    .padding(.top, 3 * v)
                }

                if let padSummary = footpadAccessibilitySummary {
                    Text(padSummary)
                        .font(.system(size: 1))
                        .opacity(0.001)
                        .allowsHitTesting(false)
                        .accessibilityHidden(false)
                }

                Spacer(minLength: 2 * v)

                bottomPair(u: max(0.74, v))
            }
            .foregroundStyle(WatchHorizonPalette.ink)
            .background {
                WatchHorizonMountainView(
                    preset: preset,
                    sunRadius: frame.isParked ? 26 : 17,
                    litAmount: 1.0,
                    trailColorOverride: nil,
                    isFlowing: frame.isTrailFlowing,
                    isNightMode: false,
                    isOffline: false,
                    footpad: frame.footpad,
                    reduceMotion: reduceMotion
                )
                .keyframeAnimator(initialValue: 1.0, trigger: reconnected) { content, saturation in
                    content.saturation(saturation)
                } keyframes: { _ in
                    KeyframeTrack(\Double.self) {
                        MoveKeyframe((reconnected && !reduceMotion) ? 0.1 : 1.0)
                        CubicKeyframe(1.0, duration: (reconnected && !reduceMotion) ? 0.45 : 0)
                    }
                }
                .ignoresSafeArea()
            }
            .overlay {
                if let alert = activeAlert {
                    let tone = alert.critical ? WatchHorizonPalette.red : WatchHorizonPalette.amber
                    ContainerRelativeShape()
                        .fill(tone.opacity(0.11))
                        .overlay {
                            ContainerRelativeShape()
                                .strokeBorder(tone, lineWidth: 3.5)
                        }
                        .ignoresSafeArea()
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
            .overlay {
                if activeAlert == nil, frame.showsWarningRing == true {
                    let tone =
                        frame.headroomSeverity() == .critical
                        ? WatchHorizonPalette.red : WatchHorizonPalette.amber
                    ContainerRelativeShape()
                        .strokeBorder(tone, lineWidth: 2.5)
                        .ignoresSafeArea()
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
        }
    }

    private var footpadAccessibilitySummary: String? {
        guard let footpad = frame.footpad, footpad.mode != .hidden else { return nil }
        if footpad.mode == .unavailable { return "Footpads unavailable" }
        func label(_ contact: Bool?) -> String {
            switch contact {
            case true: "engaged"
            case false: "clear"
            case nil: "unknown"
            }
        }
        return "Left footpad \(label(footpad.leftContact)), right footpad \(label(footpad.rightContact))"
    }

    @ViewBuilder
    private func headerRow(u: CGFloat) -> some View {
        HStack(spacing: 5 * u) {
            if frame.isParked {
                Text("Board")
                    .font(.system(size: 15 * u, weight: .semibold, design: .rounded))
                    .foregroundStyle(WatchHorizonPalette.gold)
            } else {
                Circle()
                    .fill(frame.recording ? WatchHorizonPalette.red : WatchHorizonPalette.mutedInk)
                    .frame(width: 7.2 * u, height: 7.2 * u)
                Text(frame.duration ?? "—")
                    .font(.system(size: 15 * u, weight: .semibold, design: .rounded))
                    .foregroundStyle(WatchHorizonPalette.ink)
            }
            Spacer()
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(
            frame.isParked
                ? "Board"
                : "\(frame.recording ? "Recording" : "Standby"), \(frame.duration ?? "no elapsed time")"
        )
    }

    @ViewBuilder
    private func heroBlock(u: CGFloat, v: CGFloat) -> some View {
        if frame.isParked {
            VStack(spacing: 2 * v) {
                Text("Parked")
                    .font(.system(size: max(28, 40 * v), weight: .semibold, design: .rounded))
                    .minimumScaleFactor(0.6)
                    .lineLimit(1)
                Text(parkedSubtitle)
                    .font(.system(size: max(12, 15 * v), weight: .semibold, design: .rounded))
                    .foregroundStyle(WatchHorizonPalette.ink)
            }
            .shadow(color: WatchHorizonPalette.readoutShadow, radius: 2, x: 0, y: 1)
            .accessibilityElement(children: .combine)
        } else {
            let speedText = frame.speedText ?? "—"
            let unitBase = frame.unit
            let subtitle =
                frame.isBalancing
                ? (unitBase.isEmpty ? "Balancing" : "\(unitBase) · Balancing")
                : unitBase
            VStack(spacing: -4 * v) {
                Text(speedText)
                    .font(.system(size: max(46, 68 * v), weight: .bold, design: .rounded))
                    .monospacedDigit()
                    .minimumScaleFactor(0.55)
                    .lineLimit(1)
                Text(subtitle)
                    .font(.system(size: max(12.5, 16 * v), weight: .semibold, design: .rounded))
                    .minimumScaleFactor(0.75)
                    .lineLimit(1)
            }
            .shadow(color: WatchHorizonPalette.readoutShadow, radius: 2, x: 0, y: 1)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Speed")
            .accessibilityValue(
                speedText == "—" ? "Unavailable" : "\(speedText) \(subtitle)"
            )
        }
    }

    private var parkedSubtitle: String {
        guard let footpad = frame.footpad, footpad.mode != .hidden else { return "Ready" }
        switch (footpad.leftContact, footpad.rightContact) {
        case (.some(true), .some(true)): return "Both active"
        case (.some(true), .some(false)): return "Left only"
        case (.some(false), .some(true)): return "Right only"
        case (.some(false), .some(false)): return "No contact"
        case (.none, _), (_, .none): return "Pad unavailable"
        }
    }

    private func badgePill(_ title: String, fill: Color, textColor: Color, u: CGFloat) -> some View {
        Text(title)
            .font(.system(size: 14 * u, weight: .semibold, design: .rounded))
            .foregroundStyle(textColor)
            .lineLimit(1)
            .minimumScaleFactor(0.7)
            .padding(.horizontal, 14 * u)
            .frame(minWidth: 110 * u, minHeight: 26 * u)
            .background(fill, in: Capsule())
    }

    @ViewBuilder
    private func bottomPair(u: CGFloat) -> some View {
        let batteryValue = frame.battery.map { "\($0)%" } ?? "—"
        let batteryColor = frame.battery == nil ? WatchHorizonPalette.mutedInk : WatchHorizonPalette.green

        HStack(spacing: 0) {
            if frame.isParked {
                let powerValue = frame.wristPowerText ?? "—"
                let powerColor = frame.wristPowerText == nil ? WatchHorizonPalette.mutedInk : WatchHorizonPalette.ink
                pairColumn(value: powerValue, label: "Power", color: powerColor, u: u)
                pairDivider(u: u)
            } else {
                switch frame.rideMode {
                case .drive:
                    let powerValue = frame.wristPowerText ?? "—"
                    let powerColor =
                        frame.wristPowerText == nil ? WatchHorizonPalette.mutedInk : WatchHorizonPalette.gold
                    pairColumn(value: powerValue, label: "Power", color: powerColor, u: u)
                    pairDivider(u: u)
                case .balance:
                    let marginValue = frame.marginText ?? "—"
                    pairColumn(
                        value: marginValue,
                        label: "\(frame.marginName) margin",
                        color: frame.margin == nil ? WatchHorizonPalette.mutedInk : marginColor,
                        u: u
                    )
                    pairDivider(u: u)
                case .unavailable:
                    EmptyView()
                }
            }

            pairColumn(value: batteryValue, label: "Battery", color: batteryColor, u: u)
        }
        .padding(.horizontal, 14 * u)
        .padding(.vertical, 3 * u)
        .background {
            LinearGradient(
                colors: [
                    WatchHorizonPalette.canvas.opacity(0),
                    WatchHorizonPalette.canvas.opacity(0.52),
                    WatchHorizonPalette.canvas.opacity(0.78),
                ],
                startPoint: .top,
                endPoint: .bottom
            )
            .allowsHitTesting(false)
        }
    }

    private func pairDivider(u: CGFloat) -> some View {
        Rectangle()
            .fill(Color.white.opacity(0.22))
            .frame(width: 1, height: 28 * u)
            .accessibilityHidden(true)
    }

    private func pairColumn(value: String, label: String, color: Color, u: CGFloat) -> some View {
        VStack(spacing: 0) {
            Text(value)
                .font(.system(size: min(22 * u, 20), weight: .semibold, design: .rounded))
                .monospacedDigit()
                .foregroundStyle(color)
                .shadow(color: WatchHorizonPalette.canvas.opacity(0.92), radius: 4, x: 0, y: 1)
                .lineLimit(1)
                .minimumScaleFactor(0.65)
            Text(label)
                .font(.system(size: min(12 * u, 11.5), weight: .medium, design: .rounded))
                .foregroundStyle(WatchHorizonPalette.mutedInk)
                .shadow(color: WatchHorizonPalette.canvas.opacity(0.85), radius: 3, x: 0, y: 1)
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .combine)
    }
}

struct WatchHorizonChargeView: View {
    let frame: WatchSnapshot
    var reduceMotion = false

    private var chargeFraction: Double {
        guard let battery = frame.battery else { return 0 }
        return min(1, max(0, Double(battery) / 100.0))
    }

    private var isFull: Bool {
        frame.battery == 100
    }

    var body: some View {
        GeometryReader { geometry in
            let w = max(1, geometry.size.width)
            let h = max(1, geometry.size.height)
            let u = w / 210.0
            let v = min(u, h / 190.0)

            VStack(spacing: 0) {
                HStack {
                    Text("Charge")
                        .font(.system(size: max(12, 15 * u), weight: .semibold, design: .rounded))
                        .foregroundStyle(WatchHorizonPalette.green)
                    Spacer()
                }
                .padding(.top, 2 * v)
                .padding(.horizontal, 10 * u)

                Spacer(minLength: 2)

                ZStack(alignment: .bottom) {
                    Canvas { context, size in
                        let sx = size.width / 168.0
                        let sy = size.height / 66.0
                        let cu = min(sx, sy)
                        let arcTransform = CGAffineTransform(translationX: -21, y: -39)
                            .concatenating(CGAffineTransform(scaleX: sx, y: sy))
                        let arc = WatchHorizonGeometry.chargeArcPath.applying(arcTransform)
                        context.stroke(
                            arc,
                            with: .color(Color.white.opacity(0.19)),
                            style: StrokeStyle(lineWidth: 3.5 * cu, lineCap: .round)
                        )
                        if chargeFraction > 0 {
                            let litArc = WatchHorizonGeometry.chargeArcPath
                                .trimmedPath(from: 0, to: chargeFraction)
                                .applying(arcTransform)
                            context.stroke(
                                litArc,
                                with: .color(WatchHorizonPalette.green),
                                style: StrokeStyle(lineWidth: 3.5 * cu, lineCap: .round)
                            )
                        }
                    }
                    .frame(width: 168 * v, height: 66 * v)
                    .allowsHitTesting(false)

                    VStack(spacing: 1 * v) {
                        Text(frame.battery.map { "\($0)%" } ?? "—")
                            .font(.system(size: max(30, (isFull ? 40 : 48) * v), weight: .semibold, design: .rounded))
                            .monospacedDigit()
                            .foregroundStyle(
                                frame.battery == nil ? WatchHorizonPalette.mutedInk : WatchHorizonPalette.ink
                            )
                            .lineLimit(1)
                            .minimumScaleFactor(0.6)
                        Text(isFull ? "Battery full" : "Charging")
                            .font(.system(size: max(12, 15 * v), weight: .semibold, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.ink)
                    }
                    .offset(y: 12 * v)
                    .shadow(color: WatchHorizonPalette.readoutShadow, radius: 2, x: 0, y: 1)
                }
                .accessibilityElement(children: .combine)
                .padding(.bottom, 12 * v)

                Spacer(minLength: 4 * v)

                VStack(spacing: 1 * v) {
                    Text("Pack voltage")
                        .font(.system(size: max(10.5, 13 * v), weight: .medium, design: .rounded))
                        .foregroundStyle(WatchHorizonPalette.ink.opacity(0.9))
                    Text(frame.voltage ?? "—")
                        .font(.system(size: max(15, 19 * v), weight: .semibold, design: .rounded))
                        .foregroundStyle(
                            frame.voltage == nil ? WatchHorizonPalette.mutedInk : WatchHorizonPalette.green)
                }
                .shadow(color: WatchHorizonPalette.canvas.opacity(0.95), radius: 4, x: 0, y: 1)
                .padding(.horizontal, 12 * v)
                .padding(.vertical, 3 * v)
                .background(
                    Capsule()
                        .fill(WatchHorizonPalette.canvas.opacity(0.62))
                )
                .padding(.bottom, 1 * v)
                .accessibilityElement(children: .combine)
            }
            .background {
                WatchHorizonMountainView(
                    preset: .dusk,
                    sunRadius: 17,
                    litAmount: chargeFraction,
                    trailColorOverride: WatchHorizonPalette.green,
                    isFlowing: frame.isTrailFlowing,
                    isNightMode: false,
                    isOffline: false,
                    footpad: nil,
                    reduceMotion: reduceMotion
                )
                .ignoresSafeArea()
            }
        }
    }
}

struct WatchHorizonQuietView: View {
    let frame: WatchSnapshot
    var isOffline = false

    private var isCharging: Bool { !isOffline && frame.state == .charging }
    private var isParked: Bool { !isOffline && frame.isParked }
    private var hasRecording: Bool { !isOffline && !isCharging && !isParked && frame.duration != nil }

    var body: some View {
        GeometryReader { geometry in
            let w = max(1, geometry.size.width)
            let h = max(1, geometry.size.height)
            let u = w / 210.0
            let v = min(u, h / 190.0)

            VStack(spacing: 0) {
                HStack(spacing: 5 * u) {
                    if isCharging {
                        Text("Charge")
                            .font(.system(size: max(12, 15 * u), weight: .semibold, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.green)
                    } else if isParked {
                        Text("Board")
                            .font(.system(size: max(12, 15 * u), weight: .semibold, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.gold)
                    } else {
                        Circle()
                            .fill(WatchHorizonPalette.mutedInk)
                            .frame(width: 7.2 * u, height: 7.2 * u)
                        Text("Ride")
                            .font(.system(size: max(12, 15 * u), weight: .semibold, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.mutedInk)
                    }
                    Spacer()
                }
                .padding(.top, 2 * v)
                .padding(.horizontal, 10 * u)

                Spacer(minLength: 2)

                VStack(spacing: 2 * v) {
                    Text(hasRecording ? (frame.duration ?? "—") : "CutOut")
                        .font(.system(size: max(30, (hasRecording ? 48 : 38) * v), weight: .semibold, design: .rounded))
                        .monospacedDigit()
                        .foregroundStyle(WatchHorizonPalette.quietHero)
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                    if hasRecording {
                        Text("Ride time")
                            .font(.system(size: max(12, 15 * v), weight: .medium, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.quietSub)
                    }
                }

                Spacer(minLength: 4 * v)

                Text("Raise your wrist")
                    .font(.system(size: max(11, 14 * v), weight: .medium, design: .rounded))
                    .foregroundStyle(WatchHorizonPalette.quietSub)
                    .padding(.bottom, 8 * v)
            }
            .background {
                WatchHorizonMountainView(
                    preset: .night,
                    sunRadius: 17,
                    litAmount: isCharging ? Double(frame.battery ?? 0) / 100.0 : 1.0,
                    trailColorOverride: isCharging ? WatchHorizonPalette.green : nil,
                    isFlowing: false,
                    isNightMode: true,
                    isOffline: false,
                    footpad: nil,
                    reduceMotion: true
                )
                .ignoresSafeArea()
            }
        }
    }
}

struct WatchHorizonOfflineView: View {
    let subtitle: String
    var reduceMotion = false
    let onRetry: () -> Void

    var body: some View {
        GeometryReader { geometry in
            let w = max(1, geometry.size.width)
            let h = max(1, geometry.size.height)
            let u = w / 210.0
            let v = min(u, h / 190.0)

            VStack(spacing: 0) {
                Spacer()

                VStack(spacing: 2 * v) {
                    Text("—")
                        .font(.system(size: max(38, 56 * v), weight: .semibold, design: .rounded))
                        .foregroundStyle(WatchHorizonPalette.mutedInk)
                    Text(subtitle)
                        .font(.system(size: max(13, 17 * v), weight: .semibold, design: .rounded))
                        .foregroundStyle(WatchHorizonPalette.ink)
                }

                Spacer()

                Button(action: onRetry) {
                    Text("Waiting for data")
                        .font(.system(size: max(12, 15 * v), weight: .medium, design: .rounded))
                        .foregroundStyle(WatchHorizonPalette.mutedInk)
                }
                .buttonStyle(.plain)
                .padding(.bottom, 8 * v)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background {
                WatchHorizonMountainView(
                    preset: .sunset,
                    sunRadius: 17,
                    litAmount: 0,
                    trailColorOverride: nil,
                    isFlowing: false,
                    isNightMode: false,
                    isOffline: true,
                    footpad: nil,
                    reduceMotion: reduceMotion
                )
                .ignoresSafeArea()
            }
        }
    }
}

private struct HorizonStatusScreen: View {
    let icon: String
    let title: String
    let detail: String
    let accent: Color
    let actionTitle: String
    let action: () -> Void
    let onAlerts: () -> Void

    var body: some View {
        ScrollView {
            VStack(spacing: 3) {
                HStack {
                    Text("CutOut")
                        .font(.system(size: 13.5, weight: .bold, design: .rounded))
                        .foregroundStyle(WatchHorizonPalette.gold)
                    Spacer()
                }
                ZStack {
                    Circle()
                        .fill(accent.opacity(0.14))
                        .frame(width: 32, height: 32)
                    Image(systemName: icon)
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(accent)
                }
                Text(title)
                    .font(.system(size: 15.5, weight: .semibold, design: .rounded))
                    .foregroundStyle(accent)
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
                Text(detail)
                    .font(.system(size: 12, weight: .regular, design: .rounded))
                    .foregroundStyle(WatchHorizonPalette.ink)
                    .multilineTextAlignment(.center)
                    .lineSpacing(-1)
                Button(actionTitle, action: action)
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .tint(accent)
                    .foregroundStyle(WatchHorizonPalette.alertInk)
                    .padding(.top, 2)
                Button("Wrist alerts", action: onAlerts)
                    .font(.footnote)
                    .foregroundStyle(WatchHorizonPalette.mutedInk)
            }
            .padding(.horizontal, 8)
            .padding(.bottom, 4)
        }
    }
}

private struct WatchHorizonHeadroomDetailView: View {
    let frame: WatchSnapshot

    private var color: Color {
        WatchHorizonPalette.headroomColor(for: frame)
    }

    var body: some View {
        VStack(spacing: 8) {
            detailHeader(frame.marginName, color: color)
            Text(frame.marginText ?? "—")
                .font(.system(size: 44, weight: .semibold, design: .rounded))
                .foregroundStyle(color)
            SegmentedBarGauge(percent: frame.margin, color: color)
            Text("\(frame.marginName) headroom")
                .font(.system(size: 14, weight: .medium, design: .rounded))
                .foregroundStyle(WatchHorizonPalette.mutedInk)
            HorizonMetricRow("Duty", frame.duty)
            HorizonMetricRow("Lowest", frame.minimum, valueColor: color)
        }
        .padding(.horizontal, 8)
    }
}

private struct WatchHorizonBatteryDetailView: View {
    let frame: WatchSnapshot

    var body: some View {
        VStack(spacing: 8) {
            detailHeader("Battery", color: frame.battery == nil ? WatchHorizonPalette.gold : WatchHorizonPalette.green)
            Text(frame.battery.map { "\($0)%" } ?? "—")
                .font(.system(size: 44, weight: .semibold, design: .rounded))
                .foregroundStyle(frame.battery == nil ? WatchHorizonPalette.mutedInk : WatchHorizonPalette.green)
            if frame.battery == nil {
                Text("Charge unavailable")
                    .font(.system(size: 14, weight: .medium, design: .rounded))
                    .foregroundStyle(WatchHorizonPalette.mutedInk)
            } else {
                SegmentedBarGauge(percent: frame.battery.map(Double.init), color: WatchHorizonPalette.green)
                Text("Remaining")
                    .font(.system(size: 14, weight: .medium, design: .rounded))
                    .foregroundStyle(WatchHorizonPalette.mutedInk)
            }
            HorizonMetricRow("Voltage", frame.voltage)
            HorizonMetricRow("Current", frame.current)
        }
        .padding(.horizontal, 8)
    }
}

private struct WatchHorizonRecordingDetailView: View {
    let frame: WatchSnapshot
    let samples: [Double]

    private var title: String {
        frame.recording ? "Recording" : frame.duration == nil ? "No recording" : "Paused"
    }

    var body: some View {
        VStack(spacing: 8) {
            detailHeader(title, color: WatchHorizonPalette.gold)
            Text(frame.duration ?? "—")
                .font(.system(size: 42, weight: .semibold, design: .rounded))
                .foregroundStyle(WatchHorizonPalette.gold)
                .minimumScaleFactor(0.6)
                .lineLimit(1)
            Sparkline(values: samples, color: WatchHorizonPalette.gold)
            HorizonMetricRow("Distance", frame.distance)
            HorizonMetricRow("Avg speed", frame.average)
            HorizonMetricRow("Peak", frame.peak)
        }
        .padding(.horizontal, 8)
    }
}

private struct WatchHorizonPowerDetailView: View {
    let frame: WatchSnapshot
    let samples: [Double]
    let onAlerts: () -> Void

    var body: some View {
        VStack(spacing: 8) {
            detailHeader("Power", color: WatchHorizonPalette.blue)
            Text(frame.wristPowerText ?? "—")
                .font(.system(size: 38, weight: .semibold, design: .rounded))
                .foregroundStyle(WatchHorizonPalette.blue)
                .minimumScaleFactor(0.6)
                .lineLimit(1)
            Sparkline(values: samples, color: WatchHorizonPalette.blue)
            HorizonMetricRow("Motor", frame.motor)
            HorizonMetricRow("Controller", frame.controller)
            Button("Wrist alerts", action: onAlerts)
                .font(.footnote)
                .foregroundStyle(WatchHorizonPalette.mutedInk)
        }
        .padding(.horizontal, 8)
    }
}

private func detailHeader(_ title: String, color: Color) -> some View {
    HStack {
        Text(title)
            .font(.system(size: 15, weight: .bold, design: .rounded))
            .foregroundStyle(color)
        Spacer()
    }
}

private struct SegmentedBarGauge: View {
    let percent: Double?
    let color: Color
    private let count = 20

    var body: some View {
        let filled = Int((min(100, max(0, percent ?? 0)) / 100.0 * Double(count)).rounded(.up))
        HStack(spacing: 2) {
            ForEach(0..<count, id: \.self) { index in
                RoundedRectangle(cornerRadius: 2)
                    .fill(percent != nil && index < filled ? color : WatchHorizonPalette.barTrack)
                    .frame(height: 9)
            }
        }
        .accessibilityHidden(true)
    }
}

private struct HorizonMetricRow: View {
    let name: String
    let value: String?
    var valueColor: Color = WatchHorizonPalette.ink

    init(_ name: String, _ value: String?, valueColor: Color = WatchHorizonPalette.ink) {
        self.name = name
        self.value = value
        self.valueColor = valueColor
    }

    var body: some View {
        HStack {
            Text(name)
                .font(.system(size: 14, weight: .medium, design: .rounded))
                .foregroundStyle(WatchHorizonPalette.mutedInk)
            Spacer()
            Text(value ?? "—")
                .font(.system(size: 16, weight: .semibold, design: .rounded))
                .foregroundStyle(value == nil ? WatchHorizonPalette.mutedInk : valueColor)
        }
        .lineLimit(1)
        .minimumScaleFactor(0.7)
    }
}

private struct Sparkline: View {
    let values: [Double]
    let color: Color

    var body: some View {
        Canvas { context, size in
            var baseline = Path()
            baseline.move(to: CGPoint(x: 0, y: size.height - 1))
            baseline.addLine(to: CGPoint(x: size.width, y: size.height - 1))
            context.stroke(baseline, with: .color(WatchHorizonPalette.chartBaseline), lineWidth: 1)

            guard values.count > 1, let low = values.min(), let high = values.max() else { return }
            let span = max(high - low, 1)
            var stroke = Path()
            var fill = Path()
            for (i, value) in values.enumerated() {
                let pt = CGPoint(
                    x: size.width * Double(i) / Double(values.count - 1),
                    y: (size.height - 3) * (1 - (value - low) / span) + 1
                )
                if i == 0 {
                    stroke.move(to: pt)
                    fill.move(to: CGPoint(x: pt.x, y: size.height - 1))
                    fill.addLine(to: pt)
                } else {
                    stroke.addLine(to: pt)
                    fill.addLine(to: pt)
                }
            }
            fill.addLine(to: CGPoint(x: size.width, y: size.height - 1))
            fill.closeSubpath()
            context.fill(fill, with: .color(color.opacity(0.11)))
            context.stroke(
                stroke, with: .color(color), style: StrokeStyle(lineWidth: 2.5, lineCap: .round, lineJoin: .round))
        }
        .frame(height: 36)
        .accessibilityHidden(true)
    }
}

private struct AlertSettings: View {
    @Bindable var link: WatchLink
    @State private var tested = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                detailHeader("Alerts", color: WatchHorizonPalette.gold)
                Toggle("Haptics", isOn: $link.haptics)
                    .tint(WatchHorizonPalette.toggleOn)
                Toggle("Sound", isOn: $link.sound)
                    .tint(WatchHorizonPalette.toggleOn)
                Button(
                    (link.haptics && link.sound)
                        ? "Test both"
                        : (link.sound ? "Test sound" : "Test haptic")
                ) {
                    link.play(critical: false)
                    tested = true
                }
                .buttonStyle(.borderedProminent)
                .tint(WatchHorizonPalette.blue)
                .foregroundStyle(WatchHorizonPalette.alertInk)
                .disabled(!link.sound && !link.haptics)
                .alert("Test alert", isPresented: $tested) {
                    Button("Done") {}
                } message: {
                    Text(link.alertErrorText ?? "This is a test.")
                }
                if let frame = link.frame {
                    if !frame.authorized {
                        Text("Allow CutOut notifications on iPhone.")
                            .font(.footnote)
                            .foregroundStyle(WatchHorizonPalette.amber)
                    } else if !frame.alarmsEnabled {
                        Text("Enable ride alarms on iPhone.")
                            .font(.footnote)
                            .foregroundStyle(WatchHorizonPalette.mutedInk)
                    }
                    HorizonMetricRow(
                        frame.marginName == "Duty" ? "Duty limit" : "PWM limit",
                        frame.alarmLimitText
                    )
                }
                Text("Change limits on iPhone.")
                    .font(.footnote)
                    .foregroundStyle(WatchHorizonPalette.mutedInk)
            }
            .padding(.horizontal, 8)
        }
    }
}
