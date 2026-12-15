import SwiftUI

private enum WatchAppPalette {
    static let canvas = Color(red: 0x12 / 255, green: 0x10 / 255, blue: 0x19 / 255)
    static let ink = Color(red: 0xFF / 255, green: 0xF5 / 255, blue: 0xE8 / 255)
    static let mutedInk = Color(red: 0x9C / 255, green: 0x8F / 255, blue: 0xA8 / 255)
    static let peach = Color(red: 0xFF / 255, green: 0xAD / 255, blue: 0x83 / 255)
    static let mint = Color(red: 0x7D / 255, green: 0xE2 / 255, blue: 0xB8 / 255)
    static let amber = Color(red: 0xF5 / 255, green: 0xB7 / 255, blue: 0x31 / 255)
    static let coral = Color(red: 0xFF / 255, green: 0x6B / 255, blue: 0x6B / 255)
    static let barTrack = Color(red: 0x24 / 255, green: 0x1D / 255, blue: 0x2D / 255)
}

@main
struct CutoutWatch: App {
    @State private var link = WatchLink()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            WristDashboard(link: link)
                .onChange(of: phase, initial: true) { _, value in
                    if value == .active { link.start() } else if value == .background { link.suspend() }
                }
        }
    }
}

private struct WristDashboard: View {
    @Bindable var link: WatchLink
    @Environment(\.isLuminanceReduced) private var dimmed
    @State private var settings = false
    @State private var opened = false
    @State private var page = 0

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.5)) { clock in
            Group {
                if let notice = link.notice, let frame = link.frame, notice.visible(on: frame, at: clock.date) {
                    message(
                        notice.saved ? "checkmark.circle" : "exclamationmark.triangle.fill",
                        notice.title, notice.body,
                        notice.saved
                            ? WatchAppPalette.mint : notice.critical ? WatchAppPalette.coral : WatchAppPalette.peach,
                        "Dismiss"
                    ) { link.notice = nil }
                } else if let frame = link.frame, frame.fresh(at: clock.date) {
                    content(frame)
                        .overlay(alignment: .top) {
                            if clock.date < link.reconnectedUntil {
                                Text("Back online").font(.caption2).foregroundStyle(WatchAppPalette.mint).background(
                                    .black)
                            }
                        }
                } else if link.frame == nil {
                    message(
                        "iphone", "Set up CutOut", "Open CutOut on your iPhone.", WatchAppPalette.amber, "Check again",
                        link.start)
                } else {
                    message(
                        link.reachable ? "clock" : "iphone.slash",
                        link.reachable ? "Data delayed" : "iPhone offline",
                        link.errorText ?? (link.reachable ? "Waiting for fresh data." : "Bring your iPhone closer."),
                        WatchAppPalette.peach, "Retry", link.start)
                }
            }
            .monospacedDigit()
        }
        .onChange(of: link.frame?.state) { _, state in
            if state != .live {
                opened = false
                page = 0
            }
        }
        .sheet(isPresented: $settings) { AlertSettings(link: link) }
    }

    @ViewBuilder
    private func content(_ frame: WatchSnapshot) -> some View {
        switch frame.state {
        case .idle:
            message(
                "link", "No vehicle", "Connect a vehicle on your iPhone.", WatchAppPalette.peach, "Check again",
                link.start)
        case .connecting:
            message(
                "antenna.radiowaves.left.and.right", "Connecting", "Waiting for telemetry.", WatchAppPalette.peach,
                "Retry", link.start)
        case .disconnected:
            message(
                "link.badge.plus", "Vehicle offline", "Reconnect on your iPhone.", WatchAppPalette.peach, "Retry",
                link.start)
        case .delayed:
            message("clock", "Data delayed", "Waiting for fresh data.", WatchAppPalette.peach, "Retry", link.start)
        case .charging:
            ScrollView {
                Label("Charging", systemImage: "bolt.fill").foregroundStyle(WatchAppPalette.mint)
                BatteryPanel(frame: frame)
                settingsButton
            }
        case .live:
            if dimmed {
                VStack {
                    Text(frame.duration ?? "—").font(.title)
                    Text("Raise your wrist for live gauges").foregroundStyle(WatchAppPalette.mutedInk)
                }
            } else if !opened && frame.duration == nil && frame.speed == 0 {
                message(
                    "checkmark.circle", "Connected", frame.battery.map { "Battery \($0)%" } ?? "No active recording",
                    WatchAppPalette.mint, "View gauges"
                ) { opened = true }
            } else {
                TabView(selection: $page) {
                    WatchSpeedPanel(frame: frame).tag(0)
                    ScrollView {
                        Text(frame.marginName + " headroom")
                        PercentGauge(value: frame.margin, color: WatchAppPalette.peach)
                        Metric("Duty", frame.duty)
                        Metric("Lowest", frame.minimum)
                    }.tag(1)
                    ScrollView { BatteryPanel(frame: frame) }.tag(2)
                    ScrollView {
                        Text(frame.recording ? "Recording" : frame.duration == nil ? "No recording" : "Paused")
                            .foregroundStyle(WatchAppPalette.amber)
                        Text(frame.duration ?? "—").font(.title)
                        Sparkline(values: link.samples.compactMap(\.speed), color: WatchAppPalette.amber)
                        Metric("Distance", frame.distance)
                        Metric("Average", frame.average)
                        Metric("Peak", frame.peak)
                    }.tag(3)
                    ScrollView {
                        Text("Power").foregroundStyle(WatchAppPalette.peach)
                        Text(frame.power ?? "—").font(.title2)
                        Sparkline(values: link.samples.compactMap(\.watts), color: WatchAppPalette.peach)
                        Metric("Motor", frame.motor)
                        Metric("Controller", frame.controller)
                        settingsButton
                    }.tag(4)
                    AlertSettings(link: link).tag(5)
                }.tabViewStyle(.page)
            }
        }
    }

    private var settingsButton: some View {
        Button("Wrist alerts") { settings = true }
    }

    private func message(
        _ icon: String, _ title: String, _ detail: String, _ color: Color,
        _ action: String, _ perform: @escaping () -> Void
    ) -> some View {
        ScrollView {
            VStack(spacing: 6) {
                Image(systemName: icon).font(.title2).foregroundStyle(color)
                Text(title).font(.headline).foregroundStyle(color)
                Text(detail).font(.footnote)
                Button(action, action: perform).tint(color)
                settingsButton
            }.multilineTextAlignment(.center)
        }
    }
}

