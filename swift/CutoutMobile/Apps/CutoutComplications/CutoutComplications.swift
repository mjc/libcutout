import SwiftUI
import WidgetKit

private struct RideEntry: TimelineEntry {
    let date: Date
    let snapshot: WatchSnapshot?

    func observed(for instrument: Instrument) -> WatchSnapshot? {
        guard let snapshot, snapshot.hasComplicationReading(for: instrument.snapshotInstrument) else { return nil }
        return snapshot
    }

    var rectangularObserved: WatchSnapshot? {
        guard let snapshot, snapshot.hasObservedComplicationValue else { return nil }
        return snapshot
    }
}

private struct RideProvider: TimelineProvider {
    private let refreshInterval: TimeInterval = 5 * 60

    func placeholder(in context: Context) -> RideEntry {
        var sample = WatchSnapshot(sent: .now, expires: .now.addingTimeInterval(60), state: .live)
        sample.speed = 24
        sample.unit = "mph"
        sample.battery = 76
        sample.margin = 38
        sample.duration = "32:18"
        return RideEntry(date: .now, snapshot: sample)
    }

    private func entry() -> RideEntry {
        let data = UserDefaults(suiteName: WatchSnapshot.group)?.data(forKey: WatchSnapshot.key)
        return RideEntry(date: .now, snapshot: data.flatMap { WatchSnapshot.receive($0, after: nil, at: .now) })
    }

    func getSnapshot(in context: Context, completion: @escaping (RideEntry) -> Void) {
        let current = entry()
        if context.isPreview && current.rectangularObserved == nil {
            completion(placeholder(in: context))
        } else {
            completion(current)
        }
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<RideEntry>) -> Void) {
        let first = entry()
        completion(Timeline(entries: [first], policy: .after(.now.addingTimeInterval(refreshInterval))))
    }
}

private enum Instrument: String, CaseIterable {
    case battery = "Battery"
    case margin = "Headroom"
    case speed = "Speed"
    case time = "Ride time"

    var snapshotInstrument: WatchSnapshot.ComplicationInstrument {
        switch self {
        case .battery: .battery
        case .margin: .margin
        case .speed: .speed
        case .time: .time
        }
    }

    func value(_ frame: WatchSnapshot) -> String {
        switch self {
        case .battery:
            return frame.battery.map { "\($0)%" } ?? "—"
        case .margin:
            return frame.margin.map { $0.formatted(.number.precision(.fractionLength(0))) + "%" } ?? "—"
        case .speed:
            let unit = frame.unit.isEmpty ? "mph" : frame.unit
            return frame.speed.map { $0.formatted(.number.precision(.fractionLength(0))) + " " + unit } ?? "—"
        case .time:
            return frame.duration ?? "—"
        }
    }

    func circularPrimaryValue(_ frame: WatchSnapshot, stale: Bool) -> String {
        switch self {
        case .speed where !stale:
            return frame.speed.map { $0.formatted(.number.precision(.fractionLength(0))) } ?? "—"
        default:
            return value(frame)
        }
    }

    func circularLabel(for frame: WatchSnapshot?) -> String {
        switch self {
        case .battery: return "BATT"
        case .margin: return (frame?.marginName ?? "PWM").uppercased()
        case .speed: return frame?.unit.isEmpty == false ? (frame?.unit ?? "Speed") : "Speed"
        case .time: return "TIME"
        }
    }

    func progress(for frame: WatchSnapshot) -> Double? {
        switch self {
        case .battery: return frame.battery.map { Double($0) / 100.0 }
        case .margin: return frame.margin.map { Double($0) / 100.0 }
        case .speed, .time: return nil
        }
    }

    func accentColor(for frame: WatchSnapshot?) -> Color {
        switch self {
        case .battery: return WatchHorizonPalette.green
        case .margin: return WatchHorizonPalette.headroomColor(for: frame)
        case .speed, .time: return WatchHorizonPalette.gold
        }
    }
}

private struct ComplicationView: View {
    @Environment(\.widgetFamily) private var family
    @Environment(\.isLuminanceReduced) private var dimmed
    @Environment(\.widgetRenderingMode) private var renderingMode
    let entry: RideEntry
    let instrument: Instrument
    var nightSummary = false

    private var monochrome: Bool {
        dimmed || renderingMode != .fullColor
    }

    var body: some View {
        Group {
            if family == .accessoryRectangular {
                if let frame = entry.rectangularObserved {
                    rectangularSummary(frame, stale: true)
                } else {
                    emptyView
                }
            } else if let frame = entry.observed(for: instrument) {
                staleView(frame)
            } else {
                emptyView
            }
        }
        .lineLimit(1)
        .minimumScaleFactor(0.5)
        .monospacedDigit()
        .containerBackground(for: .widget) {
            if family == .accessoryRectangular {
                WatchHorizonValleyCardBackdrop(quiet: true, night: nightSummary)
            } else {
                WatchHorizonPalette.canvas
            }
        }
    }