private struct BatteryPanel: View {
    let frame: WatchSnapshot
    var body: some View {
        Text("Battery").foregroundStyle(WatchAppPalette.mint)
        PercentGauge(value: frame.battery.map(Double.init), color: WatchAppPalette.mint)
        if frame.battery == nil { Text("Charge unavailable").font(.footnote) }
        Metric("Voltage", frame.voltage)
        Metric("Current", frame.current)
    }
}

private struct PercentGauge: View {
    let value: Double?
    let color: Color
    var body: some View {
        Text(value.map { $0.formatted(.number.precision(.fractionLength(0...1))) + "%" } ?? "—")
            .font(.largeTitle.bold()).foregroundStyle(color)
        if let value { ProgressView(value: value, total: 100).tint(color) }
    }
}

private struct Metric: View {
    let name: String
    let value: String?
    init(_ name: String, _ value: String?) {
        self.name = name
        self.value = value
    }
    var body: some View {
        LabeledContent(name) { Text(value ?? "—").foregroundStyle(.white) }
            .font(.footnote).minimumScaleFactor(0.7)
    }
}

private struct Sparkline: View {
    let values: [Double]
    let color: Color
    var body: some View {
        Canvas { context, size in
            guard values.count > 1, let low = values.min(), let high = values.max() else { return }
            var path = Path()
            for (i, value) in values.enumerated() {
                let point = CGPoint(
                    x: size.width * Double(i) / Double(values.count - 1),
                    y: size.height * (1 - (value - low) / max(high - low, 1)))
                if i == 0 { path.move(to: point) } else { path.addLine(to: point) }
            }
            context.stroke(path, with: .color(color), lineWidth: 2)
        }.frame(height: 32).accessibilityHidden(true)
    }
}

private struct AlertSettings: View {
    @Bindable var link: WatchLink
    @State private var tested = false
    var body: some View {
        ScrollView {
            Toggle("Haptics", isOn: $link.haptics)
            Toggle("Sound", isOn: $link.sound)
            Button("Test alert") {
                link.play(critical: false)
                tested = true
            }
            .disabled(!link.sound && !link.haptics)
            .alert("Test alert", isPresented: $tested) {
                Button("Done") {}
            } message: {
                Text(link.errorText ?? "This is a test.")
            }
            if let frame = link.frame {
                if !frame.authorized {
                    Text("Allow CutOut notifications on iPhone.").foregroundStyle(WatchAppPalette.peach)
                } else if !frame.alarmsEnabled {
                    Text("Enable ride alarms on iPhone.")
                }
                Metric("PWM duty", frame.alarmLimit.map { "\($0)%" })
            }
            Text("Change limits on iPhone.").font(.footnote).foregroundStyle(WatchAppPalette.mutedInk)
        }
    }
}