    @ViewBuilder
    private func staleView(_ frame: WatchSnapshot) -> some View {
        switch family {
        case .accessoryInline:
            Text("Last \(instrument.value(frame))")
                .foregroundStyle(WatchHorizonPalette.mutedInk)
        case .accessoryCorner:
            cornerView(
                value: "Last \(instrument.value(frame))",
                label: "Last \(instrument.rawValue)",
                progress: instrument.progress(for: frame),
                color: WatchHorizonPalette.mutedInk)
        case .accessoryCircular:
            circularView(
                value: instrument.circularPrimaryValue(frame, stale: true),
                label: "Last",
                progress: instrument.progress(for: frame),
                color: WatchHorizonPalette.mutedInk,
                showScenery: false,
                compactValue: instrument == .speed)
        default:
            rectangularSummary(frame, stale: true)
        }
    }

    @ViewBuilder
    private var emptyView: some View {
        switch family {
        case .accessoryInline:
            Text("CutOut —")
                .foregroundStyle(WatchHorizonPalette.mutedInk)
        case .accessoryCorner:
            Text("—")
                .widgetCurvesContent()
                .foregroundStyle(WatchHorizonPalette.mutedInk)
                .widgetLabel { Text("CutOut") }
        case .accessoryCircular:
            circularView(
                value: "—",
                label: instrument.circularLabel(for: nil),
                progress: nil,
                color: WatchHorizonPalette.mutedInk,
                showScenery: false,
                compactValue: false)
        default:
            GeometryReader { geometry in
                let u = min(geometry.size.width / 188.0, geometry.size.height / 98.0)
                VStack(alignment: .leading, spacing: 3 * u) {
                    HStack {
                        Text("CutOut")
                            .font(.system(size: max(10.5, 13 * u), weight: .semibold, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.mutedInk)
                        Spacer()
                        if let last = entry.snapshot {
                            Text(last.sent, style: .time)
                                .font(.system(size: max(10, 12 * u), weight: .medium, design: .rounded))
                                .foregroundStyle(WatchHorizonPalette.mutedInk)
                        }
                    }
                    Spacer(minLength: 0)
                    Text("No recent data")
                        .font(.system(size: max(12.5, 16 * u), weight: .semibold, design: .rounded))
                        .foregroundStyle(WatchHorizonPalette.ink)
                    Spacer(minLength: 0)
                }
            }
        }
    }

    private func circularView(
        value: String,
        label: String,
        progress: Double?,
        color: Color,
        showScenery: Bool,
        compactValue: Bool
    ) -> some View {
        GeometryReader { geometry in
            let s = min(geometry.size.width, geometry.size.height) / 58.0
            ZStack {
                WatchHorizonCircularBackdrop(showScenery: showScenery, progress: progress, accent: color)
                VStack(spacing: (showScenery ? 4 : 1) * s) {
                    Text(value)
                        .font(.system(size: (compactValue ? 12 : 16) * s, weight: .bold, design: .rounded))
                        .foregroundStyle(color)
                    Text(label)
                        .font(.system(size: max(8.5, 10 * s), weight: .medium, design: .rounded))
                        .foregroundStyle(WatchHorizonPalette.mutedInk)
                }
                .padding(.horizontal, 4 * s)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .widgetAccentable()
    }

    private func cornerView(value: String, label: String, progress: Double?, color: Color) -> some View {
        Text(value)
            .widgetCurvesContent()
            .foregroundStyle(color)
            .widgetLabel {
                if let progress {
                    Gauge(value: min(100, max(0, progress * 100)), in: 0...100) {
                        Text(label)
                    }
                    .tint(color)
                } else {
                    Text(label)
                }
            }
    }

    private func rectangularSummary(_ frame: WatchSnapshot, stale: Bool) -> some View {
        let quiet = stale || monochrome
        return GeometryReader { geometry in
            let u = min(geometry.size.width / 188.0, geometry.size.height / 98.0)
            VStack(alignment: .leading, spacing: 2 * u) {
                HStack {
                    Text(stale ? "Last observed" : "CutOut")
                        .font(.system(size: max(10.5, 13 * u), weight: .semibold, design: .rounded))
                        .foregroundStyle(quiet ? WatchHorizonPalette.mutedInk : WatchHorizonPalette.gold)
                    Spacer()
                    if stale {
                        Text(frame.sent, style: .relative)
                            .font(.system(size: max(10, 12 * u), weight: .medium, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.ink)
                    } else {
                        Text(frame.sent, style: .time)
                            .font(.system(size: max(10, 12 * u), weight: .medium, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.ink)
                    }
                }

                Spacer(minLength: 0)

                if frame.state == .charging {
                    HStack(alignment: .firstTextBaseline, spacing: 4 * u) {
                        Text(Instrument.battery.value(frame))
                            .font(.system(size: max(20, 28 * u), weight: .bold, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.ink)
                        Text(frame.battery == 100 ? "Full" : "Charging")
                            .font(.system(size: max(10.5, 13 * u), weight: .medium, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.ink)
                    }
                } else if frame.isParked {
                    Text("Parked")
                        .font(.system(size: max(18, 24 * u), weight: .bold, design: .rounded))
                        .foregroundStyle(WatchHorizonPalette.ink)
                } else {
                    let unitText = frame.unit.isEmpty ? "mph" : frame.unit
                    HStack(alignment: .firstTextBaseline, spacing: 4 * u) {
                        Text(frame.speed.map { $0.formatted(.number.precision(.fractionLength(0))) } ?? "—")
                            .font(.system(size: max(21, 30 * u), weight: .bold, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.ink)
                        Text(unitText)
                            .font(.system(size: max(10.5, 13 * u), weight: .medium, design: .rounded))
                            .foregroundStyle(WatchHorizonPalette.ink)
                    }
                }

                Spacer(minLength: 0)

                HStack {
                    if frame.state == .charging {
                        Text("Pack \(frame.voltage ?? "—")")
                            .font(.system(size: max(10.5, 13 * u), weight: .semibold, design: .rounded))
                            .foregroundStyle(quiet ? WatchHorizonPalette.mutedInk : WatchHorizonPalette.gold)
                    } else if frame.isParked {
                        Text("Power \(frame.wristPowerText ?? "—")")
                            .font(.system(size: max(10.5, 13 * u), weight: .semibold, design: .rounded))
                            .foregroundStyle(quiet ? WatchHorizonPalette.mutedInk : WatchHorizonPalette.gold)
                    } else {
                        switch frame.rideMode {
                        case .drive:
                            Text("Power \(frame.wristPowerText ?? "—")")
                                .font(.system(size: max(10.5, 13 * u), weight: .semibold, design: .rounded))
                                .foregroundStyle(quiet ? WatchHorizonPalette.mutedInk : WatchHorizonPalette.gold)
                        case .balance:
                            Text("\(frame.marginName) \(Instrument.margin.value(frame))")
                                .font(.system(size: max(10.5, 13 * u), weight: .semibold, design: .rounded))
                                .foregroundStyle(
                                    quiet
                                        ? WatchHorizonPalette.mutedInk
                                        : WatchHorizonPalette.headroomColor(for: frame))
                        case .unavailable:
                            EmptyView()
                        }
                    }
                    Spacer()
                    Text(Instrument.battery.value(frame))
                        .font(.system(size: max(11, 14 * u), weight: .semibold, design: .rounded))
                        .foregroundStyle(quiet ? WatchHorizonPalette.mutedInk : WatchHorizonPalette.green)
                }
            }
        }
    }
}

extension Instrument {
    @MainActor fileprivate var configuration: some WidgetConfiguration {
        let instrument = self
        return StaticConfiguration(kind: "CutOut." + instrument.rawValue, provider: RideProvider()) { entry in
            ComplicationView(entry: entry, instrument: instrument)
        }
        .configurationDisplayName(Text(instrument.rawValue))
        .description("Latest CutOut ride snapshot")
        .supportedFamilies(
            instrument == .battery
                ? [.accessoryCircular, .accessoryInline, .accessoryCorner, .accessoryRectangular]
                : [.accessoryCircular, .accessoryInline, .accessoryCorner])
    }
}

private struct BatteryWidget: Widget {
    var body: some WidgetConfiguration { Instrument.battery.configuration }
}

private struct MarginWidget: Widget {
    var body: some WidgetConfiguration { Instrument.margin.configuration }
}

private struct SpeedWidget: Widget {
    var body: some WidgetConfiguration { Instrument.speed.configuration }
}

private struct TimeWidget: Widget {
    var body: some WidgetConfiguration { Instrument.time.configuration }
}

private struct SmartStackWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "CutOut.SmartStack", provider: RideProvider()) { entry in
            ComplicationView(entry: entry, instrument: .battery, nightSummary: true)
        }
        .configurationDisplayName(Text("Horizon Ride"))
        .description("Smart Stack ride summary")
        .supportedFamilies([.accessoryRectangular])
    }
}

@main
struct CutoutComplications: WidgetBundle {
    var body: some Widget {
        BatteryWidget()
        MarginWidget()
        SpeedWidget()
        TimeWidget()
        SmartStackWidget()
    }
}
